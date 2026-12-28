#!/usr/bin/env bash
# vm.sh start <image directory> <keys> <record> | wait <keys> <record> | stop <record>
#
# One disposable machine. Its QEMU runs as an account of its own (`vmguest`: no password, no
# shell, no sudo, no home), as a unit of systemd's that sees no home directory, can write to one
# directory only, and is ended after an hour whatever happens. The one way in is a port on the
# runner's 127.0.0.1. No directory of the runner is shared with it, and no credential is given to it
# but one public key that is made here.
set -euo pipefail
readonly unit=check-vm place=/srv/check-vm port=2222 account=vmguest
. "$(dirname "$0")/ssh.sh"

start() {
  local images=$1 keys=$2 record=$3 accel=tcg
  umask 077
  mkdir "$keys"
  ssh-keygen -q -t ed25519 -N '' -C check -f "$keys/login"
  # (The machine's own key is made here too, so that the first login knows whom it talks to.)
  ssh-keygen -q -t ed25519 -N '' -C check-vm -f "$keys/host"
  printf '[127.0.0.1]:%s %s\n' "$port" "$(cut -d' ' -f1,2 "$keys/host.pub")" >"$keys/known"
  {
    printf '#cloud-config\nusers:\n  - name: check\n    lock_passwd: true\n    ssh_authorized_keys:\n      - %s\n' "$(cat "$keys/login.pub")"
    printf 'disable_root: true\nssh_pwauth: false\nssh_deletekeys: true\nssh_keys:\n  ed25519_private: |\n'
    sed 's/^/    /' "$keys/host"
    printf '  ed25519_public: %s\npackages:\n  - strace\n' "$(cat "$keys/host.pub")"
  } >"$keys/user-data"
  printf 'instance-id: check-vm\nlocal-hostname: check-vm\n' >"$keys/meta-data"
  cloud-localds "$keys/seed.iso" "$keys/user-data" "$keys/meta-data"

  sudo useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin "$account"
  if getent group kvm >/dev/null; then sudo usermod --append --groups kvm "$account"; fi
  if sudo -u "$account" /usr/bin/bash -c 'exec 3<>/dev/kvm' 2>/dev/null; then accel=kvm; fi
  sudo install -d -o root -g "$account" -m 0750 "$place"
  sudo install -d -o "$account" -g "$account" -m 0700 "$place/own"
  sudo mv "$images/image.qcow2" "$place/image.qcow2"
  sudo chown root:"$account" "$place/image.qcow2" && sudo chmod 0440 "$place/image.qcow2"
  sudo install -o "$account" -g "$account" -m 0400 "$keys/seed.iso" "$place/own/seed.iso"
  sudo -u "$account" qemu-img create -q -f qcow2 -b "$place/image.qcow2" -F qcow2 "$place/own/disk.qcow2"

  local words=(/usr/bin/qemu-system-x86_64 -name "$unit" -machine q35 -accel "$accel" -cpu max -smp 2 -m 3072
    -nodefaults -no-user-config -display none
    -sandbox "on,obsolete=deny,elevateprivileges=deny,spawn=deny,resourcecontrol=deny"
    -serial "file:$place/own/console.log"
    -drive "file=$place/own/disk.qcow2,if=virtio,format=qcow2"
    -drive "file=$place/own/seed.iso,if=virtio,format=raw,readonly=on"
    -netdev "user,id=n,hostfwd=tcp:127.0.0.1:$port-:22" -device virtio-net-pci,netdev=n,romfile=
    -device virtio-rng-pci)
  sudo systemd-run --unit="$unit" --quiet \
    -p User="$account" -p Group="$account" -p NoNewPrivileges=yes -p CapabilityBoundingSet= \
    -p ProtectSystem=strict -p ProtectHome=yes -p PrivateTmp=yes -p ReadWritePaths="$place/own" \
    -p DevicePolicy=closed -p DeviceAllow='/dev/kvm rw' -p RuntimeMaxSec=3600 -p TimeoutStopSec=20 \
    "${words[@]}"
  sleep 3
  local pid
  pid=$(systemctl show -p MainPID --value "$unit")
  [[ $pid =~ ^[1-9][0-9]*$ ]] || {
    echo "the machine did not start"
    systemctl status --no-pager "$unit" || true
    exit 1
  }
  {
    printf 'accelerator asked for\t%s\n' "$accel"
    printf 'qemu\t%s\n' "$(qemu-system-x86_64 --version | head -1)"
    printf 'qemu runs as\t%s\n' "$(ps -o user=,uid=,comm= -p "$pid" | tr -s ' ')"
    printf 'its capabilities\t%s\n' "$(awk '/^CapEff/ {print $2}' "/proc/$pid/status")"
    printf 'listens on\t%s\n' "$(ss -Hltn "sport = :$port" | awk '{print $4}' | tr '\n' ' ')"
    printf 'words\t%s\n' "${words[*]}"
  } | tee "$record/vm.tsv"
  [ "$(ps -o uid= -p "$pid" | tr -d ' ')" != 0 ] || { echo "qemu runs as root" && exit 1; }
  [ "$(ss -Hltn "sport = :$port" | awk '{print $4}')" = "127.0.0.1:$port" ] || { echo "the port is not on 127.0.0.1 alone" && exit 1; }
}

# Until it lets the account in and has done its first setup.
wait_for() {
  local keys=$1 record=$2 tried=0 began=$SECONDS
  until guest "$keys" /usr/bin/true 2>"$keys/last"; do
    systemctl is-active --quiet "$unit" || { echo "the machine has ended" && exit 1; }
    tried=$((tried + 1))
    sleep 5
  done
  printf 'answered after\t%s s, %s tries before\n' "$((SECONDS - began))" "$tried" | tee -a "$record/vm.tsv"
  # (Its own status says more than "done", and which numbers it ends with depends on its version.)
  local said
  said=$(guest "$keys" '/usr/bin/cloud-init status --wait --long') || true
  printf '%s\n' "$said" | tee "$record/cloud-init.txt"
  # (While it waits it writes dots. Version 24.4 ends that line with the status, 23.4 begins a new one.)
  grep -qxE '\.*status: done' "$record/cloud-init.txt"
  grep -qxF 'errors: []' "$record/cloud-init.txt"
  guest "$keys" 'exec /usr/bin/rpm -q strace'
}

# Whatever there is of it, and says what is left. Each of these is one that `start` made.
stop() {
  local record=$1 left=0
  if [ "$(systemctl show -p LoadState --value "$unit")" != not-found ]; then
    sudo systemctl stop "$unit" || true
    sudo systemctl reset-failed "$unit" 2>/dev/null || true
  fi
  if id "$account" >/dev/null 2>&1; then
    if pgrep -u "$account" -l; then left=1; fi
  fi
  if [ -d "$place" ]; then sudo rm -r --one-file-system -- "$place"; fi
  if id "$account" >/dev/null 2>&1; then sudo userdel "$account" || left=1; fi
  if [ -e "$place" ] || systemctl is-active --quiet "$unit" || [ -n "$(ss -Hltn "sport = :$port")" ]; then left=1; fi
  if [ "$left" = 0 ]; then echo 'nothing is left of the machine: no process, port, disk or account'; else echo 'SOMETHING IS LEFT of the machine'; fi | tee "$record/cleanup.txt"
  return "$left"
}

case ${1:-} in
start) start "$2" "$3" "$4" ;;
wait) wait_for "$2" "$3" ;;
stop) stop "$2" ;;
*) echo "vm.sh start|wait|stop" && exit 2 ;;
esac
