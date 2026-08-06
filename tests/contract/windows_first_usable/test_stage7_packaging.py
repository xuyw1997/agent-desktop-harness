from __future__ import annotations

import json
import shutil
import zipfile
from pathlib import Path

import pytest
import jsonschema
import tools.packaging.windows_release as windows_release

from tools.packaging.runtime_manifest import build_manifest
from tools.packaging.windows_release import (
    compare_payload_copy,
    generate_payload_manifest,
    generate_sbom,
    inspect_embedded_installer,
    release_metadata,
    verify_payload,
    write_embedded_installer,
    write_checksum,
    write_winget_manifests,
    write_deterministic_zip,
    write_json,
)

ROOT = Path(__file__).resolve().parents[3]
RELEASE_BINARIES = windows_release.BINARIES
TEST_BINARIES = ("adh.bin", "adhd.bin", "adh-windows-driver.bin", "adh-python-worker.bin")


def _pe(path: Path) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(b"non-executable packaging fixture")


@pytest.fixture(autouse=True)
def _stub_pe_parser(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setattr(windows_release, "pe_machine", lambda path: 0x8664)
    monkeypatch.setattr(windows_release, "BINARIES", TEST_BINARIES)
    monkeypatch.setattr(windows_release, "PYTHON_EXECUTABLE", "python-runtime/python.bin")


@pytest.fixture
def stage7_root(request: pytest.FixtureRequest) -> Path:
    root = ROOT / "dist" / "stage7-contract-fixtures" / request.node.name
    if root.exists():
        shutil.rmtree(root)
    root.mkdir(parents=True)
    yield root
    shutil.rmtree(root)


def _payload(root: Path) -> Path:
    manifest = build_manifest()
    write_json(root / "runtime-manifest.json", manifest)
    write_json(root / "python-runtime/runtime-manifest.json", manifest)
    for name in windows_release.BINARIES:
        _pe(root / name)
    _pe(root / windows_release.PYTHON_EXECUTABLE)
    (root / "python-runtime/python312.dll").write_bytes(b"runtime")
    (root / "THIRD_PARTY_NOTICES.txt").write_text("notices\n", encoding="utf-8")
    shutil.copytree(ROOT / "skills/adh", root / "skills/adh")
    shutil.copytree(ROOT / "tests/smoke", root / "tests/smoke")
    write_json(root / "release-metadata.json", release_metadata("a" * 40, 1_700_000_000))
    identities = {
        name: {
            "file_version": "0.1.0.0",
            "product_version": "0.1.0.0",
            "architecture": "x86_64",
            "signing_status": "unsigned",
            "publisher": None,
            "certificate_thumbprint": None,
            "timestamped": False,
        }
        for name in windows_release.BINARIES
    }
    write_json(root / "sbom.spdx.json", generate_sbom(root))
    write_json(root / "payload-manifest.json", generate_payload_manifest(root, identities))
    return root


def test_payload_manifest_sbom_and_channel_copy_are_exact(stage7_root: Path) -> None:
    payload = _payload(stage7_root / "payload")
    result = verify_payload(payload)
    assert result["ok"] is True
    copy = stage7_root / "npm" / "dist" / "windows" / "x64"
    shutil.copytree(payload, copy)
    assert compare_payload_copy(payload, copy)["ok"] is True
    (copy / windows_release.BINARIES[0]).write_bytes(b"tampered")
    with pytest.raises(ValueError, match="byte-for-byte"):
        compare_payload_copy(payload, copy)


def test_payload_verification_rejects_tampering_and_arm64(stage7_root: Path) -> None:
    payload = _payload(stage7_root / "payload")
    (payload / "python-runtime/python312.dll").write_bytes(b"changed")
    with pytest.raises(ValueError, match="payload manifest mismatch"):
        verify_payload(payload)
    payload = _payload(stage7_root / "second")
    (payload / "arm64").mkdir()
    with pytest.raises(ValueError, match="ARM64"):
        verify_payload(payload)


def test_windows_zip_is_deterministic_and_contains_manifest(stage7_root: Path) -> None:
    payload = _payload(stage7_root / "payload")
    first = stage7_root / "first.zip"
    second = stage7_root / "second.zip"
    write_deterministic_zip(payload, first, "adh-0.1.0-windows-x64")
    write_deterministic_zip(payload, second, "adh-0.1.0-windows-x64")
    assert first.read_bytes() == second.read_bytes()
    with zipfile.ZipFile(first) as archive:
        assert "adh-0.1.0-windows-x64/payload-manifest.json" in archive.namelist()
        assert "adh-0.1.0-windows-x64/skills/adh/SKILL.md" in archive.namelist()


def test_self_contained_installer_embeds_exact_payload_and_detects_tampering(
    stage7_root: Path,
) -> None:
    payload = _payload(stage7_root / "payload")
    stub = stage7_root / "adh-installer-stub.exe"
    stub.write_bytes(b"MZ installer stub fixture")
    installer = stage7_root / "adh-0.1.0-windows-x64-installer.exe"
    result = write_embedded_installer(payload, stub, installer)
    assert result["ok"] is True
    assert result["adh_version"] == "0.1.0"
    assert result["file_count"] == len(list(path for path in payload.rglob("*") if path.is_file()))
    assert result["stub_size"] == stub.stat().st_size
    assert result["compression"] == "deflate"
    assert result["compressed_payload_size"] < result["uncompressed_payload_size"]
    assert inspect_embedded_installer(installer) == result
    second = stage7_root / "adh-0.1.0-windows-x64-installer-second.exe"
    assert write_embedded_installer(payload, stub, second)["sha256"] == result["sha256"]
    assert second.read_bytes() == installer.read_bytes()
    tampered = bytearray(installer.read_bytes())
    tampered[len(stub.read_bytes()) + 16] ^= 1
    installer.write_bytes(tampered)
    with pytest.raises(ValueError, match="checksum"):
        inspect_embedded_installer(installer)


def test_winget_manifests_reference_the_exact_installer(stage7_root: Path) -> None:
    installer = stage7_root / "adh-windows-x64-installer.exe"
    installer.write_bytes(b"installer")
    result = write_winget_manifests(installer, stage7_root / "winget")
    manifest_root = Path(result["manifest_root"])
    installer_manifest = (
        manifest_root / "ADHProject.ADH.installer.yaml"
    ).read_text(encoding="utf-8")
    assert "PackageIdentifier: ADHProject.ADH" in installer_manifest
    assert "winget-manifest.installer.1.10.0.schema.json" in installer_manifest
    assert "MinimumOSVersion: 10.0.26100.0" in installer_manifest
    assert f"InstallerSha256: {windows_release.sha256_file(installer).upper()}" in installer_manifest
    assert "Silent: install --silent" in installer_manifest
    assert (
        "InstallerUrl: https://github.com/xuyw1997/agent-desktop-harness/"
        "releases/download/v0.1.0/adh-windows-x64-installer.exe"
    ) in installer_manifest


def test_fixed_installer_checksum_and_bootstrap_contract(stage7_root: Path) -> None:
    installer = stage7_root / "adh-windows-x64-installer.exe"
    installer.write_bytes(b"installer")
    sidecar = stage7_root / "adh-windows-x64-installer.exe.sha256"
    write_checksum(installer, sidecar)
    assert sidecar.read_text(encoding="utf-8") == (
        f"{windows_release.sha256_file(installer)}  adh-windows-x64-installer.exe\n"
    )

    bootstrap = (ROOT / "packaging/windows/install.ps1").read_text(encoding="utf-8")
    assert '"adh-windows-x64-installer.exe"' in bootstrap
    assert '"adh-windows-x64-installer.exe.sha256"' in bootstrap
    assert 'releases/$ReleasePath/$Name' in bootstrap
    assert 'Get-FileHash -LiteralPath $InstallerPath -Algorithm SHA256' in bootstrap
    assert '& $InstallerPath install --silent' in bootstrap
    assert 'Join-Path $InstallRoot "payload\\adh.exe"' in bootstrap
    assert "Set-ExecutionPolicy" not in bootstrap
    assert "Add-MpPreference" not in bootstrap


def test_payload_requires_complete_agent_skill(stage7_root: Path) -> None:
    payload = _payload(stage7_root / "payload")
    (payload / "skills/adh/references/api.md").unlink()
    with pytest.raises(ValueError, match="required ADH agent skill files are missing"):
        verify_payload(payload)


def test_agent_skill_is_release_ready() -> None:
    skill_root = ROOT / "skills/adh"
    for relative in windows_release.SKILL_REQUIRED_FILES:
        assert (ROOT / relative).is_file(), relative
    skill = (skill_root / "SKILL.md").read_text(encoding="utf-8")
    assert skill.startswith("---\nname: adh\ndescription: ")
    assert "[TODO" not in skill
    assert "before app discovery, app launch, dependency selection" in skill
    assert "do not wait until the source image is already visible" in skill
    assert "`launched.windows[0]` by position alone" in skill
    assert "This is a general rule for every desktop application" in skill
    assert "Prefer the host shell, filesystem/network APIs, or ordinary code" in skill
    assert "cross into ADH only at the visible-UI boundary" in skill
    assert "classify it as either a separate `WindowRef` or an in-window overlay" in skill
    assert "Never dismiss from a broad candidate list" in skill
    assert "solely from the label `Close` / `关闭`" in skill
    assert "establish one execution-environment contract" in skill
    assert "Do not silently substitute an equivalent application" in skill
    assert (
        "one execution-environment contract before exploration and keep it unchanged "
        "through debugging and final execution"
    ) in skill
    assert "The first `run_rpa` must select exactly one smallest agent-authored Robot Task" in skill
    assert "Interactive `run_python` exploration is provisional evidence" in skill
    assert "If the same stage makes no material progress twice" in skill
    assert "A new `run_python` Observation describes the current desktop" in skill
    assert "Retry only bounded, side-effect-free state probes" in skill
    assert "never a click, refresh, navigation, submission, file write" in skill
    assert "preserve the original `${message}` and stage" in skill
    assert "close only resources the RPA created or explicitly owns" in skill
    assert not (skill_root / "agents/openai.yaml").exists()
    basic_workflows = (skill_root / "references/basic-workflows.md").read_text(
        encoding="utf-8"
    )
    assert "candidate evidence, not as proof of target identity" in basic_workflows
    assert "### Application foreground gate" in basic_workflows
    assert "Apply this gate to every GUI application" in basic_workflows
    assert "### Popup and overlay selector safety" in basic_workflows
    assert "Never use one generic dismiss-button selector for both classes" in basic_workflows
    assert "Search only that container's descendants" in basic_workflows
    assert "title-bar Close button first" in basic_workflows
    assert "state.descendants(" in basic_workflows
    assert "item.class_name != \"EdgeWindowsCaptionButton\"" in basic_workflows
    assert "The target application window still exists" in basic_workflows
    assert 'window = launched.windows[0]' not in basic_workflows
    rpa_authoring = (skill_root / "references/rpa-authoring.md").read_text(
        encoding="utf-8"
    )
    assert "Before discovery, app launch, dependency selection" in rpa_authoring
    assert "Every GUI target in an RPA must pass" in rpa_authoring
    assert "Use separate Robot keywords for a popup represented by its own `WindowRef`" in rpa_authoring
    assert "then use `Find Descendant`" in rpa_authoring
    assert "never route both through one generic dismiss helper" in rpa_authoring
    assert "Explore that exact environment" in rpa_authoring
    assert "the library does not choose a default application" in rpa_authoring
    assert "If any contract field changes" in rpa_authoring
    assert "prove one complete image as the first vertical slice" in rpa_authoring
    assert "Prefer standard Robot libraries, shell commands" in rpa_authoring
    assert "standard `Process` Library" in rpa_authoring
    assert "use Robot `Export Observation Fixture`" in rpa_authoring
    assert "Loaded fixture data is inert historical JSON" in rpa_authoring
    assert "diagnostics.source_health.findings" in rpa_authoring
    assert "# adh: pure-coordinate-helper" in rpa_authoring
    assert "unused_ui_selector" in rpa_authoring
    assert (
        "Whether the source uses `Open App` or an existing window, enumerate with "
        "`List Windows`"
    ) in rpa_authoring
    assert "## Robot vertical-slice gate" in rpa_authoring
    assert "it cannot replace a successful Robot execution" in rpa_authoring
    assert "## Failure evidence and iteration" in rpa_authoring
    assert "If the same isolated stage makes no material progress twice" in rpa_authoring
    assert "## Error transparency and retry boundaries" in rpa_authoring
    assert "Use `Wait Until Keyword Succeeds` only around" in rpa_authoring
    assert "fail with the original `${message}` plus the stage name" in rpa_authoring
    assert "Launch visible GUI applications through ADH" in rpa_authoring
    assert "teardown restores only values changed by this RPA" in rpa_authoring
    subskill = skill_root / "subskills/screenshot-text-extraction/SKILL.md"
    subskill_text = subskill.read_text(encoding="utf-8")
    assert subskill_text.startswith(
        "---\nname: screenshot-text-extraction\ndescription: "
    )
    assert "[TODO" not in subskill_text
    assert "whenever a task requires reading text from an image" in subskill_text
    assert "Load this subskill before app discovery, app launch" in subskill_text
    assert "## Reusable Robot RPA" in subskill_text
    assert "`list_windows` -> `List Windows`" in subskill_text
    assert "复制所有文本" in subskill_text
    assert "Get-Clipboard -Raw" in subskill_text
    assert "Library    Process" in subskill_text
    assert "Do not launch Notepad" in subskill_text
    subskill_agent = (
        skill_root / "subskills/screenshot-text-extraction/agents/openai.yaml"
    ).read_text(encoding="utf-8")
    assert "Use $screenshot-text-extraction" in subskill_agent
    assert "reusable ADH Robot RPA" in subskill_agent

    for markdown in skill_root.rglob("*.md"):
        in_fence = False
        for line_number, line in enumerate(
            markdown.read_text(encoding="utf-8").splitlines(), start=1
        ):
            if line.lstrip().startswith("```"):
                in_fence = not in_fence
                continue
            if not in_fence:
                assert line.count("`") % 2 == 0, (
                    f"inline code span crosses a physical line: {markdown}:{line_number}"
                )


def test_unsigned_alpha_is_default_and_future_signing_stays_strict() -> None:
    sign = (ROOT / "scripts/release/sign-windows.ps1").read_text(encoding="utf-8")
    verify = (ROOT / "scripts/release/verify-windows.ps1").read_text(encoding="utf-8")
    package = (ROOT / "scripts/release/package-windows.ps1").read_text(encoding="utf-8")
    build = (ROOT / "scripts/release/build-windows.ps1").read_text(encoding="utf-8")
    workflow = (ROOT / ".github/workflows/windows-release.yml").read_text(encoding="utf-8")
    assert "Skipping Authenticode" not in sign
    assert "ADH_WINDOWS_TIMESTAMP_URL is required" in sign
    assert "[switch]$RequireAuthenticode" in verify
    assert '"Valid", "NotSigned"' in verify
    assert "scripts/release/sign-windows.ps1" not in workflow
    assert "ADH_WINDOWS_SIGN_CERT_BASE64" not in workflow
    assert 'cd /d "{3}"' in build
    assert "windows-remote-installer-gate.ps1" in workflow
    assert 'Get-ChildItem dist/tested -Recurse -File -Filter install.ps1' in workflow
    assert '-BootstrapPath $bootstrap' in workflow
    assert "winget install --manifest" in workflow
    assert "promote-tested-release" in workflow
    assert "rustup toolchain install 1.85.1" in workflow
    assert "rustup run 1.85.1 cargo --version" in workflow
    assert "run_interactive_gate:" in workflow
    assert "github.event_name == 'push' || inputs.run_interactive_gate" in workflow
    assert 'channel = "1.85.1"' in (
        ROOT / "native/windows/rust-toolchain.toml"
    ).read_text(encoding="utf-8")
    assert "Get-Command cargo.exe" in build
    assert "Cargo version does not match" in build
    assert "vswhere.exe" in build
    assert "Microsoft.VisualStudio.Component.VC.Tools.x86.x64" in build
    assert "vswhere.exe" in verify
    assert "Microsoft.VisualStudio.Component.VC.Tools.x86.x64" in verify
    assert "Visual Studio\\18\\BuildTools" not in verify
    assert "$NativeWorkspace" in build
    assert '"skills\\adh"' in build
    repository_build = (ROOT / "scripts/windows/build.ps1").read_text(encoding="utf-8")
    assert "scripts\\release\\build-windows.ps1" in repository_build
    installer = (ROOT / "native/windows/crates/adh-cli/src/main.rs").read_text(encoding="utf-8")
    assert "spawn_process_no_inherit(&layout.daemon_path(), data.root())" in installer
    driver_supervisor = (
        ROOT / "native/windows/crates/adh-daemon/src/driver_supervisor.rs"
    ).read_text(encoding="utf-8")
    assert ".current_dir(self.data_root.root())" in driver_supervisor
    native_installer = ROOT / "native/windows/crates/adh-cli/src/installer.rs"
    assert native_installer.is_file()
    native_installer_text = native_installer.read_text(encoding="utf-8")
    assert 'const CHANNEL: &str = "windows_installer"' in native_installer_text
    assert "retry_io(|| fs::remove_dir_all(path), true, 1_200)" in native_installer_text
    assert "let helper_cleanup = schedule_delete_on_reboot(&current);" in native_installer_text
    assert package.count("& $Npm.Source pack") == 1
    toolchain = json.loads((ROOT / "packaging/node-toolchain.json").read_text(encoding="utf-8"))
    assert toolchain == {"node_major": 24, "npm_major": 11}


def test_private_release_gate_reuses_remote_lifecycle_without_printing_token() -> None:
    private_gate = (ROOT / "scripts/e2e/windows-private-release-gate.ps1").read_text(encoding="utf-8")
    remote_gate = (ROOT / "scripts/e2e/windows-remote-installer-gate.ps1").read_text(encoding="utf-8")
    package_gate = (ROOT / "scripts/e2e/windows-package-gate.ps1").read_text(encoding="utf-8")
    runbook = (ROOT / "docs/reference/windows-stage7-release.md").read_text(encoding="utf-8")

    assert '"ADH_GITHUB_TOKEN"' in private_gate
    assert 'Read-Host "GitHub fine-grained token' in private_gate
    assert "-AsSecureString" in private_gate
    assert 'Accept = "application/octet-stream"' in private_gate
    assert '"X-GitHub-Api-Version" = "2022-11-28"' in private_gate
    assert 'Join-Path $PSScriptRoot "windows-remote-installer-gate.ps1"' in private_gate
    assert "BootstrapGitHubToken = $Token" in private_gate
    assert 'BootstrapAssetName = "install.ps1"' in private_gate
    assert "install bootstrap checksum mismatch" in private_gate
    assert "Authorization = $ApiHeaders.Authorization" not in private_gate
    assert "\n        token = $token" not in private_gate.lower()
    assert "[hashtable]$InstallerRequestHeaders" in remote_gate
    assert "authenticated_download = [bool]($InstallerRequestHeaders -or $BootstrapAuthenticated)" in remote_gate
    assert '& $RemoteGate -ValidateOnly | Out-Null' in private_gate
    assert 'CurrentBuildNumber' in remote_gate
    assert 'detected build=$WindowsBuild' in remote_gate
    assert 'Get-Command python.exe -All' in remote_gate
    assert '*\\Microsoft\\WindowsApps\\python*.exe' in remote_gate
    assert '$S1SmokeOutput = (& $SmokeScript -AdhPath $Adh run --tier S1 --platform windows | Out-String)' in remote_gate
    assert 'Write-Host $S1SmokeOutput' in remote_gate
    assert "$UninstallWaitAttempts = 700" in remote_gate
    assert "related_processes=$RelatedProcesses" in remote_gate
    assert 'Get-Command python.exe -All' in package_gate
    assert '*\\Microsoft\\WindowsApps\\python*.exe' in package_gate
    assert "[DateTime]::" not in remote_gate
    assert "[DateTime]::" not in package_gate
    assert "$UninstallWaitAttempts = 700" in package_gate
    assert "Contents permission" in runbook
    assert "ADH GitHub: xuyw1997/agent-desktop-harness" in runbook
    assert "adh-vmware-bridge private-release-gate" in runbook


def test_payload_manifest_rejects_mixed_signing_state(stage7_root: Path) -> None:
    payload = _payload(stage7_root / "payload")
    identities = json.loads((payload / "payload-manifest.json").read_text(encoding="utf-8"))["pe_identities"]
    identities[windows_release.BINARIES[0]] = {
        "file_version": "0.1.0.0",
        "product_version": "0.1.0.0",
        "architecture": "x86_64",
        "signing_status": "signed",
        "publisher": "CN=ADH Test",
        "certificate_thumbprint": "00",
        "timestamped": True,
    }
    with pytest.raises(ValueError, match="consistent signed or unsigned"):
        generate_payload_manifest(payload, identities)


def test_layered_release_documents_match_schemas(stage7_root: Path) -> None:
    payload = _payload(stage7_root / "payload")
    payload_manifest = json.loads((payload / "payload-manifest.json").read_text(encoding="utf-8"))
    sample_identity = next(iter(payload_manifest["pe_identities"].values()))
    payload_manifest["pe_identities"] = {name: sample_identity for name in RELEASE_BINARIES}
    metadata = json.loads((payload / "release-metadata.json").read_text(encoding="utf-8"))
    metadata["binaries"] = list(RELEASE_BINARIES)
    metadata_schema = json.loads(
        (ROOT / "packaging/schemas/windows-payload-metadata.schema.json").read_text(encoding="utf-8")
    )
    jsonschema.Draft202012Validator(metadata_schema).validate(metadata)
    payload_schema = json.loads(
        (ROOT / "packaging/schemas/windows-payload-manifest.schema.json").read_text(encoding="utf-8")
    )
    jsonschema.Draft202012Validator(payload_schema).validate(payload_manifest)
