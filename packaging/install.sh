#!/usr/bin/env bash
# Puts Nisse's files into a folder tree. Every package is made from this one list of files.
#
#   packaging/install.sh BIN_DIR DEST_DIR [PREFIX]
#
# BIN_DIR holds the built programs nisse and nisse-gui (e.g. target/release).
# DEST_DIR is the root of the tree to fill (e.g. a package's staging folder).
# PREFIX is where the files go inside it: /usr by default, "" for the tarball (bin/, share/ at the top).
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
bin=${1:?BIN_DIR missing}
dest=${2:?DEST_DIR missing}
prefix=${3-/usr}
root=$dest$prefix

install -Dm755 "$bin/nisse" "$root/bin/nisse"
install -Dm755 "$bin/nisse-gui" "$root/bin/nisse-gui"
install -Dm644 "$repo/crates/nisse-gui/data/nisse-gui.desktop" "$root/share/applications/nisse-gui.desktop"
install -Dm644 "$repo/crates/nisse-gui/ui/images/icons/app.svg" "$root/share/icons/hicolor/scalable/apps/nisse-gui.svg"
install -Dm644 "$repo/README.md" "$root/share/doc/nisse/README.md"
install -Dm644 "$repo/LICENSE" "$root/share/doc/nisse/LICENSE"
