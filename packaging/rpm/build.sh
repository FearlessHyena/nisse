#!/usr/bin/env bash
# Makes the .rpm from the tarball. Runs where rpmbuild is installed (e.g. a Fedora container).
#
#   packaging/rpm/build.sh TARBALL OUT_DIR VERSION
#
# Environment: PACKAGER ("Name <email>"), HOMEPAGE (the project's web page).
# _rpmformat 4: RPM 6 makes its new v6 format by default, which older rpm versions can't fully read;
# format 4 is the one every rpm reads (older rpm versions ignore this setting).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
tarball=$(realpath "${1:?TARBALL missing}")
out=$(realpath -m "${2:?OUT_DIR missing}")
version=${3:?VERSION missing}
: "${PACKAGER:?PACKAGER missing}" "${HOMEPAGE:?HOMEPAGE missing}"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/tree" "$out"
tar -xzf "$tarball" --strip-components=1 -C "$work/tree"
rpmbuild -bb "$here/nisse.spec" \
  --define "_topdir $work/rpmbuild" \
  --define "_rpmdir $out" \
  --define "_build_name_fmt %%{NAME}-%%{VERSION}-%%{RELEASE}.%%{ARCH}.rpm" \
  --define "_rpmformat 4" \
  --define "pkg_version $version" \
  --define "pkg_packager $PACKAGER" \
  --define "pkg_homepage $HOMEPAGE" \
  --define "pkg_tree $work/tree"
