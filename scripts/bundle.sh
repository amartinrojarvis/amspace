#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
export PATH="$HOME/.cargo/bin:$PATH"
export MACOSX_DEPLOYMENT_TARGET=13.0
mkdir -p dist
./scripts/fetch-sparkle.sh
BUNDLE_STAGE="$(mktemp -d dist/.amspace.XXXXXX)"
trap 'rm -rf "$BUNDLE_STAGE"' EXIT
APP="$BUNDLE_STAGE/AMSpace.app"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
if [[ $# != 0 ]]; then
  echo "Uso: ./scripts/bundle.sh (Apple Silicon)" >&2
  exit 2
fi
cargo build --locked --release --target aarch64-apple-darwin
cp target/aarch64-apple-darwin/release/amspace "$APP/Contents/MacOS/amspace"
test "$(lipo -archs "$APP/Contents/MacOS/amspace")" = arm64
cp LICENSE "$APP/Contents/Resources/LICENSE.txt"
cp docs/ISS-LICENSE.txt "$APP/Contents/Resources/ISS-LICENSE.txt"
cp docs/STRAFE-LICENSE.txt "$APP/Contents/Resources/STRAFE-LICENSE.txt"
cp docs/YABAI-LICENSE.txt "$APP/Contents/Resources/YABAI-LICENSE.txt"
cp docs/SPARKLE-LICENSE.txt "$APP/Contents/Resources/SPARKLE-LICENSE.txt"
cp assets/Info.plist "$APP/Contents/Info.plist"
for language in es en; do
  ditto "assets/localizations/$language.lproj" "$APP/Contents/Resources/$language.lproj"
done
if [[ ! -f assets/AMSpace.icns ]]; then ./scripts/make-icon.sh; fi
cp assets/AMSpace.icns "$APP/Contents/Resources/AMSpace.icns"
mkdir -p "$APP/Contents/Frameworks"
ditto .cache/sparkle/Sparkle.framework "$APP/Contents/Frameworks/Sparkle.framework"
identity=${SIGNING_IDENTITY:--}
framework="$APP/Contents/Frameworks/Sparkle.framework"
if [[ "$identity" != "-" ]]; then
  # Sign inside out; only Downloader has entitlements to preserve (Sparkle 2.10).
  sign=(codesign --force --sign "$identity" --options runtime --timestamp)
  helpers="$framework/Versions/B"
  "${sign[@]}" "$helpers/XPCServices/Installer.xpc"
  "${sign[@]}" --preserve-metadata=entitlements "$helpers/XPCServices/Downloader.xpc"
  "${sign[@]}" "$helpers/Autoupdate"
  "${sign[@]}" "$helpers/Updater.app"
  "${sign[@]}" "$framework"
  "${sign[@]}" --identifier io.github.amartinrojarvis.amspace "$APP"
else
  # The pinned upstream framework and its helpers already carry valid signatures.
  codesign --force --sign - --identifier io.github.amartinrojarvis.amspace "$APP"
fi
# A private checkout or umask 077 also affects the copied executable and
# nested helpers. Normalize only the staged files, without following aliases.
find "$APP" \( -type f -o -type d \) -exec chmod go+rX,go-w {} +
codesign --verify --deep --strict "$APP"
if [[ -e dist/AMSpace.app ]]; then mv dist/AMSpace.app "$BUNDLE_STAGE/previous.app"; fi
mv "$APP" dist/AMSpace.app
echo "Built dist/AMSpace.app"
