#!/usr/bin/env bash
# Prints the version for the packages of this build.
#
#   packaging/version.sh [GIT_REF]        (GIT_REF defaults to $GITHUB_REF)
#
# A tag vX.Y.Z gives X.Y.Z and must match the version in Cargo.toml.
# Anything else gives X.Y.Z~git<commit time, UTC, to the second>.<commit>: the "~" makes package managers
# sort it before X.Y.Z, so bump the version in Cargo.toml right after each release. The time down to the
# second keeps two builds from the same day in order (otherwise the commit hash would decide).
set -euo pipefail
cd "$(dirname "$0")/.."
base=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
[[ -n $base ]] || { echo "no version in Cargo.toml" >&2; exit 1; }
ref=${1:-${GITHUB_REF:-}}
if [[ $ref == refs/tags/v* ]]; then
  tag=${ref#refs/tags/v}
  [[ $tag == "$base" ]] || { echo "tag v$tag doesn't match the version in Cargo.toml ($base)" >&2; exit 1; }
  echo "$base"
else
  stamp=$(TZ=UTC0 git log -1 --format=%cd --date=format-local:%Y%m%d%H%M%S)
  echo "$base~git$stamp.$(git rev-parse --short=7 HEAD)"
fi
