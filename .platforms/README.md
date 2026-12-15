# Packer Templates

Experimental [packer](https://developer.hashicorp.com/packer) templates for building VMs to compile Artemis on niche platforms like BSD.

Requires a Linux host with QEMU/KVM and [libvirt](https://en.wikipedia.org/wiki/Libvirt), [packer](https://developer.hashicorp.com/packer), and [vagrant](https://www.vagrantup.com/) (libvirt provider).

## OpenBSD

Supports selecting **release** and **arch** at build time. Recommend to select native CPU host, otherwise QEMU emulation is used and it will be slow.

- amd64 laptop → `arch=amd64` + `accelerator=kvm`
- arm64 laptop → `arch=arm64` + `accelerator=kvm`

From `.platforms/`:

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

### Compile Artemis

1. vagrant box add --name artemis-openbsd ./boxes/openbsd-80.box
2. vagrant up openbsd
3. vagrant ssh openbsd
4. just cli or just slim

## NetBSD

Supports selecting **release** and **arch** at build time. Recommend to select native CPU host, otherwise QEMU emulation is used and it will be slow.

- amd64 laptop → `arch=amd64` + `accelerator=kvm`
- arm64 laptop → `arch=arm64` + `accelerator=kvm`

From `.platforms/`:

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