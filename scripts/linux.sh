#!/usr/bin/env bash
# Builds and tests Seekling for Linux. Changes nothing outside this folder but Cargo's cache.
#   scripts/linux.sh test        check the format, run Clippy and the tests
#   scripts/linux.sh build       build build/bin/sf
#   scripts/linux.sh window      build the window, build/bin/seekling, and test it without a screen; needs build/bin/sf
#   scripts/linux.sh package     do both and put the release archive into dist
# rustup installs the compiler that rust-toolchain.toml names. The window needs CMake, a C++ compiler and the development files of
# Qt 6.4 or later, on Fedora qt6-qtbase-devel. If those are not installed but unpacked somewhere, CMAKE_PREFIX_PATH says where.
set -euo pipefail
cd "$(dirname "$0")/.."

check() {
    cargo fmt --check
    cargo clippy --locked --all-targets -- -D warnings
    cargo test --locked
    # Dates in a time zone that changes its clock.
    TZ=Europe/Berlin cargo test --locked -p seekling-linux
    cargo fmt --check --manifest-path fuzz/Cargo.toml
    cargo clippy --locked --all-targets --manifest-path fuzz/Cargo.toml -- -D warnings
}

build() {
    mkdir -p build/bin
    # A panic says where in the source it happened. Without this, that would be a path with the name of whoever built the program.
    cargo build --locked --release --target-dir target -p seekling-cli \
        --config "build.rustflags=['--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=cargo', '--remap-path-prefix=$PWD=seekling']"
    cp target/release/sf build/bin/sf
}

window() {
    cmake -S src/qt -B build/qt -DCMAKE_BUILD_TYPE=Release
    cmake --build build/qt --parallel
    cp build/qt/seekling build/bin/seekling
    SEEKLING_SF=$PWD/build/bin/sf QT_QPA_PLATFORM=offscreen timeout 300 build/qt/window_tests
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
    install -m 644 "packaging/linux/$id.desktop" "packaging/linux/$id.metainfo.xml" CHANGELOG.md docs/QUERY.md THIRD-PARTY-NOTICES.md "$stage/$name/"
    install -m 644 src/qt/icon.png "$stage/$name/$id.png"
    install -m 644 LICENSE "$stage/$name/LICENSE.txt"
    # As release.ps1 does: no banner, and what is not in the archive is linked on GitHub.
    sed -e "s|^# !\[.*\](docs/seekling\.svg)|# Seekling $ver|" -e 's|docs/QUERY.md|QUERY.md|g' -e 's|](LICENSE)|](LICENSE.txt)|g' \
        -e "s#\(PERFORMANCE\|ARCHITECTURE\|ROADMAP\|CONTRIBUTING\|SECURITY\)\.md#https://github.com/PavluntiyJ/seekling/blob/v$ver/&#g" README.md > "$stage/$name/README.md"
    # The same bytes for the same files, whoever packs them.
    tar --sort=name --owner=0 --group=0 --numeric-owner --mode=go-w --mtime="@$(git log -1 --format=%ct)" -C "$stage" -cf - "$name" | gzip -n9 > "dist/$name.tar.gz"
    rm -rf "${stage:?}"
    ls -l "dist/$name.tar.gz"
}

case "${1:-}" in
    test) check ;;
    build) build ;;
    window) window ;;
    package) build; window; package ;;
    *) sed -n '2,8s/^# \{0,1\}//p' "$0"; exit 2 ;;
esac
