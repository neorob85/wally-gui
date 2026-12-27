#!/bin/sh
# Builds the Wally firmware package (display app + web panel).
#
#   scripts/crea-pacchetto.sh [version]
#
# Without an argument it uses the version in webserver/Cargo.toml.
# Result in ../dist/:
#   wally-<version>.tar.gz   to upload in the «Updates» page or to put on the update server
#   manifest.json            to put on the server next to the package (automatic updates)
#
# Transition from "tab3": the package also contains tab3-gui and tab3-web, copies of the two
# programs, because the web panels before 0.6.0 refuse packages without them. When no tablet
# runs those versions any more, set TAB3_COPIES=0 (smaller package).
set -eu
cd "$(dirname "$0")/.."
WEB=$(pwd)
ROOT=$(dirname "$WEB")
VER=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
TARGET=armv7-unknown-linux-musleabihf
TAB3_COPIES=${TAB3_COPIES:-1}
. "$HOME/.cargo/env" 2>/dev/null || true

echo "== building the display app"
(cd "$ROOT/gui" && cargo build --release)
echo "== building the web panel"
cargo build --release

OUT="$ROOT/dist"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
cp "$ROOT/gui/target/$TARGET/release/wally-gui" "$WEB/target/$TARGET/release/wally-web" "$STAGE/"
cp "$WEB/deploy/setup.sh" "$WEB/deploy/wally-gui.initd" "$WEB/deploy/wally-web.initd" "$WEB/deploy/71-backlight.rules" "$STAGE/"
FILES="wally-gui wally-web setup.sh wally-gui.initd wally-web.initd 71-backlight.rules"
if [ "$TAB3_COPIES" = 1 ]; then
	cp "$STAGE/wally-gui" "$STAGE/tab3-gui"
	cp "$STAGE/wally-web" "$STAGE/tab3-web"
	FILES="$FILES tab3-gui tab3-web"
fi

# manifest: version and SHA-256 of every file
LIST=""
for f in $FILES; do
	LIST="$LIST${LIST:+,}\"$f\":\"$(sha256sum "$STAGE/$f" | cut -d' ' -f1)\""
done
printf '{"version":"%s","files":{%s}}\n' "$VER" "$LIST" > "$STAGE/manifest.json"

mkdir -p "$OUT"
BUNDLE="wally-$VER.tar.gz"
tar -C "$STAGE" -czf "$OUT/$BUNDLE" manifest.json $FILES
SHA=$(sha256sum "$OUT/$BUNDLE" | cut -d' ' -f1)
printf '{"version":"%s","bundle":"%s","sha256":"%s"}\n' "$VER" "$BUNDLE" "$SHA" > "$OUT/manifest.json"

echo "== ready"
ls -l "$OUT/$BUNDLE" "$OUT/manifest.json"
cat "$OUT/manifest.json"
