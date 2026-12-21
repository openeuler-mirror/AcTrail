"""Build only the selected Kata binaries. No system installer or web assets."""
import json
import os
from pathlib import Path
import subprocess

from v2_artifacts_support.metadata import source_commit
from v2_artifacts_support.model import GUEST_RELEASE_FILES, RELEASE_FILES, RUNTIME_RELEASE_FILES


def record_revision(repo: Path, log_path: Path) -> str:
    with log_path.open("w", encoding="utf-8") as log:
        commit = source_commit(repo, log=log)
        print(f"source_commit={commit}", file=log)
        return commit


def _release_directory(repo: Path, messages: str, expected: set[str]) -> Path:
    # Cargo also emits compiler-artifact for fresh outputs on a cache hit.
    # A leftover file without such a record must never satisfy this build.
    outputs = set()
    for line in messages.splitlines():
        try:
            message = json.loads(line)
        except json.JSONDecodeError as error:
            raise RuntimeError("invalid Cargo JSON output") from error
        if message.get("reason") == "compiler-artifact":
            outputs.update(Path(name) for name in message["filenames"] if Path(name).name in expected)
    missing = expected - {path.name for path in outputs}
    if missing:
        raise RuntimeError(f"Cargo did not produce: {', '.join(sorted(missing))}")
    directories = {path.parent.resolve() for path in outputs}
    if len(directories) != 1:
        raise RuntimeError(f"ambiguous Kata release directories: {sorted(directories)}")
    directory = directories.pop()
    target = (repo / "target").resolve()
    if directory != target / "release":
        version = subprocess.run(["rustc", "-vV"], cwd=repo, text=True, capture_output=True)
        host = next((line[6:] for line in version.stdout.splitlines() if line.startswith("host: ")), None)
        if version.returncode or not host or directory != target / host / "release":
            raise RuntimeError(f"Kata requires a native release, got {directory} (host={host})")
    for path in outputs:
        if not path.is_file() or (path.suffix != ".so" and not os.access(path, os.X_OK)):
            raise RuntimeError(f"unusable Kata build output: {path}")
    return directory


def build_release(repo: Path, cases: set[str], log_path: Path, commit: str) -> Path:
    packages = ["daemon", "ctl", "view", "tls_payload_probe_sync"]
    expected = set(RUNTIME_RELEASE_FILES.values())
    isolation = any(case.startswith("execution_isolation_") for case in cases)
    if isolation or "virtual_container" in cases:
        packages.append("sb")
        expected.update(GUEST_RELEASE_FILES.values())
    if isolation:
        packages += ["vsock_gateway", "alert-proxy"]
        expected.update(RELEASE_FILES.values())
        expected.add("actraild-alert-proxy")
    command = [
        "cargo", "build", "--release", "--locked", "--target-dir", str(repo / "target"),
        "--message-format=json-render-diagnostics",
    ]
    for name in packages:
        command.extend(["-p", name])
    with log_path.open("a", encoding="utf-8") as log:
        if log.tell() == 0:
            print(f"source_commit={commit}", file=log, flush=True)
        result = subprocess.run(command, cwd=repo, text=True, stdout=subprocess.PIPE, stderr=log)
        if result.returncode:
            raise RuntimeError(f"Cargo build failed (exit {result.returncode}), see {log_path}")
        directory = _release_directory(repo, result.stdout, expected)
        print(f"kata_bin_dir={directory}", file=log)
        return directory
