from __future__ import annotations

import tempfile
import tomllib
import unittest
from pathlib import Path

from tests.e2e.common.core import TestRunDirectories
from tests.e2e.regression.resource_metrics_cgroup.case import (
    PATCH_CONFIG,
    ResourceMetricsCgroupCase,
)


class ResourceMetricsCgroupContractTest(unittest.TestCase):
    def test_patch_keeps_required_mode_and_delegated_service_root(self) -> None:
        with tempfile.TemporaryDirectory() as directory:
            directories = TestRunDirectories(
                repo=Path("/repo"),
                bin_dir=Path("target/release"),
                work_dir=Path(directory),
            )
            case = ResourceMetricsCgroupCase(directories)

            values = case._operator_values()
            patch = tomllib.loads(PATCH_CONFIG.read_text(encoding="utf-8"))
            workload = patch["resource_profiling"]["collection"]["workload"]
            managed = values["resource_profiling"]["collection"]["workload"]["cgroup"]["v2"]["managed"]

            self.assertEqual(workload["mode"], "cgroup")
            self.assertIn("/sys/fs/cgroup/system.slice/", managed["root"])
            self.assertEqual(workload["cgroup"]["v2"]["managed"]["finalization_timeout_ms"], 1000)


if __name__ == "__main__":
    unittest.main()
