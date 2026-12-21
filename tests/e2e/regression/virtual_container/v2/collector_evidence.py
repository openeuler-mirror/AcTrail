"""Host Collector evidence for the virtual-container OTLP egress path.

The Guest-local SQLite assertions cannot tell whether a span ever left the
sandbox. This module reads the Host Collector's JSON file exporter output, so
the acceptance run proves delivery instead of relying on a manual log check.
"""

from __future__ import annotations

import json
import re
import time
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path


@dataclass(frozen=True)
class CollectorEvidence:
    spans: int
    traces: int
    unreadable_lines: int


def read_spans_since(
    path: Path, since_unix_nano: int, *, expected_traces: dict[str, int]
) -> CollectorEvidence:
    """Match Viewer names, raw IDs and timestamps within each Collector batch."""

    spans = 0
    trace_ids: set[str] = set()
    unreadable_lines = 0
    try:
        stream = path.open(encoding="utf-8", errors="replace")
    except FileNotFoundError:
        return CollectorEvidence(0, 0, 0)
    with stream:
        for line in stream:
            if not line.strip():
                continue
            try:
                document = json.loads(line)
            except json.JSONDecodeError:
                # The exporter may be in the middle of appending the last batch.
                unreadable_lines += 1
                continue
            for span in _spans(document, expected_traces):
                try:
                    started = int(span.get("startTimeUnixNano", 0))
                except (TypeError, ValueError, OverflowError):
                    continue
                if started < since_unix_nano:
                    continue
                trace_id = span.get("traceId")
                if (isinstance(trace_id, str) and re.fullmatch(r"[0-9a-fA-F]{32}", trace_id)
                        and trace_id != "0" * 32):
                    spans += 1
                    trace_ids.add(trace_id.lower())
    return CollectorEvidence(spans, len(trace_ids), unreadable_lines)


def wait_for_spans(
    path: Path,
    since_unix_nano: int,
    timeout_seconds: float,
    *,
    expected_traces: dict[str, int],
    clock: Callable[[], float] = time.monotonic,
    sleep: Callable[[float], None] = time.sleep,
) -> CollectorEvidence:
    """Wait until the Collector has written at least one span of this run."""

    deadline = clock() + timeout_seconds
    while True:
        evidence = read_spans_since(path, since_unix_nano, expected_traces=expected_traces)
        if evidence.spans > 0:
            return evidence
        if clock() >= deadline:
            state = "exists" if path.exists() else "does not exist"
            raise RuntimeError(
                f"no span from this run reached the Host Collector within "
                f"{timeout_seconds:g}s: {path} {state}, "
                f"expected={sorted(expected_traces)}, unreadable_lines={evidence.unreadable_lines}"
            )
        sleep(0.5)


def _spans(document: object, expected_traces: dict[str, int]):
    if not isinstance(document, dict):
        return
    for resource_spans in _list(document.get("resourceSpans")):
        if not isinstance(resource_spans, dict):
            continue
        resource = resource_spans.get("resource")
        if not isinstance(resource, dict):
            continue
        # actrail.trace.id is the Guest-local integer. OTLP traceId is a
        # separate 128-bit identifier and must not be compared to this value.
        title = _attribute(resource, "actrail.trace.display_name", "stringValue")
        raw_id = _attribute(resource, "actrail.trace.id", "intValue")
        if not isinstance(title, str) or title not in expected_traces:
            continue
        if type(raw_id) not in (str, int) or str(raw_id) != str(expected_traces[title]):
            continue
        for scope_spans in _list(resource_spans.get("scopeSpans")):
            if not isinstance(scope_spans, dict):
                continue
            for span in _list(scope_spans.get("spans")):
                if isinstance(span, dict):
                    yield span


def _attribute(resource: dict, name: str, field: str) -> object:
    values = [attr.get("value") for attr in _list(resource.get("attributes"))
              if isinstance(attr, dict) and attr.get("key") == name]
    if len(values) == 1 and isinstance(values[0], dict):
        return values[0].get(field)
    return None


def _list(value: object) -> list:
    return value if isinstance(value, list) else []
