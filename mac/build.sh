#!/bin/bash
# Build a native Apple Silicon bundle. From the Folio checkout, run bash mac/build.sh.
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
BASE=$(cd "$HERE/.." && pwd)
OUT=${FOLIO_OUT:-"$BASE/build/Mac"}
mkdir -p "$OUT"
OUT=$(cd "$OUT" && pwd)
APP="$OUT/Folio.app"
MAC="$APP/Contents/MacOS"
RES="$APP/Contents/Resources"
mkdir -p "$MAC" "$RES"
export MACOSX_DEPLOYMENT_TARGET=13.0
export CARGO_PROFILE_RELEASE_LTO=false CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16
TRIPLE=aarch64-apple-darwin
cd "$BASE"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
if [[ $(uname -s) == Darwin ]]; then
    cargo build --locked --release --target "$TRIPLE"
    xcrun clang -arch arm64 -mmacosx-version-min=13.0 -fobjc-arc -O2 -framework Cocoa -framework CoreGraphics "$HERE/Folio.m" -o "$MAC/Folio"
else
    # Cross-building on Linux requires Zig, cargo-zigbuild, Python 3 and rcodesign.
    if [[ -z ${FOLIO_ENGINE:-} ]]; then
        cargo zigbuild --locked --release --target "$TRIPLE"
    fi
    objc="$CARGO_TARGET_DIR/mac-objc"
    python3 "$HERE/link_interfaces.py" "$objc"
    zig cc -target aarch64-macos.13.0 -O2 -Wall -fobjc-arc -c "$HERE/Folio.m" -o "$objc/Folio.o"
    zig cc -target aarch64-macos.13.0 -O2 "$objc/Folio.o" -L"$objc" -lAppKit -lFoundation -lCoreFoundation -lCoreGraphics -lobjc -o "$MAC/Folio"
fi
cp "${FOLIO_ENGINE:-$CARGO_TARGET_DIR/$TRIPLE/release/folio}" "$MAC/folio-engine"
cp "$HERE/Info.plist" "$APP/Contents/Info.plist"
cp "$HERE/Folio.icns" "$BASE/Setup.html" "$BASE/LICENSE" "$BASE/NOTICE.md" "$RES/"
cp -R "$BASE/Licenses" "$RES/"
chmod 755 "$MAC/Folio" "$MAC/folio-engine"
if [[ $(uname -s) == Darwin ]]; then
    codesign --force --sign - --identifier org.folio.scribe.engine "$MAC/folio-engine"
    codesign --force --sign - "$APP"
    codesign --verify --strict --deep "$APP"
else
    rcodesign sign --timestamp-url none "$APP"
    python3 "$HERE/check_bundle.py" "$APP"
fi
echo "Built $APP"
