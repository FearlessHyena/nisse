#!/usr/bin/env bash
# Makes the .deb (Debian, Ubuntu, Mint, Pop!_OS) from the tarball. Runs on Debian or Ubuntu: it needs
# dpkg-deb and dpkg-shlibdeps (package dpkg-dev).
#
#   packaging/deb/build.sh TARBALL OUT_DIR VERSION
#
# Environment: PACKAGER ("Name <email>", the Maintainer field), HOMEPAGE (the project's web page).
set -euo pipefail
tarball=$(realpath "${1:?TARBALL missing}")
out=$(realpath -m "${2:?OUT_DIR missing}")
version=${3:?VERSION missing}
: "${PACKAGER:?PACKAGER missing}" "${HOMEPAGE:?HOMEPAGE missing}"
arch=$(dpkg --print-architecture)
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

root=$work/root
mkdir -p "$root/usr" "$root/DEBIAN"
tar -xzf "$tarball" --strip-components=1 -C "$root/usr"

# The libraries the programs are linked to, as package names of this system (libc6, libfontconfig1, ...).
# dpkg-shlibdeps only runs next to a debian/control file, so it gets an empty one.
mkdir -p "$work/shlibs/debian"
touch "$work/shlibs/debian/control"
linked=$(cd "$work/shlibs" && dpkg-shlibdeps -O "$root/usr/bin/nisse" "$root/usr/bin/nisse-gui" |
  sed -n 's/^shlibs:Depends=//p')
[[ -n $linked ]] || { echo "dpkg-shlibdeps found no libraries" >&2; exit 1; }

# Added by hand: libraries nisse-gui loads while running (keyboard, OpenGL; Wayland or X11) and the tools
# Nisse runs (chattr/lsattr from e2fsprogs, curl). Wayland and X11 are only recommended: a desktop has one.
cat > "$root/DEBIAN/control" <<EOF
Package: nisse
Version: $version-1
Architecture: $arch
Maintainer: $PACKAGER
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $linked, libxkbcommon0, libegl1 | libgl1, e2fsprogs, curl
Recommends: libwayland-client0, libwayland-egl1, libx11-6, libx11-xcb1, libxcursor1, libxi6, libxrender1, libxkbcommon-x11-0, udisks2, xdg-utils
Suggests: python3
Section: games
Priority: optional
Homepage: $HOMEPAGE
Description: Moves Windows games and saves to Linux
 Nisse restores Windows game saves from Ludusavi backups into Steam's Proton
 folders, copies games from a Windows drive into a Steam library, and
 prepares a game's Windows folder without starting the game.
 .
 Comes with a desktop app (nisse-gui) and a command line (nisse).
 python3 is only needed for umu-launcher, which the app can download.
EOF

mkdir -p "$out"
dpkg-deb --root-owner-group --build "$root" "$out/nisse_${version}-1_$arch.deb"
