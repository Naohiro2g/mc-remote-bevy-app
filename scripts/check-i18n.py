#!/usr/bin/env python3
"""Validate web/i18n locale files against web/i18n/index.json."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

PLACEHOLDER_RE = re.compile(r"\{([A-Za-z0-9_]+)\}")


def extract_placeholders(value: str) -> set[str]:
    return set(PLACEHOLDER_RE.findall(value))


def main() -> int:
    root_dir = Path(__file__).resolve().parent.parent
    i18n_dir = root_dir / "web" / "i18n"
    index_path = i18n_dir / "index.json"

    if not index_path.is_file():
        print(f"Missing index.json: {index_path}", file=sys.stderr)
        return 1

    try:
        index_data = json.loads(index_path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as err:
        print(f"Invalid JSON in {index_path}: {err}", file=sys.stderr)
        return 1

    locales = index_data.get("locales")
    default_locale = index_data.get("defaultLocale")
    if not isinstance(locales, list) or not locales:
        print("index.json must define a non-empty 'locales' array.", file=sys.stderr)
        return 1

    listed_codes: list[str] = []
    for entry in locales:
        if not isinstance(entry, dict):
            print(f"Invalid locale entry in index.json: {entry!r}", file=sys.stderr)
            return 1
        code = entry.get("code")
        native_name = entry.get("nativeName")
        if not isinstance(code, str) or not code.strip():
            print(f"Invalid locale code in index.json: {entry!r}", file=sys.stderr)
            return 1
        if not isinstance(native_name, str) or not native_name.strip():
            print(f"Invalid nativeName for '{code}' in index.json", file=sys.stderr)
            return 1
        if code in listed_codes:
            print(f"Duplicate locale code in index.json: {code}", file=sys.stderr)
            return 1
        listed_codes.append(code)

    if default_locale not in listed_codes:
        print(
            f"defaultLocale {default_locale!r} is not present in index.json locales.",
            file=sys.stderr,
        )
        return 1

    disk_codes = sorted(
        p.stem for p in i18n_dir.glob("*.json") if p.name != "index.json"
    )
    if sorted(listed_codes) != disk_codes:
        print(
            f"Locale mismatch between index.json ({sorted(listed_codes)}) "
            f"and files on disk ({disk_codes}).",
            file=sys.stderr,
        )
        return 1

    reference_code = "en" if "en" in listed_codes else listed_codes[0]
    locale_maps: dict[str, dict[str, str]] = {}

    for code in listed_codes:
        path = i18n_dir / f"{code}.json"
        try:
            raw = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as err:
            print(f"Invalid JSON in {path}: {err}", file=sys.stderr)
            return 1
        if not isinstance(raw, dict):
            print(f"{path} must contain a JSON object.", file=sys.stderr)
            return 1

        cleaned: dict[str, str] = {}
        for k, v in raw.items():
            if not isinstance(k, str) or not k:
                print(f"{path} has invalid key: {k!r}", file=sys.stderr)
                return 1
            if not isinstance(v, str) or not v.strip():
                print(f"{path} key {k!r} must be a non-empty string.", file=sys.stderr)
                return 1
            cleaned[k] = v
        locale_maps[code] = cleaned

    ref_map = locale_maps[reference_code]
    ref_keys = set(ref_map.keys())
    errors: list[str] = []

    for code in listed_codes:
        cur_map = locale_maps[code]
        cur_keys = set(cur_map.keys())
        missing = sorted(ref_keys - cur_keys)
        extra = sorted(cur_keys - ref_keys)
        if missing:
            errors.append(f"{code}.json missing keys: {missing}")
        if extra:
            errors.append(f"{code}.json extra keys: {extra}")
        for key in sorted(ref_keys & cur_keys):
            expected_ph = extract_placeholders(ref_map[key])
            actual_ph = extract_placeholders(cur_map[key])
            if expected_ph != actual_ph:
                errors.append(
                    f"{code}.json key {key!r} placeholder mismatch: "
                    f"expected {sorted(expected_ph)}, got {sorted(actual_ph)}"
                )

    if errors:
        for err in errors:
            print(f"ERROR: {err}", file=sys.stderr)
        return 1

    print(
        f"i18n check OK: {len(listed_codes)} locales, "
        f"{len(ref_keys)} keys each."
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
