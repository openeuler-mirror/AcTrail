"""Define test results, case behavior and automatic case registration."""
from __future__ import annotations

from abc import ABC, ABCMeta, abstractmethod
from dataclasses import dataclass, field
from enum import Enum
from typing import TYPE_CHECKING, ClassVar

from .config import TestRunDirectories

if TYPE_CHECKING:
    from tests.e2e.common.runner.testing_context import TestingContextSingleton


class TestStatus(Enum):
    SKIPPED = "skipped"
    PASSED = "passed"
    FAILED = "failed"
    COMPOSITE = "composite"  # For composite test cases that contain multiple sub-tests


@dataclass
class TestResult:
    status: TestStatus
    message: str = ""
    details: dict[str, "TestResult"] = field(default_factory=dict)
    duration_seconds: float | None = None

    def effective_status(self) -> TestStatus:
        if self.status != TestStatus.COMPOSITE:
            return self.status
        if not self.details:
            return TestStatus.PASSED
        child_statuses = [child.effective_status() for child in self.details.values()]
        if TestStatus.FAILED in child_statuses:
            return TestStatus.FAILED
        if all(status == TestStatus.SKIPPED for status in child_statuses):
            return TestStatus.SKIPPED
        return TestStatus.PASSED

    def has_failure(self) -> bool:
        return self.effective_status() == TestStatus.FAILED


class TestCaseMeta(ABCMeta):
    """Register cases that implement the complete abstract interface."""

    __name2cls__ = dict()

    def __new__(mcs, name, bases, namespace):
        cls = super().__new__(mcs, name, bases, namespace)
        if not cls.__abstractmethods__:
            case_id = cls.case_id
            if case_id in mcs.__name2cls__:
                raise ValueError(f"duplicate test case: {case_id}")
            mcs.__name2cls__[case_id] = cls
        return cls

    def get_test_case_class_by_name(cls, name: str) -> type[TestCase]:
        """
        Get the test case class by its name.
        """
        if name not in cls.__name2cls__:
            raise ValueError(f"unknown test case class: {name}")
        return cls.__name2cls__[name]

    def get_all_test_case_classes(cls) -> dict[str, type[TestCase]]:
        """
        Get all registered test case classes.
        """
        return dict(cls.__name2cls__)


class TestCase(ABC, metaclass=TestCaseMeta):
    """
    Abstract base class for test cases.
    """

    description: ClassVar[str]
    default_enabled = True
    kata_case: bool = False
    skip_if_skipped: tuple[str, ...] = ()

    @abstractmethod
    def __init__(self, directories: TestRunDirectories) -> None:
        """Build scenario configuration from run directories and its environment."""
        raise NotImplementedError

    @property
    @abstractmethod
    def case_id(self) -> str:
        """Unique registry key, implemented as a concrete case's class attribute."""
        raise NotImplementedError


    @abstractmethod
    def run(self, test_context: TestingContextSingleton) -> TestResult:
        """
        Run the test case.
        """
        raise NotImplementedError

    def cleanup(
        self,
        test_context: TestingContextSingleton,
    ) -> TestResult | None:
        """
        Clean resources owned by the case when the outer runner requests it.

        Cases that manage cleanup internally may keep the default no-op hook.
        """
        return None


__all__ = ["TestCase", "TestResult", "TestStatus"]
