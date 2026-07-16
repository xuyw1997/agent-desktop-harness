from __future__ import annotations

import json
import re
import unittest

from adh.smoke_registry import SmokeRegistry


class SmokeRegistryTests(unittest.TestCase):
    def test_registry_is_valid_and_complete(self) -> None:
        registry = SmokeRegistry.load()
        self.assertEqual(9, len(registry.cases))
        self.assertEqual(
            {
                "S0-01", "S0-02", "S0-03",
                "S1-01", "S1-02", "S1-03", "S1-04", "S1-06", "S1-07",
            },
            {case.id for case in registry.cases},
        )
        self.assertEqual([], registry.validate())

    def test_registry_is_json_compatible_yaml(self) -> None:
        registry = SmokeRegistry.load()
        value = json.loads(registry.path.read_text(encoding="utf-8"))
        self.assertEqual(1, value["version"])
        self.assertEqual("json-compatible-yaml", value["format"])

    def test_documented_inventory_matches_registry(self) -> None:
        registry = SmokeRegistry.load()
        self.assertEqual([], registry.check_design_inventory())

    def test_windows_implementation_plan_maps_every_canonical_case(self) -> None:
        registry = SmokeRegistry.load()
        plan_path = registry.root / "docs" / "design" / "agent-computer-use-windows-implementation-plan.md"
        mapped = set(re.findall(r"^\| (S[01]-\d{2}) ", plan_path.read_text(encoding="utf-8"), re.MULTILINE))
        self.assertEqual({case.id for case in registry.cases}, mapped)

    def test_filters(self) -> None:
        registry = SmokeRegistry.load()
        self.assertTrue(all("windows" in case.platform for case in registry.list(platform="windows")))
        self.assertTrue(all(case.tier == "S1" for case in registry.list(tier="s1")))


if __name__ == "__main__":
    unittest.main()
