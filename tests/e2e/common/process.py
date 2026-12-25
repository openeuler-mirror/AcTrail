from __future__ import annotations

import os
import signal
import subprocess
import threading
import time
from collections.abc import Mapping, Sequence
from dataclasses import dataclass
from pathlib import Path
from typing import Protocol, TextIO

from .constants import PROCESS_DEFAULTS as DEFAULTS


@dataclass(frozen=True)
class CommandResult:
    argv: tuple[str, ...]
    returncode: int
    stdout: str
    stderr: str

    @property
    def diagnostic(self) -> str:
        return (self.stderr or self.stdout).strip()


class CommandRunner(Protocol):
    def run(
        self,
        argv: Sequence[str],
        *,
        timeout: float | None = None,
        cwd: Path | None = None,
        environment: Mapping[str, str] | None = None,
        input_text: str | None = None,
    ) -> CommandResult: ...


class ProcessRunner(CommandRunner, Protocol):
    def start(
        self,
        argv: Sequence[str],
        *,
        cwd: Path | None = None,
        environment: Mapping[str, str] | None = None,
    ) -> ManagedProcess: ...


class CommandTimeoutError(RuntimeError):
    def __init__(self, result: CommandResult):
        self.result = result
        super().__init__(
            "command timed out and its process group was terminated: "
            + " ".join(result.argv)
        )


class ManagedProcess:
    """Owns a subprocess and the independent process group created for it."""

    def __init__(
        self,
        argv: tuple[str, ...],
        process: subprocess.Popen[str],
    ) -> None:
        self.argv = argv
        self._process = process
        self._group_closed = False
        if process.stdout is None or process.stderr is None:
            raise ValueError("managed process requires captured stdout and stderr")
        self._output_condition = threading.Condition()
        self._stdout: list[str] = []
        self._stderr: list[str] = []
        self._output_threads = (
            self._start_output_thread(process.stdout, self._stdout),
            self._start_output_thread(process.stderr, self._stderr),
        )

    @property
    def pid(self) -> int:
        return self._process.pid

    def poll(self) -> int | None:
        return self._process.poll()

    def wait_for_output(self, marker: str, *, timeout: float) -> str:
        """Return the line containing the marker from either captured stream."""

        if not marker:
            raise ValueError("managed process output marker must not be empty")
        if timeout <= 0:
            raise ValueError("managed process output timeout must be positive")
        deadline = time.monotonic() + timeout
        while True:
            with self._output_condition:
                if line := self._matching_line(marker):
                    return line
                returncode = self._process.poll()
                remaining = deadline - time.monotonic()
                if returncode is None and remaining > 0:
                    self._output_condition.wait(timeout=remaining)
                    continue
            if returncode is not None:
                if not self._join_output_threads(deadline):
                    raise TimeoutError(f"timed out draining output for marker {marker!r}")
                with self._output_condition:
                    if line := self._matching_line(marker):
                        return line
                    diagnostic = self._diagnostic()
                raise RuntimeError(
                    "managed process exited before output marker "
                    f"{marker!r} exit={returncode}: "
                    f"{diagnostic or 'no diagnostic output'}"
                )
            with self._output_condition:
                diagnostic = self._diagnostic()
            raise TimeoutError(
                f"timed out waiting for managed process output {marker!r}: "
                f"{diagnostic or 'no diagnostic output'}"
            )

    def wait(
        self,
        *,
        timeout: float | None = None,
        terminate_grace_seconds: float = DEFAULTS.terminate_grace_seconds,
    ) -> CommandResult:
        if terminate_grace_seconds < 0:
            raise ValueError("terminate grace must be non-negative")
        deadline = None if timeout is None else time.monotonic() + timeout
        try:
            self._process.wait(timeout=timeout)
        except subprocess.TimeoutExpired:
            result = self.terminate(grace_seconds=terminate_grace_seconds)
            raise CommandTimeoutError(result)
        if not self._join_output_threads(deadline):
            raise CommandTimeoutError(self.terminate(grace_seconds=terminate_grace_seconds))
        if not self._group_closed:
            self._group_closed = _group_exited(self.pid, time.monotonic())
        return self._result()

    def terminate(self, *, grace_seconds: float = DEFAULTS.terminate_grace_seconds) -> CommandResult:
        if grace_seconds < 0:
            raise ValueError("termination grace must be non-negative")
        if self._group_closed:
            # A later cleanup must not signal a potentially recycled group ID.
            return self._result()
        # The leader can already have exited. Give the whole group one grace
        # period, including the time spent draining the two output streams.
        deadline = time.monotonic() + grace_seconds
        _signal_process_group(self._process, signal.SIGTERM)
        try:
            self._process.wait(timeout=grace_seconds)
        except subprocess.TimeoutExpired:
            pass
        else:
            if self._join_output_threads(deadline) and _group_exited(self.pid, deadline):
                self._group_closed = True
                return self._result()
        _signal_process_group(self._process, signal.SIGKILL)
        deadline = time.monotonic() + DEFAULTS.terminate_grace_seconds
        try:
            self._process.wait(timeout=DEFAULTS.terminate_grace_seconds)
        except subprocess.TimeoutExpired as error:
            raise TimeoutError(f"process group {self.pid} did not exit after SIGKILL") from error
        if not self._join_output_threads(deadline):
            raise TimeoutError(f"process group {self.pid} still has open output pipes after SIGKILL")
        self._group_closed = True
        return self._result()

    def _start_output_thread(
        self,
        stream: TextIO,
        chunks: list[str],
    ) -> threading.Thread:
        thread = threading.Thread(
            target=self._drain_output,
            args=(stream, chunks),
            daemon=True,
        )
        thread.start()
        return thread

    def _drain_output(self, stream: TextIO, chunks: list[str]) -> None:
        try:
            for line in iter(stream.readline, ""):
                with self._output_condition:
                    chunks.append(line)
                    self._output_condition.notify_all()
        finally:
            stream.close()
            with self._output_condition:
                self._output_condition.notify_all()

    def _join_output_threads(self, deadline: float | None) -> bool:
        for thread in self._output_threads:
            thread.join(None if deadline is None else max(0.0, deadline - time.monotonic()))
            if thread.is_alive():
                return False
        return True

    def _matching_line(self, marker: str) -> str | None:
        for stream in (self._stdout, self._stderr):
            for line in stream:
                if marker in line:
                    return line
        return None

    def _diagnostic(self) -> str:
        return ("".join(self._stderr) or "".join(self._stdout)).strip()

    def _result(self) -> CommandResult:
        returncode = self._process.returncode
        if returncode is None:
            raise RuntimeError("managed process result requested before exit")
        return CommandResult(
            self.argv,
            returncode,
            "".join(self._stdout),
            "".join(self._stderr),
        )


class SubprocessRunner:
    """Runs argv-only commands without invoking a shell."""

    def __init__(
        self, *, terminate_grace_seconds: float = DEFAULTS.terminate_grace_seconds,
        search_path: str | None = None,
    ) -> None:
        if terminate_grace_seconds < 0:
            raise ValueError("termination grace must be non-negative")
        self._terminate_grace_seconds = terminate_grace_seconds
        self._search_path = search_path

    def _environment(
        self, environment: Mapping[str, str] | None, *, inherit: bool = True,
    ) -> dict[str, str] | None:
        if inherit and not environment and self._search_path is None:
            return None
        env = dict(os.environ) if inherit else {}
        env.update(environment or {})
        if self._search_path is not None:
            env["PATH"] = self._search_path
        return env

    def run(
        self,
        argv: Sequence[str],
        *,
        timeout: float | None = None,
        cwd: Path | None = None,
        environment: Mapping[str, str] | None = None,
        input_text: str | None = None,
        inherit_environment: bool = True,
    ) -> CommandResult:
        command = tuple(str(value) for value in argv)
        process = subprocess.Popen(
            command,
            cwd=cwd,
            env=self._environment(environment, inherit=inherit_environment),
            text=True,
            stdin=subprocess.PIPE if input_text is not None else None,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        try:
            stdout, stderr = process.communicate(input_text, timeout=timeout)
        except BaseException as error:
            deadline = time.monotonic() + self._terminate_grace_seconds
            _signal_process_group(process, signal.SIGTERM)
            try:
                stdout, stderr = process.communicate(
                    timeout=self._terminate_grace_seconds
                )
            except subprocess.TimeoutExpired:
                _signal_process_group(process, signal.SIGKILL)
                try:
                    stdout, stderr = process.communicate(timeout=DEFAULTS.terminate_grace_seconds)
                except subprocess.TimeoutExpired as drain_error:
                    # A descendant outside the group may still hold a pipe.
                    for stream in (process.stdin, process.stdout, process.stderr):
                        if stream is not None:
                            stream.close()
                    process.poll()
                    reason = f"process group {process.pid} did not finish draining output after SIGKILL"
                    if isinstance(error, subprocess.TimeoutExpired):
                        raise TimeoutError(reason) from drain_error
                    error.add_note(reason)
                    raise error from drain_error
            else:
                if not _group_exited(process.pid, deadline):
                    _signal_process_group(process, signal.SIGKILL)
            if not isinstance(error, subprocess.TimeoutExpired):
                raise
            raise CommandTimeoutError(
                CommandResult(command, process.returncode, stdout, stderr)
            )
        return CommandResult(
            command,
            process.returncode,
            stdout,
            stderr,
        )

    def start(
        self,
        argv: Sequence[str],
        *,
        cwd: Path | None = None,
        environment: Mapping[str, str] | None = None,
    ) -> ManagedProcess:
        command = tuple(str(value) for value in argv)
        process = subprocess.Popen(
            command,
            cwd=cwd,
            env=self._environment(environment),
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            start_new_session=True,
        )
        return ManagedProcess(command, process)


def _group_exited(pgid: int, deadline: float) -> bool:
    # Reaping the leader and seeing EOF says nothing about redirected workers.
    while True:
        try:
            os.killpg(pgid, 0)
        except ProcessLookupError:
            return True
        except PermissionError:
            # EPERM is not evidence that the group has gone away.
            pass
        remaining = deadline - time.monotonic()
        if remaining <= 0:
            return False
        time.sleep(min(remaining, 0.05))


def _signal_process_group(process: subprocess.Popen[str], sig: int) -> None:
    try:
        # start_new_session=True makes the original PID the process group ID.
        # getpgid(pid) no longer works once the group leader has been reaped.
        os.killpg(process.pid, sig)
    except ProcessLookupError:
        return
