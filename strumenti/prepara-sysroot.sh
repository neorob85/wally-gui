#!/bin/sh
# Crea (o ricrea) la sysroot armv7 usata per compilare tab3-gui e tab3-web:
# un Alpine/postmarketOS minimale con le sole librerie di sviluppo necessarie.
# Non serve pmbootstrap né root: usa apk.static e le chiavi in strumenti/.
#
#   strumenti/prepara-sysroot.sh [cartella]     (predefinita: ../sysroot)
set -eu
T=$(cd "$(dirname "$0")" && pwd)
R=${1:-$(dirname "$T")/sysroot}
# versioni del sistema dei tablet
PMOS=v26.12
ALPINE=v3.25
PACCHETTI="musl-dev gcc libinput-dev eudev-dev libxkbcommon-dev libdrm-dev mesa-dev fontconfig-dev freetype-dev"

[ -e "$R" ] && { echo "$R esiste già: cancellala prima per ricrearla" >&2; exit 1; }
mkdir -p "$R"
"$T/apk.static" --root "$R" --initdb --usermode --arch armv7 --no-scripts \
	--keys-dir "$T/chiavi-apk" \
	-X "http://mirror.postmarketos.org/postmarketos/$PMOS" \
	-X "http://dl-cdn.alpinelinux.org/alpine/$ALPINE/main" \
	-X "http://dl-cdn.alpinelinux.org/alpine/$ALPINE/community" \
	--update-cache add $PACCHETTI
echo "sysroot pronta in $R"
