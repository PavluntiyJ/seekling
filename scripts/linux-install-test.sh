#!/usr/bin/env bash
# Installs the archive in dist into a home folder made for this, installs over it and removes it again.
set -euo pipefail
cd "$(dirname "$0")/.."
ver=$(tr -d '[:space:]' < VERSION)
tmp=$(mktemp -d)
trap 'rm -rf "${tmp:?}"' EXIT
tar -xzf "dist/Seekling-$ver-linux-x64.tar.gz" -C "$tmp"
new=$tmp/Seekling-$ver-linux-x64
# With everything in its name that has to be quoted.
export HOME="$tmp/ho me \$x%\"\\y"
unset XDG_DATA_HOME
mkdir "$HOME"
share=$HOME/.local/share
id=io.github.pavluntiyj.seekling
"$new/install.sh"
"$new/install.sh" > /dev/null
[ -f "$HOME/.local/lib/seekling/THIRD-PARTY-NOTICES.md" ]
[ "$(QT_QPA_PLATFORM=offscreen "$HOME/.local/bin/seekling" --version)" = "seekling $ver" ]
"$HOME/.local/lib/seekling/sf" help > /dev/null
# A data folder that it makes is for the user only, whatever the umask is. It runs until it is stopped.
(umask 022; QT_QPA_PLATFORM=offscreen timeout 3 "$HOME/.local/bin/seekling" --data "$HOME/own/data" || [ $? = 124 ])
[ "$(stat -c %a "$HOME/own/data")" = 700 ]
if command -v desktop-file-validate > /dev/null; then desktop-file-validate "$share/applications/$id.desktop"; fi
want=$(printf '%s' "$HOME/.local/lib/seekling/seekling" | python3 -Ic 'import sys; p=sys.stdin.read(); q="".join("\\"+c if c in "\\\"`$" else c for c in p); print("Exec=\""+q.replace("\\","\\\\").replace("%","%%")+"\"")')
grep -Fx "$want" "$share/applications/$id.desktop"
mkdir -p "$share/seekling"
ours="settings.ini settings.ini.lock index.sfidx runs.txt .settings.ini.blood-tmp-7-1 .index.sfidx.blood-tmp-7-1 .runs.txt.blood-tmp-7-1 index.sfidx.7.tmp runs.txt.7.tmp"
for f in $ours mine; do touch "$share/seekling/$f"; done
"$HOME/.local/lib/seekling/uninstall.sh"
[ -f "$share/seekling/settings.ini" ] && [ -f "$share/seekling/runs.txt" ] && [ ! -e "$HOME/.local/lib/seekling" ] && [ ! -L "$HOME/.local/bin/seekling" ]
"$new/uninstall.sh" --data
[ "$(ls -A "$share/seekling")" = mine ]
[ -z "$(find "$HOME" -name "$id*")" ]
# Something else with that name is left alone.
touch "$HOME/.local/bin/seekling"
if "$new/install.sh" 2> /dev/null; then echo "it replaced a foreign file" >&2; exit 1; fi
# So is a link to something that is not there at the moment.
ln -sfn /nowhere/else "$HOME/.local/bin/seekling"
if "$new/install.sh" 2> /dev/null; then echo "it replaced a foreign link" >&2; exit 1; fi
[ "$(readlink "$HOME/.local/bin/seekling")" = /nowhere/else ]
echo "ok: install, update and uninstall"
