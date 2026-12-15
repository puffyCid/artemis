#!/bin/sh
set -e

ROOT=/target
[ -d /target/etc ] || ROOT=/

mount -u -w "$ROOT" 2>/dev/null || mount -u -o rw "$ROOT" 2>/dev/null || true

mkdir -p "$ROOT/home/vagrant/.ssh"
chmod 700 "$ROOT/home/vagrant/.ssh"
ftp -o "$ROOT/home/vagrant/.ssh/authorized_keys" "http://${PACKER_HTTP}/vagrant.pub"
chmod 600 "$ROOT/home/vagrant/.ssh/authorized_keys"
chown -R vagrant:vagrant "$ROOT/home/vagrant" "$ROOT/home/vagrant/.ssh"

printf '%s\n' 'PubkeyAuthentication yes' 'PasswordAuthentication yes' 'KbdInteractiveAuthentication no' 'ChallengeResponseAuthentication no' 'UsePAM no' >> "$ROOT/etc/ssh/sshd_config"

export PKG_PATH
if [ "$ROOT" != "/" ]; then
  chroot "$ROOT" /bin/sh -c "export PKG_PATH='$PKG_PATH'; pkg_add pkgin; pkgin -y update; pkgin -y install sudo mozilla-rootcerts-openssl; mozilla-rootcerts install || true; mkdir -p /usr/pkg/etc/sudoers.d; echo 'vagrant ALL=(ALL) NOPASSWD: ALL' > /usr/pkg/etc/sudoers.d/vagrant; chmod 440 /usr/pkg/etc/sudoers.d/vagrant"
else
  pkg_add pkgin
  pkgin -y update
  pkgin -y install sudo mozilla-rootcerts-openssl
  mozilla-rootcerts install || true
  mkdir -p /usr/pkg/etc/sudoers.d
  echo 'vagrant ALL=(ALL) NOPASSWD: ALL' > /usr/pkg/etc/sudoers.d/vagrant
  chmod 440 /usr/pkg/etc/sudoers.d/vagrant
fi