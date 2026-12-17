#!/usr/bin/env bash

# https://gist.github.com/mohanpedala/1e2ff5661761d3abd0385e8223e16425
set -euo pipefail

GUEST_DIR=/home/vagrant/artemis
RECIPES="cli slim tiny duck"

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

dry_run=0
arch_override=
recipe=

usage() {
  cat >&2 <<'EOF'
usage: .platforms/assemble.sh [--dry-run] [--arch <arch>] box <openbsd|netbsd> [arch]
       .platforms/assemble.sh [--dry-run] [--arch <arch>] build <openbsd|netbsd> [recipe]
       .platforms/assemble.sh [--dry-run] [--arch <arch>] down <openbsd|netbsd>

Script defaults to host info for arch.
openbsd: amd64, arm64. netbsd: amd64, aarch64.
recipe must be one of: cli slim tiny duck.
EOF
  exit 2
}

# Print a command during --dry-run. 
# Otherwise run commands for packer, vagrant, ssh, and scp.
run() {
  if [ "$dry_run" -eq 1 ]; then
    printf '+'
    printf ' %q' "$@"
    printf '\n'
    return 0
  fi
  "$@"
}

# Map a host or user arch onto the arch string in the Packer template.
packer_arch() {
  local os=$1
  local raw=$2
  case "$os:$raw" in
    openbsd:amd64|openbsd:x86_64) printf '%s\n' amd64 ;;
    openbsd:arm64|openbsd:aarch64) printf '%s\n' arm64 ;;
    netbsd:amd64|netbsd:x86_64) printf '%s\n' amd64 ;;
    netbsd:aarch64|netbsd:arm64) printf '%s\n' aarch64 ;;
    *)
      echo "unsupported arch ${raw} for ${os}" >&2
      return 1
      ;;
  esac
}

# Assign os machine release ver pkr_arch box_env box_name
#       template var_file box_file box_path details
load_platform() {
  os=$1
  local raw=${2:-$(uname -m)}

  case "$os" in
    openbsd)
      machine=openbsd
      release=8.0
      box_env=OPENBSD_BOX
      ;;
    netbsd)
      machine=netbsd
      release=11.1
      box_env=NETBSD_BOX
      ;;
    *)
      echo "unsupported os ${os} (expected openbsd or netbsd)" >&2
      exit 1
      ;;
  esac

  pkr_arch=$(packer_arch "$os" "$raw")
  ver=${release//./}
  template=".platforms/${os}.pkr.hcl"
  var_file="http/${os}/${os}-${pkr_arch}.pkrvars.hcl"
  box_file="${os}-${ver}-${pkr_arch}.box"
  box_name="artemis-${os}-${ver}-${pkr_arch}"
  box_path=".platforms/boxes/${box_file}"

  if [ ! -f "$template" ]; then
    echo "missing ${template}" >&2
    exit 1
  fi
  if [ ! -f ".platforms/${var_file}" ]; then
    echo "missing .platforms/${var_file}" >&2
    exit 1
  fi
}

show_platform() {
  printf 'action:    %s\n' "$1"
  printf 'os:        %s\n' "$os"
  printf 'machine:   %s\n' "$machine"
  printf 'release:   %s\n' "$release"
  printf 'arch:      %s\n' "$pkr_arch"
  printf 'box:       %s=%s\n' "$box_env" "$box_name"
  printf 'template:  %s\n' "$template"
  printf 'var_file:  .platforms/%s\n' "$var_file"
  printf 'box_file:  %s\n' "$box_path"
  printf 'guest_dir: %s\n' "$GUEST_DIR"
  if [ -n "$recipe" ]; then
    printf 'recipe:    %s\n' "$recipe"
  fi
  printf 'dry_run:   %s\n' "$dry_run"
}

cmd_box() {
  load_platform "$1" "$arch_override"
  show_platform box
}

cmd_build() {
  recipe=${2:-cli}
  case " ${RECIPES} " in
    *" ${recipe} "*) ;;
    *)
      echo "recipe must be one of: ${RECIPES}" >&2
      exit 1
      ;;
  esac
  load_platform "$1" "$arch_override"
  show_platform build
}

cmd_down() {
  load_platform "$1" "$arch_override"
  show_platform down
}

while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) dry_run=1; shift ;;
    --arch)
      [ $# -ge 2 ] || usage
      arch_override=$2
      shift 2
      ;;
    --) shift; break ;;
    -*) echo "unknown option: $1" >&2; usage ;;
    *) break ;;
  esac
done

[ $# -ge 2 ] || usage
action=$1
os=$2
shift 2

case "$action" in
  box)
    if [ $# -gt 1 ]; then usage; fi
    if [ $# -eq 1 ]; then
      if [ -n "$arch_override" ] && [ "$arch_override" != "$1" ]; then
        echo "arch given twice: --arch ${arch_override} and ${1}" >&2
        exit 2
      fi
      arch_override=$1
    fi
    cmd_box "$os"
    ;;
  build)
    [ $# -le 1 ] || usage
    cmd_build "$os" "${1:-cli}"
    ;;
  down)
    [ $# -eq 0 ] || usage
    cmd_down "$os"
    ;;
  *) usage ;;
esac