#!/bin/sh
# Prints the version that people see. Cargo takes three numbers only, so the fourth, which counts the fork's own
# releases, stands behind a plus there: 0.3.1+2 in Cargo.toml is 0.3.1.2 everywhere else.
#   packaging/version.sh            0.3.1.2
#   packaging/version.sh --notes    what the changelog says about it
set -eu
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1 | tr + .)
case ${1:-} in
--notes) awk -v v="$version" '/^## / { on = $2 == v; next } on' CHANGELOG.md | sed '/./,$!d' ;;
*) echo "$version" ;;
esac
