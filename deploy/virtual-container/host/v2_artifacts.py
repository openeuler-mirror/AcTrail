"""Content-addressed packages for Kata deployment and regression runs."""

from __future__ import annotations

import os
import shutil
import signal
import subprocess
import sys
import tempfile
import time
from contextlib import suppress
from pathlib import Path
from typing import Any, Mapping, Sequence

from v2_artifacts_support import OTEL_PLUGIN, TOOLS, deployment_state_dir
from v2_artifacts_support.backend import kata_backend
from v2_artifacts_support.checksums import sha256_file
from v2_artifacts_support.containerd_image import (
    containerd_image_check_ready,
    verified_image_archive_snapshot,
)
from v2_artifacts_support.manifest import RuntimeArtifacts, verify_guest_inputs
from v2_artifacts_support.io import atomic_json
from v2_artifacts_support.metadata import (
    build_input_document, bundle_dependencies, cache_key_for, display_path, fsync_tree,
    restore_invoking_user_ownership, shell_display, source_commit,
)
from v2_artifacts_support.model import PreparationInputs
from v2_artifacts_support.store import ArtifactStore


class CommandExecutor:
    @staticmethod
    def _stop_group(child: subprocess.Popen[str]) -> str:
        # Let the injector's EXIT trap detach its loop device. A grandchild
        # can hold the pipes open even after the shell itself has exited.
        diagnostic = None
        for sig, timeout in ((signal.SIGTERM, 5), (signal.SIGKILL, 2)):
            deadline = time.monotonic() + timeout
            with suppress(ProcessLookupError):
                os.killpg(child.pid, sig)
            if diagnostic is None:
                try:
                    _, diagnostic = child.communicate(timeout=timeout)
                except subprocess.TimeoutExpired:
                    continue
            # A worker that redirects its output can outlive both pipes.
            # Give it only the remainder of this signal's grace period.
            while True:
                try:
                    os.killpg(child.pid, 0)
                except ProcessLookupError:
                    return diagnostic
                remaining = deadline - time.monotonic()
                if remaining <= 0:
                    break
                time.sleep(min(0.05, remaining))
        for stream in (child.stdout, child.stderr):
            if stream is not None:
                stream.close()
        child.poll()
        return f"{diagnostic or ''}failed to drain process group {child.pid} after SIGKILL"

    def __init__(self, *, search_path: str | None = None):
        self.search_path = search_path

    def run(
        self,
        command: Sequence[str],
        *,
        environment: Mapping[str, str] | None = None,
        capture: bool = False,
    ) -> subprocess.CompletedProcess[str]:
        endpoint = command[command.index("--otel-endpoint") + 1] if "--otel-endpoint" in command else None
        printable = " ".join(
            "<redacted>" if value == endpoint else shell_display(value) for value in command
        )
        print(f"+ {printable}", flush=True)
        if self.search_path:
            environment = dict(environment or os.environ, PATH=self.search_path)
        child = subprocess.Popen(
            list(command), env=environment, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            text=True, start_new_session=True,
        )
        try:
            stdout, stderr = child.communicate()
        except BaseException:
            diagnostic = self._stop_group(child)
            if diagnostic:
                print(diagnostic.replace(endpoint, "<redacted>") if endpoint else diagnostic, file=sys.stderr)
            raise
        result = subprocess.CompletedProcess(command, child.returncode, stdout, stderr)
        if endpoint:
            result.stdout = result.stdout.replace(endpoint, "<redacted>")
            result.stderr = result.stderr.replace(endpoint, "<redacted>")
        if not capture:
            print(result.stdout, end="", flush=True)
            print(result.stderr, end="", file=sys.stderr, flush=True)
        if result.returncode != 0:
            diagnostic = (result.stderr or result.stdout).strip() or "no diagnostic output"
            raise RuntimeError(f"command failed exit={result.returncode}: {printable}: {diagnostic}")
        return result


class ArtifactPreparer:
    artifact_type = RuntimeArtifacts
    ready_marker = "ACTRAIL_ARTIFACTS_READY"
    missing_image_hint = "provide --workload-image-archive"

    def __init__(
        self,
        inputs: PreparationInputs,
        executor: CommandExecutor | None = None,
        *,
        store: ArtifactStore | None = None,
    ) -> None:
        self.inputs = inputs
        self.executor = executor or CommandExecutor()
        self.store = store or ArtifactStore(inputs.output_root)

    def prepare(self, **options: Any) -> Path:
        return self.prepare_package(**options).manifest

    def prepare_package(
        self,
        *,
        check_only: bool = False,
        ensure_workload_image: bool = True,
        current_root: Path | None = None,
    ) -> RuntimeArtifacts:
        if self.inputs.runtime_only != self.artifact_type.runtime_only:
            raise ValueError("artifact inputs do not match the selected package type")
        if current_root is not None and not self.inputs.runtime_only:
            raise ValueError("only deployment packages may be activated")
        # Repair must recognize readers of current/ even without --activate.
        references = current_root
        if self.inputs.runtime_only and references is None:
            references = deployment_state_dir(self.inputs.repo) / "current"
        with self.store.locked(check_only=check_only, reference_root=references):
            return self._prepare(check_only, ensure_workload_image, current_root)

    def _bundle_environment(self) -> dict[str, str]:
        return os.environ | {
            "ACTRAIL_REPO_ROOT": str(self.inputs.repo),
            "ACTRAIL_OTEL_PLUGIN_DIR": str(OTEL_PLUGIN),
            "ACTRAIL_BIN_DIR": str(self.inputs.bin_dir),
            "ACTRAIL_BUILD": "0",
            # Only deployment can supply a separately built musl probe.
            "COPY_MUSL_PROBE": "1" if self.inputs.runtime_only else "0",
            "BUNDLE_RUNTIME_ONLY": "0" if self.inputs.sandbox_observer or "base" in self.inputs.profiles else "1",
            "COPY_OPENSSL": os.environ.get("COPY_OPENSSL", "1") if "base" in self.inputs.profiles else "0",
        }

    def _prepare(
        self, check_only: bool, ensure_workload_image: bool, current_root: Path | None,
    ) -> RuntimeArtifacts:
        print("artifact_inputs=hashing", flush=True)
        guest = TOOLS / "guest/prepare-guest-bundle.sh"
        result = self.executor.run(
            [str(guest), "--print-inputs", "--with-targets"],
            environment=self._bundle_environment(), capture=True,
        )
        input_document = build_input_document(self.inputs, dependencies=bundle_dependencies(result.stdout))
        cache_key = cache_key_for(input_document)
        final = self.inputs.output_root / cache_key
        manifest = final / "manifest.json"

        if final.is_symlink() or manifest.is_symlink():
            raise RuntimeError(f"refusing linked artifact or manifest: {manifest}")
        try:
            published = self._validate_published(manifest)
        except (OSError, RuntimeError, ValueError) as error:
            if check_only:
                if not manifest.is_file():
                    raise RuntimeError(
                        "content-addressed artifact is missing; rerun without "
                        f"--check-only: {manifest}"
                    ) from error
                raise
            state = "invalid" if os.path.lexists(final) else "miss"
            print(f"artifact_cache={state} digest={cache_key} reason={error}", flush=True)
            repairing = os.path.lexists(final)
            if repairing:
                self.store.assert_unused(final)
                paths = [self.inputs.bin_dir, *map(Path, input_document["paths"].values())]
                if any(p.resolve().is_relative_to(final.resolve()) for p in paths):
                    raise RuntimeError(f"refusing to replace artifact containing an input: {final}")
                if not manifest.is_file() or final.is_mount():
                    raise RuntimeError(f"unrecognized artifact: {final}") from error
                try:
                    old = self.artifact_type.read_manifest(manifest)
                    if old.get("cache_key") != cache_key or old.get("inputs") != input_document:
                        raise ValueError("unexpected inputs")
                except (RuntimeError, ValueError) as invalid:
                    raise RuntimeError(f"unrecognized artifact: {final}: {invalid}") from invalid
            published = self._build(final, cache_key, input_document, repairing, ensure_workload_image)
            if repairing:
                ensure_workload_image = False
        else:
            # Cache hits skip the bundle build that normally reports optional inputs.
            for line in result.stderr.splitlines():
                if line.startswith("warning:"):
                    print(line, file=sys.stderr)
            print(f"artifact_cache=hit digest={cache_key}", flush=True)
        manifest = published.manifest
        try:
            if ensure_workload_image:
                self._ensure_image(published, input_document, check_only)
            if not check_only and current_root is not None:
                self.store.activate(
                    manifest,
                    current=current_root,
                    backend=self.inputs.backend,
                    egress_mode=self.inputs.egress_mode,
                )
        finally:
            if not check_only:
                restore_invoking_user_ownership(self.inputs.output_root, manifest)
        print(self.ready_marker, flush=True)
        print(f"artifact_digest={cache_key}", flush=True)
        print(f"artifact_manifest={manifest}", flush=True)
        return published

    def _build(
        self,
        final: Path,
        cache_key: str,
        input_document: dict[str, Any],
        repairing: bool,
        ensure_workload_image: bool,
    ) -> RuntimeArtifacts:
        output_root = self.inputs.output_root
        output_root.mkdir(parents=True, exist_ok=True)
        staging = Path(
            tempfile.mkdtemp(prefix=f".{cache_key}.build.", dir=output_root)
        )
        owned = staging.stat()
        try:
            guest_bundle = staging / "guest-bundle"
            workload_bundle = staging / "workload-bundle"
            environment = self._bundle_environment() | {"BUNDLE_DIR": str(guest_bundle)}
            guest = TOOLS / "guest/prepare-guest-bundle.sh"
            self.executor.run([str(guest)], environment=environment)
            files = input_document["files"]
            verify_guest_inputs(guest_bundle, files, otel_source=display_path(OTEL_PLUGIN, self.inputs.repo))
            if self.inputs.backend != "firecracker":
                self.executor.run(
                    [
                        str(TOOLS / "workload/prepare-bundle.sh"),
                        "--guest-bundle",
                        str(guest_bundle),
                        "--output",
                        str(workload_bundle),
                        "--socket-gid",
                        str(self.inputs.socket_gid),
                        "--seccomp-notify",
                        self.inputs.seccomp_notify,
                    ],
                    environment=environment,
                )
            sources = self.inputs.source_files()
            shared = "base" not in self.inputs.profiles or (
                files["base_image_source"] == files["data_image_source"]
            )
            images: dict[str, str] = {}
            configs: dict[str, str] = {}
            for profile in self.inputs.profiles:
                image = "guest.img" if shared else f"guest-{profile}.img"
                if image not in images.values():
                    source_key = f"{profile}_image_source"
                    self._inject(sources[source_key], files[source_key], staging / image, guest_bundle)
                images[profile] = image
                configs[profile] = f"configuration-{profile}.toml"
                self._make_config(
                    sources[f"{profile}_config_source"],
                    sources[f"{profile}_kernel"],
                    staging / image,
                    final / image,
                    staging / configs[profile],
                    source_digest=files[f"{profile}_config_source"],
                    data=profile == "data",
                )
            manifest_document = self._manifest_document(
                cache_key,
                input_document,
                staging,
                images=images,
                configs=configs,
            )
            self._finish_package(staging, manifest_document)
            atomic_json(staging / "manifest.json", manifest_document)
            fsync_tree(staging)
            if os.path.lexists(final) != repairing or final.is_symlink():
                raise RuntimeError(f"artifact destination changed during build: {final}")
            if repairing:
                # A damaged package can have missing files. An unexpected member
                # might instead belong to the operator. Never move such a tree.
                for item in final.rglob("*"):
                    expected = staging / item.relative_to(final)
                    if item.is_symlink() or item.is_mount() or not expected.exists() or item.is_dir() != expected.is_dir():
                        raise RuntimeError(f"unclassified artifact content: {item}")
                candidate = self._validate_published(staging / "manifest.json", destination=final)
                if ensure_workload_image:
                    self._ensure_image(candidate, input_document, False)
            return self.store.publish(
                staging,
                final,
                lambda path: self._validate_published(path / "manifest.json"),
            )
        finally:
            if staging.exists() and os.path.samestat(staging.lstat(), owned):
                # A failed injector leaves its private directory only when it
                # could not release the loop device or remove the disk safely.
                if any(staging.glob(".inject.*")):
                    print(f"artifact_cleanup=kept path={staging} reason=incomplete-injection", flush=True)
                else:
                    shutil.rmtree(staging)

    def _finish_package(self, staging: Path, document: dict[str, Any]) -> None:
        # After injection and client packaging the guest bundle is no longer needed.
        shutil.rmtree(staging / "guest-bundle")

    def _inject(self, source: Path, digest: str, output: Path, guest_bundle: Path) -> None:
        command = [
            str(TOOLS / "guest/inject-image.sh"),
            "--source-image",
            str(source),
            "--source-sha256",
            digest,
            "--output-image",
            str(output),
            "--bundle",
            str(guest_bundle),
            "--egress-mode",
            self.inputs.egress_mode,
            "--with-viewer",
            "--socket-gid",
            str(self.inputs.socket_gid),
            "--seccomp-notify",
            self.inputs.seccomp_notify,
            "--grow-mib",
            "128",
        ]
        if self.inputs.otel_endpoint is not None:
            command.extend(
                [
                    "--otel-endpoint",
                    self.inputs.otel_endpoint,
                    "--otel-attribute-mode",
                    self.inputs.otel_attribute_mode,
                ]
            )
        if self.inputs.guest_vsock_port is not None:
            command.extend(["--vsock-port", str(self.inputs.guest_vsock_port)])
        if self.inputs.sandbox_observer:
            command.append("--with-sandbox-observer")
        self.executor.run(command)

    def _make_config(
        self,
        source: Path,
        kernel: Path,
        staging_image: Path,
        final_image: Path,
        output: Path,
        *,
        source_digest: str,
        data: bool,
    ) -> None:
        command = [
            sys.executable,
            str(TOOLS / "host/prepare-kata-config.py"),
            "--kata-prefix",
            str(self.inputs.kata_prefix),
            "--backend",
            self.inputs.backend,
            "--base-config",
            str(source),
            "--base-config-sha256",
            source_digest,
            "--output",
            str(output),
            "--hypervisor",
            str(self.inputs.hypervisor),
            "--kernel",
            str(kernel),
            "--image",
            str(staging_image),
            "--image-config-path",
            str(final_image),
        ]
        if self.inputs.virtiofsd is not None:
            command.extend(["--virtiofsd", str(self.inputs.virtiofsd)])
        if self.inputs.jailer is not None:
            command.extend(["--jailer", str(self.inputs.jailer)])
        if data:
            command.extend(["--default-vcpus", str(self.inputs.data_vcpus)])
            if not self.inputs.runtime_only:
                command.append("--debug")
        self.executor.run(command)

    def _manifest_document(
        self,
        cache_key: str,
        input_document: dict[str, Any],
        staging: Path,
        *,
        images: dict[str, str],
        configs: dict[str, str],
    ) -> dict[str, Any]:
        workload_bundle = staging / "workload-bundle"
        document = {
            "format": self.artifact_type.manifest_format,
            "runtime_only": self.inputs.runtime_only,
            "cache_key": cache_key,
            "source_commit": source_commit(self.inputs.repo),
            "backend": self.inputs.backend,
            "runtime": self.inputs.runtime,
            "egress_mode": self.inputs.egress_mode,
            "vsock_port": self.inputs.guest_vsock_port,
            "otel_export_enabled": self.inputs.otel_endpoint is not None,
            "otel_attribute_mode": self.inputs.otel_attribute_mode,
            "sandbox_observer_enabled": self.inputs.sandbox_observer,
            "seccomp_notify": self.inputs.seccomp_notify,
            "release": {
                name: input_document["files"][f"release.{name}"]
                for name in self.inputs.release_files
            },
            "images": images,
            "runtime_configs": configs,
            "integrity": {
                name: sha256_file(staging / name)
                for name in sorted(set(images.values()) | set(configs.values()))
            },
            "workload_image": {"reference": self.inputs.workload_image},
            "inputs": input_document,
        }

        if self.inputs.backend != "firecracker":
            document["workload_bundle"] = {
                "path": "workload-bundle",
                "manifest_sha256": sha256_file(
                    workload_bundle / "MANIFEST.sha256"
                ),
                "actrailctl_sha256": sha256_file(
                    workload_bundle / "bin/actrailctl"
                ),
            }
        return document

    def _validate_published(self, manifest: Path, *, destination: Path | None = None) -> RuntimeArtifacts:
        return self.artifact_type.load(
            manifest, destination=destination,
            bin_dir=self.inputs.bin_dir,
            expected_backend=self.inputs.backend,
            expected_runtime=self.inputs.runtime,
        )

    def _ensure_image(self, package: RuntimeArtifacts, inputs: dict[str, Any], check_only: bool) -> None:
        self._ensure_workload_image(
            reference=package.workload_image,
            archive=package.workload_image_archive or self.inputs.workload_image_archive,
            archive_sha256=package.workload_image_archive_sha256 or inputs["files"].get("workload_image_archive"),
            check_only=check_only,
        )

    def _ensure_workload_image(
        self,
        *,
        reference: str | None = None,
        archive: Path | None = None,
        archive_sha256: str | None = None,
        check_only: bool = False,
    ) -> None:
        reference = self.inputs.workload_image if reference is None else reference
        if archive is None:
            archive = self.inputs.workload_image_archive
        snapshotter = kata_backend(self.inputs.backend).default_snapshotter
        snapshotter_option = (
            [] if snapshotter is None else ["--snapshotter", snapshotter]
        )
        present = self._workload_image_present(snapshotter, reference)
        # Shared-filesystem tests use the deployment's containerd namespace.
        # Only Firecracker tests import a separately tagged, derived image.
        read_only = check_only or (not self.inputs.runtime_only and self.inputs.backend != "firecracker")
        if read_only and not present:
            raise RuntimeError(f"workload image is not ready: {reference}; {self.missing_image_hint}")
        if present and (read_only or self.inputs.image_pull_policy != "always"):
            print("workload_image_cache=hit", flush=True)
            return
        if archive is not None:
            print("workload_image_cache=import", flush=True)
            if archive_sha256 is None:
                self._import_workload_image_archive(
                    archive,
                    snapshotter_option,
                )
            else:
                with verified_image_archive_snapshot(
                    archive,
                    archive_sha256,
                ) as snapshot:
                    self._import_workload_image_archive(
                        snapshot,
                        snapshotter_option,
                    )
            self._verify_snapshotter_image_ready(
                snapshotter,
                "import",
                reference,
            )
            return
        if self.inputs.image_pull_policy == "never":
            state = "missing"
            if snapshotter is not None:
                state = (
                    "missing, incomplete, or not unpacked for snapshotter "
                    + snapshotter
                )
            raise RuntimeError(
                f"workload image is {state} and pull policy is never: "
                f"{reference}; {self.missing_image_hint}"
            )
        print("workload_image_cache=pull", flush=True)
        self.executor.run(
            [
                "ctr",
                "-n",
                "default",
                "images",
                "pull",
                *snapshotter_option,
                reference,
            ]
        )
        self._verify_snapshotter_image_ready(snapshotter, "pull", reference)

    def _import_workload_image_archive(
        self,
        archive: Path,
        snapshotter_option: list[str],
    ) -> None:
        self.executor.run(
            [
                "ctr",
                "-n",
                "default",
                "images",
                "import",
                *snapshotter_option,
                str(archive),
            ]
        )

    def _workload_image_present(
        self,
        snapshotter: str | None,
        reference: str | None = None,
    ) -> bool:
        reference = self.inputs.workload_image if reference is None else reference
        prefix = ["ctr", "-n", "default", "images"]
        selector = f"name=={reference}"
        if snapshotter is None:
            listing = self.executor.run([*prefix, "list", selector], capture=True)
            machine = os.uname().machine.lower()
            arch = {"x86_64": "amd64", "aarch64": "arm64"}.get(machine, machine)
            platforms = {
                platform
                for line in listing.stdout.splitlines()
                if (fields := line.split()) and fields[0] == reference
                for column in fields[3:] for platform in column.split(",")
                if platform.startswith("linux/")
            }
            if not any(item.split("/")[:2] == ["linux", arch] for item in platforms):
                return False
        options = [] if snapshotter is None else ["--snapshotter", snapshotter]
        checked = self.executor.run([*prefix, "check", *options, selector], capture=True)
        return containerd_image_check_ready(checked.stdout, reference)

    def _verify_snapshotter_image_ready(
        self,
        snapshotter: str | None,
        operation: str,
        reference: str | None = None,
    ) -> None:
        reference = self.inputs.workload_image if reference is None else reference
        if not self._workload_image_present(snapshotter, reference):
            raise RuntimeError(
                f"workload image {operation} completed but {reference} "
                "is missing, incompatible, incomplete or not unpacked "
                f"for snapshotter {snapshotter or 'default'}"
            )
