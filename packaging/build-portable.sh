#!/bin/sh
# Builds a release tarball with a prebuilt binary, so target machines need no Rust.
#
# Linked against glibc 2.31 (via cargo-zigbuild): runs on x86_64 Ubuntu 20.04+, Debian 11+,
# Arch and other distributions from 2020 onwards. The only link-time dependency besides libc
# is libasound.so.2; graphics libraries are loaded at run time.
#
# Requirements: cargo, cargo-zigbuild, zig (or mise), ALSA headers.
set -eu

cd "$(dirname "$0")/.."
TARGET=x86_64-unknown-linux-gnu
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

if zig version >/dev/null 2>&1; then
    cargo zigbuild --release --locked --target "$TARGET.2.31"
elif command -v mise >/dev/null 2>&1; then
    mise exec zig@0.14 -- cargo zigbuild --release --locked --target "$TARGET.2.31"
else
    echo "zig not found: install zig or mise" >&2
    exit 1
fi

NAME="rustamp-$VERSION-x86_64-linux"
rm -rf "dist/$NAME"
mkdir -p "dist/$NAME/packaging"
cp "target/$TARGET/release/rustamp" install.sh README.md README.pl.md LICENSE "dist/$NAME/"
cp packaging/rustamp.desktop packaging/rustamp.svg "dist/$NAME/packaging/"
tar -C dist -czf "dist/$NAME.tar.gz" "$NAME"
echo "Created dist/$NAME.tar.gz"
