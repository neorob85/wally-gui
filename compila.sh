#!/bin/sh
# Builds wally-gui and wally-web for the tablets (armv7, musl) and creates the update package
# in dist/ (wally-<version>.tar.gz + manifest.json).
#
#   ./compila.sh [version]      without argument: the version in webserver/Cargo.toml
#
# CAREFUL: rebuilding a version already published changes its sha256 and rewrites
# dist/manifest.json. Before building, raise the version in gui/Cargo.toml and
# webserver/Cargo.toml.
set -eu
W=$(cd "$(dirname "$0")" && pwd)
[ -d "${WALL_SYSROOT:-$W/sysroot}/usr/lib" ] || "$W/strumenti/prepara-sysroot.sh"
exec "$W/webserver/scripts/crea-pacchetto.sh" "$@"
