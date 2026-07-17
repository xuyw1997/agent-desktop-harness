from pathlib import Path

from adh.python_runtime.worker_manager import CanonicalEventLog


def test_event_log_flushes_each_append_and_resolves_ids(tmp_path: Path) -> None:
    log = CanonicalEventLog(tmp_path / "windows-m2.jsonl")
    event_id = log.append(
        "python.cell.start",
        session_id="session-a",
        cell_id="cell-a",
        source_sha256="0" * 64,
        source_redacted=True,
    )
    assert log.path.stat().st_size > 0
    assert log.contains(event_id)
    payload = log.path.read_text(encoding="utf-8")
    assert '"source":' not in payload
    assert '"source_redacted":true' in payload
