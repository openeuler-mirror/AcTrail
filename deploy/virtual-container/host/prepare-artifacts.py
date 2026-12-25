#!/usr/bin/env python3
"""Prepare a Kata deployment package."""

from __future__ import annotations

import signal
import sys

from v2_artifacts_support.cli import parser, prepare


def main(argv: list[str] | None = None) -> int:
    return prepare(parser().parse_args(argv))


if __name__ == "__main__":
    signal.signal(signal.SIGTERM, lambda signum, frame: sys.exit(128 + signum))
    sys.exit(main())
