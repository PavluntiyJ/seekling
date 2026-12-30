#!/bin/sh
# Installs Seekling for the current user, or a newer version over an older one. Needs no administrator rights.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
id=io.github.pavluntiyj.seekling
data=${XDG_DATA_HOME:-${HOME:?}/.local/share}
to=${HOME:?}/.local/lib/seekling
bin=${HOME:?}/.local/bin

for f in seekling sf uninstall.sh "$id.desktop" "$id.metainfo.xml" "$id.png"; do
    [ -f "$here/$f" ] || { echo "$f is missing. Run this from the unpacked release." >&2; exit 1; }
done
if command -v ldd >/dev/null && ldd "$here/seekling" "$here/sf" 2>&1 | grep -E 'not found'; then
    echo "Seekling needs these libraries. Install Qt 6.4 or later first:" >&2
    echo "  Fedora: sudo dnf install qt6-qtbase-gui    Debian, Ubuntu: sudo apt install libqt6widgets6 libqt6network6 libqt6dbus6 qt6-wayland" >&2
    echo "  Arch:   sudo pacman -S qt6-base qt6-wayland" >&2
    exit 1
fi
if { [ -e "$bin/seekling" ] || [ -L "$bin/seekling" ]; } && [ "$(readlink "$bin/seekling" || true)" != "$to/seekling" ]; then
    echo "$bin/seekling belongs to something else. Nothing was installed." >&2
    exit 1
fi
mkdir -p "$to" "$bin" "$data/applications" "$data/metainfo" "$data/icons/hicolor/256x256/apps"
# Put beside the old ones first and then renamed, so that a running copy is not disturbed.
for f in seekling sf uninstall.sh; do
    cp "$here/$f" "$to/$f.new"
    chmod 755 "$to/$f.new"
    mv -f "$to/$f.new" "$to/$f"
done
for f in README.md QUERY.md CHANGELOG.md LICENSE.txt THIRD-PARTY-NOTICES.md BLOOD-LICENSE.txt UNICODE-LICENSE.txt; do
    if [ -f "$here/$f" ]; then cp "$here/$f" "$to/$f"; fi
done
ln -sfn "$to/seekling" "$bin/seekling"
# The whole path, because not every desktop looks into ~/.local/bin. Inside quotes these four need a backslash, and that one another.
path=$(printf '%s' "$to/seekling" | sed -e 's/\\/\\\\\\\\/g' -e 's/["`$]/\\\\&/g' -e 's/%/%%/g')
while IFS= read -r line || [ -n "$line" ]; do
    if [ "$line" = Exec=seekling ]; then printf 'Exec="%s"\n' "$path"; else printf '%s\n' "$line"; fi
done < "$here/$id.desktop" > "$data/applications/$id.desktop"
cp "$here/$id.metainfo.xml" "$data/metainfo/"
cp "$here/$id.png" "$data/icons/hicolor/256x256/apps/$id.png"
if command -v update-desktop-database >/dev/null; then update-desktop-database -q "$data/applications" || true; fi
echo "Seekling is in your application menu now. To remove it: $to/uninstall.sh"
