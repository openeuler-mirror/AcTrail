"""Resolve machine inputs once per selected Kata case. Never export a profile."""
from __future__ import annotations

import os
import re
import shutil
import tomllib
from dataclasses import dataclass
from pathlib import Path

from tests.e2e.common.process import SubprocessRunner
from tests.e2e.common.core import TestRunDirectories
from v2_artifacts import CommandExecutor
from v2_artifacts_support.metadata import default_tool_inputs, infer_runtime_path
from v2_artifacts_support.model import EXPECTED_KATA_VERSION, PreparationInputs, validate_kata_version

from .backend import kata_backend, shared_filesystem_backends, shim_binary, supported_backends
from .manifest import DeploymentArtifacts
from .preparation import RegressionArtifactPreparer

CONFIG = Path("/etc/actrail/kata-test.toml")
LOCAL_BIN = Path("/usr/local/bin")
_ROLE = {"image_source", "config_source", "kernel"}
_BACKEND = _ROLE | {"hypervisor", "virtiofsd", "workload_image_archive", "isolation_image_source"}
_COMMON = _BACKEND | {
    "backend", "runtime", "kata_prefix", "xiaoo", "workload_image", "otel_endpoint",
    "egress_mode", "collector_traces_file", "cni_config",
}


class MissingPrerequisite(RuntimeError):
    """Only missing external capabilities can skip a configured case."""


@dataclass(frozen=True)
class Machine:
    inputs: PreparationInputs
    path: str
    collector: Path | None = None
    cni: Path | None = None

    def check_host(self) -> None:
        inputs = self.inputs
        print(f"kata_backend={inputs.backend} runtime={inputs.runtime}", flush=True)
        if not os.access("/dev/kvm", os.R_OK | os.W_OK):
            raise MissingPrerequisite("readable/writable /dev/kvm is unavailable")
        runtime = inputs.kata_prefix / "bin/kata-runtime"
        if not shutil.which(str(runtime)):
            raise MissingPrerequisite(f"configured Kata runtime is unavailable: {runtime}")
        shim = shim_binary(inputs.runtime)
        for command in ("ctr", "script"):
            if shutil.which(command, path=self.path) is None:
                raise MissingPrerequisite(f"{command} is unavailable")
        executable = shutil.which(shim, path=self.path)
        if executable is None:
            raise MissingPrerequisite(f"{shim} is unavailable")
        runner = SubprocessRunner(search_path=self.path)
        version = runner.run((executable, "--version"), timeout=15)
        match = re.search(r"\bversion:\s*([^,\s]+)", version.stdout)
        if version.returncode or not match or match.group(1) != EXPECTED_KATA_VERSION:
            raise RuntimeError(f"expected Kata shim version {EXPECTED_KATA_VERSION} at {executable}: {version.diagnostic}")
        print(f"kata_runtime={runtime} kata_shim={executable} kata_version={match.group(1)}", flush=True)
        probe = runner.run(("ctr", "version"), timeout=15)
        if probe.returncode:
            message = probe.diagnostic or f"exit={probe.returncode}"
            if "dial unix" in message and ("no such file" in message or "connection refused" in message):
                raise MissingPrerequisite(f"containerd is unavailable: {message}")
            raise RuntimeError(f"containerd probe failed: {message}")

    def prepare(self) -> DeploymentArtifacts:
        preparer = RegressionArtifactPreparer(self.inputs, CommandExecutor(search_path=self.path))
        return preparer.prepare_package()


def load_machine(
    directories: TestRunDirectories, *, isolation_backend: str | None = None,
    concurrency: bool = False, source: Path | None = None,
) -> Machine:
    source = source or CONFIG
    try:
        with source.open("rb") as stream:
            raw = tomllib.load(stream)
    except FileNotFoundError as error:
        raise MissingPrerequisite(f"configure {source} from kata-test.toml.example") from error
    except tomllib.TOMLDecodeError as error:
        raise ValueError(f"{source}: {error}") from error

    def _values(section: object, allowed: set[str], name: str) -> dict[str, str]:
        if not isinstance(section, dict):
            raise ValueError(f"{source}: expected [{name}] table")
        for key, value in section.items():
            if key not in allowed or not isinstance(value, str) or not value.strip():
                raise ValueError(f"{source}: invalid {name}.{key}")
        return section

    def _file(key: str, value: str | Path | None) -> Path:
        if not value or not Path(value).is_absolute() or not Path(value).is_file():
            raise ValueError(f"{source}: {key} requires an existing absolute file, got {value!r}")
        return Path(value).resolve()

    sections = {key: raw.pop(key, {}) for key in (*supported_backends(), "base", "data")}
    # Only the base/data scenario exports traces. Other cases ignore its bridge settings.
    vsock_port = raw.pop("vsock_port", None)
    if isolation_backend or concurrency:
        vsock_port = None
    elif vsock_port is not None and type(vsock_port) is not int:
        raise ValueError(f"{source}: vsock_port must be an integer")
    common = _values(raw, _COMMON, "common")
    backend = isolation_backend or common.get("backend", "stratovirt")
    if not isolation_backend and backend not in shared_filesystem_backends():
        raise ValueError(f"{source}: unsupported shared-filesystem backend {backend!r}")
    spec = kata_backend(backend)
    values = common | _values(sections[backend], _BACKEND, backend)
    runtime = values.get("runtime", "io.containerd.kata332.v2")
    try:
        shim_binary(runtime)
    except ValueError as error:
        raise ValueError(f"{source}: invalid runtime {runtime!r}: {error}") from error
    prefix = Path(values.get("kata_prefix", "/opt/kata"))
    if not prefix.is_absolute() or not prefix.is_dir():
        raise ValueError(f"{source}: invalid kata_prefix: {prefix}")
    validate_kata_version(prefix)
    default_config = prefix / "share/defaults/kata-containers" / spec.default_config_name

    def role(name: str) -> tuple[Path, Path, Path]:
        paths = values if isolation_backend else values | _values(sections[name], _ROLE, name)
        image = paths.get("image_source")
        if isolation_backend:
            image = paths.get("isolation_image_source", image)
        config = _file(f"{name}.config_source", paths.get("config_source", default_config))
        kernel = _file(f"{name}.kernel", paths.get("kernel") or infer_runtime_path(config, backend, "kernel"))
        return _file(f"{name}.image_source", image), config, kernel

    data = role("data")
    base = data if concurrency or isolation_backend else role("base")
    hypervisor = _file("hypervisor", values.get("hypervisor") or infer_runtime_path(data[1], backend, "path"))
    virtiofsd = None
    if spec.supports_shared_filesystem:
        virtiofsd = _file("virtiofsd", values.get("virtiofsd") or infer_runtime_path(data[1], backend, "virtio_fs_daemon"))
    archive = None
    if backend == "firecracker":
        archive = _file("workload_image_archive (use ctr images export)", values.get("workload_image_archive"))
    xiaoo = _file("xiaoo", values.get("xiaoo")) if concurrency or isolation_backend else None
    repo = directories.repo.resolve()
    endpoint = values.get("otel_endpoint") if not (isolation_backend or concurrency) else None
    mode = values.get("egress_mode", "network") if not (isolation_backend or concurrency) else "network"
    collector = cni = None
    if not (isolation_backend or concurrency):
        if "collector_traces_file" in values:
            collector = Path(values["collector_traces_file"])
            if not endpoint or not collector.is_absolute():
                raise ValueError("collector_traces_file requires an absolute path and otel_endpoint")
        if "cni_config" in values:
            if not endpoint or mode != "network":
                raise ValueError("cni_config requires a network otel_endpoint")
            cni = _file("cni_config", values["cni_config"])
    inputs = PreparationInputs(
        repo=repo, bin_dir=directories.bin_dir.resolve(), output_root=repo / "local/kata/test-artifacts",
        backend=backend, runtime=runtime, kata_prefix=prefix,
        base_image_source=base[0], base_config_source=base[1], base_kernel=base[2],
        data_image_source=data[0], data_config_source=data[1], data_kernel=data[2],
        hypervisor=hypervisor, virtiofsd=virtiofsd, xiaoo=xiaoo,
        sandbox_observer=isolation_backend is not None,
        workload_image=values.get("workload_image", "docker.io/library/actrail-openeuler-workload:24.03"),
        workload_image_archive=archive, image_pull_policy="never", socket_gid=39000, data_vcpus=2,
        otel_endpoint=endpoint, egress_mode=mode, vsock_port=vsock_port,
        tool_inputs=default_tool_inputs(repo, runtime_only=not isolation_backend)
        + RegressionArtifactPreparer.extra_tool_inputs(repo, backend),
    )
    inputs.validate()
    # The installer creates versioned shim aliases in /usr/local/bin.
    # A distribution VMM in /usr/bin must not shadow either Kata tool.
    paths = [prefix / "bin", LOCAL_BIN, hypervisor.parent]
    if virtiofsd:
        paths.append(virtiofsd.parent)
    paths.extend(Path(path) for path in os.get_exec_path() if path)
    return Machine(inputs, os.pathsep.join(map(str, dict.fromkeys(paths))), collector, cni)
