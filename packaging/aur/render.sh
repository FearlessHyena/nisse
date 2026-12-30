#!/usr/bin/env bash
# Fills in the AUR package files (PKGBUILD.in -> PKGBUILD) for one version.
#
#   packaging/aur/render.sh OUT_DIR VERSION REPO_URL [TARBALL]
#
# Writes OUT_DIR/nisse, OUT_DIR/nisse-bin and OUT_DIR/nisse-git, each with a PKGBUILD.
# REPO_URL is the project's GitHub page (no .git). TARBALL, if given, is the release tarball: nisse-bin
# gets its checksum. Without it nisse-bin's checksum stays SKIP, like the source package's, and the AUR
# workflow fills both in from the published release (updpkgsums).
# The @DEPENDS@ line becomes depends.in (depends and optdepends, the same for all three packages).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
out=${1:?OUT_DIR missing}
version=${2:?VERSION missing}
url=${3:?REPO_URL missing}
sum=SKIP
[[ -z ${4:-} ]] || sum=$(sha256sum "$4" | cut -d' ' -f1)

for pkg in nisse nisse-bin nisse-git; do
  mkdir -p "$out/$pkg"
  sed -e "/^@DEPENDS@\$/{r $here/depends.in" -e 'd}' \
    -e "s|@VERSION@|$version|g" -e "s|@URL@|$url|g" -e "s|@BIN_SHA256@|$sum|g" \
    "$here/$pkg/PKGBUILD.in" > "$out/$pkg/PKGBUILD"
  if grep -n '@[A-Z0-9_]*@' "$out/$pkg/PKGBUILD"; then
    echo "$pkg: a placeholder above wasn't filled in" >&2
    exit 1
  fi
done
