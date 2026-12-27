#!/bin/sh
# Compila tab3-gui e tab3-web per i tablet (armv7, musl) e crea il pacchetto di aggiornamento
# in dist/ (tab3-<versione>.tar.gz + manifest.json).
#
#   ./compila.sh [versione]     senza argomento: la versione di webserver/Cargo.toml
#
# ATTENZIONE: ricompilare una versione già pubblicata ne cambia lo sha256 e riscrive
# dist/manifest.json. Prima di compilare, alza la versione in gui/Cargo.toml e
# webserver/Cargo.toml.
set -eu
W=$(cd "$(dirname "$0")" && pwd)
[ -d "${WALL_SYSROOT:-$W/sysroot}/usr/lib" ] || "$W/strumenti/prepara-sysroot.sh"
exec "$W/webserver/scripts/crea-pacchetto.sh" "$@"
