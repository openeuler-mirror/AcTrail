"""Kata backend definitions, owned by the virtual-container deployment tools."""

import tomllib
from pathlib import Path

from v2_artifacts_support.backend import (
    KataBackend,
    kata_backend,
    shared_filesystem_backends,
    shim_binary,
    supported_backends,
)

__all__ = [
    "KataBackend",
    "kata_backend",
    "require_data_config",
    "shared_filesystem_backends",
    "shim_binary",
    "supported_backends",
]


def require_data_config(path: Path, backend: str) -> None:
    """Validate exactly the tables consumed by the selected Kata backend."""
    section = kata_backend(backend).toml_section
    try:
        with path.open("rb") as stream:
            config = tomllib.load(stream)
    except (OSError, ValueError) as error:
        raise RuntimeError(f"invalid Kata data config {path}: {error}") from error

    def field(table: str, name: str):
        node = config
        for key in (*table.split("."), name):
            if not isinstance(node, dict) or key not in node:
                raise RuntimeError(f"Kata data config {path} requires [{table}].{name}")
            node = node[key]
        return node

    if field("agent.kata", "debug_console_enabled") is not True:
        raise RuntimeError(f"Kata data config {path} must enable [agent.kata].debug_console_enabled")
    cpus = field(section, "default_vcpus")
    if type(cpus) is not int or cpus < 2:
        raise RuntimeError(f"Kata data config {path} requires [{section}].default_vcpus >= 2")
