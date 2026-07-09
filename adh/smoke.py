from __future__ import annotations

import json
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path
from typing import Callable

from . import __version__
from .models import SmokeCaseResult
from .platforms.macos import MacOSBackend
from .rpa import draft_robot, validate_robot
from .session import SessionStore


class SmokeRunner:
    def __init__(self, backend: MacOSBackend | None = None):
        self.store = SessionStore()
        self.backend = backend or MacOSBackend(self.store)

    def run_s0(self) -> list[SmokeCaseResult]:
        cases: list[tuple[str, str, Callable[[], SmokeCaseResult]]] = [
            ("S0-01", "CLI bootstrap", self.s0_cli_bootstrap),
            ("S0-02", "target management", self.s0_target_management),
            ("S0-03", "observe compact real window", self.s0_observe),
            ("S0-04", "element_index action resolution", self.s0_action_resolution),
            ("S0-05", "MCP self-test with real app", self.s0_mcp_self_test),
        ]
        return [self._run(case_id, name, func) for case_id, name, func in cases]

    def run_s1(self) -> list[SmokeCaseResult]:
        cases: list[tuple[str, str, Callable[[], SmokeCaseResult]]] = [
            ("S1-01", "type text into editor", self.s1_type_text),
            ("S1-02", "combo key", self.s1_combo_key),
            ("S1-03", "click button / invoke control", self.s1_calculator),
            ("S1-04", "stale element after UI change", self.s1_stale),
            ("S1-05", "artifact search for large tree", self.s1_artifact_search),
            ("S1-06", "policy block with real sensitive app", self.s1_policy_block),
            ("S1-07", "RPA draft from real session log", self.s1_rpa),
        ]
        return [self._run(case_id, name, func) for case_id, name, func in cases]

    def run_case(self, case_id: str) -> SmokeCaseResult:
        lookup = {result.id: result for result in []}
        methods = {
            "S0-01": ("CLI bootstrap", self.s0_cli_bootstrap),
            "S0-02": ("target management", self.s0_target_management),
            "S0-03": ("observe compact real window", self.s0_observe),
            "S0-04": ("element_index action resolution", self.s0_action_resolution),
            "S0-05": ("MCP self-test with real app", self.s0_mcp_self_test),
            "S1-01": ("type text into editor", self.s1_type_text),
            "S1-02": ("combo key", self.s1_combo_key),
            "S1-03": ("click button / invoke control", self.s1_calculator),
            "S1-04": ("stale element after UI change", self.s1_stale),
            "S1-05": ("artifact search for large tree", self.s1_artifact_search),
            "S1-06": ("policy block with real sensitive app", self.s1_policy_block),
            "S1-07": ("RPA draft from real session log", self.s1_rpa),
        }
        if case_id not in methods:
            return SmokeCaseResult(id=case_id, name="unknown", ok=False, details="unknown smoke case")
        name, func = methods[case_id]
        return self._run(case_id, name, func)

    def s0_cli_bootstrap(self) -> SmokeCaseResult:
        doctor = self.backend.doctor()
        ok = (
            bool(re.match(r"^\d+\.\d+\.\d+", __version__))
            and doctor.get("platform") == "macos"
            and all(k in doctor for k in ["runtime", "permissions", "ready", "issues"])
            and ".adh-dev" in doctor["runtime"]["dev_data_directory"]
        )
        details = "version/schema/dev runtime ok" if ok else f"doctor schema mismatch: {doctor}"
        return SmokeCaseResult(id="S0-01", name="CLI bootstrap", ok=ok, details=details)

    def s0_target_management(self) -> SmokeCaseResult:
        launch = self.backend.launch("TextEdit")
        windows = self.backend.list_windows("TextEdit")
        focus = self.backend.focus(app="TextEdit")
        ok = bool(launch.get("ok")) and bool(windows) and bool(focus.get("ok"))
        if windows:
            first = windows[0]
            ok = ok and bool(first.stable_id) and first.pid > 0 and first.bounds.w > 0 and first.bounds.h > 0
        return SmokeCaseResult(
            id="S0-02",
            name="target management",
            ok=ok,
            details=f"windows={len(windows)} focus={focus.get('ok')}",
        )

    def s0_observe(self) -> SmokeCaseResult:
        self.backend.launch("TextEdit")
        obs = self.backend.observe("TextEdit")
        has_editor = any(e.role in {"text area", "text field"} for e in obs.elements)
        screenshot = Path(obs.artifacts.get("screenshot", ""))
        ok = bool(obs.snapshot_id) and screenshot.exists() and bool(obs.tree_lines) and has_editor
        ok = ok and "elements" not in obs.compact_json()["structuredContent"]
        return SmokeCaseResult(
            id="S0-03",
            name="observe compact real window",
            ok=ok,
            details=f"snapshot={obs.snapshot_id} elements={len(obs.elements)} editor={has_editor}",
            artifacts=obs.artifacts,
        )

    def s0_action_resolution(self) -> SmokeCaseResult:
        obs = self.backend.observe("TextEdit")
        editor = next((e for e in obs.elements if e.role in {"text area", "text field"}), None)
        if not editor:
            return SmokeCaseResult(id="S0-04", name="element_index action resolution", ok=False, details="no editor element")
        result = self.backend.click(editor.element_index, snapshot_id=obs.snapshot_id)
        events = self.store.latest_events()
        latest = events[-1] if events else {}
        ok = (
            result.ok
            and latest.get("resolved", {}).get("snapshot_id") == obs.snapshot_id
            and latest.get("resolved", {}).get("element_index") == editor.element_index
            and bool(latest.get("dispatch", {}).get("action_path"))
        )
        return SmokeCaseResult(
            id="S0-04",
            name="element_index action resolution",
            ok=ok,
            details=f"click={result.ok} action_path={result.action_path}",
        )

    def s0_mcp_self_test(self) -> SmokeCaseResult:
        result = self.backend.mcp_self_test("TextEdit")
        ok = (
            result.get("ok")
            and "observe" in result
            and not result.get("debug_tools_exposed")
            and result["observe"].get("snapshot_id")
        )
        return SmokeCaseResult(id="S0-05", name="MCP self-test with real app", ok=bool(ok), details=json.dumps(result.get("observe", {})))

    def s1_type_text(self) -> SmokeCaseResult:
        self.backend.launch("TextEdit")
        obs = self.backend.observe("TextEdit")
        editor = next((e for e in obs.elements if e.role in {"text area", "text field"}), None)
        if editor:
            self.backend.click(editor.element_index, obs.snapshot_id)
        typed = self.backend.type_text("ADH smoke test", app="TextEdit")
        after = self.backend.observe("TextEdit")
        visible = "ADH smoke test" in "\n".join(after.tree_lines)
        return SmokeCaseResult(
            id="S1-01",
            name="type text into editor",
            ok=typed.ok and visible,
            details=f"typed={typed.ok} visible_in_observe={visible} path={typed.action_path}",
            artifacts=after.artifacts,
        )

    def s1_combo_key(self) -> SmokeCaseResult:
        self.backend.focus(app="TextEdit")
        find = self.backend.press_key("mod+f", app="TextEdit")
        typed = self.backend.type_text("ADH smoke test", app="TextEdit")
        esc = self.backend.press_key("Escape", app="TextEdit")
        ok = find.ok and typed.ok and esc.ok
        return SmokeCaseResult(
            id="S1-02",
            name="combo key",
            ok=ok,
            details=f"mod+f={find.ok} type={typed.ok} escape={esc.ok}; platform_sequence={find.details.get('platform_key_sequence')}",
        )

    def s1_calculator(self) -> SmokeCaseResult:
        launch = self.backend.launch("Calculator")
        obs = self.backend.observe("Calculator")
        clear = next((e for e in obs.elements if e.role == "button" and e.name in {"AC", "C", "All Clear", "全部清除", "清除"}), None)
        if clear:
            self.backend.click(clear.element_index, obs.snapshot_id)
        wanted = ["1", "+", "2", "="]
        aliases = {
            "1": {"1"},
            "2": {"2"},
            "+": {"+", "Add", "Plus", "加"},
            "=": {"=", "Equals", "等于"},
        }
        clicked = []
        for label in wanted:
            element = next((e for e in obs.elements if e.role == "button" and e.name in aliases[label]), None)
            if not element:
                return SmokeCaseResult(
                    id="S1-03",
                    name="click button / invoke control",
                    ok=False,
                    details=f"missing Calculator button {label}; observed {len(obs.elements)} elements",
                    artifacts=obs.artifacts,
                )
            result = self.backend.click(element.element_index, obs.snapshot_id)
            clicked.append(f"{label}:{result.ok}:{result.action_path}")
        after = self.backend.observe("Calculator")
        tree = "\n".join(after.tree_lines)
        ok = "3" in tree
        return SmokeCaseResult(
            id="S1-03",
            name="click button / invoke control",
            ok=ok,
            details=f"launch={launch.get('ok')} clicked={clicked} result_visible={ok}",
            artifacts=after.artifacts,
        )

    def s1_stale(self) -> SmokeCaseResult:
        first = self.backend.observe("TextEdit")
        second = self.backend.observe("TextEdit")
        element = next((e for e in first.elements if e.role in {"text area", "text field", "standard window"}), None)
        if not element:
            return SmokeCaseResult(id="S1-04", name="stale element after UI change", ok=False, details="no element to test")
        result = self.backend.click(element.element_index, snapshot_id=first.snapshot_id)
        ok = (not result.ok) and result.error == "stale_snapshot" and result.recovery == "observe"
        return SmokeCaseResult(
            id="S1-04",
            name="stale element after UI change",
            ok=ok,
            details=f"first={first.snapshot_id} latest={second.snapshot_id} error={result.error}",
        )

    def s1_artifact_search(self) -> SmokeCaseResult:
        self.backend.launch("System Settings")
        obs = self.backend.observe("System Settings", max_lines=20)
        tree = obs.artifacts.get("tree", "")
        rg = shutil.which("rg")
        found = False
        if rg and tree:
            proc = subprocess.run([rg, "-n", "Privacy|Accessibility|Display|隐私|辅助|显示|显示器", tree], stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
            found = proc.returncode == 0
        ok = obs.truncated and bool(tree) and Path(tree).exists() and bool(rg) and found
        return SmokeCaseResult(
            id="S1-05",
            name="artifact search for large tree",
            ok=ok,
            details=f"truncated={obs.truncated} rg={bool(rg)} search_found={found}",
            artifacts=obs.artifacts,
        )

    def s1_policy_block(self) -> SmokeCaseResult:
        obs = self.backend.observe("Keychain Access")
        ok = obs.diagnostics.get("error") == "policy_denied"
        return SmokeCaseResult(
            id="S1-06",
            name="policy block with real sensitive app",
            ok=ok,
            details=f"error={obs.diagnostics.get('error')} deny_reason={obs.diagnostics.get('deny_reason')}",
            artifacts=obs.artifacts,
        )

    def s1_rpa(self) -> SmokeCaseResult:
        out = Path(tempfile.gettempdir()) / "adh-real-app-smoke.robot"
        draft = draft_robot(self.store, out)
        validation = validate_robot(out)
        ok = draft.get("ok") and validation.get("ok")
        return SmokeCaseResult(
            id="S1-07",
            name="RPA draft from real session log",
            ok=bool(ok),
            details=f"draft={draft} validate={validation}",
            artifacts={"robot": str(out)},
        )

    def _run(self, case_id: str, name: str, func: Callable[[], SmokeCaseResult]) -> SmokeCaseResult:
        try:
            result = func()
            result.id = case_id
            result.name = name
            return result
        except Exception as exc:
            return SmokeCaseResult(id=case_id, name=name, ok=False, details=f"{type(exc).__name__}: {exc}")


def summarize(results: list[SmokeCaseResult]) -> dict:
    return {
        "ok": all(result.ok for result in results),
        "passed": sum(1 for result in results if result.ok),
        "failed": sum(1 for result in results if not result.ok),
        "cases": [result.model_dump() for result in results],
    }
