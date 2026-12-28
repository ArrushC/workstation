# Check on a host that enforces SELinux, before 0.3.0 is merged

Proposed on 2026-12-26, revised the same day after the owner's remarks and an independent reader's, and twice on 2026-12-28 by the owner's instructions (what is read has to have been read, and a failed `chcon` is no refusal by the policy: 4, 5). **The target is approved:** the two disposable machines of section 9, el8 and el9, and no other host. Each other access needs an approval of its own, which this text is not.

**Done on both on 2026-12-28, and passed** (section 10). The merge has an approval of its own.

**Why before the merge:** `ws-release.yml` publishes a version as soon as its commit is on `main`, and a release is immutable. **What no test showed before:** that a new file really gets the label that the program expects, and that the kernel answers as its source says, on a host where SELinux has a policy. This machine has SELinux in its kernel without a policy, and CI's runners have none either.

## What is used, and what is not touched

- **A host that enforces, for el8 and for el9.** One of each: the kernels that answer for a label differ (4.18, 5.14), and so do the policies, bash (4.4, 5.1) and the tools.
- **One script**, `stage3.1a-selinux-host.sh` beside this text, as it was tried here. It starts nothing but the program and tools in `/usr/bin` and `/usr/sbin`, each by its whole path. No tool of it lists or asks the mounted file systems (no `df`, `findmnt`, `mount`, `lsof`, no search outside its own directory). It reads `/sys/fs/selinux`, which is the kernel's own.
- **The program:** built from the exact commit that is to be merged, by the release's own command **with debug assertions** (9.2). It calls itself `0.3.0-dev`, so that nobody takes it for the released one. Only with them can it be told another place for the administrator's settings (`WS_DEBUG_MANAGED_SETTINGS`). The released program would read the host's real `/etc/claude-code`. That is not approved, and what is there would decide the exit status. The check for labels is the same source in both. **It is the acceptance binary, and not the file that will be released** (7). The script starts only a program with the SHA-256 it was given.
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
| `getenforce` | It answers, and says `Enforcing` |
| `/proc/self/attr/current` | A whole label, with a level. (`kernel`, nothing, or a part of one: there is no policy) |
| The label of the new directory | It can be read, and is a whole one that is not `unlabeled_t` |
| **The policy refuses this very process something,** and the script can tell that from a `chcon` that fails | Three relabellings of a file made for it (4, "A refusal"). `getenforce` speaks for the host only, and not for the type that the account runs as |
| `strace`, `awk`, `stat` … in `/usr/bin` | There. The script lets `strace` follow `cat` once. Where the host forbids tracing it ends there, before the first case, and that is reported |
| `sha256sum` of the program | The one of the build |

With the fourth word `no-policy` it is a **rehearsal** on a machine without a policy. It reads no label, needs none, and says so in its last line. It ends at once on a machine that has a policy, so it cannot stand in for the check there.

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
| 4 | As 3, another *user* in the label (`chcon -u system_u`) | 0: who made it is not compared. If it is shown that the policy does not let this account do that: "not tried" (below). If `chcon` fails and that is not shown: `VOID`, and the script **ends there** |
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
| 15 | After all of them: `getenforce`, and the three relabellings of the start again | It enforces still, and the policy refuses this process what it refused before |

**What a line can say:**

| | |
|---|---|
| `ok` | It was seen, and is as it has to be |
| `FAILED` | It was seen, and is not |
| `VOID` | **It has shown nothing:** something that it goes by could not be read, was not as it had to be before the start, or was not reached |
| `not tried` | Only 4, if it is shown that the policy refuses that relabelling. (In a rehearsal also 5, 6, 7, 12 and 15) |

**It has passed only if the last line is `result: passed, with SELinux enforcing` and the exit status is 0.** For that each of the 19 cases must have come out as `ok` (or 4 as not tried, which the line then says). A `FAILED`, a `VOID` or a case that was never reached is `result: NOT passed`. Anything else than a pass stops the merge, and nothing is tried a second time in another way before it has been reported.

### That what is read was read

The owner's points of 2026-12-28. The script before that piped `stat` into `sed`. Where `stat` failed, both labels were empty, and equal.

1. **A label counts only if it was read.** `stat` has to end with 0 and to say a whole label with user, role, type and level. A `?`, nothing, a part of one, or `unlabeled_t` is none. A label that was not read makes the case `VOID`. Two that were not read are never equal.
2. **What `chcon` says of itself counts for nothing** (4, 5, 6, 7, 12). The *whole* label is read before and after. The part that was meant (the user for 4, the level for 6, the type for the others) has to be the new one, and **every other part the one before**. Then the settings' label is compared with their directory's, as the case needs it. Only after that is `ws` started. Else: `VOID`, and `ws` is not started. The lines `label` show both labels.
3. **Nothing that a tool did not say is taken for "nothing".** Each tool's own status is looked at, and no pipe stands between them. A trace counts only if `awk` says how many lines it has read, if the shell counts the same number, and if the program's end is among them. Case 13 tries its reading on made-up lines first, with a foreign path, a `..`, a second path and a network call. Case 14 wants as many files as there were starts, and has to find the word where it is known to be.

### A refusal by the policy, and a `chcon` that fails (4, and 15)

The owner's point of 2026-12-28, the second: until then a `chcon` that failed and left the label as it was counted as a refusal. A broken tool does the same. **Now it counts as one only if all of this is so,** and the kernel's own line is printed with it:

1. `chcon` is started again under `strace`, and comes to exactly one system call that sets a label: for this file, with the whole label that was wanted.
2. The kernel answers that one with `EACCES`. (Not `EPERM`, `EINVAL`, `EOPNOTSUPP` or a word of the tool's.)
3. The label is still the one before.
4. The policy, asked by itself through `/sys/fs/selinux/access`, lets this process take the old label away and give it, **and does not let it give the new one.** That is the question the kernel asks itself, and asking changes nothing.

Else 4 is `VOID`, with the reason, and nothing is tried after it.

*That this can tell the two apart is shown on the host itself,* before the first case and after the last, on a file of its own: a relabelling that is allowed works; one to a type that no policy has fails with `EINVAL`, the label stays, and it is **not** taken for a refusal; one to the type of this very process, which no file may have, **is** refused by the policy. If one of the three is otherwise, the script ends before the first case, or 15 is `VOID`.

### That an error reaches the right question (8 and 9)

The program asks for several attributes of each file, through the same system call. An error at another one ends it with 1 as well. **So exit 1 alone shows nothing.** The first version of this text put the error into every `fgetxattr`: that hits the first question that comes, whatever it is. Now:

1. *Where is it?* The program runs in a world of its own under `strace -f -y -e trace=fgetxattr`, without any error, and has to end with 0. In the trace is the number of the first call for `"security.selinux"` on the descriptor of this very file. (`-y` shows the path behind a descriptor.)
2. *Once, there.* In a second world, made in the same way, `-e inject=fgetxattr:error=ENODATA:when=<that number>` puts the error into that one call. `strace` answers in the kernel's place. Nothing on the host changes.
3. *Was it that one?* The case counts only if **exactly one** `fgetxattr` in the trace is marked `(INJECTED)`, and its line has this file's path, `"security.selinux"` and this error. The shell itself reads that line. Otherwise it is `VOID`, which is no pass. The message has to name the label as well.

*Case 9c* puts the error in one call later, on purpose. The program then ends with 1, and the check has to say that it was another question, and which. If no question at all was answered with the error, this case is `VOID` too: it would have shown nothing.

## 5. What was tried here (2026-12-28)

**The script's enforcing path has run here, against the real program.** Until then it never had: this machine has no policy. The trial is a closed namespace (`bwrap`: no network, `/usr` read-only, everything else its own) on a file system in memory. There labels are real attributes, set by the real `chcon`, read by the real `stat` and by `ws`, and compared by the kernel's own bytes. Five things are made up: that a new file gets its directory's label (a small library does that, as a policy would), the label of a process, `getenforce`, the line that says the place is on XFS, and a policy of a few rules: the kernel really returns the error, by a filter for that one system call, and the question to the policy is answered from the same rules.

**It shows that the script and the program work together, and that the script notices what goes wrong. It does not show what a policy does.** That is what the host is for.

The numbers are those of the script as it is now (SHA-256 `506ca1c20c74e17e0595ef1d090c979d4e4ebb19f06c620b520609af770e6151`). It was run through all of it again after the correction for case 4.

| What was started | What came out |
|---|---|
| **The control:** nothing broken, a debug build of the accepted program | 19 of 19 `ok` |
| **Every reading of a label broken,** in nine ways: `stat` fails with or without words, says `?`, nothing, one word, a label without a level, `unlabeled_t`, the right label with a failure, always the same label | Each ends before the first case, with no `ok` at all. **The script before 2026-12-28 passed all nine, with every case `ok`** |
| **`chcon` broken** in five ways: does nothing and says 0; does nothing and says 1; does it and says 1; changes another part; changes one part more | Each ends before the first case: a refusal could not be told from a failure |
| **Case 4 alone** (19 runs). The account may not change the user: the policy says so and the kernel answers `EACCES` | "not tried", with the kernel's line, and passed. *The one run of the 19, beside the control, that may pass* |
| **Case 4, no refusal by the policy:** `EACCES` although the policy allows it; `EPERM`; `chcon` fails silently; it only *says* "Permission denied"; it ends with 126; it fails once and works the next time; it changes another part; the refusal leaves no trace, or an empty one | `VOID` for 4, nothing after it, NOT passed, each |
| **A policy that refuses nothing** (the account's type is permissive), that cannot be asked, that answers with rubbish, or always no, or always yes | Ends before the first case. Refuses nothing, or is switched off, only *after* the start: 15 `VOID` |
| `awk`, `cat`, `grep`, `find`, `sha256sum`, `ls`, `sed` and `strace` broken in 22 ways: failing, silent with 0, half of the file, the first line only, a trace cut in the middle, an empty one | Never passed |
| **The same, one call at a time:** 567 runs, in each of which a single call goes wrong, for every call that the script makes of these ten tools | 556 not passed. **11 passed, and each was looked at:** in 6 a trace was cut behind the line that was looked for, and the number found in it is checked by the error put in there afterwards; in 3 the call was the first trial of `strace` or `cat`, whose words nobody uses; in 2 a file of case 13's first world was not written, which is written again before it is used. None of `stat`, `chcon`, `grep`, `find`, `ls`, `sed` or `sha256sum` |
| `getenforce` fails, is silent, or says `Permissive`; the process has no label; a rehearsal where there is a policy | Each ends before anything is made |
| **Six programs broken on purpose** (built from the accepted source with one change each) | No comparison: 5, 6. A missing label counts as none: 8a, 8b. The user is compared too: 4. The level is not: 6. It prints a value: 14. It looks at another path: 13. Each time these `FAILED`, and nothing else |
| **The rehearsal without a policy,** with the acceptance binary itself (9.2) | 13 `ok`, 6 "not tried". With the script before, the first time, 8a and 8b failed with this binary: it is linked with musl, which opens files by another system call, and the rehearsal looked for one only. Corrected; it does not concern a host with a policy |

*Three gaps of the new versions were found by these controls and closed:* 10 took silence for an answer; 9c a failing `grep` for another question; and the trial with a type that no policy has was content with any failure, where it has to be `EINVAL` and nothing else (seen in a first pass through the 605 calls of that version, 12 more of which passed).

*Not shown by all of this:* anything about a real policy, the kernels of el8 and el9, bash 4.4, and the acceptance binary where labels count: the library of the trial cannot get into a program that is linked statically.

Before (2026-12-26 and 27, with the script of then): the rehearsal; case 9c by itself; a program that takes a missing label for none; an error put in behind the last question; a path through a link, with `..`, on `/proc`, a relative one, a directory that is not there, a program from elsewhere or with another sum, a `run` that is there already, a misspelt or missing fourth word. Each ended as it should.

## 6. At the end

- On a host that lasts, the directory stays until the owner says that it can go. It is then removed by its exact path, after a look at what is in it. A disposable machine goes with everything in it, once the evidence is copied (9.4).
- The result goes into the evidence with the release of the host (el8 or el9), the kernel, the kind of file system and the program's SHA-256, without the name of a host, a person or a mount.

## 7. Not covered

- *Permissive and switched off* on a real host: neither is set up for this. The program treats permissive as enforcing. "Switched off" is held by tests with the kernel's answers put in, which were read from its source (4.18, 5.14, 6.6, 6.12).
- **The very file that is released:** it is built by CI from the merged commit, without debug assertions, and with `WS_RELEASE=1`. The same source, compiler, target and options otherwise, but not the same bytes. What it does in a scratch home is asked after the release (the plan, S5, step 6).
- A home that a site has labelled in its own way. Case 12 is the nearest to it.
- Other security modules, containers and file systems that are not in the list.

## 8. Not part of this, each a separate approval

- `ws claude-settings --compare` with the real home. It writes nothing, but it opens and reads the real settings. I'd leave that to S7, where the plan has it anyway.
- One start of the released program without debug assertions, which would read `/etc/claude-code`.

## 9. The target, and how it is done there

### 9.1. Which host

**The RHEL 8.10 host that `ws` is used on is not suitable, as far as it is recorded.** Its home is local, on an XFS volume of its own, by the preflights of stages 2.6d and 2.8a. But nothing that is on record says that it enforces, and what there is speaks against it (the owner has the particulars). Nobody has asked the host for this. No el9 host is known that is not WSL, and WSL has no policy.

**Approved instead (the owner, 2026-12-28): two disposable virtual machines,** one el8 and one el9, each started for this check alone and thrown away.

| | el8 | el9 |
|---|---|---|
| Release | AlmaLinux 8.10, a rebuild of RHEL 8.10 | AlmaLinux 9.9, a rebuild of RHEL 9.9 |
| Kernel | 4.18.0, el8_10 | 5.14.0, el9 |
| Image, from `https://repo.almalinux.org/almalinux/<8 or 9>/cloud/x86_64/images/` | `AlmaLinux-8-GenericCloud-8.10-20261123.x86_64.qcow2` | `AlmaLinux-9-GenericCloud-9.9-20261130.x86_64.qcow2` |
| SHA-256, from the publisher's signed `CHECKSUM` | `5c3f62b9649fd5649faaaa204c763d0ce671ba7a3012168f73a20df7a219d9c2` | `8d1aefbea25472d141055c2aa0a9da383fae2a948d676de8a689b47f74c1ee5b` |
| The key that signs it (fingerprint by `almalinux.org/security`, which is another place than the images') | `BC5EDDCADF502C077F1582882AE81E8ACED7258B` | `BF18AC2876178908D6E71267D36CB86CB86B3716` |
| The home is local | Yes: the machine has one disk, its image, and no network file system. The script checks it again | the same |
| An enforcing policy | Yes, as it was shipped (section 10). The script ends if not | the same |

**Where they run:** each on a GitHub-hosted `ubuntu-24.04` runner, those that are free for a public repository, from a branch `investigate/selinux-check` that is never merged, as with the registry. Nothing is installed or started on a machine of the owner's, no network of theirs is near it, and the log is there for everybody. The conditions of that investigation hold: `contents: read`, no secret, actions by their commit, a start by a push to that branch alone. GitHub promises hardware virtualisation on these runners only for Android. It was there each time. Without it `qemu` works in software: slower, with the same result.

**What it is not:** RHEL itself. The kernel, the policy and the tools are built from the same sources, by somebody else. If it has to be RHEL, its image needs a Red Hat account and must not be put on a public runner. A machine on this development host instead would need an approval of its own.

**Both, and not one:** el8 is the one that must not be left out: its kernel, its bash and its `coreutils` are the oldest that `ws` meets, and the one lasting host has them. el9 costs the same few minutes, and is the release of the other Linux host.

### 9.2. The program

The release's own command (`ws-release.yml`), with debug assertions, and without `WS_RELEASE`:

```bash
git -C <repository> archive <commit> | tar -x -C <a new directory>
cd <that directory>
export CARGO_PROFILE_RELEASE_DEBUG_ASSERTIONS=true WS_BUILD_COMMIT=<the commit's first 12 digits>
cargo build --release --locked -p ws --bin ws --target x86_64-unknown-linux-musl
sha256sum crates/target/x86_64-unknown-linux-musl/release/ws
```

Rust 1.100.1, as `rust-toolchain.toml` pins it. **Tried here** with `c8f40477`: two builds in two directories gave the same bytes (3,629,952; SHA-256 `f41ae451b6c942083a4408e31a6d5db5ed71c1f57b4eef3e87e5c07723178b8e`), linked statically; `ws --version` says `0.3.0-dev (c8f404778682)`. The sum holds for one place of cargo's own directory only, because paths of the dependencies are in the file. On the runner it is therefore built once, its sum written down, and compared again in each machine. The file from here is not used: it has this machine's paths in it.

### 9.3. The machine

The scripts are on the branch `investigate/selinux-check`, in `investigate/selinux-check/`, with a `README.md` that has the criteria from before the first run. In short:

| | |
|---|---|
| `image.sh` | Fetches the manifest, its signature and the key. The signature has to be the pinned key's and no other's, the manifest has to have the pinned sum for the pinned name, and the image has to have that sum. No redirection is followed. *Tried here:* a changed manifest, another key, a signature by the other release's key or by one that was put into the key file, none at all, other bytes: each refused |
| `vm.sh start` | QEMU as an **account of its own**, without a password, shell, home or `sudo`, in a unit of systemd's that sees no home, writes to one directory, has no capability and ends after an hour. KVM if that account can open it, else software. One way in: a port on the runner's `127.0.0.1`. The keys of both sides are made for this machine, so the first login already knows whom it talks to |
| in the machine | The image as it is, an account `check` without `sudo`, and the package `strace` from the distribution's own repository. Nothing about SELinux is set |
| `vm.sh stop` | On success, failure and after a step that took too long: the unit, the disk, the keys and the account go, and it says what is left |
| `look.sh` | The record is uploaded only if every file in it is known by name, and none has a key or a token |

### 9.4. In it, for each of the two programs

A new directory `~/ws-label-check-<random>`, made exclusively. The program, the script and two small ones (`run.sh`, `facts.sh`) are copied into it, and the sums of program and script are taken **there** and compared with the build's and the commit's. Then `facts.sh`, the script, and `facts.sh` again:

```bash
/usr/bin/bash --noprofile --norc $dir/stage3.1a-selinux-host.sh $dir/run $dir/ws $sha256 >$dir/result 2>&1 </dev/null
printf '%s\n' "$?" >$dir/status        # its own status, which ssh's trouble (255) cannot be taken for
```

`facts.sh` reads: release, kernel, `getenforce`, the kernel's own `enforce` and `policyvers`, `sestatus`, the sums of the policy and of the file contexts, all booleans, the process's label, the account, the home and its file system, the packages. Whatever of this is another afterwards is a fault.

1. **The acceptance program.** It has to come out as in section 4.
2. **After that, and only if that is so, the program that does not compare labels** (the first of the six in section 5). It has to end with 1 and `NOT passed`, with 5 and 6 `FAILED` *because* it replaced the settings, and every other case as in 1. That shows on a real policy that the check can fail, and for the right reason.

`judge.sh` decides that, and not a reader. It was tried on results of the closed world: other broken programs, a stopped script, a `VOID`, another status, a cut result, another release, a policy that was switched off meanwhile. Each was told as what it is.

**What is made on it:** two directories, mode 0700, each with the program (3.6 MB), the scripts and `run` (about 230 small files, 1.4 MB, all made up). Beside that only what any login writes. All of it goes with the machine.

**What is kept:** results, statuses, facts, sums, `ls -Z` of everything, the made-up worlds with their traces, the publisher's manifest and signature, the machine's words and its cleanup. As an artifact, in a copy outside the temporary directory on the development machine, and what is small also in the repository.

### 9.5. On a host that lasts

If the owner names one instead: section 1 first, then the steps of 9.4 with that host's own `ssh` words, without the machine and without the program that is broken on purpose. `strace` has to be there already, because nothing is installed. The three files are compared by their sums on both sides. `labels` and `mountinfo` name things of the host and stay out of the repository.

## 10. What came out (2026-12-28)

| | el8 (AlmaLinux 8.10) | el9 (AlmaLinux 9.9) |
|---|---|---|
| The acceptance program | 19 of 19 `ok`, 0, `result: passed, with SELinux enforcing` | the same |
| The program that does not compare | 5 and 6 `FAILED`, the others `ok`, 1, `result: NOT passed` | the same |

The script was `506ca1c2…`, the acceptance program `9532d1dd…`, built from `e657dd7f`. The exception for case 4 was not needed. The numbers, the limits and the one correction of the machinery are in the evidence ("the look at machines that enforce SELinux"), and the records in `../specs/2026-12-28-ws-selinux-check/`.
