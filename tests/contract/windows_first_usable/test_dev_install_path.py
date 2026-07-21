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


def test_dev_installer_refreshes_packaged_skill_in_user_agents_directory() -> None:
    installer = (ROOT / "scripts/dev/windows/install.ps1").read_text(encoding="utf-8")

    assert 'Join-Path $InstallRoot "skills\\adh"' in installer
    assert 'Join-Path $env:USERPROFILE ".agents\\skills"' in installer
    assert 'Join-Path $UserSkillsRoot "adh"' in installer
    assert 'Join-Path $SkillSource "SKILL.md"' in installer
    assert "Copy-Item -LiteralPath $SkillSource -Destination $SkillStaging -Recurse" in installer
    assert "Install-AdhAgentSkill" in installer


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
