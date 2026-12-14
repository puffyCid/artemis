# Packer Templates

Experimental [packer](https://developer.hashicorp.com/packer) for building VMs to compile artemis. These templates are useful if you want to compile artemis on niche platforms like BSD.

All steps assume you are on a Linux host system with [libvirt](https://en.wikipedia.org/wiki/Libvirt) library and QEMU installed

Sample setup steps:

1. Install [packer](https://developer.hashicorp.com/packer) and [vagrant](https://developer.hashicorp.com/vagrant)
2. Initialize the target template with packer. `packer init openbsd.pkr.hcl`
3. Validate the target template with packer. `packer validate openbsd.pkr.hcl`
4. Build the Vagrant box. `packer build openbsd.pkr.hcl`
5. Once the box is built, add it locally. `vagrant box add --name artemis-openbsd ./boxes/openbsd-78.box`
6. Initialize the box from repo root directory. `vagrant init artemis-openbsd`
7. Start the box from repo root directory. `vagrant up --name artemis-openbsd`
8. SSH into the the box. `vagrant ssh openbsd`
10. Compile for OpenBSD. `just slim`

# Packer Templates

Experimental [packer](https://developer.hashicorp.com/packer) templates for building VMs to compile Artemis on niche platforms like BSD.

Requires a Linux host with QEMU/KVM and [libvirt](https://en.wikipedia.org/wiki/Libvirt), [packer](https://developer.hashicorp.com/packer), and [vagrant](https://www.vagrantup.com/) (libvirt provider).

## OpenBSD

Supports selecting **release** and **arch** at build time. Recommend to use native CPU host, other QEMU emulation is required and will be slow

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
  -var-file=openbsd-amd64.pkrvars.hcl \
  -var iso_path=/path/to/install80.iso \
  -var iso_checksum=sha256:YOUR_SHA256 \
  openbsd.pkr.hcl

# Debug autoinstall template
packer build -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl -var headless=false openbsd.pkr.hcl

# Skip .box packaging while testing packer file
packer build -var-file=http/openbsd/openbsd-amd64.pkrvars.hcl -var create_vagrant_box=false openbsd.pkr.hcl
```

## Compile Artemis

1. vagrant box add --name artemis-openbsd ./boxes/openbsd-80.box
2. vagrant up openbsd
3. vagrant ssh openbsd
4. just cli or just slim