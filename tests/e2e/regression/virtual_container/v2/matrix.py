from __future__ import annotations

from dataclasses import dataclass


TRACE_TITLE_TOKEN = "@TRACE_TITLE@"


@dataclass(frozen=True)
class InterfaceCase:
    name: str
    gid_delta: int
    command: tuple[str, ...]
    expected_markers: tuple[str, ...]
    expect_failure: bool = False


@dataclass(frozen=True)
class DataCase:
    name: str
    needs_tls: bool
    needs_network: bool = False


INTERFACE_CASES = (
    InterfaceCase(
        name="verify",
        gid_delta=0,
        command=("/opt/actrail/bin/verify-interface",),
        expected_markers=("ACTRAIL_WORKLOAD_INTERFACE_OK",),
    ),
    InterfaceCase(
        name="deny",
        gid_delta=1,
        command=("/opt/actrail/bin/verify-interface",),
        expected_markers=("missing supplemental GID",),
        expect_failure=True,
    ),
    InterfaceCase(
        name="launch",
        gid_delta=0,
        command=(
            "/opt/actrail/cli/actrailctl",
            "launch",
            "--name",
            TRACE_TITLE_TOKEN,
            "--",
            "/bin/true",
        ),
        expected_markers=(
            "deployment_permissions_selected=",
            "trace ",
        ),
    ),
    InterfaceCase(
        name="namespace",
        gid_delta=0,
        command=(
            "/opt/actrail/cli/actrailctl",
            "launch",
            "--name",
            TRACE_TITLE_TOKEN,
            "--exit-settle",  # The VM is torn down after this last interface case.
            "--",
            "/opt/actrail-test/assert-pid-namespace",
        ),
        expected_markers=("ACTRAIL_PID_NAMESPACE_OK",),
    ),
)


# All three cells require eBPF capture. Only combo asserts network events.
DATA_CASES = (
    DataCase("tls-only", needs_tls=True),
    DataCase("ebpf-only", needs_tls=False),
    DataCase("combo", needs_tls=True, needs_network=True),
)
