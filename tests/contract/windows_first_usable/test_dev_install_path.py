from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]


def test_refresh_targets_only_the_formal_product_payload() -> None:
    refresh = (ROOT / "scripts/windows/refresh.ps1").read_text(encoding="utf-8")

    assert '"Programs\\ADH"' in refresh
    assert '$InstallRoot = Join-Path $ProductRoot "payload"' in refresh
    assert "ADH Dev" not in refresh
    assert "runtime-manifest.dev.json" not in refresh
    assert "Assert-ProductChild" in refresh
    assert "payload.staging-" in refresh
    assert "payload.backup-" in refresh


def test_refresh_does_not_mutate_agent_registration_unless_requested() -> None:
    refresh = (ROOT / "scripts/windows/refresh.ps1").read_text(encoding="utf-8")

    assert "[switch]$RegisterAgent" in refresh
    assert "if ($RegisterAgent)" in refresh
    assert "install agent --client codex --scope user" in refresh
    assert "install mcp --client codex --scope user" not in refresh


def test_repository_windows_wrappers_replace_the_dev_cli_namespace() -> None:
    scripts = ROOT / "scripts/windows"

    for name in ("build.cmd", "refresh.cmd", "check.cmd", "smoke.cmd", "benchmark.cmd"):
        assert (scripts / name).is_file(), name
    assert not (ROOT / "scripts/dev/windows").exists()
