from pathlib import Path


ROOT = Path(__file__).resolve().parents[3]


def test_dev_installer_registers_stable_install_root_on_user_path() -> None:
    installer = (ROOT / "scripts/dev/windows/install.ps1").read_text(encoding="utf-8")

    assert '$UserPathEntry = "%LOCALAPPDATA%\\ADH Dev"' in installer
    assert '"Registry::HKEY_CURRENT_USER\\Environment"' in installer
    assert "Get-ItemPropertyValue" in installer
    assert "Set-ItemProperty" in installer
    assert "-PropertyType ExpandString" in installer
    assert "$HasEntry" in installer
    assert "if ($InstallExitCode -ne 0)" in installer


def test_dev_installer_uses_atomic_agent_integration_command() -> None:
    installer = (ROOT / "scripts/dev/windows/install.ps1").read_text(encoding="utf-8")

    assert "Install-AdhAgentIntegration" in installer
    assert "install agent --client codex --scope user" in installer
    assert "Install-AdhAgentSkill" not in installer
    assert "install mcp --client codex --scope user" not in installer


def test_refresh_defaults_to_concise_progress_with_failure_log() -> None:
    script = (ROOT / "scripts/dev/windows/dev.ps1").read_text(encoding="utf-8")

    assert "function Invoke-RefreshStep" in script
    assert '"logs\\refresh.log"' in script
    assert "& $Operation *>> $script:RefreshLog" in script
    assert '$ErrorActionPreference = "Continue"' in script
    assert "$ErrorActionPreference = $PreviousErrorActionPreference" in script
    assert "Get-Content -LiteralPath $script:RefreshLog -Tail 40" in script
    assert '$VerbosePreference -eq "Continue"' in script
    assert '$TotalSteps = 5' in script
