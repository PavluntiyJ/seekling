#!/bin/sh
# Removes Seekling for the current user. The settings, the index and the counts of opened files stay, unless --data is given.
set -eu
case "${1:-}" in ''|--data) ;; *) echo "usage: uninstall.sh [--data]" >&2; exit 2 ;; esac
data=${XDG_DATA_HOME:-${HOME:?}/.local/share}
to=${HOME:?}/.local/lib/seekling
if [ "$(readlink "$HOME/.local/bin/seekling" || true)" = "$to/seekling" ]; then rm -f "${HOME:?}/.local/bin/seekling"; fi
rm -f "${data:?}/applications/io.github.pavluntiyj.seekling.desktop"
rm -f "${data:?}/metainfo/io.github.pavluntiyj.seekling.metainfo.xml"
rm -f "${data:?}/icons/hicolor/256x256/apps/io.github.pavluntiyj.seekling.png"
# By name, so that nothing else is lost.
for f in seekling sf README.md QUERY.md CHANGELOG.md LICENSE.txt THIRD-PARTY-NOTICES.md BLOOD-LICENSE.txt UNICODE-LICENSE.txt uninstall.sh seekling.new sf.new uninstall.sh.new; do rm -f "${to:?}/${f:?}"; done
rmdir "$to" 2>/dev/null || true
if [ "${1:-}" = --data ]; then
    # sf writes <name>.<pid>.tmp and then renames it. Until it was written in Rust that was .<name>.blood-tmp-<pid>-<n>. The window's settings have Qt's lock beside them.
    for f in index.sfidx settings.ini runs.txt; do rm -f "${data:?}/seekling/$f" "${data:?}/seekling/$f."[0-9]*.tmp "${data:?}/seekling/.$f.blood-tmp-"*; done
    rm -f "${data:?}/seekling/settings.ini.lock"
    rmdir "$data/seekling" 2>/dev/null || true
    echo "Seekling is gone, with its settings, its index and its counts of opened files."
else
    echo "Seekling is gone. Its settings, index and counts of opened files are still in $data/seekling."
fi
