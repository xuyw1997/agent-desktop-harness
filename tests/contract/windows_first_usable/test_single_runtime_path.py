from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]
LEGACY_MARKER = "de" + "v"
FORBIDDEN_WINDOWS_RUNTIME_TERMS = (
    f"adh {LEGACY_MARKER}",
    "adh " + "python",
    f"runtime-manifest.{LEGACY_MARKER}",
    f"%LOCALAPPDATA%\\ADH {LEGACY_MARKER.title()}",
    f"scripts/{LEGACY_MARKER}/windows",
    f"adh-{LEGACY_MARKER}-session",
    f"{LEGACY_MARKER}elopment_intermediate",
    f"{LEGACY_MARKER}_unsigned_allowed",
)


def test_refresh_targets_only_the_formal_product_payload() -> None:
    refresh = (ROOT / "scripts/windows/refresh.ps1").read_text(encoding="utf-8")

    assert '"Programs\\ADH"' in refresh
    assert '$InstallRoot = Join-Path $ProductRoot "payload"' in refresh
    assert f"ADH {LEGACY_MARKER.title()}" not in refresh
    assert f"runtime-manifest.{LEGACY_MARKER}.json" not in refresh
    assert "Assert-ProductChild" in refresh
    assert "payload.staging-" in refresh
    assert "payload.backup-" in refresh
    assert "[IO.Path]::" not in refresh
    assert "[StringComparison]::" not in refresh
    assert "& powershell.exe @BuildArguments 1> $BuildStdoutPath 2> $BuildStderrPath" in refresh
    assert "*>> $LogPath" not in refresh
    assert "function Start-RefreshStep" in refresh
    assert "function Complete-RefreshStep" in refresh
    assert "function Show-RefreshFailureLog" in refresh
    assert '$TotalSteps = 6' in refresh
    assert '"Build and verify release payload"' in refresh
    assert '"Start, verify, and register refreshed runtime"' in refresh
    assert '$ErrorActionPreference = "Continue"' in refresh
    assert "$BuildExitCode = $LASTEXITCODE" in refresh
    assert "windows repair-path --json" in refresh
    assert "path_updated = [bool]$PathRepair.changed" in refresh
    assert "deprecated_path_entries_removed" in refresh
    assert "shell_restart_required" in refresh
    assert "$BackupCleanupDeferred = $true" in refresh
    assert "backup cleanup deferred" in refresh
    assert "terminate other active agent tasks" in refresh


def test_refresh_registers_agent_integration_by_default_with_explicit_opt_out() -> None:
    refresh = (ROOT / "scripts/windows/refresh.ps1").read_text(encoding="utf-8")

    assert "[switch]$RegisterAgent" in refresh
    assert "[switch]$SkipAgentRegistration" in refresh
    assert "$ShouldRegisterAgent = -not $SkipAgentRegistration" in refresh
    assert "if ($ShouldRegisterAgent)" in refresh
    assert "if ($RegisterAgent)" not in refresh
    assert "-RegisterAgent and -SkipAgentRegistration cannot be used together" in refresh
    assert "install agent --client codex --scope user" in refresh
    assert "install mcp --client codex --scope user" not in refresh
    assert "$AgentRegistrationOutput" in refresh
    assert "$AgentRegistrationOutput | ConvertFrom-Json" in refresh
    assert "agent_skill_updated" in refresh
    assert "agent_mcp_configuration_updated" in refresh


def test_repository_windows_wrappers_replace_the_removed_cli_namespace() -> None:
    scripts = ROOT / "scripts/windows"

    for name in ("build.cmd", "refresh.cmd", "check.cmd", "smoke.cmd", "benchmark.cmd"):
        assert (scripts / name).is_file(), name
    assert not (ROOT / f"scripts/{LEGACY_MARKER}/windows").exists()


def test_current_windows_documents_use_single_runtime_names() -> None:
    current = (
        "docs/design/agent-computer-use-windows-single-runtime-design.md",
        "docs/design/agent-computer-use-smoke-cases.md",
        "docs/design/agent-computer-use-windows-codex-integration-resolution.md",
        "docs/reference/windows-stage2-runtime.md",
        "docs/reference/windows-stage3-runtime.md",
    )
    removed = (
        f"docs/design/agent-computer-use-windows-{LEGACY_MARKER}-release-design.md",
        f"docs/design/agent-computer-use-{LEGACY_MARKER}-smoke-cases.md",
        "docs/design/agent-computer-use-windows-codex-integration-test-issues.md",
        f"docs/reference/windows-stage2-{LEGACY_MARKER}.md",
        f"docs/reference/windows-stage3-{LEGACY_MARKER}.md",
    )

    assert all((ROOT / relative).is_file() for relative in current)
    assert all(not (ROOT / relative).exists() for relative in removed)


def test_windows_product_and_current_docs_do_not_restore_a_second_runtime() -> None:
    files = [
        ROOT / "adh/cli.py",
        ROOT / "adh/ipc/windows_locator.py",
        ROOT / "adh/platforms/windows.py",
        ROOT / "adh/smoke_runner.py",
        ROOT / "packaging/runtime-manifest.json",
        ROOT / "docs/reference/computer-sdk-api.md",
        ROOT / "docs/reference/doctor-report-api.md",
    ]
    for root in (
        ROOT / "native/windows",
        ROOT / "scripts/windows",
        ROOT / "skills/adh",
        ROOT / "docs/reference",
        ROOT / "docs/design",
    ):
        pattern = (
            "agent-computer-use-windows-*.md"
            if root.name == "design"
            else "windows-*.md"
            if root.name == "reference"
            else "*"
        )
        files.extend(
            path
            for path in root.rglob(pattern)
            if path.is_file()
            and "target" not in path.relative_to(ROOT).parts
            and path.suffix.casefold()
            in {".py", ".rs", ".ps1", ".cmd", ".md", ".json", ".toml", ".yaml", ".yml"}
        )

    violations: list[str] = []
    for path in sorted(set(files)):
        text = path.read_text(encoding="utf-8", errors="replace")
        for term in FORBIDDEN_WINDOWS_RUNTIME_TERMS:
            if term in text:
                violations.append(f"{path.relative_to(ROOT)}: {term}")

    assert violations == []
