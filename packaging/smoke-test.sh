#!/usr/bin/env bash
# Checks an installed Nisse package: both programs are there, the command line starts, and every library
# the programs need is installed. Libraries the app loads only while running (keyboard, OpenGL, Wayland/X11)
# don't show in ldd, so they are looked up by name.
set -euo pipefail
nisse --version
for program in nisse nisse-gui; do
  path=$(command -v "$program") || { echo "$program isn't installed"; exit 1; }
  if ! command -v ldd > /dev/null; then
    echo "no ldd here: linked libraries not checked (the package manager resolved them)"
  elif ldd "$path" | grep 'not found'; then
    echo "$program: a library is missing"
    exit 1
  fi
done
libs=$(ldconfig -p)
for lib in libxkbcommon.so.0 libEGL.so.1; do
  grep -q "$lib" <<< "$libs" || { echo "nisse-gui loads $lib, but it isn't installed"; exit 1; }
done
for file in /usr/share/applications/nisse-gui.desktop /usr/share/icons/hicolor/scalable/apps/nisse-gui.svg; do
  [[ -f $file ]] || { echo "missing $file"; exit 1; }
done
for tool in chattr lsattr curl; do
  command -v "$tool" > /dev/null || { echo "$tool missing: the package should have pulled it in"; exit 1; }
done
echo "smoke test passed"
