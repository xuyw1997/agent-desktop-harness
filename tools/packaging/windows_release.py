from __future__ import annotations

import argparse
import hashlib
import json
import os
import struct
import tempfile
import time
import tomllib
import zipfile
import zlib
from pathlib import Path
from typing import Any, Iterable

from tools.packaging.runtime_manifest import build_manifest, canonical_json

ROOT = Path(__file__).resolve().parents[2]
BINARIES = (
    "adh.exe",
    "adhd.exe",
    "adh-windows-driver.exe",
    "adh-python-worker.exe",
)
PYTHON_EXECUTABLE = "python-runtime/python.exe"
PAYLOAD_MANIFEST = "payload-manifest.json"
SBOM = "sbom.spdx.json"
SKILL_REQUIRED_FILES = (
    "skills/adh/SKILL.md",
    "skills/adh/references/basic-workflows.md",
    "skills/adh/references/api.md",
    "skills/adh/references/action-path-diagnostics.md",
    "skills/adh/references/platform-diagnostics.md",
    "skills/adh/references/robot-library-api.md",
    "skills/adh/references/rpa-authoring.md",
    "skills/adh/subskills/screenshot-text-extraction/SKILL.md",
    "skills/adh/subskills/screenshot-text-extraction/agents/openai.yaml",
)
SMOKE_REQUIRED_FILES = (
    "tests/smoke/cases.yaml",
    "tests/smoke/fixtures.json",
    "tests/smoke/cleanups.json",
)
INSTALLER_BUNDLE_MAGIC = b"ADHBNDL2"
INSTALLER_FOOTER_MAGIC = b"ADHINST1"
INSTALLER_FOOTER_SIZE = 56
INSTALLER_BUNDLE_SCHEMA_VERSION = 2
INSTALLER_BUNDLE_COMPRESSION = "deflate"
WINGET_PACKAGE_IDENTIFIER = "ADHProject.ADH"


def read_json(path: Path) -> dict[str, Any]:
    value = json.loads(path.read_text(encoding="utf-8-sig"))
    if not isinstance(value, dict):
        raise ValueError(f"{path} must contain a JSON object")
    return value


def write_json(path: Path, value: Any) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(
        json.dumps(value, ensure_ascii=False, indent=2, sort_keys=True) + "\n",
        encoding="utf-8",
        newline="\n",
    )


def sha256_file(path: Path) -> str:
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b""):
            digest.update(chunk)
    return digest.hexdigest()


def relative_files(root: Path, *, exclude: Iterable[str] = ()) -> list[Path]:
    excluded = {value.replace("\\", "/") for value in exclude}
    files = []
    for path in root.rglob("*"):
        if not path.is_file():
            continue
        relative = path.relative_to(root).as_posix()
        if relative not in excluded:
            files.append(path)
    return sorted(files, key=lambda path: path.relative_to(root).as_posix())


def file_records(root: Path, *, exclude: Iterable[str] = ()) -> list[dict[str, Any]]:
    return [
        {
            "path": path.relative_to(root).as_posix(),
            "size": path.stat().st_size,
            "sha256": sha256_file(path),
        }
        for path in relative_files(root, exclude=exclude)
    ]


def project_version() -> str:
    with (ROOT / "pyproject.toml").open("rb") as stream:
        return str(tomllib.load(stream)["project"]["version"])


def release_metadata(source_revision: str, source_date_epoch: int) -> dict[str, Any]:
    runtime = build_manifest()
    baseline = read_json(ROOT / "packaging/windows-baseline.json")
    return {
        "schema_version": 1,
        "adh_version": project_version(),
        "runtime_id": runtime["runtime_id"],
        "source_revision": source_revision,
        "source_date_epoch": source_date_epoch,
        "platform": "windows",
        "architecture": "x86_64",
        "rust_target": baseline["rust_target"],
        "minimum_version": baseline["minimum_version"],
        "minimum_windows_build": baseline["minimum_windows_build"],
        "crt_linkage": baseline["crt_linkage"],
        "native_dependencies": baseline["native_dependencies"],
        "windows_arm64": {
            "status": baseline["arm64"]["readiness"],
            "reason": baseline["arm64"]["reason"],
        },
        "canonical_payload": True,
        "authenticode": {
            "required": False,
            "status": "held",
            "reason": "certificate_not_available_for_windows_packaging_alpha",
        },
        "binaries": list(BINARIES),
    }


def generate_sbom(payload_root: Path) -> dict[str, Any]:
    runtime = build_manifest()
    lock = read_json(ROOT / "packaging/python-base-requirements.lock")
    files = file_records(payload_root, exclude=(PAYLOAD_MANIFEST, SBOM))
    packages = [
        {
            "SPDXID": f"SPDXRef-Package-{item['name'].replace('_', '-')}",
            "name": item["name"],
            "versionInfo": item["version"],
            "downloadLocation": "NOASSERTION",
            "filesAnalyzed": False,
            "checksums": [
                {"algorithm": "SHA256", "checksumValue": value}
                for value in item["sha256"]
            ],
        }
        for item in lock["packages"]
    ]
    return {
        "spdxVersion": "SPDX-2.3",
        "dataLicense": "CC0-1.0",
        "SPDXID": "SPDXRef-DOCUMENT",
        "name": f"ADH {project_version()} Windows x64 canonical payload",
        "documentNamespace": f"https://adh.dev/spdx/{runtime['runtime_id']}",
        "creationInfo": {"creators": ["Tool: ADH windows_release.py"]},
        "packages": packages,
        "files": [
            {
                "SPDXID": "SPDXRef-File-" + record["sha256"],
                "fileName": record["path"],
                "checksums": [
                    {"algorithm": "SHA256", "checksumValue": record["sha256"]}
                ],
            }
            for record in files
        ],
    }


def generate_payload_manifest(
    payload_root: Path, pe_identities: dict[str, Any]
) -> dict[str, Any]:
    runtime = build_manifest()
    if set(pe_identities) != set(BINARIES):
        raise ValueError("PE identities must cover exactly the four ADH executables")
    signing_statuses = {identity.get("signing_status") for identity in pe_identities.values()}
    if len(signing_statuses) != 1 or signing_statuses.pop() not in {"signed", "unsigned"}:
        raise ValueError("PE identities must use one consistent signed or unsigned status")
    signing_status = next(iter(pe_identities.values()))["signing_status"]
    if signing_status == "signed":
        publishers = {identity.get("publisher") for identity in pe_identities.values()}
        if None in publishers or len(publishers) != 1:
            raise ValueError("signed PE identities must use one publisher")
        if any(
            not identity.get("certificate_thumbprint") or identity.get("timestamped") is not True
            for identity in pe_identities.values()
        ):
            raise ValueError("signed PE identities require certificate thumbprints and timestamps")
    elif any(
        identity.get("publisher") is not None
        or identity.get("certificate_thumbprint") is not None
        or identity.get("timestamped") is not False
        for identity in pe_identities.values()
    ):
        raise ValueError("unsigned PE identities cannot claim a publisher, certificate, or timestamp")
    return {
        "schema_version": 1,
        "adh_version": project_version(),
        "runtime_id": runtime["runtime_id"],
        "runtime_upstream_sha256": runtime["upstream_sha256"],
        "base_packages_lock_sha256": runtime["base_packages_lock_sha256"],
        "platform": "windows",
        "architecture": "x86_64",
        "code_signing": {"required": False, "status": signing_status},
        "pe_identities": pe_identities,
        "files": file_records(payload_root, exclude=(PAYLOAD_MANIFEST,)),
    }


def pe_machine(path: Path) -> int:
    with path.open("rb") as stream:
        if stream.read(2) != b"MZ":
            raise ValueError(f"{path} is not a PE image")
        stream.seek(0x3C)
        pe_offset = struct.unpack("<I", stream.read(4))[0]
        stream.seek(pe_offset)
        if stream.read(4) != b"PE\0\0":
            raise ValueError(f"{path} has an invalid PE signature")
        return struct.unpack("<H", stream.read(2))[0]


def _records_by_path(records: object) -> dict[str, dict[str, Any]]:
    if not isinstance(records, list):
        raise ValueError("manifest files must be an array")
    result: dict[str, dict[str, Any]] = {}
    for record in records:
        if not isinstance(record, dict) or not isinstance(record.get("path"), str):
            raise ValueError("manifest file record is invalid")
        path = str(record["path"])
        if path in result or "\\" in path or path.startswith("/") or ".." in Path(path).parts:
            raise ValueError(f"unsafe or duplicate manifest path: {path}")
        result[path] = record
    return result


def verify_payload(payload_root: Path) -> dict[str, Any]:
    payload_root = payload_root.resolve()
    manifest_path = payload_root / PAYLOAD_MANIFEST
    manifest = read_json(manifest_path)
    missing_skill_files = [path for path in SKILL_REQUIRED_FILES if not (payload_root / path).is_file()]
    if missing_skill_files:
        raise ValueError(f"required ADH agent skill files are missing: {missing_skill_files}")
    missing_smoke_files = [path for path in SMOKE_REQUIRED_FILES if not (payload_root / path).is_file()]
    if missing_smoke_files:
        raise ValueError(f"required ADH smoke files are missing: {missing_smoke_files}")
    expected_runtime = build_manifest()
    root_runtime = read_json(payload_root / "runtime-manifest.json")
    embedded_runtime = read_json(payload_root / "python-runtime/runtime-manifest.json")
    if canonical_json(root_runtime) != canonical_json(expected_runtime):
        raise ValueError("root runtime manifest does not match the locked runtime identity")
    if canonical_json(embedded_runtime) != canonical_json(expected_runtime):
        raise ValueError("embedded runtime manifest does not match the locked runtime identity")
    if manifest.get("runtime_id") != expected_runtime["runtime_id"]:
        raise ValueError("payload runtime identity mismatch")
    actual = _records_by_path(file_records(payload_root, exclude=(PAYLOAD_MANIFEST,)))
    declared = _records_by_path(manifest.get("files"))
    if actual != declared:
        missing = sorted(set(actual) - set(declared))
        extra = sorted(set(declared) - set(actual))
        changed = sorted(
            path for path in set(actual) & set(declared) if actual[path] != declared[path]
        )
        raise ValueError(
            f"payload manifest mismatch: missing={missing}, extra={extra}, changed={changed}"
        )
    for name in BINARIES:
        if pe_machine(payload_root / name) != 0x8664:
            raise ValueError(f"{name} is not an x64 PE image")
    if pe_machine(payload_root / PYTHON_EXECUTABLE) != 0x8664:
        raise ValueError("embedded python.exe is not x64")
    forbidden = [path for path in relative_files(payload_root) if path.suffix.casefold() == ".pdb"]
    if forbidden:
        raise ValueError(f"private symbols leaked into payload: {forbidden}")
    if any(
        part.casefold() == "arm64"
        for path in payload_root.rglob("*")
        for part in path.relative_to(payload_root).parts
    ):
        raise ValueError("Windows alpha payload must not contain an ARM64 placeholder")
    sbom = read_json(payload_root / SBOM)
    sbom_paths = {
        item["fileName"] for item in sbom.get("files", []) if isinstance(item, dict)
    }
    expected_sbom_paths = {
        path.relative_to(payload_root).as_posix()
        for path in relative_files(payload_root, exclude=(PAYLOAD_MANIFEST, SBOM))
    }
    if sbom_paths != expected_sbom_paths:
        raise ValueError("SBOM does not cover the complete non-recursive payload")
    metadata = read_json(payload_root / "release-metadata.json")
    if metadata.get("windows_arm64") != {
        "status": "unavailable",
        "reason": "not_in_windows_alpha",
    }:
        raise ValueError("release metadata must mark Windows ARM64 unavailable")
    return {
        "ok": True,
        "payload_root": str(payload_root),
        "file_count": len(actual),
        "adh_version": manifest["adh_version"],
        "runtime_id": manifest["runtime_id"],
    }


def compare_payload_copy(payload_root: Path, copy_root: Path) -> dict[str, Any]:
    source = _records_by_path(read_json(payload_root / PAYLOAD_MANIFEST)["files"])
    copied = _records_by_path(file_records(copy_root, exclude=(PAYLOAD_MANIFEST,)))
    copied_manifest = read_json(copy_root / PAYLOAD_MANIFEST)
    if copied_manifest != read_json(payload_root / PAYLOAD_MANIFEST) or source != copied:
        raise ValueError("channel payload is not a byte-for-byte copy of the canonical payload")
    return {"ok": True, "file_count": len(copied), "copy_root": str(copy_root)}


def write_checksum(path: Path, output: Path) -> None:
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(f"{sha256_file(path)}  {path.name}\n", encoding="utf-8", newline="\n")


def write_checksums(paths: Iterable[Path], output: Path) -> None:
    records = sorted(
        ((path.name, sha256_file(path)) for path in paths), key=lambda item: item[0].casefold()
    )
    if not records:
        raise ValueError("at least one release file is required for checksums")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(
        "".join(f"{digest}  {name}\n" for name, digest in records),
        encoding="utf-8",
        newline="\n",
    )


def write_embedded_installer(payload_root: Path, stub: Path, output: Path) -> dict[str, Any]:
    verify_payload(payload_root)
    if pe_machine(stub) != 0x8664:
        raise ValueError("installer stub is not an x64 PE image")
    output.parent.mkdir(parents=True, exist_ok=True)
    files = file_records(payload_root)
    paths = relative_files(payload_root)
    with tempfile.TemporaryFile() as compressed_payload:
        for record, path in zip(files, paths, strict=True):
            start = compressed_payload.tell()
            compressor = zlib.compressobj(level=9, wbits=-zlib.MAX_WBITS)
            with path.open("rb") as source:
                for chunk in iter(lambda: source.read(1024 * 1024), b""):
                    compressed_payload.write(compressor.compress(chunk))
            compressed_payload.write(compressor.flush())
            record["compressed_size"] = compressed_payload.tell() - start

        metadata = canonical_json(
            {
                "schema_version": INSTALLER_BUNDLE_SCHEMA_VERSION,
                "adh_version": project_version(),
                "compression": INSTALLER_BUNDLE_COMPRESSION,
                "files": files,
            }
        )
        digest = hashlib.sha256()
        with output.open("wb") as stream:
            stub_bytes = stub.read_bytes()
            stream.write(stub_bytes)
            bundle_offset = stream.tell()

            def write_bundle(value: bytes) -> None:
                stream.write(value)
                digest.update(value)

            write_bundle(INSTALLER_BUNDLE_MAGIC)
            write_bundle(struct.pack("<Q", len(metadata)))
            write_bundle(metadata)
            compressed_payload.seek(0)
            for chunk in iter(lambda: compressed_payload.read(1024 * 1024), b""):
                write_bundle(chunk)
            bundle_length = stream.tell() - bundle_offset
            stream.write(INSTALLER_FOOTER_MAGIC)
            stream.write(struct.pack("<Q", bundle_offset))
            stream.write(struct.pack("<Q", bundle_length))
            stream.write(digest.digest())
    result = inspect_embedded_installer(output)
    if result["stub_size"] != len(stub_bytes):
        raise ValueError("installer stub boundary mismatch")
    return result


def inspect_embedded_installer(path: Path) -> dict[str, Any]:
    size = path.stat().st_size
    if size < INSTALLER_FOOTER_SIZE:
        raise ValueError("installer footer is missing")
    with path.open("rb") as stream:
        stream.seek(-INSTALLER_FOOTER_SIZE, os.SEEK_END)
        footer = stream.read(INSTALLER_FOOTER_SIZE)
        if footer[:8] != INSTALLER_FOOTER_MAGIC:
            raise ValueError("installer footer magic is invalid")
        offset, length = struct.unpack("<QQ", footer[8:24])
        expected_digest = footer[24:56]
        if offset <= 0 or length < 16 or offset + length + INSTALLER_FOOTER_SIZE != size:
            raise ValueError("installer bundle bounds are invalid")
        stream.seek(offset)
        bundle = stream.read(length)
    if hashlib.sha256(bundle).digest() != expected_digest:
        raise ValueError("installer bundle checksum is invalid")
    if bundle[:8] != INSTALLER_BUNDLE_MAGIC:
        raise ValueError("installer bundle magic is invalid")
    metadata_length = struct.unpack("<Q", bundle[8:16])[0]
    metadata_end = 16 + metadata_length
    if metadata_length <= 0 or metadata_end > len(bundle):
        raise ValueError("installer metadata bounds are invalid")
    metadata = json.loads(bundle[16:metadata_end])
    records = _records_by_path(metadata.get("files"))
    if metadata.get("schema_version") != INSTALLER_BUNDLE_SCHEMA_VERSION:
        raise ValueError("unsupported installer payload schema")
    if metadata.get("compression") != INSTALLER_BUNDLE_COMPRESSION:
        raise ValueError("unsupported installer payload compression")
    uncompressed_bytes = 0
    compressed_bytes = 0
    for record in records.values():
        size = record.get("size")
        compressed_size = record.get("compressed_size")
        digest = record.get("sha256")
        if isinstance(size, bool) or not isinstance(size, int) or size < 0:
            raise ValueError("installer payload file size is invalid")
        if (
            isinstance(compressed_size, bool)
            or not isinstance(compressed_size, int)
            or compressed_size <= 0
        ):
            raise ValueError("installer payload compressed file size is invalid")
        if (
            not isinstance(digest, str)
            or len(digest) != 64
            or any(value not in "0123456789abcdef" for value in digest)
        ):
            raise ValueError("installer payload file checksum is invalid")
        uncompressed_bytes += size
        compressed_bytes += compressed_size
    if metadata_end + compressed_bytes != len(bundle):
        raise ValueError("installer bundle data length does not match metadata")
    return {
        "ok": True,
        "path": str(path),
        "adh_version": metadata.get("adh_version"),
        "file_count": len(records),
        "stub_size": offset,
        "bundle_size": length,
        "compression": INSTALLER_BUNDLE_COMPRESSION,
        "uncompressed_payload_size": uncompressed_bytes,
        "compressed_payload_size": compressed_bytes,
        "sha256": sha256_file(path),
    }


def write_winget_manifests(
    installer: Path,
    output_root: Path,
    repository: str = "xuyw1997/agent-desktop-harness",
    tag: str | None = None,
) -> dict[str, Any]:
    version = project_version()
    tag = tag or f"v{version}"
    target = output_root / "a" / "ADHProject" / "ADH" / version
    target.mkdir(parents=True, exist_ok=True)
    installer_url = f"https://github.com/{repository}/releases/download/{tag}/{installer.name}"
    installer_sha256 = sha256_file(installer).upper()
    version_manifest = f"""# yaml-language-server: $schema=https://aka.ms/winget-manifest.version.1.10.0.schema.json
# Created by ADH release tooling
PackageIdentifier: {WINGET_PACKAGE_IDENTIFIER}
PackageVersion: {version}
DefaultLocale: en-US
ManifestType: version
ManifestVersion: 1.10.0
"""
    installer_manifest = f"""# yaml-language-server: $schema=https://aka.ms/winget-manifest.installer.1.10.0.schema.json
# Created by ADH release tooling
PackageIdentifier: {WINGET_PACKAGE_IDENTIFIER}
PackageVersion: {version}
MinimumOSVersion: 10.0.26100.0
InstallerType: exe
Scope: user
UpgradeBehavior: install
Commands:
  - adh
Installers:
  - Architecture: x64
    InstallerUrl: {installer_url}
    InstallerSha256: {installer_sha256}
    InstallerSwitches:
      Silent: install --silent
      SilentWithProgress: install --silent
    AppsAndFeaturesEntries:
      - DisplayName: Agent Desktop Harness
        Publisher: ADH Project
        DisplayVersion: {version}
ManifestType: installer
ManifestVersion: 1.10.0
"""
    locale_manifest = f"""# yaml-language-server: $schema=https://aka.ms/winget-manifest.defaultLocale.1.10.0.schema.json
# Created by ADH release tooling
PackageIdentifier: {WINGET_PACKAGE_IDENTIFIER}
PackageVersion: {version}
PackageLocale: en-US
Publisher: ADH Project
PublisherUrl: https://github.com/{repository}
PublisherSupportUrl: https://github.com/{repository}/issues
PackageName: Agent Desktop Harness
PackageUrl: https://github.com/{repository}
License: Apache-2.0
ShortDescription: Trusted Python computer-use harness for Windows desktop agents.
Tags:
  - agent
  - automation
  - computer-use
  - desktop
  - mcp
  - rpa
ManifestType: defaultLocale
ManifestVersion: 1.10.0
"""
    outputs = {
        target / f"{WINGET_PACKAGE_IDENTIFIER}.yaml": version_manifest,
        target / f"{WINGET_PACKAGE_IDENTIFIER}.installer.yaml": installer_manifest,
        target / f"{WINGET_PACKAGE_IDENTIFIER}.locale.en-US.yaml": locale_manifest,
    }
    for path, value in outputs.items():
        path.write_text(value, encoding="utf-8", newline="\n")
    return {
        "ok": True,
        "package_identifier": WINGET_PACKAGE_IDENTIFIER,
        "version": version,
        "installer_url": installer_url,
        "installer_sha256": installer_sha256,
        "manifest_root": str(target),
    }


def write_deterministic_zip(payload_root: Path, output: Path, prefix: str) -> None:
    metadata = read_json(payload_root / "release-metadata.json")
    epoch = max(int(metadata["source_date_epoch"]), 315532800)
    date_time = time.gmtime(epoch)[:6]
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(
        output, "w", compression=zipfile.ZIP_DEFLATED, compresslevel=9
    ) as archive:
        for path in relative_files(payload_root):
            relative = path.relative_to(payload_root).as_posix()
            info = zipfile.ZipInfo(f"{prefix}/{relative}", date_time=date_time)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16
            archive.writestr(info, path.read_bytes(), compresslevel=9)


def main() -> int:
    parser = argparse.ArgumentParser()
    sub = parser.add_subparsers(dest="command", required=True)
    metadata = sub.add_parser("metadata")
    metadata.add_argument("--output", type=Path, required=True)
    metadata.add_argument("--source-revision", required=True)
    metadata.add_argument("--source-date-epoch", type=int, required=True)
    finalize = sub.add_parser("finalize")
    finalize.add_argument("--payload-root", type=Path, required=True)
    finalize.add_argument("--pe-identities", type=Path, required=True)
    verify = sub.add_parser("verify")
    verify.add_argument("--payload-root", type=Path, required=True)
    compare = sub.add_parser("compare")
    compare.add_argument("--payload-root", type=Path, required=True)
    compare.add_argument("--copy-root", type=Path, required=True)
    checksum = sub.add_parser("checksum")
    checksum.add_argument("--file", type=Path, required=True)
    checksum.add_argument("--output", type=Path, required=True)
    checksums = sub.add_parser("checksums")
    checksums.add_argument("--file", type=Path, action="append", required=True)
    checksums.add_argument("--output", type=Path, required=True)
    zip_command = sub.add_parser("zip")
    zip_command.add_argument("--payload-root", type=Path, required=True)
    zip_command.add_argument("--output", type=Path, required=True)
    zip_command.add_argument("--prefix", required=True)
    installer = sub.add_parser("installer")
    installer.add_argument("--payload-root", type=Path, required=True)
    installer.add_argument("--stub", type=Path, required=True)
    installer.add_argument("--output", type=Path, required=True)
    inspect_installer = sub.add_parser("inspect-installer")
    inspect_installer.add_argument("--file", type=Path, required=True)
    winget = sub.add_parser("winget")
    winget.add_argument("--installer", type=Path, required=True)
    winget.add_argument("--output-root", type=Path, required=True)
    winget.add_argument("--repository", default="xuyw1997/agent-desktop-harness")
    winget.add_argument("--tag")
    args = parser.parse_args()
    if args.command == "metadata":
        write_json(args.output, release_metadata(args.source_revision, args.source_date_epoch))
    elif args.command == "finalize":
        write_json(args.payload_root / SBOM, generate_sbom(args.payload_root))
        identities = read_json(args.pe_identities)
        write_json(
            args.payload_root / PAYLOAD_MANIFEST,
            generate_payload_manifest(args.payload_root, identities),
        )
        print(json.dumps(verify_payload(args.payload_root), sort_keys=True))
    elif args.command == "verify":
        print(json.dumps(verify_payload(args.payload_root), sort_keys=True))
    elif args.command == "compare":
        print(json.dumps(compare_payload_copy(args.payload_root, args.copy_root), sort_keys=True))
    elif args.command == "checksum":
        write_checksum(args.file, args.output)
    elif args.command == "checksums":
        write_checksums(args.file, args.output)
    elif args.command == "zip":
        write_deterministic_zip(args.payload_root, args.output, args.prefix)
    elif args.command == "installer":
        print(json.dumps(write_embedded_installer(args.payload_root, args.stub, args.output), sort_keys=True))
    elif args.command == "inspect-installer":
        print(json.dumps(inspect_embedded_installer(args.file), sort_keys=True))
    elif args.command == "winget":
        print(
            json.dumps(
                write_winget_manifests(
                    args.installer,
                    args.output_root,
                    repository=args.repository,
                    tag=args.tag,
                ),
                sort_keys=True,
            )
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
