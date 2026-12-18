# Packer Templates

Experimental [packer](https://developer.hashicorp.com/packer) templates for building VMs to compile Artemis on niche platforms like BSD.

Requires a Linux host with QEMU/KVM and [libvirt](https://en.wikipedia.org/wiki/Libvirt), [packer](https://developer.hashicorp.com/packer), and [vagrant](https://www.vagrantup.com/) (libvirt provider).


# Auto Building Artemis or Vagrant Boxes

A simple just command and bash script is available to automate building of several Vagrant boxes

- assemble.sh - bash script to build boxes and artemis

1. `just assemble box openbsd` builds the OpenBSD Vagrant box
2. `just assemble build openbsd` builds artemis for OpenBSD. If the OpenBSD box is not available then the box will be built too.

You can view the assemble.sh script help menu with `just assemble`

```
usage: .platforms/assemble.sh [--dry-run] [--arch <arch>] [--version <version>] box <openbsd|netbsd> [arch]
       .platforms/assemble.sh [--dry-run] [--arch <arch>] [--version <version>] build <openbsd|netbsd> [recipe]
       .platforms/assemble.sh [--dry-run] [--arch <arch>] [--version <version>] down <openbsd|netbsd>

Flags control box, build, or down.
Script defaults to host info for arch.
Version selects the OS version.
recipe should be one of: cli slim tiny duck.
build requires the box from: ./.platforms/assemble.sh box <os>
```

## OpenBSD

You can build an OpenBSD Vagrant box using the `openbsd.pkr.hcl` file provided. Both Intel and ARM platforms *should* be supported.

There is an OpenBSD auto-installer that will setup the OpenBSD instance.

```bash
packer init openbsd.pkr.hcl
packer validate -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl openbsd.pkr.hcl

# amd64 laptop (default is OpenBSD 8.0)
packer build -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl openbsd.pkr.hcl

# If using an arm64 laptop
packer build -var-file=http/openbsd/openbsd-arm64.pkrvars.hcl openbsd.pkr.hcl

# Pick specific release
packer build -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl -var openbsd_release=8.0 openbsd.pkr.hcl

# Local ISO file
packer build \
  -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl \
  -var iso_path=/path/to/install80.iso \
  -var iso_checksum=sha256:YOUR_SHA256 \
  openbsd.pkr.hcl

# Debug autoinstall template
packer build -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl -var headless=false openbsd.pkr.hcl

# Skip .box packaging while testing packer file
packer build -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl -var create_vagrant_box=false openbsd.pkr.hcl
```

## NetBSD

You can build a NetBSD Vagrant box using the `netbsd.pkr.hcl` file provided. Both Intel and ARM platforms *should* be supported.

There is a NetBSD bootstrap script that will setup the NetBSD instance.

```bash
packer init netbsd.pkr.hcl
packer validate -var-file=http/netbsd/netbsd-amd64.pkrvars.hcl netbsd.pkr.hcl

# amd64 laptop (default is netbsd 11.1)
packer build -var-file=http/netbsd/netbsd-amd64.pkrvars.hcl netbsd.pkr.hcl

# Pick specific release
packer build -var-file=http/netbsd/netbsd-amd64.pkrvars.hcl -var netbsd=11.0 netbsd.pkr.hcl

# Local ISO file
packer build \
  -var-file=http/netbsd/netbsd-amd64.pkrvars.hcl \
  -var iso_path=/path/to/netbsd11.1.iso \
  -var iso_checksum=sha256:YOUR_SHA256 \
  netbsd.pkr.hcl

# Debug install
packer build -var-file=http/netbsd/netbsd-amd64.pkrvars.hcl -var headless=false netbsd.pkr.hcl

# Skip .box packaging while testing packer file
packer build -var-file=http/netbsd/netbsd-amd64.pkrvars.hcl -var create_vagrant_box=false netbsd.pkr.hcl
```


## Compile Artemis

1. vagrant box add --name {box name} ./boxes/{box name}.box
2. vagrant up {box name}
3. vagrant ssh {box name}
4. just cli or just slim