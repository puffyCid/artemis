packer {
  required_plugins {
    qemu = {
      version = ">= 1.1.0"
      source  = "github.com/hashicorp/qemu"
    }
    vagrant = {
      version = ">= 1.0.0"
      source  = "github.com/hashicorp/vagrant"
    }
  }
}

variable "netbsd_release" {
  type        = string
  default     = "11.1"
  description = "NetBSD release (e.g. 11.1)"

  validation {
    condition     = contains(["11.1"], var.netbsd_release)
    error_message = "Supported netbsd_release values: 11.1."
  }
}

variable "arch" {
  type        = string
  default     = "amd64"
  description = "NetBSD arch: amd64 or aarch64"

  validation {
    condition     = contains(["amd64", "aarch64"], var.arch)
    error_message = "Supported arch values: amd64, aarch64."
  }
}

variable "headless" {
  type    = bool
  default = true
}

variable "accelerator" {
  type    = string
  default = "kvm"
}

variable "cpus" {
  type    = number
  default = 2
}

variable "memory" {
  type    = number
  default = 8192
}

variable "disk_size" {
  type    = string
  default = "20G"
}

variable "mirror" {
  type    = string
  default = "cdn.netbsd.org"
}

variable "iso_path" {
  type    = string
  default = ""
}

variable "iso_checksum" {
  type    = string
  default = ""
}

variable "packages" {
  type        = string
  default     = "git rsync sudo mozilla-rootcerts-openssl curl"
}

variable "create_vagrant_box" {
  type    = bool
  default = true
}

variable "root_password" {
  type    = string
  default = "vagrant"
}

variable "vagrant_password" {
  type    = string
  default = "vagrant"
}

variable "aarch64_firmware" {
  type    = string
  default = "/usr/share/AAVMF/AAVMF_CODE.fd"
}

variable "aarch64_firmware_vars" {
  type    = string
  default = "/usr/share/AAVMF/AAVMF_VARS.fd"
}

locals {
  ver_compact = replace(var.netbsd_release, ".", "")

  # ISO naming: amd64 vs aarch64 (https://wiki.netbsd.org/ports/evbarm)
  iso_arch = {
    amd64   = "amd64"
    aarch64 = "evbarm-aarch64"
  }[var.arch]

  iso_name = "NetBSD-${var.netbsd_release}-${local.iso_arch}.iso"

  cdn_iso_url  = "https://${var.mirror}/pub/NetBSD/NetBSD-${var.netbsd_release}/images/${local.iso_name}"
  cdn_checksum = "file:https://${var.mirror}/pub/NetBSD/NetBSD-${var.netbsd_release}/images/SHA512"

  iso_url      = var.iso_path != "" ? "file://${var.iso_path}" : local.cdn_iso_url
  iso_checksum = var.iso_path != "" ? var.iso_checksum : local.cdn_checksum

  qemu_by_arch = {
    amd64 = {
      binary   = "qemu-system-x86_64"
      machine  = "pc"
      use_uefi = false
    }
    aarch64 = {
      binary   = "qemu-system-aarch64"
      machine  = "virt"
      use_uefi = true
    }
  }

  qemu = local.qemu_by_arch[var.arch]

  pkg_arch = var.arch
  pkg_path = "https://${var.mirror}/pub/pkgsrc/packages/NetBSD/${local.pkg_arch}/${var.netbsd_release}/All"

  box_name   = "netbsd-${local.ver_compact}-${var.arch}"
  output_dir = "output-netbsd-${local.ver_compact}-${var.arch}"

  ssh_bootstrap = <<-EOT
    mkdir -p /home/vagrant/.ssh
    chmod 700 /home/vagrant/.ssh
    ftp -o /home/vagrant/.ssh/authorized_keys http://{{ .HTTPIP }}:{{ .HTTPPort }}/vagrant.pub
    chmod 600 /home/vagrant/.ssh/authorized_keys
    chown -R vagrant:vagrant /home/vagrant /home/vagrant/.ssh
    printf '%s\n' \
      'PubkeyAuthentication yes' \
      'PasswordAuthentication yes' \
      'KbdInteractiveAuthentication no' \
      'ChallengeResponseAuthentication no' \
      'UsePAM no' >> /etc/ssh/sshd_config
  EOT
}

source "qemu" "netbsd" {
  iso_url      = local.iso_url
  iso_checksum = local.iso_checksum

  qemu_binary  = local.qemu.binary
  machine_type = local.qemu.machine

  headless         = var.headless
  accelerator      = var.accelerator
  cpus             = var.cpus
  memory           = var.memory
  disk_size        = var.disk_size
  disk_interface   = "virtio"
  net_device       = "virtio-net"
  format           = "qcow2"
  output_directory = local.output_dir
  vm_name          = "box.img"

  firmware = local.qemu.use_uefi ? var.aarch64_firmware : ""
  http_content = {
    "/vagrant.pub" = file("${path.root}/http/netbsd/vagrant.pub")
  }
  boot_wait = var.arch == "aarch64" ? "60s" : "40s"

  boot_steps = [
    ["<enter><wait5>", "Boot installer / English messages"],
    ["<enter><wait5>", "Keyboard type: unchanged"],
    ["a<enter><wait5>", "Install NetBSD to hard disk"],
    ["b<enter><wait5>", "Continue: Yes"],
    ["a<enter><wait5>", "Select disk (ld0)"],
    ["a<enter><wait5>", "Guid Partition Table (GPT)"],
    ["a<enter><wait5>", "This is the correct geometry"],
    ["b<enter><wait5>", "Use default partition sizes"],
    ["x<enter><wait5>", "Partition sizes ok"],
    ["b<enter><wait5>", "Continue: Yes"],
    ["a<enter><wait5>", "Use default bootblocks (not serial)"],
    ["a<enter><wait5>", "Installation type: full/default sets as offered"],
    ["a<enter><wait5>", "Install from CD-ROM / install image media"],
    ["<wait150>", "Extract sets (may need to tune for your network/disk)"],
    ["<enter><wait75>", "Continue to extract sets"],
    ["<enter><wait5>", "Continue after install"],
    ["${var.root_password}<enter><wait3>", "Root password"],
    ["${var.root_password}<enter><wait3>", "Root password confirm"],
    ["${var.root_password}<enter><wait5>", "Root password retype"],
    ["x<enter><wait5>", "Skip weak-password / entropy warning if shown"],
    ["o<enter><wait5>", "Add a user"],
    ["vagrant<enter><wait3>", "Username"],
    ["a<enter><wait3>", "Add to group wheel: Yes"],
    ["a<enter><wait3>", "Shell: sh (or default)"],
    ["${var.vagrant_password}<enter><wait3>", "User password"],
    ["${var.vagrant_password}<enter><wait3>", "User password confirm"],
    ["${var.vagrant_password}<enter><wait5>", "User password retype"],
    ["g<enter><wait5>", "Enable sshd"],
    ["a<enter><wait5>", "Configure network"],
    ["a<enter><wait5>", "First interface (vioif0)"],
    ["<enter><wait3>", "Network media type: default"],
    ["a<enter><wait60>", "Perform autoconfiguration: Yes"],
    ["netbsd<enter><wait3>", "Hostname"],
    ["<enter><wait3>", "DNS domain: default/empty"],
    ["a<enter><wait5>", "Network info OK: Yes"],
    ["a<enter><wait5>", "Install network config in /etc: Yes"],
    ["x<enter><wait5>", "Finished configuring"],
    ["<enter><wait5>", "Continue"],
    # Bootstrap SSH
    ["e<enter><wait5>", "Utility menu"],
    ["a<enter><wait5>", "Run /bin/sh"],
    ["${replace(local.ssh_bootstrap, "\n", "; ")}<enter><wait5>", "sshd + vagrant authorized_keys"],
    ["exit<enter><wait5>", "Leave shell"],
    ["x<enter><wait5>", "Exit utility menu"],
    ["d<enter><wait30>", "Reboot"],
  ]

  ssh_username         = "vagrant"
  ssh_private_key_file = "${path.root}/http/netbsd/vagrant"
  ssh_timeout          = "45m"
  shutdown_command     = "sudo -n /sbin/shutdown -p now"

}

build {
  sources = ["source.qemu.netbsd"]

  provisioner "shell" {
    execute_command = "chmod +x {{ .Path }}; env {{ .Vars }} {{ .Path }}"
    inline = [
      # vagrant user (skip creation if sysinst already added it)
      "id vagrant >/dev/null 2>&1 || useradd -m -G wheel -s /bin/sh vagrant",
      "echo '${var.vagrant_password}\n${var.vagrant_password}' | passwd vagrant",

      "mkdir -p /home/vagrant/.ssh",
      "chmod 0700 /home/vagrant/.ssh",
      "ftp -o /home/vagrant/.ssh/authorized_keys https://raw.githubusercontent.com/hashicorp/vagrant/v2.4.3/keys/vagrant.pub",
      "chmod 0600 /home/vagrant/.ssh/authorized_keys",
      "chown -R vagrant:vagrant /home/vagrant/.ssh",

      "mozilla-rootcerts install || true",
      "export PKG_PATH='${local.pkg_path}'",
      "pkg_add pkgin || true",
      "pkgin -y update",
      "pkgin -y install ${var.packages}",

      "mkdir -p /usr/pkg/etc/sudoers.d",
      "echo 'vagrant ALL=(ALL) NOPASSWD: ALL' > /usr/pkg/etc/sudoers.d/vagrant",
      "chmod 0440 /usr/pkg/etc/sudoers.d/vagrant",

      # rustup and just amd64 NetBSD
      "su - vagrant -c 'curl --proto \"=https\" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable'",
      "su - vagrant -c '. \"$$HOME/.cargo/env\" && cargo install just'",
      "grep -q .cargo/bin /home/vagrant/.profile || echo 'export PATH=\"$$HOME/.cargo/bin:$$PATH\"' >> /home/vagrant/.profile",
      "chown vagrant:vagrant /home/vagrant/.profile",
    ]
  }

  dynamic "post-processor" {
    for_each = var.create_vagrant_box ? [1] : []
    labels   = ["vagrant"]
    content {
      keep_input_artifact = false
      output              = "./boxes/${local.box_name}.box"
      provider_override   = "libvirt"
    }
  }
}