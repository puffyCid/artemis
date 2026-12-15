#!/bin/sh
set -e

ROOT=/targetroot
mkdir -p "$ROOT"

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
cat > "$ROOT/home/vagrant/.ssh/authorized_keys" <<'EOF'
ssh-rsa AAAAB3NzaC1yc2EAAAABIwAAAQEA6NF8iallvQVp22WDkTkyrtvp9eWW6A8YVr+kz4TjGYe7gHzIw+niNltGEFHzD8+v1I2YJ6oXevct1YeS0o9HZyN1Q9qgCgzUFtdOKLv6IedplqoPkcmF0aYet2PkEDo3MlTBckFXPITAMzF8dJSIFo9D8HfdOV0IAdx4O7PtixWKn5y2hMNG0zQPyUecp4pzC6kivAIhyfHilFR61RGL+GPXQ2MWZWFYbAGjyiYJnAmCP3NOTd0jMZEnDkbUvxhMmBYSdETk1rRgm+R4LOzFUGaHqHDLKLX+FIPKcF96hrucXzcWyLbIbEgE98OHlnVYCzRdK8jlqm8tehUc9c9WhQ== vagrant insecure public key
EOF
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