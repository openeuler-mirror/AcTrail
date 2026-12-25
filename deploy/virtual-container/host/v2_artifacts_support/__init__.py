"""Paths shared by the source tree and the installed Kata tools."""

from pathlib import Path


TOOLS = Path(__file__).resolve().parents[2]
# Resolve from the installed files so a staged RPM tree works without a chroot.
INSTALLED = TOOLS.parts[-3:] == ("libexec", "actrail", "kata")
if INSTALLED:
    ROOT = TOOLS.parents[2]  # /usr
    BIN_DIR = ROOT / "bin"
    OTEL_PLUGIN = TOOLS / "guest/otel-http"
else:
    ROOT = TOOLS.parents[1]
    BIN_DIR = ROOT / "target/release"
    OTEL_PLUGIN = ROOT / "examples/plugins/builtin/otel-http"


def deployment_state_dir(repo: Path) -> Path:
    return repo.parent / "var/lib/actrail/kata" if INSTALLED else repo / "local/kata"


STATE_DIR = deployment_state_dir(ROOT)
