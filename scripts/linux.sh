#!/usr/bin/env bash
# Builds and tests Seekling for Linux. Changes nothing outside this folder but Blood's cache.
#   scripts/linux.sh bootstrap   download the pinned Blood into .toolchain, and the libraries in package.lock
#   scripts/linux.sh test        run the tests of the engine and of the Linux programs
#   scripts/linux.sh build       build build/bin/sf
#   scripts/linux.sh window      build the window, build/bin/seekling, and test it without a screen
#   scripts/linux.sh rust        build the Rust sf, test the window with it and compare it with build/bin/sf
#   scripts/linux.sh package     do both and put the release archive into dist
# The window needs CMake, a C++ compiler and the development files of Qt 6.4 or later, on Fedora qt6-qtbase-devel.
# If those are not installed but unpacked somewhere, CMAKE_PREFIX_PATH says where.
# Clang 16 or later and lld must be installed, on Fedora with: sudo dnf install clang lld
set -euo pipefail
cd "$(dirname "$0")/.."

# The version that scripts/toolchain.json pins for Windows, with the hash of its archive for Linux.
version=0.0.28
sha256=6722f48ec0407017595c0539682077132385607710f1657e3766884a6483365b
grep -q "\"version\": \"$version\"" scripts/toolchain.json || { echo "scripts/toolchain.json pins another Blood than $version: update scripts/linux.sh" >&2; exit 1; }
dir=.toolchain/blood-$version-linux
export PATH="$PWD/$dir:$PATH" BLOOD_CC="${BLOOD_CC:-clang}" BLOOD_TEST_TIMEOUT_MS="${BLOOD_TEST_TIMEOUT_MS:-120000}"

bootstrap() {
    if [ ! -x "$dir/blood" ]; then
        local file=blood-$version-linux-x86_64.tar.gz
        mkdir -p .toolchain/dl
        [ -f ".toolchain/dl/$file" ] || {
            curl -fL --retry 3 -o ".toolchain/dl/$file.part" "https://github.com/anomalyco/blood/releases/download/v$version/$file"
            mv ".toolchain/dl/$file.part" ".toolchain/dl/$file"
        }
        echo "$sha256  .toolchain/dl/$file" | sha256sum -c -
        rm -rf "$dir.part"
        mkdir "$dir.part"
        tar -xzf ".toolchain/dl/$file" -C "$dir.part"
        mv "$dir.part" "$dir"
    fi
    blood pkg fetch
}

build() { mkdir -p build/bin; blood build linux.main -o build/bin/sf; }

window() {
    cmake -S src/qt -B build/qt -DCMAKE_BUILD_TYPE=Release
    cmake --build build/qt --parallel
    cp build/qt/seekling build/bin/seekling
    SEEKLING_SF=$PWD/build/bin/sf QT_QPA_PLATFORM=offscreen timeout 300 build/qt/window_tests
}

# After `build` and `window`.
rust() {
    cargo build --locked --release -p seekling-cli
    SEEKLING_SF=$PWD/target/release/sf QT_QPA_PLATFORM=offscreen timeout 300 build/qt/window_tests
    python3 -I experiments/parity/linux.py build/bin/sf target/release/sf
}

package() {
    local ver name stage id=io.github.pavluntiyj.seekling
    ver=$(tr -d '[:space:]' < VERSION)
    name=Seekling-$ver-linux-x64
    mkdir -p dist
    # A new folder each time, so that nothing old gets into the archive.
    stage=$(mktemp -d build/package.XXXXXX)
    mkdir "$stage/$name"
    install -m 755 build/bin/seekling build/bin/sf packaging/linux/install.sh packaging/linux/uninstall.sh "$stage/$name/"
    strip "$stage/$name/seekling" "$stage/$name/sf"
    install -m 644 "packaging/linux/$id.desktop" "packaging/linux/$id.metainfo.xml" CHANGELOG.md docs/QUERY.md "$dir/THIRD-PARTY-NOTICES.md" "$dir/UNICODE-LICENSE.txt" "$stage/$name/"
    install -m 644 src/qt/icon.png "$stage/$name/$id.png"
    install -m 644 LICENSE "$stage/$name/LICENSE.txt"
    install -m 644 "$dir/LICENSE" "$stage/$name/BLOOD-LICENSE.txt"
    # As release.ps1 does: no banner, and what is not in the archive is linked on GitHub.
    sed -e "s|^# !\[.*\](docs/seekling\.svg)|# Seekling $ver|" -e 's|docs/QUERY.md|QUERY.md|g' -e 's|](LICENSE)|](LICENSE.txt)|g' \
        -e "s#\(PERFORMANCE\|ARCHITECTURE\|ROADMAP\|CONTRIBUTING\|SECURITY\)\.md#https://github.com/PavluntiyJ/seekling/blob/v$ver/&#g" README.md > "$stage/$name/README.md"
    # The same bytes for the same files, whoever packs them.
    tar --sort=name --owner=0 --group=0 --numeric-owner --mode=go-w --mtime="@$(git log -1 --format=%ct)" -C "$stage" -cf - "$name" | gzip -n9 > "dist/$name.tar.gz"
    rm -rf "${stage:?}"
    ls -l "dist/$name.tar.gz"
}

case "${1:-}" in
    bootstrap) bootstrap ;;
    # The tests of `native` and `app` need Windows, so they are left out by name.
    test) blood check linux; blood test -k engine.; blood test -k linux. ;;
    build) build ;;
    window) window ;;
    rust) rust ;;
    package) build; window; package ;;
    *) sed -n '2,11s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
