#!/usr/bin/env bash
# Fetch the pinned uBlock Origin Lite release (packaging/ubol.pin), the Browser page's ad blocker,
# verify it and unpack it.
#
#   packaging/fetch-ubol.sh [DEST]     DEST defaults to target/ubol, where source builds look
#
# Needs: curl, sha256sum, unzip.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DEST="${1:-$HERE/target/ubol}"
# shellcheck source=ubol.pin
. <(tr -d '\r' < "$HERE/packaging/ubol.pin")
NAME="uBOLite_$UBOL_VERSION.edge.zip"
URL="https://github.com/uBlockOrigin/uBOL-home/releases/download/$UBOL_VERSION/$NAME"

if [ -d "$DEST" ] && [ -n "$(ls -A "$DEST")" ] && [ ! -f "$DEST/manifest.json" ]; then
  echo "$DEST exists and does not hold an extension" >&2
  exit 1
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
curl -fsSL --retry 3 -o "$TMP/$NAME" "$URL"
actual="$(sha256sum < "$TMP/$NAME" | cut -d' ' -f1)"
if [ "$actual" != "$UBOL_SHA256" ]; then
  echo "$NAME: SHA-256 is $actual, packaging/ubol.pin expects $UBOL_SHA256" >&2
  exit 1
fi

rm -rf "$DEST"
mkdir -p "$DEST"
unzip -q "$TMP/$NAME" -d "$DEST"
for file in manifest.json LICENSE.txt; do
  [ -f "$DEST/$file" ] || { echo "$NAME has no $file" >&2; exit 1; }
done
echo "uBlock Origin Lite $UBOL_VERSION at $DEST"
