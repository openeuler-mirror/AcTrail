"""Locked artifact publication and atomic activation of a single deployment link."""

from __future__ import annotations

import ctypes
import errno
import fcntl
import os
import re
import stat
import sys
import tempfile
from contextlib import contextmanager
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Iterator, TypeVar

_Published = TypeVar("_Published")


def _exchange(left: Path, right: Path) -> None:
    """Repair an existing package without a window where current is dangling."""
    libc = ctypes.CDLL(None, use_errno=True)
    if sys.platform == "darwin":
        result = libc.renamex_np(os.fsencode(left), os.fsencode(right), 2)  # RENAME_SWAP
    elif hasattr(libc, "renameat2"):
        # Absolute paths, AT_FDCWD, RENAME_EXCHANGE.
        result = libc.renameat2(-100, os.fsencode(left), -100, os.fsencode(right), 2)
    else:
        raise RuntimeError("atomic directory exchange unavailable, keeping original artifact")
    if result:
        error = ctypes.get_errno()
        raise OSError(error, os.strerror(error), str(right))


@dataclass(frozen=True)
class ProcessReferences:
    names: frozenset[str] = frozenset()
    uncertain: str | None = None


def process_references(
    root: Path,
    current_root: Path | None,
    proc_root: Path,
) -> ProcessReferences:
    """Find open, mapped, mounted and command-line references; fail closed."""
    names: set[str] = set()
    uncertain: str | None = None

    def reference_pattern(path: Path) -> re.Pattern[str]:
        # Command lines can use the checkout path or the physical path of a relocated local/.
        prefixes = {str(path), str(path.resolve())}
        return re.compile(r"(?:" + "|".join(map(re.escape, prefixes)) + r")/([^/\s\x00\"']+)")

    artifacts = reference_pattern(root)
    links = reference_pattern(current_root) if current_root is not None else None
    physical_root = root.resolve()

    def collect_target(target: Path) -> None:
        resolved = target.resolve()
        if resolved != physical_root and resolved.is_relative_to(physical_root):
            names.add(resolved.relative_to(physical_root).parts[0])

    def collect(value: str) -> None:
        value = value.replace(r"\040", " ")
        names.update(artifacts.findall(value))
        if current_root is not None and links is not None:
            for name in links.findall(value):
                collect_target(current_root / name)

    def collect_arguments(cmdline: str, cwd: Path | None) -> None:
        # A reader can use a relative path or another checkout's current link.
        # Preserve spaces and recognize both --config=PATH and ctr's
        # --mount type=bind,src=PATH,dst=... arguments.
        for field in re.split(r"\x00|,(?=[\w.-]+=)", cmdline):
            if "/" not in field:
                continue
            path = Path(re.sub(r"^[\w.-]+=", "", field))
            if not path.is_absolute():
                if cwd is None:
                    continue
                path = cwd / path
            if "current" in path.parts or root.name in path.parts:
                collect_target(path)

    def unavailable(path: Path, error: OSError) -> None:
        nonlocal uncertain
        if error.errno not in {errno.ENOENT, errno.ESRCH}:
            uncertain = f"cannot inspect {path}: {error}"

    try:
        processes = list(proc_root.iterdir())
    except OSError as error:
        return ProcessReferences(uncertain=f"cannot inspect {proc_root}: {error}")
    for process in processes:
        if not process.name.isdigit():
            continue
        cwd = None
        try:
            cwd = Path(os.readlink(process / "cwd"))
            collect(str(cwd))
        except OSError as error:
            unavailable(process / "cwd", error)
        files = ("mountinfo",) if int(process.name) == os.getpid() else ("cmdline", "maps", "mountinfo")
        for name in files:
            path = process / name
            try:
                value = path.read_bytes().decode("utf-8", errors="surrogateescape")
                collect(value)
                if name == "cmdline":
                    collect_arguments(value, cwd)
            except OSError as error:
                if name == "mountinfo" and error.errno == errno.EINVAL:
                    # Exited tasks have no mount namespace. Only ignore the
                    # error if /proc confirms that the task is a zombie.
                    try:
                        status = (process / "status").read_bytes()
                    except OSError:
                        pass
                    else:
                        if re.search(rb"^State:\s+Z\b", status, re.MULTILINE):
                            continue
                unavailable(path, error)
        try:
            descriptors = list((process / "fd").iterdir())
        except OSError as error:
            unavailable(process / "fd", error)
            descriptors = []
        for path in [*descriptors, process / "root", process / "exe"]:
            try:
                collect(os.readlink(path))
            except OSError as error:
                unavailable(path, error)
    return ProcessReferences(frozenset(names), uncertain)


class ArtifactStore:
    def __init__(self, root: Path, *, proc_root: Path = Path("/proc")) -> None:
        self.root = root
        self.proc_root = proc_root
        self.reference_root: Path | None = None

    @contextmanager
    def locked(
        self, *, check_only: bool = False, reference_root: Path | None = None,
    ) -> Iterator[None]:
        # A check-only invocation must not create directories or a lock file.
        lock = self.root / ".prepare.lock"
        if check_only and not lock.exists():
            yield
            return
        if not check_only:
            self.root.mkdir(parents=True, exist_ok=True)
        flags = os.O_RDONLY | os.O_NOFOLLOW
        if not check_only:
            flags |= os.O_CREAT
        descriptor = os.open(lock, flags, 0o644)
        try:
            if not stat.S_ISREG(os.fstat(descriptor).st_mode):
                raise RuntimeError(f"artifact lock is not a regular file: {lock}")
            fcntl.flock(descriptor, fcntl.LOCK_SH if check_only else fcntl.LOCK_EX)
            self.reference_root = reference_root
            yield
        finally:
            self.reference_root = None
            os.close(descriptor)

    def references(self) -> ProcessReferences:
        return process_references(self.root, self.reference_root, self.proc_root)

    def assert_unused(self, path: Path) -> None:
        references = self.references()
        if references.uncertain is not None or path.name in references.names:
            reason = references.uncertain or "referenced by a running process"
            raise RuntimeError(f"cannot replace in-use artifact {path}: {reason}")

    def publish(
        self,
        staging: Path,
        final: Path,
        validate: Callable[[Path], _Published],
    ) -> _Published:
        # Never infer ownership from a .backup filename or replace an unknown tree.
        replacing = os.path.lexists(final)
        if replacing:
            self.assert_unused(final)
            _exchange(staging, final)
        else:
            os.replace(staging, final)
        try:
            self.sync()
            published = validate(final)
        except BaseException:
            if replacing:
                _exchange(staging, final)
            else:
                os.replace(final, staging)
            self.sync()
            raise
        if replacing:
            # Leave damaged inputs intact for diagnosis, even if interrupted here.
            print(f"artifact_repair=preserved old={staging}", flush=True)
        return published

    def activate(self, manifest: Path, *, current: Path, backend: str, egress_mode: str) -> None:
        if current.is_symlink():
            raise ValueError(f"unexpected symlink for deployment directory: {current}")
        # Resolve ancestors before computing the relative link (e.g. local/ on another volume).
        current = current.resolve()
        if current.is_relative_to(self.root.resolve()):
            raise ValueError("current root must be outside the artifact root")
        current.mkdir(parents=True, exist_ok=True)
        mode = "vsock" if egress_mode == "vsock-bridge" else "network"
        link = current / f"{backend}-{mode}"
        if not link.is_symlink() and link.exists():
            raise RuntimeError(f"refusing to replace non-link: {link}")
        target = os.path.relpath(manifest.parent.resolve(strict=True), current)
        if not link.is_symlink() or os.readlink(link) != target:
            # Publish in one rename. Until it succeeds, readers still see the old link.
            with tempfile.TemporaryDirectory(dir=current, prefix=".switch-") as tmp:
                pending = Path(tmp) / "link"
                pending.symlink_to(target)
                os.replace(pending, link)
        # Also retry a failed directory sync when the requested link is already in place.
        try:
            self.sync(current)
        except OSError as error:
            raise RuntimeError(
                f"deployment link is in place: {link} -> {target}, "
                f"but directory sync failed, durability unconfirmed: {error}"
            ) from error
        print(f"artifact_current={link}", flush=True)

    def sync(self, directory: Path | None = None) -> None:
        descriptor = os.open(directory or self.root, os.O_RDONLY | os.O_DIRECTORY)
        try:
            os.fsync(descriptor)
        finally:
            os.close(descriptor)
