#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUT_DIR="$ROOT/target/dist"
SKIP_BUILD=0
MAKE_ZIP=0

usage() {
  cat <<'EOF'
Usage: scripts/bundle-macos.sh [--skip-build] [--zip] [--out <dir>]

Assembles and signs Scultui.app from the release binary and packaging/macos assets.

Options:
  --skip-build   Reuse existing target/release/scultui instead of running cargo build
  --zip          Also archive Scultui.app into Scultui-macos-<arch>.zip
  --out <dir>    Output directory (default: target/dist)
  -h, --help     Show this help message
EOF
}

while [[ $# -gt 0 ]]; do
  case "$1" in
    --skip-build)
      SKIP_BUILD=1
      shift
      ;;
    --zip)
      MAKE_ZIP=1
      shift
      ;;
    --out)
      if [[ $# -lt 2 || -z "$2" || "$2" == -* ]]; then
        echo "error: --out requires a non-empty directory path" >&2
        exit 1
      fi
      OUT_DIR="$2"
      shift 2
      ;;
    -h|--help)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $1" >&2
      usage >&2
      exit 1
      ;;
  esac
done

if [[ "$(uname -s)" != "Darwin" ]]; then
  echo "error: scripts/bundle-macos.sh must run on macOS" >&2
  exit 1
fi

if [[ "$SKIP_BUILD" -eq 0 ]]; then
  (
    cd "$ROOT"
    MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --locked --release -p scultui
  )
fi

BIN="$ROOT/target/release/scultui"
PLIST="$ROOT/packaging/macos/Info.plist"
ICON="$ROOT/packaging/macos/AppIcon.icns"
LICENSE_FILE="$ROOT/LICENSE"
NOTICES_FILE="$ROOT/packaging/macos/THIRD_PARTY_NOTICES.txt"

for required in "$BIN" "$PLIST" "$ICON" "$LICENSE_FILE" "$NOTICES_FILE"; do
  if [[ ! -f "$required" ]]; then
    echo "error: missing required file: $required" >&2
    exit 1
  fi
done

mkdir -p "$OUT_DIR"
STAGE_DIR="$(mktemp -d "${OUT_DIR%/}/.scultui-stage.XXXXXX")"
trap 'rm -rf "$STAGE_DIR"' EXIT

STAGE_APP="$STAGE_DIR/Scultui.app"
mkdir -p "$STAGE_APP/Contents/MacOS" "$STAGE_APP/Contents/Resources"

cp "$BIN" "$STAGE_APP/Contents/MacOS/scultui"
chmod +x "$STAGE_APP/Contents/MacOS/scultui"
cp "$PLIST" "$STAGE_APP/Contents/Info.plist"
cp "$ICON" "$STAGE_APP/Contents/Resources/AppIcon.icns"
cp "$LICENSE_FILE" "$STAGE_APP/Contents/Resources/LICENSE"
cp "$NOTICES_FILE" "$STAGE_APP/Contents/Resources/THIRD_PARTY_NOTICES.txt"

plutil -lint "$STAGE_APP/Contents/Info.plist" >/dev/null
codesign --force --deep --sign "${CODESIGN_IDENTITY:--}" "$STAGE_APP"
codesign --verify --deep --strict "$STAGE_APP"

APP="$OUT_DIR/Scultui.app"
rm -rf "$APP"
mv "$STAGE_APP" "$APP"

echo "Bundled: $APP"

if [[ "$MAKE_ZIP" -eq 1 ]]; then
  ARCH="$(uname -m)"
  ZIP_PATH="$OUT_DIR/Scultui-macos-${ARCH}.zip"
  rm -f "$ZIP_PATH"
  ditto -c -k --sequesterRsrc --keepParent "$APP" "$ZIP_PATH"
  echo "Archived: $ZIP_PATH"
fi
