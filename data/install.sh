#!/usr/bin/env bash
# Installs the program for the current user, or removes it with --remove.
set -euo pipefail

id=page.codeberg.mantamburini.Scrptor
project=$(dirname "$(dirname "$(realpath "$0")")")
data=${XDG_DATA_HOME:-$HOME/.local/share}
program=$HOME/.local/bin/scrptor
menu=$data/applications/$id.desktop
icon=$data/icons/hicolor/scalable/apps/$id.svg
type=$data/mime/packages/$id.xml
about=$data/metainfo/$id.metainfo.xml

[[ $# == 0 || $* == --remove ]] || { echo "Use: $0 [--remove]" >&2; exit 1; }

if [[ ${1:-} == --remove ]]; then
    rm -f -- "$program" "$menu" "$icon" "$type" "$about"
else
    built=$project/target/release/scrptor
    [[ -x $built ]] || { echo "First run: cargo build --release" >&2; exit 1; }
    install -Dm755 "$built" "$program"
    install -Dm644 "$project/data/icons/scalable/apps/$id.svg" "$icon"
    install -Dm644 "$project/data/$id.xml" "$type"
    install -Dm644 "$project/data/$id.metainfo.xml" "$about"
    install -Dm644 "$project/data/$id.desktop" "$menu"
    sed -i "s|^Exec=scrptor|Exec=\"$program\"|" "$menu"
fi
mkdir -p "$data/mime/packages" "$data/applications"
update-mime-database "$data/mime" 2>/dev/null || true
update-desktop-database "$data/applications" 2>/dev/null || true
