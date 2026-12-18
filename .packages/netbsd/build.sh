#!/bin/sh
# Build a NetBSD package for artemis. Run from the repo root on NetBSD.
# Requires target/release-action/artemis
set -euo pipefail

if [ "$(uname -s)" != NetBSD ]; then
  echo "netbsd/build.sh must run on NetBSD" >&2
  exit 1
fi

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
cd "$repo_root"

bin=target/release-action/artemis
if [ ! -f "$bin" ]; then
  echo "missing ${bin}; build with just _bsd_release first" >&2
  exit 1
fi

if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck source=/dev/null
  . "$HOME/.cargo/env"
fi

ver=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
if [ -z "$ver" ]; then
  echo "could not read version from Cargo.toml" >&2
  exit 1
fi

triple=$(rustc -vV | sed -n 's/^host: //p' | tr -d '\r')
case "$triple" in
  *[!A-Za-z0-9_-]*|"") echo "unexpected rustc host: '${triple}'" >&2; exit 1 ;;
esac

pkg_name="artemis-v${ver}.${triple}"
pkg_file="target/release-action/${pkg_name}.tgz"

stage=$(mktemp -d)
plist=$(mktemp)
trap 'rm -rf "$stage" "$plist"' EXIT

mkdir -p \
  "$stage/bin" \
  "$stage/share/man/man1" \
  "$stage/share/doc/artemis"

install -m 755 "$bin" "$stage/bin/artemis"
install -m 644 .packages/artemis.man "$stage/share/man/man1/artemis.1"
install -m 644 README.md "$stage/share/doc/artemis/README.md"
install -m 644 LICENSE "$stage/share/doc/artemis/LICENSE"

{
  echo bin/artemis
  echo share/man/man1/artemis.1
  echo share/doc/artemis/README.md
  echo share/doc/artemis/LICENSE
} > "$plist"

build_info=$(mktemp)
trap 'rm -rf "$stage" "$plist" "$build_info"' EXIT

{
  echo "OPSYS=$(uname -s)"
  echo "OS_VERSION=$(uname -r)"
  echo "MACHINE_ARCH=$(uname -p)"
  echo "PKGTOOLS_VERSION=$(pkg_info -V)"
} > "$build_info"


pkg_create \
  -c .packages/netbsd/+COMMENT \
  -d .packages/netbsd/+DESC \
  -f "$plist" \
  -I /usr \
  -p "$stage" \
  -B "$build_info" \
  "$pkg_file"

echo "package: ${pkg_file}"