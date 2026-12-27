#!/bin/sh
# Installs Wally (wally-gui + wally-web) on a tablet, or repairs an installation. Run as root
# from the folder of an extracted package; it can be run again at any time.
#
#   sh setup.sh              first installation (also moves the data of a "tab3" installation)
#   sh setup.sh --migrate    the same, started by the web panel on a "tab3" installation: it also
#                            checks the new services and goes back to tab3 if they do not work
#   sh setup.sh --refresh    only the system files (services, udev rule, sudo rule): used by
#                            the activation script at every update
#
# Paths (also in gui/src/paths.rs):
#   /opt/wally/releases/<version>, /opt/wally/current    programs
#   /var/lib/wally/{config,secrets,state}                 data
#   /run/wally                                            files exchanged by the two programs
#   /var/log/wally                                        logs
set -u
MODE=${1:-install}
SRC=$(cd "$(dirname "$0")" && pwd)
VER=$(sed -n 's/.*"version" *: *"\([^"]*\)".*/\1/p' "$SRC/manifest.json")
DATA=/var/lib/wally
OPT=/opt/wally
LOGDIR=/var/log/wally
OLD_CONFIG=/home/user/.config/tab3-gui
OLD_CACHE=/home/user/.cache/tab3-gui
OLD_ETC=/etc/tab3

mkdir -p "$LOGDIR"
log() { echo "$(date '+%Y-%m-%d %H:%M:%S') setup: $*" | tee -a "$LOGDIR/update.log"; }
die() { log "ERROR: $*"; exit 1; }

[ "$(id -u)" = 0 ] || die "run it as root"
[ -n "$VER" ] && [ -x "$SRC/wally-gui" ] && [ -x "$SRC/wally-web" ] || die "run it from the folder of a Wally package"

# ---------------------------------------------------------------- system files
system_files() {
	install -m 755 "$SRC/wally-gui.initd" /etc/init.d/wally-gui
	install -m 755 "$SRC/wally-web.initd" /etc/init.d/wally-web
	if [ -d /etc/udev/rules.d ]; then
		install -m 644 "$SRC/71-backlight.rules" /etc/udev/rules.d/71-backlight.rules
	fi
	# the app turns the tablet off and restarts it with "sudo -n" (buttons in the composer)
	if [ -d /etc/sudoers.d ]; then
		printf 'wally ALL=(root) NOPASSWD: /usr/sbin/poweroff, /usr/sbin/reboot\n' > /etc/sudoers.d/wally.tmp
		chmod 0440 /etc/sudoers.d/wally.tmp && mv -f /etc/sudoers.d/wally.tmp /etc/sudoers.d/wally
	fi
}

if [ "$MODE" = --refresh ]; then
	system_files
	exit 0
fi

log "installing version $VER ($MODE)"

# ---------------------------------------------------------------- user
# system user without login and without a home of its own; its groups give access to the
# screen and the GPU (video), the touch screen (input) and the sound card (audio)
addgroup -S wally 2>/dev/null
id wally >/dev/null 2>&1 || adduser -S -D -H -h "$DATA" -s /sbin/nologin -G wally -g "Wally display app" wally || die "cannot create the user wally"
for g in video input audio render; do
	grep -q "^$g:" /etc/group && addgroup wally "$g" 2>/dev/null
done

# ---------------------------------------------------------------- folders
install -d -m 0755 "$OPT" "$OPT/releases"
install -d -o root -g wally -m 0750 "$DATA" "$DATA/config" "$DATA/secrets"
install -d -o wally -g wally -m 0750 "$DATA/state"
install -d -o wally -g wally -m 0770 /run/wally

# ---------------------------------------------------------------- data of a "tab3" installation
# copied only if the new file does not exist yet; the old files stay where they are
copy() { # source destination owner mode
	[ -f "$1" ] && [ ! -e "$2" ] || return 0
	cp "$1" "$2" && chown "$3" "$2" && chmod "$4" "$2" && log "copied $1 → $2"
}
copy "$OLD_CONFIG/config.toml"  "$DATA/config/gui.toml"     root:wally  0640
copy "$OLD_CONFIG/layout.json"  "$DATA/config/layout.json"  root:wally  0640
copy "$OLD_CONFIG/cameras.json" "$DATA/secrets/cameras.json" root:wally 0640
copy "$OLD_ETC/web.toml"        "$DATA/config/web.toml"     root:root   0600
copy "$OLD_ETC/devices.json"    "$DATA/state/devices.json"  root:root   0644
for f in state.json ages.json volumes.json; do
	copy "$OLD_CACHE/$f" "$DATA/state/$f" wally:wally 0644
done

# ---------------------------------------------------------------- programs
DEST="$OPT/releases/$VER"
if [ "$SRC" != "$DEST" ]; then
	rm -rf "$DEST.new" && mkdir -p "$DEST.new" || die "cannot write in $OPT"
	for f in "$SRC"/*; do
		case "$(basename "$f")" in
			tab3-gui|tab3-web) ;;   # copies for the old web panels, not needed here
			*) cp -p "$f" "$DEST.new/" || die "cannot copy $f" ;;
		esac
	done
	rm -rf "$DEST" && mv "$DEST.new" "$DEST"
fi
ln -sfn "releases/$VER" "$OPT/current"

system_files

# ---------------------------------------------------------------- services
WAS_TAB3=0
for s in tab3-gui tab3-web; do
	[ -f "/etc/init.d/$s" ] || continue
	WAS_TAB3=1
	rc-update del "$s" default >/dev/null 2>&1
done
rc-update add wally-gui default >/dev/null 2>&1
rc-update add wally-web default >/dev/null 2>&1

# the app needs the screen: the old one must stop first; the same for the port of the web panel
rc-service tab3-gui stop >/dev/null 2>&1
rc-service wally-gui restart >/dev/null 2>&1
rc-service tab3-web stop >/dev/null 2>&1
rc-service wally-web restart >/dev/null 2>&1

if [ "$MODE" != --migrate ]; then
	log "version $VER installed; panel on port $(sed -n 's/^port *= *//p' "$DATA/config/web.toml" 2>/dev/null || echo 80)"
	exit 0
fi

# ---------------------------------------------------------------- check after the move
PORT=$(sed -n 's/^port *= *//p' "$DATA/config/web.toml" 2>/dev/null)
sleep 20
ok=1
wget -q -T 5 -O - "http://127.0.0.1:${PORT:-80}/api/version" 2>/dev/null | grep -q '"version"' || { ok=0; log "wally-web does not answer"; }
p1=$(pidof wally-gui); sleep 10; p2=$(pidof wally-gui)
if [ -z "$p1" ] || [ "$p1" != "$p2" ]; then ok=0; log "wally-gui does not keep running"; fi

if [ "$ok" = 1 ]; then
	log "tablet moved to /var/lib/wally; the old files (tab3) are still in $OLD_CONFIG, $OLD_CACHE, $OLD_ETC and /opt/tab3"
	exit 0
fi

# the tablet goes back to the tab3 services, which keep using the old paths
log "the move failed: going back to tab3-gui and tab3-web"
rc-service wally-gui stop >/dev/null 2>&1
rc-service wally-web stop >/dev/null 2>&1
rc-update del wally-gui default >/dev/null 2>&1
rc-update del wally-web default >/dev/null 2>&1
mv "$DATA" "$DATA.failed-$(date +%Y%m%d-%H%M%S)"
[ "$WAS_TAB3" = 1 ] && for s in tab3-gui tab3-web; do
	rc-update add "$s" default >/dev/null 2>&1
	rc-service "$s" start >/dev/null 2>&1
done
mkdir -p "$OLD_ETC" && date > "$OLD_ETC/migration-failed"
exit 1
