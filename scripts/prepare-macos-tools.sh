#!/usr/bin/env bash
set -euo pipefail

ARCH="${1:-}"
if [[ "$ARCH" != "arm64" && "$ARCH" != "x64" ]]; then
  echo "Usage: $0 <arm64|x64>" >&2
  exit 1
fi

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MAC_SHARED_DIR="$ROOT_DIR/tools/mac"
TARGET_DIR="$MAC_SHARED_DIR/$ARCH"

mkdir -p \
  "$MAC_SHARED_DIR/yt-dlp/stable" \
  "$MAC_SHARED_DIR/yt-dlp/nightly" \
  "$TARGET_DIR/deno" \
  "$TARGET_DIR/bgutil-ytdlp-pot-provider/server"

echo "==> [1/4] Checking universal yt-dlp_macos (stable & nightly)..."
if [[ ! -f "$MAC_SHARED_DIR/yt-dlp/stable/yt-dlp" ]]; then
  curl -fL --retry 3 "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_macos" \
    -o "$MAC_SHARED_DIR/yt-dlp/stable/yt-dlp"
else
  echo "    Using existing $MAC_SHARED_DIR/yt-dlp/stable/yt-dlp"
fi
if [[ ! -f "$MAC_SHARED_DIR/yt-dlp/nightly/yt-dlp" ]]; then
  curl -fL --retry 3 "https://github.com/yt-dlp/yt-dlp-nightly-builds/releases/latest/download/yt-dlp_macos" \
    -o "$MAC_SHARED_DIR/yt-dlp/nightly/yt-dlp"
else
  echo "    Using existing $MAC_SHARED_DIR/yt-dlp/nightly/yt-dlp"
fi
chmod +x "$MAC_SHARED_DIR/yt-dlp/stable/yt-dlp" "$MAC_SHARED_DIR/yt-dlp/nightly/yt-dlp"

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT

echo "==> [2/4] Checking Deno ($ARCH)..."
if [[ ! -f "$TARGET_DIR/deno/deno" ]]; then
  if [[ "$ARCH" == "arm64" ]]; then
    DENO_ASSET="deno-aarch64-apple-darwin.zip"
  else
    DENO_ASSET="deno-x86_64-apple-darwin.zip"
  fi
  curl -fL --retry 3 "https://github.com/denoland/deno/releases/latest/download/$DENO_ASSET" \
    -o "$TMP_DIR/$DENO_ASSET"
  unzip -o "$TMP_DIR/$DENO_ASSET" -d "$TMP_DIR/deno-unpack" >/dev/null
  cp "$TMP_DIR/deno-unpack/deno" "$TARGET_DIR/deno/deno"
else
  echo "    Using existing $TARGET_DIR/deno/deno"
fi
chmod +x "$TARGET_DIR/deno/deno"

echo "==> [3/4] Checking ffmpeg & ffprobe ($ARCH)..."
if [[ -f "$TARGET_DIR/ffmpeg" && -f "$TARGET_DIR/ffprobe" ]]; then
  echo "    Using existing self-compiled ffmpeg & ffprobe in $TARGET_DIR"
else
  if [[ "$ARCH" == "arm64" && -x "/opt/homebrew/bin/ffmpeg" ]]; then
    FFMPEG_SRC="/opt/homebrew/bin/ffmpeg"
    FFPROBE_SRC="/opt/homebrew/bin/ffprobe"
  elif [[ "$ARCH" == "x64" && -x "/usr/local/bin/ffmpeg" ]]; then
    FFMPEG_SRC="/usr/local/bin/ffmpeg"
    FFPROBE_SRC="/usr/local/bin/ffprobe"
  elif command -v ffmpeg >/dev/null 2>&1; then
    FFMPEG_SRC="$(command -v ffmpeg)"
    FFPROBE_SRC="$(command -v ffprobe || true)"
  else
    echo "Error: ffmpeg not found in $TARGET_DIR or PATH." >&2
    exit 1
  fi
  cp -L "$FFMPEG_SRC" "$TARGET_DIR/ffmpeg"
  if [[ -n "${FFPROBE_SRC:-}" && -f "$FFPROBE_SRC" ]]; then
    cp -L "$FFPROBE_SRC" "$TARGET_DIR/ffprobe"
  fi
fi
chmod +x "$TARGET_DIR/ffmpeg"
[[ -f "$TARGET_DIR/ffprobe" ]] && chmod +x "$TARGET_DIR/ffprobe"

echo "==> [4/4] Installing bgutil-ytdlp-pot-provider node_modules ($ARCH)..."
SERVER_STAGE="$TMP_DIR/bgutil-server"
mkdir -p "$SERVER_STAGE"
cp "$ROOT_DIR/tools/bgutil-ytdlp-pot-provider/server/package.json" "$SERVER_STAGE/"
if [[ -f "$ROOT_DIR/tools/bgutil-ytdlp-pot-provider/server/package-lock.json" ]]; then
  cp "$ROOT_DIR/tools/bgutil-ytdlp-pot-provider/server/package-lock.json" "$SERVER_STAGE/"
fi
if [[ -f "$ROOT_DIR/tools/bgutil-ytdlp-pot-provider/server/deno.lock" ]]; then
  cp "$ROOT_DIR/tools/bgutil-ytdlp-pot-provider/server/deno.lock" "$SERVER_STAGE/"
fi

(
  cd "$SERVER_STAGE"
  if command -v npm >/dev/null 2>&1; then
    npm ci --omit=dev || npm install --omit=dev
  else
    "$TARGET_DIR/deno/deno" install --allow-scripts
  fi
)

rm -rf "$TARGET_DIR/bgutil-ytdlp-pot-provider/server/node_modules"
mv "$SERVER_STAGE/node_modules" "$TARGET_DIR/bgutil-ytdlp-pot-provider/server/node_modules"

if [[ "$(uname -s)" == "Darwin" ]]; then
  CANVAS_NODE="$TARGET_DIR/bgutil-ytdlp-pot-provider/server/node_modules/canvas/build/Release/canvas.node"
  if [[ -f "$CANVAS_NODE" ]]; then
    echo "==> Verifying canvas.node has no Homebrew dylib dependencies..."
    if otool -L "$CANVAS_NODE" | grep -E '/opt/homebrew|/usr/local'; then
      echo "ERROR: canvas.node links to Homebrew/local dylibs instead of bundled prebuild!" >&2
      exit 1
    fi
  fi
  echo "==> Applying ad-hoc codesign to macOS binaries..."
  codesign --force --sign - "$TARGET_DIR/ffmpeg" "$TARGET_DIR/deno/deno" "$MAC_SHARED_DIR/yt-dlp/stable/yt-dlp" "$MAC_SHARED_DIR/yt-dlp/nightly/yt-dlp"
  [[ -f "$TARGET_DIR/ffprobe" ]] && codesign --force --sign - "$TARGET_DIR/ffprobe"
fi

echo "==> Done! Prepared macOS ($ARCH) tools in $TARGET_DIR"
