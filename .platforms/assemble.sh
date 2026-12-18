#!/bin/bash

# https://gist.github.com/mohanpedala/1e2ff5661761d3abd0385e8223e16425
set -euo pipefail

GUEST_DIR=/home/vagrant/artemis
RECIPES="cli slim tiny duck _bsd_release"
PROFILE_DIR=release-action
guest_prelude='if [ -f "$HOME/.cargo/env" ]; then . "$HOME/.cargo/env"; fi'

repo_root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$repo_root"

dry_run=0
arch_override=
version_override=
version=
recipe=

# Very simple cli doc
usage() {
  cat >&2 <<'EOF'
usage: .platforms/assemble.sh [--dry-run] [--arch <arch>] [--version <version>] box <openbsd|netbsd> [arch]
       .platforms/assemble.sh [--dry-run] [--arch <arch>] [--version <version>] build <openbsd|netbsd> [recipe]
       .platforms/assemble.sh [--dry-run] [--arch <arch>] [--version <version>] package <openbsd|netbsd> [recipe]
       .platforms/assemble.sh [--dry-run] [--arch <arch>] [--version <version>] down <openbsd|netbsd>

Assemble options are: box, build, package, or down.
Version specifies the OS version. (Optional)
Recipe options: cli slim tiny duck.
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

# Packer var-files are relative to .platforms/.
packer_run() {
  if [ "$dry_run" -eq 1 ]; then
    printf '+ (cd %q &&' .platforms
    printf ' %q' "$@"
    printf ')\n'
    return 0
  fi
  ( cd .platforms && "$@" )
}

# Vagrantfile reads *_BOX and *_MACHINE when it loads.
vagrant_run() {
  run env "${box_env}=${box_name}" "${machine_env}=${machine}" vagrant "$@"
}

# Crete the Vagrant box using packer
packer_build() {
  packer_run packer init "${os}.pkr.hcl"
  packer_run packer build \
    -var-file="$var_file" \
    -var "arch=${pkr_arch}" \
    -var "${release_var}=${version}" \
    "${os}.pkr.hcl"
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

# Load defaults
load_platform() {
  os=$1
  local raw=${2:-$(uname -m)}
  local default_version supported_versions

  case "$os" in
    openbsd)
      default_version=8.0
      supported_versions="8.0"
      machine_env=OPENBSD_MACHINE
      box_env=OPENBSD_BOX
      release_var=openbsd_release
      ;;
    netbsd)
      default_version=11.1
      supported_versions="11.1"
      machine_env=NETBSD_MACHINE
      box_env=NETBSD_BOX
      release_var=netbsd_release
      ;;
    *)
      echo "unsupported os ${os} (expected openbsd or netbsd)" >&2
      exit 1
      ;;
  esac

  version=${version_override:-$default_version}
  case " ${supported_versions} " in
    *" ${version} "*) ;;
    *)
      echo "unsupported version ${version} for ${os} (supported: ${supported_versions})" >&2
      exit 1
      ;;
  esac

  pkr_arch=$(packer_arch "$os" "$raw")
  ver=${version//./}
   if [ -n "$version_override" ] && [ "$version" != "$default_version" ]; then
    machine="${os}"
   else
    machine=$os
   fi
  machine="${os}"
  template=".platforms/${os}.pkr.hcl"
  var_file="http/${os}/${os}-${pkr_arch}.pkrvars.hcl"
  box_file="${os}.box"
  box_name="artemis-${os}"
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

# Show dry run results
show_platform() {
  printf 'action:    %s\n' "$1"
  printf 'os:        %s\n' "$os"
  printf 'version:   %s\n' "$version"
  printf 'machine:   %s=%s\n' "$machine_env" "$machine"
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

box_installed() {
  local list
  list=$(vagrant box list) || exit 1
  printf '%s\n' "$list" | awk '{print $1}' | grep -qx "$box_name"
}

# Create Vagrant box via Packer
cmd_box() {
  load_platform "$1" "$arch_override"
  if [ "$dry_run" -eq 1 ]; then
    show_platform box
    packer_build
    run vagrant box add --provider libvirt --name "$box_name" "$box_path"
    return 0
  fi
  if box_installed; then
    echo "box ${box_name} already installed"
    return 0
  fi
  # Re-run of a finished packer build only registers the file.
  # vagrant box remove <name> to force packer to run again.
  if [ ! -f "$box_path" ]; then
    packer_build
  fi
  if [ ! -f "$box_path" ]; then
    echo "packer did not write ${box_path}" >&2
    exit 1
  fi
  run vagrant box add --provider libvirt --name "$box_name" "$box_path"
}

# Compile artemis on specified box
# Will also try to build the box if not found
cmd_build() {
  recipe=${2:-_bsd_release}
  case " ${RECIPES} " in
    *" ${recipe} "*) ;;
    *)
      echo "recipe must be one of: ${RECIPES}" >&2
      exit 1
      ;;
  esac
  load_platform "$1" "$arch_override"

  local profile_dir guest_bin
  case "$recipe" in
    _bsd_release)
      profile_dir=release-action
      guest_bin=target/release-action/artemis
      ;;
    *)
      profile_dir=release
      guest_bin=target/release/artemis
      ;;
  esac

  local guest_cmd
  guest_cmd="cd ${GUEST_DIR} && ${guest_prelude} && just ${recipe}"

  if [ "$dry_run" -eq 1 ]; then
    show_platform build
    vagrant_run up "$machine" --provider libvirt
    vagrant_run rsync "$machine"
    vagrant_run ssh "$machine" -c "$guest_cmd"
    printf '+ scp %s:%s/%s -> target/%s-%s/<triple>/%s/artemis\n' \
      "$machine" "$GUEST_DIR" "$guest_bin" "$os" "$version" "$profile_dir"
    return 0
  fi

  if ! box_installed; then
    echo "box ${box_name} is missing; building it"
    cmd_box "$os"
  fi

  echo "building ${recipe} on ${box_name}"
  vagrant_run up "$machine" --provider libvirt
  vagrant_run rsync "$machine"
  vagrant_run ssh "$machine" -c "$guest_cmd"

  local cfg rustc_v triple dest
  cfg=$(mktemp)
  env "${box_env}=${box_name}" "${machine_env}=${machine}" vagrant ssh-config "$machine" > "$cfg"

  rustc_v=$(ssh -F "$cfg" "$machine" "${guest_prelude}; rustc -vV")
  triple=$(printf '%s\n' "$rustc_v" | sed -n 's/^host: //p' | tr -d '\r')
  case "$triple" in
    *[!A-Za-z0-9_-]*|"")
      rm -f "$cfg"
      echo "unexpected rustc host triple: '${triple}'" >&2
      exit 1
      ;;
    *-*-*) ;;
    *)
      rm -f "$cfg"
      echo "unexpected rustc host triple: '${triple}'" >&2
      exit 1
      ;;
  esac

  dest="target/${os}-${version}/${triple}/${profile_dir}"
  mkdir -p "$dest"
  run scp -q -F "$cfg" "${machine}:${GUEST_DIR}/${guest_bin}" "${dest}/artemis"
  rm -f "$cfg"
  echo "binary is located at: ${dest}/artemis"
}

# Build an OpenBSD/NetBSD package on the guest and copy it to the host.
cmd_package() {
  # Release packages always use the CI profile.
  load_platform "$1" "$arch_override"

  local pkg_recipe
  case "$os" in
    openbsd) pkg_recipe=_package_openbsd ;;
    netbsd)  pkg_recipe=_package_netbsd ;;
  esac

  local guest_pkg_cmd
  guest_pkg_cmd="cd ${GUEST_DIR} && ${guest_prelude} && just ${pkg_recipe}"

  if [ "$dry_run" -eq 1 ]; then
    show_platform package
    printf '+ cmd_build %s _bsd_release\n' "$os"
    vagrant_run ssh "$machine" -c "$guest_pkg_cmd"
    printf '+ scp package + binary under target/%s-%s/<triple>/release-action/\n' \
      "$os" "$version"
    return 0
  fi

  cmd_build "$1" _bsd_release

  echo "packaging with 'just ${pkg_recipe}' on ${box_name}"
  vagrant_run ssh "$machine" -c "$guest_pkg_cmd"

  local cfg rustc_v triple dest ver pkg_file
  cfg=$(mktemp)
  env "${box_env}=${box_name}" "${machine_env}=${machine}" vagrant ssh-config "$machine" > "$cfg"

  rustc_v=$(ssh -F "$cfg" "$machine" "${guest_prelude}; rustc -vV")
  triple=$(printf '%s\n' "$rustc_v" | sed -n 's/^host: //p' | tr -d '\r')
  case "$triple" in
    *[!A-Za-z0-9_-]*|"")
      rm -f "$cfg"
      echo "unexpected rustc host triple: '${triple}'" >&2
      exit 1
      ;;
    *-*-*) ;;
    *)
      rm -f "$cfg"
      echo "unexpected rustc host triple: '${triple}'" >&2
      exit 1
      ;;
  esac

  ver=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
  if [ -z "$ver" ]; then
    rm -f "$cfg"
    echo "could not read version from Cargo.toml" >&2
    exit 1
  fi

  pkg_file="artemis-v${ver}.${triple}.tgz"
  dest="target/${os}-${version}/${triple}/release-action"
  mkdir -p "$dest"

  run scp -q -F "$cfg" \
    "${machine}:${GUEST_DIR}/target/release-action/${pkg_file}" \
    "${dest}/${pkg_file}"
  rm -f "$cfg"

  echo "binary is located at: ${dest}/artemis"
  echo "package is located at: ${dest}/${pkg_file}"
}

# Stops running Vagrant box
cmd_down() {
  load_platform "$1" "$arch_override"
  if [ "$dry_run" -eq 1 ]; then
    show_platform down
  fi
  vagrant_run halt "$machine"
}

while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) dry_run=1; shift ;;
    --arch)
      [ $# -ge 2 ] || usage
      arch_override=$2
      shift 2
      ;;
    --version)
      [ $# -ge 2 ] || usage
      version_override=$2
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

case "$os" in
  openbsd|netbsd) ;;
  *)
    echo "unsupported os ${os} (expected openbsd or netbsd)" >&2
    exit 1
    ;;
esac

case "$action" in
  box)
    if [ $# -gt 1 ]; then usage; fi
    if [ $# -eq 1 ]; then
      if [ -n "$arch_override" ]; then
        left=$(packer_arch "$os" "$arch_override")
        right=$(packer_arch "$os" "$1")
        if [ "$left" != "$right" ]; then
          echo "arch given twice: --arch ${arch_override} and ${1}" >&2
          exit 2
        fi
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
  package)
    [ $# -le 1 ] || usage
    cmd_package "$os"
    ;;
  *) usage ;;
esac