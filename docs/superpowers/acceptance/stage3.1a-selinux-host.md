# Check on a host that enforces SELinux, before 0.3.0 is merged

Proposed 2026-12-26. Nothing of it has been run. Each access to a host needs the owner's approval, which this text is not.

**Why before the merge:** `ws-release.yml` publishes a version as soon as its commit is on `main`, and a release is immutable. **What no test shows so far:** that a new file really gets the label that the program expects, and
that the kernel answers as its source says, on a host where SELinux has a policy. This machine has SELinux in its kernel without a policy, and so have CI's runners none.

**What it needs first:** a finished S5. The command `ws claude-settings` is not in the pushed program yet.

## What is used, and what is not touched

- One RHEL host of the owner's, el8 or el9, that enforces. If both releases are in use, one of each: their kernels differ (4.18, 5.14).
- The program is built on this machine from the exact commit that is to be merged, as the release is (`x86_64-unknown-linux-musl`, `--release --locked`). It is copied to the host with its SHA-256, and started by its absolute path only. It isn't installed: no `~/.local/bin/ws`, no pin, no mise.
- A new directory in the home, `~/ws-label-check-<random>`, made exclusively. It has to be in the home, and not in `/tmp`, because labels go by the place. In it: a home, a state directory, a configuration directory, a temporary directory, and a
  small checkout that has made-up layers (three rules, one hook command).
- Every start: `env -i` with `HOME`, `WS_REPO`, `WS_STATE_DIR`, `WS_CONFIG_DIR`, `TMPDIR` and `XDG_*` all inside that directory, `PATH=/usr/bin`, the working directory in it too, input closed, `timeout 60`. The script checks this environment before the first start and ends if one path leads out.
- **Not touched:** the real `~/.claude`, `~/.local`, the checkout, mise, any service, any policy, boolean or file context. No `sudo`, no `setenforce`, no `restorecon`, no `semanage`. Nothing that is typed into a shell by a program: one script, started over ssh, with its output in a file.
- **No network file system.** Before anything else the script reads `/proc/self/mountinfo` (this touches no mount) and finds what the home is on. Is it `nfs`, `nfs4`, `cifs`, `autofs`, `fuse` or anything not in the program's list, the script ends there and says so. That is a result: `ws` would refuse such a home.

## A. Conditions (each is recorded, and the script ends if one doesn't hold)

| | Expected |
|---|---|
| `getenforce` | `Enforcing` |
| `/proc/filesystems` | Has `proc` and `selinuxfs` |
| `/proc/self/attr/current` | Not `kernel` |
| File system of the home, from `mountinfo`, then `stat -f` on the new directory | `xfs` or `ext4` |
| `sha256sum` of the program | The one of the build |
| Label, mode, owner, times and inode of the real `~/.claude` and `~/.claude/settings.json`, by `stat` alone, without opening them | Recorded, to be compared at the end |

## B. What has to be so

Before and after each case: label (`stat -c %C`), mode, owner, inode, SHA-256 and times of everything in the directory. The settings have made-up content.

| | Case | Expected |
|---|---|---|
| 1 | No settings yet | 0. The new file has the type of `.claude` and mode 0600 |
| 2 | The same again | 0, nothing changed: the same inode and times |
| 3 | An ordinary file, made as an editor does it (a temporary one, then a rename), with a layer that changes something | 0. **Type and level are the same as before.** One private copy, equal to the old bytes |
| 4 | As 3, the file with another *user* in its label (`chcon -u system_u`) | 0: who made it is not compared. If the policy doesn't allow this `chcon`: "not tried" |
| 5 | As 3, the file with another **type** (`chcon -t user_tmp_t`) | **1.** File, label and inode as they were. The message names the label and `ls -lZ` |
| 6 | As 3, the file with another **level** (`chcon -l s0:c1`) | **1,** the same |
| 7 | As 5, the settings need no change | 0, nothing replaced, the label as it was |
| 8 | As 3, but the program is told that there is **no label** (`strace -f -e inject=fgetxattr:error=ENODATA`: the answer only, nothing on the host changes) | **1:** the label cannot be read and SELinux is on. File as it was. *This is the owner's condition: a missing label never waives the comparison on an enforcing host* |
| 9 | As 8 with `error=EACCES` | **1,** the same |
| 10 | As 3 under `strace -e trace=fgetxattr,renameat,linkat` | `security.selinux` is asked for on the old and on the new file, and answered, **before** the rename |
| 11 | Everything in the state directory after 3 | 0700 and 0600, the user's, the type of the directory |
| 12 | Directory and file both with the other type | 0: the new file gets the directory's type, which is the old file's |

## C. At the end

- The real `~/.claude` and `~/.claude/settings.json`: the same as in A, by the same `stat`.
- The whole output is searched for the made-up marker words that stand for a person's rules: none.
- The directory stays until the owner says that it can go.
- The result goes into the evidence with the release of the host (el8 or el9), the kernel, the file system and the program's SHA-256, without the name of a host or a person.

**It has passed only if all of B is as expected, or "not tried" for 4.** Anything else stops the merge, and nothing is tried a second time in another way before it has been reported.

## D. Not covered

- *Permissive and switched off* on a real host: neither is set up for this. The program treats permissive as enforcing. "Switched off" is held by tests with the kernel's answers put in, which were read from its source (4.18, 5.14, 6.6, 6.12).
- A home that a site has labelled in its own way. Case 12 is the nearest to it.
- Other security modules, containers and file systems that aren't in the list.

## E. Optional, a separate approval

`ws claude-settings --compare` with the real home and an export of the tree. It writes nothing, but it opens and reads the real settings. It would tell beforehand whether this host's file is one that `ws` refuses. I'd leave that to S7, where the plan has it anyway.

**Time:** the script and a trial of it here (where SELinux has no policy, so 5 to 9 can only be tried for their steps) are part of S5. On the host it is one start of about a minute.
