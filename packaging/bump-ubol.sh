#!/usr/bin/env bash
# Point packaging/ubol.pin at another uBlock Origin Lite release. Review the diff before committing.
#
#   packaging/bump-ubol.sh [VERSION]     VERSION defaults to the latest release
#
# Needs: curl, sha256sum.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RELEASES=https://github.com/uBlockOrigin/uBOL-home/releases

version="${1:-}"
if [ -z "$version" ]; then
  latest="$(curl -fsSL --retry 3 -o /dev/null -w '%{url_effective}' "$RELEASES/latest")"
  version="${latest##*/}"
fi
if ! [[ "$version" =~ ^[0-9]+(\.[0-9]+)+$ ]]; then
  echo "not a release version: $version" >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -fsSL --retry 3 -o "$TMP/ubol.zip" "$RELEASES/download/$version/uBOLite_$version.edge.zip"
sha="$(sha256sum < "$TMP/ubol.zip" | cut -d' ' -f1)"

printf 'UBOL_VERSION=%s\nUBOL_SHA256=%s\n' "$version" "$sha" > "$HERE/packaging/ubol.pin"
echo "packaging/ubol.pin: uBlock Origin Lite $version"
