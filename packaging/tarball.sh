#!/usr/bin/env bash
# Makes the tarball every other package is made from: nisse-VERSION-x86_64-linux.tar.gz with one folder
# nisse-VERSION/ holding bin/ and share/. Unpacked into ~/.local it works as it is:
#   tar -xzf nisse-VERSION-x86_64-linux.tar.gz --strip-components=1 -C ~/.local
#
#   packaging/tarball.sh BIN_DIR OUT_DIR VERSION
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
bin=${1:?BIN_DIR missing}
out=${2:?OUT_DIR missing}
version=${3:?VERSION missing}
name=nisse-$version
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

"$here/install.sh" "$bin" "$work/$name" ""
mkdir -p "$out"
# Files owned by root (not the build user) and in a fixed order.
tar --sort=name --owner=0 --group=0 --numeric-owner -C "$work" -czf "$out/$name-x86_64-linux.tar.gz" "$name"
echo "$out/$name-x86_64-linux.tar.gz"
