#!/bin/sh
# Creates the armv7 sysroot used to build wally-gui and wally-web:
# a minimal Alpine/postmarketOS with only the development libraries that are needed.
# Neither pmbootstrap nor root is needed: it uses apk.static and the keys in strumenti/.
#
#   strumenti/prepara-sysroot.sh [folder]     (default: ../sysroot)
set -eu
T=$(cd "$(dirname "$0")" && pwd)
R=${1:-$(dirname "$T")/sysroot}
# system versions of the tablets
PMOS=v26.12
ALPINE=v3.25
PACCHETTI="musl-dev gcc libinput-dev eudev-dev libxkbcommon-dev libdrm-dev mesa-dev fontconfig-dev freetype-dev"

[ -e "$R" ] && { echo "$R already exists: delete it first to create it again" >&2; exit 1; }
mkdir -p "$R"
"$T/apk.static" --root "$R" --initdb --usermode --arch armv7 --no-scripts \
	--keys-dir "$T/chiavi-apk" \
	-X "http://mirror.postmarketos.org/postmarketos/$PMOS" \
	-X "http://dl-cdn.alpinelinux.org/alpine/$ALPINE/main" \
	-X "http://dl-cdn.alpinelinux.org/alpine/$ALPINE/community" \
	--update-cache add $PACCHETTI
echo "sysroot ready in $R"
