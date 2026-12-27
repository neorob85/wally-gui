#!/bin/sh
# Crea il pacchetto firmware di tab3 (app grafica + pannello web).
#
#   scripts/crea-pacchetto.sh [versione]
#
# Senza argomento usa la versione di webserver/Cargo.toml.
# Risultato in ../dist/:
#   tab3-<versione>.tar.gz   da caricare nella pagina «Aggiornamenti» o da mettere sul server
#   manifest.json            da mettere sul server accanto al pacchetto (aggiornamento automatico)
set -eu
cd "$(dirname "$0")/.."
WEB=$(pwd)
ROOT=$(dirname "$WEB")
VER=${1:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}
TARGET=armv7-unknown-linux-musleabihf
. "$HOME/.cargo/env" 2>/dev/null || true

echo "== compilazione app grafica"
(cd "$ROOT/gui" && cargo build --release)
echo "== compilazione pannello web"
cargo build --release

OUT="$ROOT/dist"
STAGE=$(mktemp -d)
trap 'rm -rf "$STAGE"' EXIT
cp "$ROOT/gui/target/$TARGET/release/tab3-gui" "$WEB/target/$TARGET/release/tab3-web" "$STAGE/"
G=$(sha256sum "$STAGE/tab3-gui" | cut -d' ' -f1)
W=$(sha256sum "$STAGE/tab3-web" | cut -d' ' -f1)
printf '{"version":"%s","files":{"tab3-gui":"%s","tab3-web":"%s"}}\n' "$VER" "$G" "$W" > "$STAGE/manifest.json"

mkdir -p "$OUT"
BUNDLE="tab3-$VER.tar.gz"
tar -C "$STAGE" -czf "$OUT/$BUNDLE" manifest.json tab3-gui tab3-web
SHA=$(sha256sum "$OUT/$BUNDLE" | cut -d' ' -f1)
printf '{"version":"%s","bundle":"%s","sha256":"%s"}\n' "$VER" "$BUNDLE" "$SHA" > "$OUT/manifest.json"

echo "== pronto"
ls -l "$OUT/$BUNDLE" "$OUT/manifest.json"
cat "$OUT/manifest.json"
