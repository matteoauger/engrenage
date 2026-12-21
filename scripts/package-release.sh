#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 3 || ! -f "$1" || ! -f "$2/index.html" ]]; then
    echo "usage: package-release.sh BINARY DIST OUTPUT.tar.gz (binary and dist/index.html must exist)" >&2
    exit 1
fi

binary=$(realpath "$1")
dist=$(realpath "$2")
output=$(realpath -m "$3")
mkdir -p "$(dirname "$output")"
staging=$(mktemp -d)
trap 'rm -rf "$staging"' EXIT
mkdir -p "$staging/engrenage/web"
cp "$binary" "$staging/engrenage/engrenage"
cp -a "$dist" "$staging/engrenage/web/dist"
tar -czf "$output" -C "$staging" engrenage
echo "$output"
