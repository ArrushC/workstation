#!/usr/bin/bash
# facts.sh, in the machine, as the account that runs the check: what it is, and what SELinux does.
# It reads, and changes nothing. What must not have changed between two of these is marked `keep`.
export LC_ALL=C
say() { printf '%s\t%s\t%s\n' "$1" "$2" "$3"; }
sum() { /usr/bin/sha256sum <"$1" | /usr/bin/cut -d' ' -f1; }
say note when "$(/usr/bin/date -u +%FT%TZ)"
say keep release "$(/usr/bin/cat /etc/redhat-release)"
say keep kernel "$(/usr/bin/cat /proc/sys/kernel/osrelease)"
say keep machine "$(/usr/bin/systemd-detect-virt)"
say keep getenforce "$(/usr/sbin/getenforce)"
say keep '/sys/fs/selinux/enforce' "$(/usr/bin/cat /sys/fs/selinux/enforce)"
say keep '/sys/fs/selinux/policyvers' "$(/usr/bin/cat /sys/fs/selinux/policyvers)"
say keep '/sys/fs/selinux/deny_unknown' "$(/usr/bin/cat /sys/fs/selinux/deny_unknown)"
while IFS= read -r line; do say keep sestatus "$line"; done < <(/usr/sbin/sestatus)
say keep configured "$(/usr/bin/grep -E '^SELINUX(TYPE)?=' /etc/selinux/config | /usr/bin/tr '\n' ' ')"
for file in /etc/selinux/targeted/policy/policy.* /etc/selinux/targeted/contexts/files/file_contexts*; do
  say keep "sha256 of $file" "$(sum "$file")"
done
say keep 'booleans, sha256' "$(/usr/sbin/getsebool -a | /usr/bin/sha256sum | /usr/bin/cut -d' ' -f1)"
say keep 'booleans that are on' "$(/usr/sbin/getsebool -a | /usr/bin/grep -c ' on$')"
say keep process "$(/usr/bin/tr -d '\0' </proc/self/attr/current)"
say keep account "$(/usr/bin/id)"
say keep home "$(/usr/bin/stat -c '%n %U %a %C' "$HOME")"
say keep 'home is on' "$(/usr/bin/findmnt -n -o SOURCE,FSTYPE,OPTIONS -T "$HOME")"
for package in kernel-core selinux-policy selinux-policy-targeted libselinux libsepol coreutils coreutils-single bash gawk grep sed findutils strace openssh-server cloud-init; do
  if said=$(/usr/bin/rpm -q --qf '%{NVRA} %{SIGPGP:pgpsig}%{RSAHEADER:pgpsig}' "$package"); then say keep package "$said"; fi
done
