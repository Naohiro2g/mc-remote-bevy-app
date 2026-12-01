#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="wasm-release"
RUN_WASM_OPT="auto"
REQUIRE_WASM_OPT="no"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --profile)
      PROFILE="${2:?--profile requires a value}"
      shift 2
      ;;
    --no-wasm-opt)
      RUN_WASM_OPT="no"
      shift
      ;;
    --require-wasm-opt)
      REQUIRE_WASM_OPT="yes"
      shift
      ;;
    -h|--help)
      echo "Usage: $0 [--profile dev|wasm-ci|wasm-release] [--no-wasm-opt] [--require-wasm-opt]"
      exit 0
      ;;
    *)
      echo "Unknown option: $1" >&2
      exit 1
      ;;
  esac
done

cd "$ROOT_DIR"

if [[ ! -f Cargo.lock ]]; then
  echo "Cargo.lock not found; run 'cargo metadata --locked' or generate Cargo.lock first." >&2
  exit 1
fi

LOCKED_WBG_VER="$(
  awk '
    /^\[\[package\]\]/ { in_pkg = 1; name = ""; version = ""; next }
    in_pkg && /^name = / { gsub(/"/, "", $3); name = $3 }
    in_pkg && /^version = / { gsub(/"/, "", $3); version = $3 }
    in_pkg && /^$/ { if (name == "wasm-bindgen") { print version; found = 1; exit } in_pkg = 0 }
    END { if (!found && in_pkg && name == "wasm-bindgen") print version }
  ' Cargo.lock
)"

if [[ -z "$LOCKED_WBG_VER" ]]; then
  echo "Failed to read wasm-bindgen version from Cargo.lock" >&2
  exit 1
fi

if ! command -v wasm-bindgen >/dev/null 2>&1; then
  echo "wasm-bindgen CLI not found. Install version $LOCKED_WBG_VER (cargo install --locked wasm-bindgen-cli --version $LOCKED_WBG_VER)." >&2
  exit 1
fi

INSTALLED_WBG_VER="$(wasm-bindgen --version | awk '{print $2}')"
if [[ "$INSTALLED_WBG_VER" != "$LOCKED_WBG_VER" ]]; then
  echo "wasm-bindgen version mismatch: Cargo.lock=$LOCKED_WBG_VER, installed=$INSTALLED_WBG_VER" >&2
  exit 1
fi

echo "Building bevy-app (profile=$PROFILE, wasm-bindgen=$LOCKED_WBG_VER)..."
if [[ "$PROFILE" == "dev" ]]; then
  cargo build -p bevy-app --target wasm32-unknown-unknown
  WASM_PATH="target/wasm32-unknown-unknown/debug/bevy-app.wasm"
else
  cargo build -p bevy-app --target wasm32-unknown-unknown --profile "$PROFILE"
  WASM_PATH="target/wasm32-unknown-unknown/$PROFILE/bevy-app.wasm"
fi

if [[ ! -f "$WASM_PATH" ]]; then
  WASM_PATH="${WASM_PATH/bevy-app.wasm/bevy_app.wasm}"
fi
if [[ ! -f "$WASM_PATH" ]]; then
  echo "Expected Wasm artifact not found: $WASM_PATH" >&2
  exit 1
fi

OUT_DIR="$ROOT_DIR/web/dist"
rm -rf "$OUT_DIR"
mkdir -p "$OUT_DIR"

wasm-bindgen \
  --target web \
  --no-typescript \
  --out-dir "$OUT_DIR" \
  --out-name bevy-app \
  "$WASM_PATH"

BG_WASM="$OUT_DIR/bevy-app_bg.wasm"
SIZE_BEFORE="$(wc -c < "$BG_WASM")"
echo "wasm-bindgen output: $BG_WASM ($SIZE_BEFORE bytes)"

if [[ "$RUN_WASM_OPT" == "auto" && "$PROFILE" == "wasm-release" ]] && command -v wasm-opt >/dev/null 2>&1; then
  echo "Running wasm-opt -Oz..."
  wasm-opt -Oz "$BG_WASM" -o "${BG_WASM}.opt"
  mv "${BG_WASM}.opt" "$BG_WASM"
  SIZE_AFTER="$(wc -c < "$BG_WASM")"
  echo "After wasm-opt -Oz: $SIZE_AFTER bytes"
else
  if [[ "$REQUIRE_WASM_OPT" == "yes" ]]; then
    echo "Error: --require-wasm-opt specified, but wasm-opt did not run (profile=$PROFILE, run_wasm_opt=$RUN_WASM_OPT, wasm-opt=$(command -v wasm-opt || echo missing))" >&2
    exit 1
  fi
  SIZE_AFTER="$SIZE_BEFORE"
fi

GZIP_SIZE="$(gzip -9 -c "$BG_WASM" | wc -c)"
echo "Gzip compressed size: $GZIP_SIZE bytes"
