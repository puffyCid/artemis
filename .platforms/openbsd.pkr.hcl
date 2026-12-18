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

# OpenBSD typically does not have compatibility between releases
# A binary compiled on version 8.0 will not work on 8.1, 9.0, etc
# https://github.com/rust-lang/rustup/issues/2168
# https://github.com/golang/go/issues/15227#issuecomment-218500051
variable "openbsd_release" {
  type        = string
  default     = "8.0"
  description = "OpenBSD release (e.g. 8.0)"

  validation {
    condition     = contains(["8.0"], var.openbsd_release)
    error_message = "Supported openbsd_release values: 8.0."
  }
}

variable "arch" {
  type        = string
  default     = "amd64"
  description = "OpenBSD architecture: amd64 or arm64"

  validation {
    condition     = contains(["amd64", "arm64"], var.arch)
    error_message = "Supported arch values: amd64, arm64."
  }
}

variable "headless" {
  type    = bool
  default = true
}

variable "accelerator" {
  type        = string
  default     = "kvm"
  description = "QEMU VM accelerator"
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
  default = "80G"
}

variable "mirror" {
  type    = string
  default = "cdn.openbsd.org"
}

variable "iso_path" {
  type        = string
  default     = ""
  description = "Optional local ISO absolute path"
}

variable "iso_checksum" {
  type        = string
  default     = ""
  description = "Required when iso_path is set (e.g. sha256:...)"
}

variable "packages" {
  type        = string
  default     = "rust just cmake rsync-- git"
  description = "Space-separated pkg_add list"
}

variable "create_vagrant_box" {
  type        = bool
  default     = true
  description = "If false, keep qcow2 only (faster template iteration)"
}

variable "aarch64_firmware" {
  type        = string
  default     = "/usr/share/AAVMF/AAVMF_CODE.fd"
  description = "UEFI CODE firmware for qemu-system-aarch64 (arm64 laptop)"
}

variable "aarch64_firmware_vars" {
  type        = string
  default     = "/usr/share/AAVMF/AAVMF_VARS.fd"
  description = "UEFI VARS template for qemu-system-aarch64 (arm64 laptop)"
}

locals {
  ver_compact = replace(var.openbsd_release, ".", "")
  iso_name    = "install${local.ver_compact}.iso"

  cdn_iso_url  = "https://${var.mirror}/pub/OpenBSD/${var.openbsd_release}/${var.arch}/${local.iso_name}"
  cdn_checksum = "file:https://${var.mirror}/pub/OpenBSD/${var.openbsd_release}/${var.arch}/SHA256"

  iso_url      = var.iso_path != "" ? "file://${var.iso_path}" : local.cdn_iso_url
  iso_checksum = var.iso_path != "" ? var.iso_checksum : local.cdn_checksum

  qemu_by_arch = {
    amd64 = {
      binary        = "qemu-system-x86_64"
      machine       = "pc"
      use_uefi      = false
    }
    arm64 = {
      binary        = "qemu-system-aarch64"
      machine       = "virt"
      use_uefi      = true
    }
  }

  qemu = local.qemu_by_arch[var.arch]

  install_templates = {
    "8.0" = "${path.root}/http/openbsd/install.conf.pkrtpl"
  }

 install_conf = templatefile(local.install_templates[var.openbsd_release], {
    hostname      = "openbsd"
    release       = var.openbsd_release
    arch          = var.arch
    mirror        = var.mirror
    netif         = "vio0"
    root_password = "vagrant"
    user_name     = "vagrant"
    user_password = "vagrant"
    timezone      = "UTC"
    disk          = "sd0"
  })

  box_name   = "openbsd"
  output_dir = "output-openbsd-${local.ver_compact}-${var.arch}"
}

source "qemu" "openbsd" {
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

  # arm64 needs UEFI
  firmware = local.qemu.use_uefi ? var.aarch64_firmware : ""

  http_content = {
    "/install.conf" = local.install_conf
  }

  boot_wait = var.arch == "arm64" ? "60s" : "30s"
  boot_command = [
    "S<enter><wait>",
    "ifconfig vio0 inet autoconf<enter><wait5>",
    "ftp -Vo install.conf http://{{ .HTTPIP }}:{{ .HTTPPort }}/install.conf<enter><wait>",
    "install -af install.conf && reboot<enter>",
  ]

  ssh_username     = "vagrant"
  ssh_password     = "vagrant"
  ssh_timeout      = "45m"
  shutdown_command = "echo 'vagrant' | su - root -c 'halt -p'"
}

build {
  sources = ["source.qemu.openbsd"]

  provisioner "shell" {
    execute_command = "echo 'vagrant' | su - root -c 'sh -c \"{{.Vars}} {{.Path}}\"'"
    inline = [
      "echo 'permit nopass vagrant as root' > /etc/doas.conf",

      "mkdir -p /home/vagrant/.ssh",
      "chmod 0700 /home/vagrant/.ssh",
      "ftp -Vo /home/vagrant/.ssh/authorized_keys https://raw.githubusercontent.com/hashicorp/vagrant/v2.4.3/keys/vagrant.pub",
      "chmod 0600 /home/vagrant/.ssh/authorized_keys",
      "chown -R vagrant:vagrant /home/vagrant/.ssh",

      # Raise the user memory limit
      "printf '%s\\n' 'vagrant:\\' '	:datasize-cur=infinity:\\' '	:datasize-max=infinity:\\' '	:openfiles-cur=4096:\\' '	:openfiles-max=8192:\\' '	:tc=default:' >> /etc/login.conf",
      "cap_mkdb /etc/login.conf",
      "usermod -L vagrant vagrant",

      "pkg_add -I ${var.packages}",
      "su - vagrant -c 'cargo install cargo-auditable'",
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