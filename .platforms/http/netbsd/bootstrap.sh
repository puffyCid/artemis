#!/bin/sh
set -e

ROOT=/targetroot
mkdir -p "$ROOT"

# sysinst often leaves /targetroot empty; GPT root is dk0 on virtio (ld0)
if [ ! -d "$ROOT/etc" ]; then
  dkctl ld0 makewedges 2>/dev/null || true
  umount "$ROOT" 2>/dev/null || true
  mount -t ffs -o rw /dev/dk0 "$ROOT"
fi

[ -d "$ROOT/etc" ] || {
  echo "bootstrap: /dev/dk0 did not provide $ROOT/etc" >&2
  mount
  ls -la /dev/dk* /dev/ld0* 2>/dev/null || true
  exit 1
}

mount -u -w "$ROOT" 2>/dev/null || true

mkdir -p "$ROOT/home/vagrant/.ssh"
chmod 700 "$ROOT/home/vagrant/.ssh"
ftp -o "$ROOT/home/vagrant/.ssh/authorized_keys" "http://${PACKER_HTTP}/vagrant.pub"
chmod 600 "$ROOT/home/vagrant/.ssh/authorized_keys"


uid=$(awk -F: '$1 == "vagrant" { print $3; exit }' "$ROOT/etc/master.passwd")
[ -n "$uid" ] || {
  echo "bootstrap: could not find vagrant in $ROOT/etc/master.passwd" >&2
  exit 1
}
chown -R "${uid}:users" "$ROOT/home/vagrant"
chmod 755 "$ROOT/home/vagrant"
chmod 700 "$ROOT/home/vagrant/.ssh"
chmod 600 "$ROOT/home/vagrant/.ssh/authorized_keys"

printf '%s\n' \
  'PubkeyAuthentication yes' \
  'PasswordAuthentication yes' \
  'KbdInteractiveAuthentication no' \
  'ChallengeResponseAuthentication no' \
  'UsePAM no' >> "$ROOT/etc/ssh/sshd_config"

export PKG_PATH
chroot "$ROOT" /bin/sh -c "
  export PKG_PATH='$PKG_PATH'
  export PATH=\"/usr/sbin:/sbin:/usr/bin:/bin:/usr/pkg/bin:\$PATH\"
  /usr/sbin/pkg_add pkgin
  /usr/pkg/bin/pkgin -y update
  /usr/pkg/bin/pkgin -y install sudo mozilla-rootcerts-openssl curl
  mkdir -p /usr/pkg/etc/sudoers.d
  echo 'vagrant ALL=(ALL) NOPASSWD: ALL' > /usr/pkg/etc/sudoers.d/vagrant
  chmod 440 /usr/pkg/etc/sudoers.d/vagrant
"