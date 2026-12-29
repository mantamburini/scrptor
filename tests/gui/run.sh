#!/usr/bin/env bash
# Runs the GUI test in a session that shares nothing with the user's desktop:
# own runtime folder, own settings, and a D-Bus that cannot start services.
set -euo pipefail

out=$(realpath -m "${1:?usage: run.sh OUTPUT_FOLDER [TEST...]}")
here=$(dirname "$(realpath "$0")")
private=$(mktemp -d)
trap 'rm -rf -- "$private"' EXIT
mkdir -m 700 "$private/run" "$private/config" "$private/data" "$private/cache"

cat > "$private/bus.conf" <<EOF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:path=$private/run/bus</listen>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
EOF

env -u DISPLAY -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS \
    XDG_RUNTIME_DIR="$private/run" XDG_CONFIG_HOME="$private/config" \
    XDG_DATA_HOME="$private/data" XDG_CACHE_HOME="$private/cache" \
    LC_ALL=C.UTF-8 GSETTINGS_BACKEND=memory GTK_A11Y=none GDK_DEBUG=no-portals ADW_DISABLE_PORTAL=1 \
    dbus-run-session --config-file="$private/bus.conf" -- \
    python3 "$here/drive.py" "$out" "${@:2}"
