# 用例与步骤上下文：集中报告进度、记录结果并控制失败传播。
from __future__ import annotations

from contextlib import contextmanager
from typing import Iterator, NoReturn

from ..core import TestResult, TestStatus
from ..core.output import ProgressStep


class _CaseSkipped(Exception):
    """将跳过原因传递至用例边界。"""


class CaseScope:
    """维护结果树；步骤默认传播失败，用例边界负责收束异常。"""

    def __init__(self, name: str):
        self.result = TestResult(TestStatus.COMPOSITE, name)
        self._parents = [self.result]
        # 只记住正在向外传播的异常，避免每层重复添加同一失败。
        self._propagating_failure: tuple[Exception, TestResult] | None = None

    def __enter__(self) -> CaseScope:
        from .testing_context import TestingContextSingleton

        self._scope = TestingContextSingleton.current().step(self.result.message)
        self.result = self._scope.__enter__()
        self.result.message = self.result.name
        self._parents = [self.result]
        return self

    def __exit__(self, exception_type, exception, traceback) -> bool:
        handled = isinstance(exception, Exception)
        if isinstance(exception, _CaseSkipped):
            self.result.message = str(exception)
            if not self.result.has_failure():
                self.result.status = TestStatus.SKIPPED
        elif handled:
            self._record_failure(self.result, exception)
        self._propagating_failure = None
        if exception is None or handled:
            self._scope.__exit__(None, None, None)
        else:
            self._scope.__exit__(exception_type, exception, traceback)
        return handled

    def skip(self, message: str) -> NoReturn:
        """终止当前用例；已经记录的失败仍保留在汇总中。"""
        raise _CaseSkipped(message)

    @contextmanager
    def step(self, name: str, propagate: bool = True) -> Iterator[ProgressStep]:
        """Attach the shared live step to the case result tree."""
        from .testing_context import TestingContextSingleton

        parent = self._parents[-1]
        if name in parent.details:
            raise ValueError(f"duplicate step name: {name}")
        with TestingContextSingleton.current().step(name) as result:
            parent.details[name] = result
            self._parents.append(result)
            try:
                yield result
            except _CaseSkipped as error:
                if not result.has_failure():
                    result.status = TestStatus.SKIPPED
                result.message = str(error)
                raise
            except Exception as error:
                self._record_failure(result, error)
                if propagate:
                    raise
                self._propagating_failure = None
            finally:
                self._parents.pop()

    def _record_failure(self, result: TestResult, error: Exception) -> None:
        message = str(error) or type(error).__name__
        notes = getattr(error, "__notes__", ())
        if notes:
            message += "\n" + "\n".join(notes)
        if self._propagating_failure is not None:
            recorded_error, failure = self._propagating_failure
            if error is recorded_error:
                # 资源退出时可能补充清理失败说明，更新同一条失败即可。
                failure.message = message
                return
        # 保留已完成的子步骤；当前作用域自身的失败作为独立结果。
        key = "failure"
        while key in result.details:
            key = "_" + key
        failure = TestResult(TestStatus.FAILED, message)
        result.details[key] = failure
        self._propagating_failure = (error, failure)

