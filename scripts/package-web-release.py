#!/usr/bin/env python3
"""Package built web assets into bevy-app-web.zip and bevy-app-web.manifest.json."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import subprocess
import sys
import zipfile
from pathlib import Path

ARCHIVE_NAME = "bevy-app-web.zip"
MANIFEST_NAME = "bevy-app-web.manifest.json"
DISPLAY_SYNC_CONTRACT_COMMIT = "5437a7f064d842889c07ed3924b632a9e1c7bd8f"
EXPECTED_FAVICON_SVG_SHA256 = (
    "d96c09a730f75c3f9c55a04fca4e98d4a4e608576c6e8ed7c913cfb61bf93f8d"
)
EXPECTED_OGP_JPG_SHA256 = (
    "19af56f289ddba41b5f3693a367a5f7b9a7ed50ffccf587c638c5385314a1946"
)
FORBIDDEN_ARCHIVE_NAMES = {"app-config.json"}
FORBIDDEN_ARCHIVE_SUFFIXES = (".gz", ".br", ".zst")
ZIP_FIXED_DATETIME = (1980, 1, 1, 0, 0, 0)


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def sha256_file(path: Path) -> str:
    return sha256_bytes(path.read_bytes())


def detect_git_commit(root_dir: Path) -> str:
    return (
        subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=root_dir)
        .decode("utf-8")
        .strip()
    )


def read_app_version(root_dir: Path) -> str:
    raw = (root_dir / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^version\s*=\s*"([^"]+)"', raw, flags=re.MULTILINE)
    return m.group(1) if m else "unknown"


def read_rust_version(root_dir: Path) -> str:
    raw = (root_dir / "rust-toolchain.toml").read_text(encoding="utf-8")
    m = re.search(r'^channel\s*=\s*"([^"]+)"', raw, flags=re.MULTILINE)
    return m.group(1) if m else "unknown"


def read_bevy_version(root_dir: Path) -> str:
    raw = (root_dir / "crates" / "bevy-app" / "Cargo.toml").read_text(encoding="utf-8")
    m = re.search(r'^bevy\s*=\s*\{[^}]*version\s*=\s*"([^"]+)"', raw, flags=re.MULTILINE)
    return m.group(1) if m else "unknown"


def read_wasm_bindgen_version(root_dir: Path) -> str:
    raw = (root_dir / "Cargo.lock").read_text(encoding="utf-8")
    m = re.search(
        r'\[\[package\]\]\s*\nname = "wasm-bindgen"\s*\nversion = "([^"]+)"',
        raw,
    )
    return m.group(1) if m else "unknown"


def detect_wasm_opt_version() -> str:
    try:
        out = subprocess.check_output(["wasm-opt", "--version"], stderr=subprocess.STDOUT)
        return out.decode("utf-8", errors="replace").strip()
    except (OSError, subprocess.CalledProcessError):
        return "not-run"


def collect_allowlist_files(root_dir: Path, web_dir: Path) -> list[tuple[str, Path]]:
    items = [
        ("LICENSE", root_dir / "LICENSE"),
        ("apple-touch-icon.png", web_dir / "apple-touch-icon.png"),
        ("dist/bevy-app.js", web_dir / "dist" / "bevy-app.js"),
        ("dist/bevy-app_bg.wasm", web_dir / "dist" / "bevy-app_bg.wasm"),
        ("favicon.ico", web_dir / "favicon.ico"),
        ("favicon.svg", web_dir / "favicon.svg"),
        ("index.html", web_dir / "index.html"),
        ("ogp.jpg", web_dir / "ogp.jpg"),
        ("style.css", web_dir / "style.css"),
    ]
    i18n_dir = web_dir / "i18n"
    for path in sorted(i18n_dir.glob("*.json")):
        if path.is_file():
            items.append((f"i18n/{path.name}", path))
    return sorted(items, key=lambda pair: pair[0])


def validate_archive_member_name(arcname: str) -> None:
    basename = arcname.rsplit("/", 1)[-1]
    if basename in FORBIDDEN_ARCHIVE_NAMES:
        raise ValueError(f"forbidden file in release archive: {arcname}")
    if arcname.endswith(FORBIDDEN_ARCHIVE_SUFFIXES):
        raise ValueError(f"forbidden precompressed file in release archive: {arcname}")


def build_package(
    root_dir: Path,
    web_dir: Path,
    out_dir: Path,
    source_commit: str,
    tag: str | None,
) -> tuple[Path, Path]:
    files = collect_allowlist_files(root_dir, web_dir)
    for arcname, src_path in files:
        validate_archive_member_name(arcname)
        if not src_path.is_file():
            raise FileNotFoundError(
                f"required release asset missing: {src_path} (run ./scripts/build-web.sh first)"
            )
        if src_path.stat().st_size == 0:
            raise ValueError(f"required release asset is empty: {src_path}")

    out_dir.mkdir(parents=True, exist_ok=True)
    archive_path = out_dir / ARCHIVE_NAME
    manifest_path = out_dir / MANIFEST_NAME

    asset_records: list[dict[str, object]] = []
    with zipfile.ZipFile(
        archive_path,
        mode="w",
        compression=zipfile.ZIP_DEFLATED,
        compresslevel=9,
    ) as zf:
        for arcname, src_path in files:
            data = src_path.read_bytes()
            info = zipfile.ZipInfo(filename=arcname, date_time=ZIP_FIXED_DATETIME)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.create_system = 3
            info.external_attr = 0o644 << 16
            zf.writestr(info, data)
            asset_records.append(
                {
                    "path": arcname,
                    "bytes": len(data),
                    "sha256": sha256_bytes(data),
                }
            )

    archive_bytes = archive_path.read_bytes()
    manifest = {
        "manifest_schema": "mcremote.bevy.app-manifest",
        "manifest_version": 1,
        "archive": {
            "file": ARCHIVE_NAME,
            "format": "zip",
            "format_version": 1,
            "bytes": len(archive_bytes),
            "sha256": sha256_bytes(archive_bytes),
        },
        "source": {
            "repository": "https://github.com/Naohiro2g/mc-remote-bevy-app",
            "version": read_app_version(root_dir),
            "commit": source_commit,
            "tag": tag,
            "corresponding_source_url": f"https://github.com/Naohiro2g/mc-remote-bevy-app/tree/{source_commit}",
        },
        "build": {
            "recipe": (
                "./scripts/build-web.sh --profile wasm-release --require-wasm-opt "
                f"&& python3 scripts/package-web-release.py --out-dir release-dist --source-commit {source_commit} --verify"
            ),
            "toolchain": {
                "rust": read_rust_version(root_dir),
                "bevy": read_bevy_version(root_dir),
                "wasm_bindgen": read_wasm_bindgen_version(root_dir),
                "wasm_opt": detect_wasm_opt_version(),
            },
            "input_identity": {
                "source_commit": source_commit,
                "cargo_toml_sha256": sha256_file(root_dir / "Cargo.toml"),
                "cargo_lock_sha256": sha256_file(root_dir / "Cargo.lock"),
                "rust_toolchain_sha256": sha256_file(root_dir / "rust-toolchain.toml"),
            },
        },
        "protocols": {
            "display_sync_contract": {
                "repository": "https://github.com/Naohiro2g/mc-remote-unity-sandbox",
                "path": "docs/unity-sandbox-display-sync_ja.md",
                "commit": DISPLAY_SYNC_CONTRACT_COMMIT,
            }
        },
        "assets": asset_records,
        "license_expression": "MIT",
    }

    manifest_path.write_text(
        json.dumps(manifest, indent=2, ensure_ascii=False) + "\n",
        encoding="utf-8",
    )
    return archive_path, manifest_path


def verify_package(out_dir: Path) -> None:
    archive_path = out_dir / ARCHIVE_NAME
    manifest_path = out_dir / MANIFEST_NAME
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))

    archive_bytes = archive_path.read_bytes()
    actual_sha = sha256_bytes(archive_bytes)
    expected_archive = manifest["archive"]
    if len(archive_bytes) != expected_archive["bytes"] or actual_sha != expected_archive["sha256"]:
        raise ValueError("archive size or sha256 does not match manifest")

    source_version = manifest.get("source", {}).get("version")
    if not isinstance(source_version, str) or not source_version.strip():
        raise ValueError("manifest source.version is missing or empty")

    expected_assets = {entry["path"]: entry for entry in manifest["assets"]}
    required_i18n = {"i18n/index.json", "i18n/ja.json", "i18n/en.json"}
    missing_i18n = sorted(required_i18n - set(expected_assets.keys()))
    if missing_i18n:
        raise ValueError(f"missing required i18n assets in archive: {missing_i18n}")
    required_favicons = {"favicon.svg", "favicon.ico", "apple-touch-icon.png", "ogp.jpg"}
    missing_favicons = sorted(required_favicons - set(expected_assets.keys()))
    if missing_favicons:
        raise ValueError(f"missing required favicon/ogp assets in archive: {missing_favicons}")
    with zipfile.ZipFile(archive_path, mode="r") as zf:
        names = zf.namelist()
        if sorted(names) != sorted(expected_assets.keys()):
            raise ValueError(f"zip entries mismatch: {names} != {sorted(expected_assets.keys())}")
        for name in names:
            validate_archive_member_name(name)
            payload = zf.read(name)
            expected = expected_assets[name]
            if len(payload) != expected["bytes"] or sha256_bytes(payload) != expected["sha256"]:
                raise ValueError(f"asset mismatch inside zip: {name}")
            if name == "favicon.svg" and sha256_bytes(payload) != EXPECTED_FAVICON_SVG_SHA256:
                raise ValueError(
                    f"favicon.svg sha256 mismatch: {sha256_bytes(payload)} != {EXPECTED_FAVICON_SVG_SHA256}"
                )
            if name == "ogp.jpg" and sha256_bytes(payload) != EXPECTED_OGP_JPG_SHA256:
                raise ValueError(
                    f"ogp.jpg sha256 mismatch: {sha256_bytes(payload)} != {EXPECTED_OGP_JPG_SHA256}"
                )


def main() -> int:
    root_dir = Path(__file__).resolve().parent.parent
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out-dir", default="release-dist", help="output directory")
    parser.add_argument("--web-dir", default="web", help="web root directory")
    parser.add_argument("--source-commit", default=None, help="git commit SHA")
    parser.add_argument("--tag", default=None, help="release tag name")
    parser.add_argument(
        "--verify",
        action="store_true",
        help="verify archive contents and digests against manifest",
    )
    args = parser.parse_args()

    out_dir = (root_dir / args.out_dir).resolve()
    web_dir = (root_dir / args.web_dir).resolve()
    source_commit = args.source_commit or detect_git_commit(root_dir)

    archive_path, manifest_path = build_package(root_dir, web_dir, out_dir, source_commit, args.tag)
    if args.verify:
        verify_package(out_dir)

    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    print(
        f"Packaged {archive_path} ({manifest['archive']['bytes']} bytes, sha256={manifest['archive']['sha256']})"
    )
    print(
        f"Manifest {manifest_path} ({manifest_path.stat().st_size} bytes, sha256={sha256_file(manifest_path)})"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
