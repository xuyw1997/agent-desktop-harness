from __future__ import annotations

import os
import sys

import pytest

from adh.sdk import Computer


pytestmark = pytest.mark.skipif(
    sys.platform != "win32" or os.environ.get("ADH_RUN_QQMUSIC_INTEGRATION") != "1",
    reason="requires a running QQ Music main window on a scrollable page",
)


def test_qqmusic_cached_raw_view_keeps_scrollbar_and_reports_consistency() -> None:
    computer = Computer.connect()
    assert computer.session_id is not None
    try:
        windows = [
            window
            for window in computer.list_windows("qqmusic.exe")
            if window.title and window.title != "桌面歌词"
        ]
        assert len(windows) == 1, f"expected one QQ Music main window, got {windows!r}"

        observed = computer.observe(
            windows[0],
            include_screenshot=False,
            include_tree=True,
        )

        assert observed.structure_stable is True
        assert observed.capture_attempts in {2, 3}
        scrollbars = [element for element in observed.elements if element.role == "scrollbar"]
        assert scrollbars, "QQ Music scrollable page omitted its UIA scrollbar"
        assert " scrollbar " in f" {observed.tree or ''} "
        assert observed.element(scrollbars[0].element_index).snapshot_id == observed.snapshot_id
    finally:
        computer._client.request("session.close", {"session_id": computer.session_id})
