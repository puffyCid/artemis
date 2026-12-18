#!/bin/sh
# Build an OpenBSD package for artemis. Run from the repo root on OpenBSD.
# Requires target/release-action/artemis binary
set -euo pipefail

if [ "$(uname -s)" != OpenBSD ]; then
  echo "openbsd/build.sh must run on OpenBSD" >&2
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
  "$stage/usr/bin" \
  "$stage/usr/share/man/man1" \
  "$stage/usr/share/doc/artemis"

install -m 755 "$bin" "$stage/usr/bin/artemis"
install -m 644 .packages/artemis.man "$stage/usr/share/man/man1/artemis.1"
install -m 644 README.md "$stage/usr/share/doc/artemis/README.md"
install -m 644 LICENSE "$stage/usr/share/doc/artemis/LICENSE"

comment=$(cat .packages/openbsd/+COMMENT)

cat > "$plist" <<EOF
@cwd /usr
bin/artemis
share/man/man1/artemis.1
share/doc/artemis/README.md
share/doc/artemis/LICENSE
EOF

# OpenBSD pkg name conventions
# https://man.openbsd.org/packages-specs.7
pkg_create_name="artemis-${ver}.tgz"
pkg_create_file="target/release-action/${pkg_create_name}"
pkg_file="target/release-action/artemis-v${ver}.${triple}.tgz"


pkg_create \
  -p /usr \
  -f "$plist" \
  -d .packages/openbsd/+DESC \
  -D "COMMENT=${comment}" \
  -D "MAINTAINER=puffyCid" \
  -B "$stage" \
  "$pkg_create_file"

mv -f "$pkg_create_file" "$pkg_file"

echo "package: ${pkg_file}"
echo "Install: rename to ${pkg_create_name} and 'doas pkg_add -D unsigned ./${pkg_create_name}'"