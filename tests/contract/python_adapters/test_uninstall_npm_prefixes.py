from pathlib import Path
import json
import os
import subprocess

import pytest


HELPER = Path(__file__).resolve().parents[3] / 'scripts/windows/uninstall-npm-prefixes.ps1'
pytestmark = pytest.mark.skipif(os.name != 'nt', reason='Windows uninstaller')


def discover(tmp_path, appdata):
    script = tmp_path / 'discover.ps1'
    script.write_text(
        "param([string]$AppDataRoot)\n$ErrorActionPreference = 'Stop'\n"
        + ". '" + str(HELPER).replace("'", "''") + "'\n"
        + "ConvertTo-Json -Compress -InputObject @(Get-AccioNpmPrefixes -AppDataRoot $AppDataRoot)\n",
        encoding='utf-8',
    )
    return subprocess.run(
        ['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
         str(script), '-AppDataRoot', str(appdata)],
        capture_output=True, text=True, timeout=30,
    )


def test_absent_accio_is_empty_and_creates_nothing(tmp_path):
    appdata = tmp_path / 'AppData'
    result = discover(tmp_path, appdata)
    assert result.returncode == 0, result.stderr
    assert json.loads(result.stdout) == []
    assert not appdata.exists()


def test_discovers_all_runtime_generations_without_touching_other_packages(tmp_path):
    appdata = tmp_path / 'AppData with spaces'
    expected = []
    for generation in ['old-generation', 'current-generation']:
        prefix = appdata / 'Accio/pre-install' / generation / 'node'
        package = prefix / 'node_modules/@xuyuanwu/adh/package.json'
        package.parent.mkdir(parents=True)
        package.write_text('{"version":"0.1.5"}')
        other = prefix / 'node_modules/another-package/keep.txt'
        other.parent.mkdir(parents=True)
        other.write_text('keep')
        expected.append(prefix)
    unrelated = appdata / 'OtherApp/pre-install/generation/node'
    unrelated.mkdir(parents=True)
    (appdata / 'Accio/pre-install/not-a-node-runtime').mkdir()
    before = {p: p.read_bytes() for p in appdata.rglob('*') if p.is_file()}
    result = discover(tmp_path, appdata)
    assert result.returncode == 0, result.stderr
    assert {Path(p) for p in json.loads(result.stdout)} == set(expected)
    assert {p: p.read_bytes() for p in appdata.rglob('*') if p.is_file()} == before


def test_refuses_junction_to_an_unrelated_directory(tmp_path):
    appdata = tmp_path / 'AppData'
    runtime = appdata / 'Accio/pre-install/generation'
    runtime.mkdir(parents=True)
    outside = tmp_path / 'unrelated'
    outside.mkdir()
    marker = outside / 'keep.txt'
    marker.write_text('preserve')
    script = tmp_path / 'junction.ps1'
    script.write_text(
        "param([string]$Link, [string]$Target)\n"
        "New-Item -ItemType Junction -Path $Link -Target $Target -ErrorAction Stop | Out-Null\n",
        encoding='utf-8',
    )
    subprocess.run(['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass',
                    '-File', str(script), '-Link', str(runtime / 'node'),
                    '-Target', str(outside)], check=True, capture_output=True)
    result = discover(tmp_path, appdata)
    assert result.returncode != 0
    assert 'Refusing linked Accio npm prefix' in result.stderr
    assert marker.read_text() == 'preserve'
