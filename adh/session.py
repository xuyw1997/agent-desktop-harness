from __future__ import annotations

import json
import os
import time
from datetime import datetime, timezone
from pathlib import Path
from typing import Any

from .models import ElementRecord, Observation


def default_dev_home() -> Path:
    configured = os.environ.get("ADH_DEV_HOME")
    if configured:
        return Path(configured).expanduser()
    return Path.cwd() / ".adh-dev"


class SessionStore:
    def __init__(self, root: Path | None = None, session_id: str | None = None):
        self.root = (root or default_dev_home()).expanduser()
        self.sessions_root = self.root / "sessions"
        self.sessions_root.mkdir(parents=True, exist_ok=True)
        if session_id == "latest":
            session_id = self.latest_session_id()
        self.session_id = session_id or self._new_session_id()
        self.path = self.sessions_root / self.session_id
        self.path.mkdir(parents=True, exist_ok=True)
        (self.path / "snapshots").mkdir(exist_ok=True)
        self._write_latest()
        self.manifest_path = self.path / "manifest.json"
        if not self.manifest_path.exists():
            self._write_json(
                self.manifest_path,
                {
                    "session_id": self.session_id,
                    "created_at": self._now(),
                    "platform": "macos" if os.uname().sysname == "Darwin" else "unknown",
                },
            )

    def _new_session_id(self) -> str:
        return "s_" + datetime.now(timezone.utc).strftime("%Y%m%dT%H%M%SZ")

    def _write_latest(self) -> None:
        self.root.mkdir(parents=True, exist_ok=True)
        (self.root / "latest_session.txt").write_text(self.session_id, encoding="utf-8")

    def latest_session_id(self) -> str | None:
        marker = self.root / "latest_session.txt"
        if marker.exists():
            value = marker.read_text(encoding="utf-8").strip()
            if value:
                return value
        sessions = sorted(self.sessions_root.glob("s_*"), reverse=True)
        return sessions[0].name if sessions else None

    def next_snapshot_id(self) -> str:
        existing = list((self.path / "snapshots").glob("snap_*"))
        return f"snap_{len(existing) + 1:06d}"

    def next_event_id(self) -> str:
        events = self.path / "events.jsonl"
        if not events.exists():
            return "evt_000001"
        count = sum(1 for _ in events.open("r", encoding="utf-8"))
        return f"evt_{count + 1:06d}"

    def snapshot_dir(self, snapshot_id: str) -> Path:
        path = self.path / "snapshots" / snapshot_id
        path.mkdir(parents=True, exist_ok=True)
        return path

    def save_observation(self, observation: Observation) -> Observation:
        snap_dir = self.snapshot_dir(observation.snapshot_id)
        tree_path = snap_dir / "tree.txt"
        elements_path = snap_dir / "elements.jsonl"
        meta_path = snap_dir / "snapshot.meta.json"

        artifact_lines = observation.full_tree_lines or observation.tree_lines
        tree_path.write_text("\n".join(artifact_lines) + "\n", encoding="utf-8")
        with elements_path.open("w", encoding="utf-8") as fh:
            for element in observation.elements:
                fh.write(element.model_dump_json() + "\n")

        observation.artifacts["tree"] = str(tree_path.resolve())
        observation.artifacts["elements_jsonl"] = str(elements_path.resolve())
        self._write_json(meta_path, observation.model_dump(mode="json"))
        observation.artifacts["meta"] = str(meta_path.resolve())
        self._set_latest_snapshot(observation.app, observation.snapshot_id)
        self.write_event(
            "observe",
            "observe",
            {"app": observation.app},
            {
                "snapshot_id": observation.snapshot_id,
                "element_count": len(observation.elements),
                "artifacts": observation.artifacts,
            },
        )
        return observation

    def load_observation(self, snapshot_id: str) -> Observation:
        meta_path = self.path / "snapshots" / snapshot_id / "snapshot.meta.json"
        data = json.loads(meta_path.read_text(encoding="utf-8"))
        return Observation.model_validate(data)

    def latest_snapshot_for(self, app: str | None = None) -> str | None:
        state_path = self.path / "state.json"
        if not state_path.exists():
            return None
        data = json.loads(state_path.read_text(encoding="utf-8"))
        if app:
            return data.get("latest_by_app", {}).get(app.lower())
        return data.get("latest_snapshot_id")

    def _set_latest_snapshot(self, app: str, snapshot_id: str) -> None:
        state_path = self.path / "state.json"
        data: dict[str, Any] = {}
        if state_path.exists():
            data = json.loads(state_path.read_text(encoding="utf-8"))
        data["latest_snapshot_id"] = snapshot_id
        data.setdefault("latest_by_app", {})[app.lower()] = snapshot_id
        self._write_json(state_path, data)

    def find_element(self, snapshot_id: str, element_index: int) -> ElementRecord | None:
        observation = self.load_observation(snapshot_id)
        for element in observation.elements:
            if element.element_index == element_index:
                return element
        return None

    def write_event(
        self,
        kind: str,
        tool: str,
        input_data: dict[str, Any],
        outcome: dict[str, Any],
        resolved: dict[str, Any] | None = None,
        dispatch: dict[str, Any] | None = None,
        safety: dict[str, Any] | None = None,
    ) -> str:
        event_id = self.next_event_id()
        event = {
            "event_id": event_id,
            "session_id": self.session_id,
            "ts": self._now(),
            "kind": kind,
            "actor": "agent",
            "tool": tool,
            "input": input_data,
            "resolved": resolved or {},
            "dispatch": dispatch or {},
            "outcome": outcome,
            "safety": safety or {},
            "duration_ms": 0,
        }
        with (self.path / "events.jsonl").open("a", encoding="utf-8") as fh:
            fh.write(json.dumps(event, ensure_ascii=False) + "\n")
        return event_id

    def latest_events(self) -> list[dict[str, Any]]:
        events_path = self.path / "events.jsonl"
        if not events_path.exists():
            return []
        return [
            json.loads(line)
            for line in events_path.read_text(encoding="utf-8").splitlines()
            if line.strip()
        ]

    def _write_json(self, path: Path, data: dict[str, Any]) -> None:
        path.write_text(json.dumps(data, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")

    def _now(self) -> str:
        return datetime.now(timezone.utc).isoformat(timespec="milliseconds").replace("+00:00", "Z")


def wait_for(predicate, timeout_s: float = 5.0, interval_s: float = 0.1) -> bool:
    deadline = time.time() + timeout_s
    while time.time() < deadline:
        if predicate():
            return True
        time.sleep(interval_s)
    return False
