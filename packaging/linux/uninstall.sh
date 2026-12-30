#!/bin/sh
# Removes Seekling for the current user. The settings and the index stay, unless --data is given.
set -eu
case "${1:-}" in ''|--data) ;; *) echo "usage: uninstall.sh [--data]" >&2; exit 2 ;; esac
data=${XDG_DATA_HOME:-${HOME:?}/.local/share}
to=${HOME:?}/.local/lib/seekling
if [ "$(readlink "$HOME/.local/bin/seekling" || true)" = "$to/seekling" ]; then rm -f "${HOME:?}/.local/bin/seekling"; fi
rm -f "${data:?}/applications/io.github.pavluntiyj.seekling.desktop"
rm -f "${data:?}/metainfo/io.github.pavluntiyj.seekling.metainfo.xml"
rm -f "${data:?}/icons/hicolor/256x256/apps/io.github.pavluntiyj.seekling.png"
# By name, so that nothing else is lost.
for f in seekling sf README.md QUERY.md CHANGELOG.md LICENSE.txt THIRD-PARTY-NOTICES.md BLOOD-LICENSE.txt UNICODE-LICENSE.txt uninstall.sh; do rm -f "${to:?}/${f:?}"; done
rmdir "$to" 2>/dev/null || true
if [ "${1:-}" = --data ]; then
    rm -f "${data:?}/seekling/index.sfidx" "${data:?}/seekling/settings.ini"
    rmdir "$data/seekling" 2>/dev/null || true
    echo "Seekling, its settings and its index are gone."
else
    echo "Seekling is gone. Its settings and index are still in $data/seekling."
fi
