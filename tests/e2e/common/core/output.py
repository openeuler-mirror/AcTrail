"""Render regression progress and results with shared status and duration formatting."""
from __future__ import annotations

import os
import re
import sys
import threading
import unicodedata
from contextlib import contextmanager
from time import monotonic
from typing import Iterator
from dataclasses import dataclass, field
from typing import TextIO

from .test_case import TestResult, TestStatus

from .constants import DEFAULTS


_COLORS = {
    TestStatus.PASSED: "\033[32m",
    TestStatus.FAILED: "\033[31m",
    TestStatus.SKIPPED: "\033[33m",
    "heading": "\033[36m",
    "reset": "\033[0m",
}
_SYMBOLS = {
    TestStatus.PASSED: "✓",
    TestStatus.FAILED: "✗",
    TestStatus.SKIPPED: "○",
}


@dataclass
class TestOutput:
    color_mode: str = DEFAULTS.color_mode
    stream: TextIO = field(default_factory=lambda: sys.stdout)
    _lock: threading.RLock = field(
        default_factory=threading.RLock,
        init=False,
        repr=False,
    )
    _progress_name: str | None = field(default=None, init=False, repr=False)
    _progress_message: str | None = field(default=None, init=False, repr=False)

    def line(self, message: str = "") -> None:
        with self._lock:
            redraw = self._clear_progress_line()
            print(message, file=self.stream, flush=True)
            if redraw:
                self._render_progress_line()

    def heading(self, message: str) -> None:
        self.line(self._color(message, "heading"))

    def progress(self, name: str) -> None:
        with self._lock:
            if self._progress_name is not None:
                raise RuntimeError(
                    f"progress already active for {self._progress_name}"
                )
            self._progress_name = name
            self._progress_message = None
            if self._uses_in_place_progress():
                self._render_progress_line()
            else:
                print(
                    self._progress_text(),
                    file=self.stream,
                    flush=True,
                )

    def progress_update(self, message: str) -> None:
        with self._lock:
            if self._progress_name is None:
                raise RuntimeError("cannot update inactive progress")
            if message == self._progress_message:
                return
            self._progress_message = message
            if self._uses_in_place_progress():
                self._render_progress_line()
            else:
                print(
                    f"→ {self._progress_text()}",
                    file=self.stream,
                    flush=True,
                )

    def progress_result(self, result: TestResult) -> None:
        with self._lock:
            if self._progress_name is None:
                raise RuntimeError("cannot finish inactive progress")
            status = result.effective_status()
            symbol = self._color(_SYMBOLS[status], status)
            tail = symbol
            if status is TestStatus.SKIPPED and result.message:
                tail = f"{symbol} {result.message}"
            tail += self.duration_suffix(result.duration_seconds)
            message = self._progress_text(tail)
            if self._uses_in_place_progress():
                print(
                    f"\r{self._fit_terminal_line(message)}\033[K",
                    file=self.stream,
                    flush=True,
                )
            else:
                print(f"→ {message}", file=self.stream, flush=True)
            self._progress_name = None
            self._progress_message = None

    def command_output(self, stdout: str, stderr: str) -> None:
        with self._lock:
            redraw = self._clear_progress_line()
            for output in (stdout, stderr):
                if not output:
                    continue
                print(
                    output,
                    end="" if output.endswith("\n") else "\n",
                    file=self.stream,
                    flush=True,
                )
            if redraw:
                self._render_progress_line()

    def result(self, name: str, result: TestResult, depth: int = 0) -> None:
        status = result.effective_status()
        symbol = self._color(_SYMBOLS[status], status)
        suffix = f" — {result.message}" if result.message else ""
        duration = self.duration_suffix(result.duration_seconds)
        self.line(f"{'  ' * depth}{symbol} {name}{duration}{suffix}")
        if result.status == TestStatus.COMPOSITE and result.details:
            for child_name, child in result.details.items():
                self.result(child_name, child, depth + 1)

    def summary(self, name: str, result: TestResult) -> None:
        status = result.effective_status()
        symbol = self._color(_SYMBOLS[status], status)
        self.line(f"{symbol} {name}{self.duration_suffix(result.duration_seconds)}")

    @staticmethod
    def duration_suffix(seconds: float | None) -> str:
        """Use the same elapsed-time units in progress, logs and result trees."""
        if seconds is None:
            return ""
        if seconds < 1:
            return f" ({seconds * 1000:.1f} ms)"
        if seconds < 60:
            return f" ({seconds:.2f} s)"
        return f" ({seconds / 60:.2f} min)"

    def _color(self, text: str, key: TestStatus | str) -> str:
        if not self._should_color():
            return text
        return f"{_COLORS[key]}{text}{_COLORS['reset']}"

    def _should_color(self) -> bool:
        if self.color_mode == "never":
            return False
        if self.color_mode == "always":
            return True
        return self.stream.isatty()

    def _uses_in_place_progress(self) -> bool:
        return self.stream.isatty()

    def _progress_text(self, suffix: str | None = None) -> str:
        if self._progress_name is None:
            raise RuntimeError("progress is inactive")
        marker = self._color("▶", "heading")
        tail = suffix if suffix is not None else self._progress_message
        return f"{marker} {self._progress_name}...{tail or ''}"

    def _clear_progress_line(self) -> bool:
        redraw = (
            self._progress_name is not None
            and self._uses_in_place_progress()
        )
        if redraw:
            print("\r\033[K", end="", file=self.stream, flush=True)
        return redraw

    def _render_progress_line(self) -> None:
        print(
            f"\r{self._fit_terminal_line(self._progress_text())}\033[K",
            end="",
            file=self.stream,
            flush=True,
        )

    def _fit_terminal_line(self, text: str) -> str:
        """Keep the full logical text; elide its middle only for the terminal."""
        # Leave the last column unused so progress never triggers auto-wrap.
        columns = max(0, os.get_terminal_size(self.stream.fileno()).columns - 1)
        tokens = re.findall(r"\x1b\[[0-9;]*m|[^\x1b]", text)
        widths = [
            0 if token.startswith("\x1b") or unicodedata.combining(token)
            else 2 if unicodedata.east_asian_width(token) in ("W", "F")
            else 1
            for token in tokens
        ]
        if sum(widths) <= columns:
            return text
        if columns == 0:
            return ""
        left_budget = (columns - 1) // 2
        right_budget = columns - 1 - left_budget
        left = 0
        while left < len(tokens) and widths[left] <= left_budget:
            left_budget -= widths[left]
            left += 1
        right = len(tokens)
        while right > left and widths[right - 1] <= right_budget:
            right -= 1
            right_budget -= widths[right]
        # Retain color transitions in the omitted span without their text.
        colors = "".join(token for token in tokens[left:right] if token.startswith("\x1b"))
        return "".join(tokens[:left]) + "…" + colors + "".join(tokens[right:])


class ProgressStep(TestResult):
    """A live step owns its result and its optional progress message."""

    def __init__(self, name: str, reporter: CaseProgressReporter):
        super().__init__(TestStatus.COMPOSITE)
        self.name = name
        self._reporter = reporter
        self._progress = ""

    def report_progress(self, message: str) -> None:
        """Update only the active step; completed handles cannot alter progress."""
        if not self._reporter._steps or self._reporter._steps[-1] is not self:
            raise RuntimeError("progress belongs to the active step")
        self._progress = " ".join(message.split())
        self._reporter._render_steps()


class CaseProgressReporter:
    """Routes semantic case progress to its log and selected console mode."""

    def __init__(
        self,
        console: TestOutput,
        log: TestOutput,
        *,
        detailed: bool,
    ):
        self._console = console
        self._log = log
        self._detailed = detailed
        self._lock = threading.RLock()
        self._last_progress: str | None = None
        self._steps: list[ProgressStep] = []

    @contextmanager
    def step(self, name: str) -> Iterator[ProgressStep]:
        step = ProgressStep(name, self)
        self._steps.append(step)
        started_at = monotonic()
        self._render_steps()
        try:
            yield step
        except BaseException:
            if step.status is not TestStatus.SKIPPED and not step.has_failure():
                step.status = TestStatus.FAILED
            raise
        finally:
            step.duration_seconds = monotonic() - started_at
            status = {
                TestStatus.PASSED: "Done",
                TestStatus.FAILED: "Failed",
                TestStatus.SKIPPED: "Skipped",
            }[step.effective_status()]
            self._render_steps(f"{status}{TestOutput.duration_suffix(step.duration_seconds)}")
            self._steps.pop()
            self._render_steps()

    def _render_steps(self, completion: str | None = None) -> None:
        names = [step.name for step in self._steps if step.name]
        progress = "...".join(names)
        if completion:
            progress = f"{progress} {completion}"
        elif self._steps and self._steps[-1]._progress:
            progress = "...".join(filter(None, (progress, self._steps[-1]._progress)))
        with self._lock:
            if progress == self._last_progress:
                return
            self._last_progress = progress
            if progress:
                self._log.line(f"→ {progress}")
            if self._detailed:
                if progress:
                    self._console.line(f"→ {progress}")
            else:
                self._console.progress_update(progress)
