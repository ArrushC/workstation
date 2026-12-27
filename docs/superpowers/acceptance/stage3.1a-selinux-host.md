# Check on a host that enforces SELinux, before 0.3.0 is merged

Proposed on 2026-12-26, revised the same day after the owner's remarks and an independent reader's. **Nothing of it has been run on a host.** Each access to a host needs the owner's approval, which this text is not.

**Why before the merge:** `ws-release.yml` publishes a version as soon as its commit is on `main`, and a release is immutable. **What no test shows so far:** that a new file really gets the label that the program expects, and that the kernel answers as its source says, on a host where SELinux has a policy. This machine has SELinux in its kernel without a policy, and CI's runners have none either.

**What it needs first:** a finished S5. It is in the pull request since 2026-12-27, so what is missing now is the owner's approval for a host, and that the home there is on a local disk (1).

## What is used, and what is not touched

- One RHEL host of the owner's, el8 or el9, that enforces. If both releases are in use, one of each: their kernels differ (4.18, 5.14).
- **One script**, `stage3.1a-selinux-host.sh` beside this text, as it was tried here. It starts nothing but the program and tools in `/usr/bin` and `/usr/sbin`, each by its whole path. No tool of it lists or asks the mounted file systems (no `df`, `findmnt`, `mount`, `lsof`, no search outside its own directory).
- **The program:** built here from the exact commit that is to be merged, for `x86_64-unknown-linux-musl`, `--release --locked`, **with debug assertions**. Only then can it be told another place for the administrator's settings (`WS_DEBUG_MANAGED_SETTINGS`). The released program would read the host's real `/etc/claude-code`. That is not approved, and what is there would decide the exit status. The check for labels is the same source in both. The script starts only a program with the SHA-256 it was given.
- **A new directory in the home**, `~/ws-label-check-<random>`, mode 700, made exclusively. It has to be in the home, and not in `/tmp`, because labels go by the place. Everything is in it: the program, the script, and `run`, which the script makes and which must not be there before. In that is for each case a home, a state, a configuration, a temporary and a working directory and a small checkout with made-up layers.
- Every start: `env -i`, with `HOME`, `WS_REPO`, `WS_STATE_DIR`, `WS_CONFIG_DIR`, `TMPDIR` and `XDG_*` inside that directory, `PATH=/usr/bin`, input closed, at most 60 s.
- **Not touched:** the real `~/.claude` (not opened, and not looked at by `stat` either: the first version of this text did that), `~/.local`, the checkout, mise, any service, any policy, boolean or file context. No `sudo`, `setenforce`, `restorecon` or `semanage`. Case 13 shows it from the program's own system calls.

## 1. Before anything is copied to the host: no network file system

The rule: no network file system is looked at, mounted or asked. What cannot be avoided is said first.

- **To log in is itself a use of the home:** `sshd` reads `~/.ssh/authorized_keys`, and the account's shell its start files. If the home were on a network file system, the login alone would touch it. So before the first login **the owner says that the account's home is on a local disk.** If that is not known, there is no login.
- **The first command reads two things of the kernel's own, and nothing else:**

  ```
  ssh <host> 'exec /usr/bin/cat /proc/self/mountinfo'
  ssh <host> 'exec /usr/bin/readlink /proc/self/cwd'
  ```

  Neither asks a file system. The account's shell starts them, so its own start file for commands (`.zshenv`) is read, as at any login. The answer is looked at **here**. The mount with the longest path that the home is under has to be `ext4`, `xfs` or `btrfs`, and the home must not lie under an `autofs` mount. If not, nothing more is done. That is a result too: `ws` would refuse such a home, or it is one of the kinds it does not know.
  *(The list names the host's mounts. It stays in the scratch directory here, and none of it goes into the repository.)*
- Only then the directory is made, by the path that `readlink` gave, and the two files are copied into it.
- **The script checks again, for itself,** before it looks at anything. It goes from `/` downwards, one directory at a time: first the kernel's list has to say that this path is on `ext4`, `xfs` or `btrfs`, and only then is the directory looked at. If it is a link, the script ends: a link can lead to a network file system, and the list says nothing about a path through one. So no directory is touched before it is known to be local. The program has to lie in the directory that `run` is made in, so it needs no question of its own.

  ```
  ssh <host> '/usr/bin/bash --noprofile --norc <dir>/stage3.1a-selinux-host.sh <dir>/run <dir>/ws <sha256>'
  ```

## 2. Conditions (the script ends if one does not hold)

| | Expected |
|---|---|
| Kind of file system of the directory, by `/proc/self/mountinfo` | `ext4`, `xfs` or `btrfs` |
| `getenforce` | `Enforcing` |
| `/proc/self/attr/current` | A label with a user, a role and a type |
| `strace`, `awk`, `stat` … in `/usr/bin` | There. `strace` is one of the packages that the workstation installs. The script lets it follow `cat` once. Where the host forbids tracing it ends there, before the first case, and that is reported |
| `sha256sum` of the program | The one of the build |

## 3. The made-up world, and why its statuses are what they are

A status of 0 needs three things that the first version of this text did not see to:

- **No question about rules.** At a first merge, a rule in the settings that the repository does not name is asked about: status 4. So each case begins with a first merge of settings without rules (it has to end with 0, or the script stops). Then the person's rule is added, by a new file and a rename as an editor does it. It is known to be the person's from then on.
- **No doubt about the guard hooks.** The enforced layer has one hook, of the one form that `ws` knows (`"$HOME/.claude/hooks/h.sh"`, quotes included), and that file is there and can be run. Without it the status is 3.
- **No settings of an administrator's, and no variable of the caller's.** The place for the first is a name in the scratch directory that is not there. `CLAUDE_CONFIG_DIR`, `CLAUDE_CODE_SIMPLE` and `CLAUDE_CODE_SAFE_MODE` are not set, because nothing is that `env -i` does not name.

## 4. The cases

Compared before and after, where it says "nothing touched": inode, owner, mode, times, label and SHA-256 of the settings, and that nothing else lies beside them.

| | Case | Expected |
|---|---|---|
| 1 | No settings yet | 0. The new file is 0600 and has the type of `.claude` |
| 2 | The same again | 0, nothing touched |
| 3, 3b | A rule more in the enforced layer | 0. Another inode, **type and level as before**, the person's rule still there. One copy with the bytes that were replaced |
| 4 | As 3, another *user* in the label (`chcon -u system_u`) | 0: who made it is not compared. If the policy does not allow this `chcon`: "not tried" |
| 5 | As 3, another **type** (`chcon -t user_tmp_t`) | **1**, nothing touched. The message says "another SELinux label" |
| 6 | As 3, another **level** (`chcon -l s0:c1`) | **1**, the same |
| 7 | Another type, and nothing to change | 0, nothing touched |
| 8a, 8b | The kernel says that there is **no label** (`ENODATA`): 8a of the settings, 8b of the new file that is to replace them | **1**, nothing touched, "its SELinux label cannot be read". *The owner's condition: a missing label never waives the comparison on a host that enforces* |
| 9a, 9b | The label cannot be read (`EACCES`): the same two | **1**, nothing touched, and the message names the label and not the file |
| 9c | The check itself: the error put in one question later | Noticed as another question (see below) |
| 10 | The order in 3, from the system calls | `security.selinux` was asked for of the old **and** of the new file, and answered, before the rename |
| 11 | What `ws` keeps, after 3 | 0700 and 0600, the type of the state directory |
| 12 | Directory and file both with another type | 0: the new file gets the directory's, which is the old one's |
| 13 | Every path that the program names, and every network call | Nothing outside the scratch directory but the directories above it, `/proc/filesystems`, its own `/proc/self`, `/dev/null`. No network. **The real `~/.claude` is not among them** |
| 14 | Everything that it said, in at least ten starts | None of the made-up rules or values, of the settings and of the layers |

**It has passed only if every case is `ok`, or "not tried" for 4.** Anything else stops the merge, and nothing is tried a second time in another way before it has been reported.

### That an error reaches the right question (8 and 9)

The program asks for several attributes of each file, through the same system call. An error at another one ends it with 1 as well. **So exit 1 alone shows nothing.** The first version of this text put the error into every `fgetxattr`: that hits the first question that comes, whatever it is. Now:

1. *Where is it?* The program runs in a world of its own under `strace -f -y -e trace=fgetxattr`, without any error, and has to end with 0. In the trace is the number of the first call for `"security.selinux"` on the descriptor of this very file. (`-y` shows the path behind a descriptor.)
2. *Once, there.* In a second world, made in the same way, `-e inject=fgetxattr:error=ENODATA:when=<that number>` puts the error into that one call. `strace` answers in the kernel's place. Nothing on the host changes.
3. *Was it that one?* The case counts only if **exactly one** `fgetxattr` in the trace is marked `(INJECTED)`, and its line has this file's path, `"security.selinux"` and this error. Otherwise it is `VOID`, which is no pass. The message has to name the label as well.

*Case 9c* puts the error in one call later, on purpose. The program then ends with 1, and the check has to say that it was another question, and which. If no question at all was answered with the error, this case is `VOID` too: it would have shown nothing.

## 5. What was tried here (2026-12-26)

On this machine, in scratch directories on ext4. The program was a debug build of a scratch copy that has the corrected program and the unfinished S5 together (that copy is no part of the pull request).

| What was started | What came out |
|---|---|
| The whole script | 4 to 20 s. 13 cases `ok`; 4 to 7 and 12 "not tried", because they need a policy. For 8 and 9 a second error had to be put in here, at `/proc/self/attr/current`: without a policy the program rightly finds that nothing goes by labels. On the host that is left out. Repeated with the program after the last correction: the same |
| Case 9c by itself | The error reached `system.posix_acl_access` of the same file, the program ended with 1, and the script said that it was another question |
| **A program broken on purpose** (a missing label counts as none) | 8a and 8b `FAILED`, with status 0, and nothing else. So the script can fail |
| **An error put in behind the last question** | 9c `VOID`. The version before said `ok` there, having shown nothing (found by the reader) |
| A path through a link; with `..`; on `/proc`; a relative one; a directory that is not there; a program from elsewhere, with another sum, or a `run` that is there already; a misspelt fourth word; no fourth word on this machine, which has no policy | Each ended before anything was made |

*One fault of the script was found by that:* the corrected program looks at the settings once more after their replacement, and case 10 took that question for the one before it. It counts only what comes before the step now.

**Again on 2026-12-27, with the program of the finished S5** (a debug build of the pull request's head, version 0.3.0): 13 cases `ok`, 5 not tried because they need a policy, as before.

*Not shown by all of this:* anything about a host with a policy.

## 6. At the end

- The directory stays until the owner says that it can go.
- The result goes into the evidence with the release of the host (el8 or el9), the kernel, the kind of file system and the program's SHA-256, without the name of a host, a person or a mount.

## 7. Not covered

- *Permissive and switched off* on a real host: neither is set up for this. The program treats permissive as enforcing. "Switched off" is held by tests with the kernel's answers put in, which were read from its source (4.18, 5.14, 6.6, 6.12).
- The very file that is released: it is built by CI, without debug assertions.
- A home that a site has labelled in its own way. Case 12 is the nearest to it.
- Other security modules, containers and file systems that are not in the list.

## 8. Not part of this, each a separate approval

- `ws claude-settings --compare` with the real home. It writes nothing, but it opens and reads the real settings. I'd leave that to S7, where the plan has it anyway.
- One start of the released program without debug assertions, which would read `/etc/claude-code`.

**Time:** on the host it is one start of the script, of some seconds. It is repeated here with the final program before anybody logs in anywhere.
