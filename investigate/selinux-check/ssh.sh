#!/usr/bin/env bash
# The one way into the machine. No configuration of the runner's is read, no agent, key, variable
# or port is passed on, and only the key that was made for this machine is believed or offered.
ssh_words() {
  printf '%s\n' -F /dev/null -i "$1/login" -o IdentitiesOnly=yes -o IdentityAgent=none -o ForwardAgent=no \
    -o ForwardX11=no -o ClearAllForwardings=yes -o BatchMode=yes -o PasswordAuthentication=no \
    -o StrictHostKeyChecking=yes -o "UserKnownHostsFile=$1/known" -o GlobalKnownHostsFile=/dev/null \
    -o HostKeyAlgorithms=ssh-ed25519 -o ConnectTimeout=10 -o ServerAliveInterval=15 -o ServerAliveCountMax=8
}
# guest <keys> <command>: 255 is ssh's own trouble.
guest() {
  local words=()
  mapfile -t words < <(ssh_words "$1")
  ssh "${words[@]}" -p 2222 check@127.0.0.1 "$2" </dev/null
}
# give <keys> <file> <where>
give() {
  local words=()
  mapfile -t words < <(ssh_words "$1")
  scp -q "${words[@]}" -P 2222 -- "$2" "check@127.0.0.1:$3"
}
