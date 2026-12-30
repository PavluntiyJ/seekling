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
[ "$(QT_QPA_PLATFORM=offscreen "$HOME/.local/bin/seekling" --version)" = "seekling $ver" ]
"$HOME/.local/lib/seekling/sf" help > /dev/null
if command -v desktop-file-validate > /dev/null; then desktop-file-validate "$share/applications/$id.desktop"; fi
want=$(printf '%s' "$HOME/.local/lib/seekling/seekling" | python3 -Ic 'import sys; p=sys.stdin.read(); q="".join("\\"+c if c in "\\\"`$" else c for c in p); print("Exec=\""+q.replace("\\","\\\\").replace("%","%%")+"\"")')
grep -Fx "$want" "$share/applications/$id.desktop"
mkdir -p "$share/seekling"
touch "$share/seekling/settings.ini" "$share/seekling/mine"
"$HOME/.local/lib/seekling/uninstall.sh"
[ -f "$share/seekling/settings.ini" ] && [ ! -e "$HOME/.local/lib/seekling" ] && [ ! -L "$HOME/.local/bin/seekling" ]
"$new/uninstall.sh" --data
[ ! -e "$share/seekling/settings.ini" ] && [ -f "$share/seekling/mine" ]
[ -z "$(find "$HOME" -name "$id*")" ]
# Something else with that name is left alone.
touch "$HOME/.local/bin/seekling"
if "$new/install.sh" 2> /dev/null; then echo "it replaced a foreign file" >&2; exit 1; fi
echo "ok: install, update and uninstall"
