"""ws-pinned-release.py: the released ws that a checkout pins, fetched and verified, for a CI job
that is going to run it (ws-ci.yml: notice-on-python-3-6).

    python3 -I scripts/ws-pinned-release.py <checkout> <directory to make>

The pin is the version in config.toml and the linux-x64 entry that mise.lock has for it. A pull
request may have written both, so they are data: they choose one of this repository's own releases,
and nothing else. Where it is, who has to have built it and what it holds stand here, and the
checkout has to agree with that. Then, each before the next:

  the tag ws-v<version>   names the commit (asked of GitHub)
  the archive             has the SHA-256 in mise.lock
  its attestation         says ws-release.yml, on main, from that commit, on GitHub's own runner
  <directory>/ws          is the archive's one file, taken from the bytes that were hashed

`says` in $GITHUB_OUTPUT is what that program has to answer to --version. Nothing here starts it.
Whatever does not hold ends this with one line and exit 1, before the directory is made: there is no
other version, no other source and no other ws to go on with. (A pull request runs its own copy of
this file too, as it does of the workflow: a change to either is for review to catch.)
"""

import hashlib
import io
import json
import os
import re
import subprocess
import sys
import tarfile
import tempfile
import tomllib
from pathlib import Path

REPO = "ArrushC/workstation"
TOOL = f"github:{REPO}"
CONFIGS = ("config*.toml", "conf.d/*.toml", "mise*.toml", ".mise*.toml")


def must(held, why):
    if not held:
        sys.exit(f"ws-pinned-release: refused: {why}")


def at(table, *keys):
    """What is at that path of tables, or None."""
    for key in keys:
        table = table.get(key) if isinstance(table, dict) else None
    return table


def pin(tree):
    """The version, its asset, the asset's URL and its SHA-256, as config.toml and mise.lock have them."""
    named = []  # every entry, in any file that mise may read, that names this repository
    for path in sorted(p for pattern in (*CONFIGS, "mise*.lock") for p in tree.glob(pattern)):
        try:
            tools = tomllib.loads(path.read_text(encoding="utf-8")).get("tools")
        except ValueError as error:
            sys.exit(f"ws-pinned-release: refused: {path.name} is not TOML: {error}")
        for key, value in tools.items() if isinstance(tools, dict) else ():
            if REPO.lower() in key.lower():
                named.append((path.name, key, value))
    where = [(name, key) for name, key, _ in named]
    must(where == [("config.toml", TOOL), ("mise.lock", TOOL)],
         f"the pin has to be {TOOL} in config.toml and in mise.lock, and nowhere else; it is in: {where}")
    config, entries = named[0][2], named[1][2]

    version = at(config, "version")
    must(isinstance(version, str) and re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version),
         f"config.toml: no plain version: {version!r}")
    pattern = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz"
    must(at(config, "version_prefix") == "ws-v" and at(config, "platforms", "linux-x64", "asset_pattern") == pattern,
         "config.toml: another tag or asset than ws-release.yml publishes")
    asset = pattern.replace("{{version}}", version)
    url = f"https://github.com/{REPO}/releases/download/ws-v{version}/{asset}"

    entries = entries if isinstance(entries, list) else []
    must(all((at(e, "version"), at(e, "backend")) == (version, TOOL) for e in entries),
         f"mise.lock: another version or backend than config.toml's {version}")
    linux = [(key, e[key]) for e in entries for key in e if key.startswith("platforms.linux-x64")]
    must([key for key, _ in linux] == ["platforms.linux-x64"], f"mise.lock: {len(linux)} entries for linux-x64, not the one")
    release = linux[0][1]
    assets = f"https://api.github.com/repos/{REPO}/releases/assets/"
    must(at(release, "url") == url and re.fullmatch(re.escape(assets) + "[0-9]+", str(at(release, "url_api"))),
         f"mise.lock: the URL is not {asset} of this repository's release ws-v{version}")
    must(at(release, "provenance") == "github-attestations", "mise.lock: no attestation is recorded")
    checksum = re.fullmatch(r"sha256:([0-9a-f]{64})", str(at(release, "checksum")))
    must(checksum, "mise.lock: no SHA-256")
    return version, asset, url, checksum[1]


def run(*argv):
    """A program's standard output. What it says of a failure is on standard error already."""
    done = subprocess.run(argv, stdout=subprocess.PIPE, text=True)
    must(done.returncode == 0, f"{argv[0]} {argv[1]} failed ({done.returncode})")
    return done.stdout


def main(tree, directory):
    version, asset, url, sha256 = pin(Path(tree))
    tag = json.loads(run("gh", "api", f"repos/{REPO}/git/ref/tags/ws-v{version}"))
    commit = str(at(tag, "object", "sha"))
    must((at(tag, "ref"), at(tag, "object", "type")) == (f"refs/tags/ws-v{version}", "commit")
         and re.fullmatch("[0-9a-f]{40}", commit), f"the tag ws-v{version} names no commit: {tag}")

    with tempfile.TemporaryDirectory() as scratch:
        path = Path(scratch, asset)
        run("curl", "-fsSL", "--proto", "=https", "--max-time", "300", "-o", str(path), url)
        archive = path.read_bytes()
        got = hashlib.sha256(archive).hexdigest()
        must(got == sha256, f"the archive is sha256:{got}, and mise.lock has sha256:{sha256}")
        run("gh", "attestation", "verify", str(path), "--repo", REPO,
            "--signer-workflow", f"{REPO}/.github/workflows/ws-release.yml",
            "--source-ref", "refs/heads/main", "--source-digest", commit, "--deny-self-hosted-runners")
    with tarfile.open(fileobj=io.BytesIO(archive), mode="r:gz") as tar:
        held = tar.getmembers()
        must(len(held) == 1 and held[0].name == "ws" and held[0].isreg(), f"the archive holds {held}, not one file, ws")
        program = tar.extractfile(held[0]).read()

    Path(directory).mkdir()
    target = Path(directory, "ws")
    target.write_bytes(program)
    target.chmod(0o755)
    says = f"ws {version} ({commit[:12]})"
    print(f"{says}: {asset}\n  archive  sha256:{sha256}, as in mise.lock, attested from {commit}\n"
          f"  program  sha256:{hashlib.sha256(program).hexdigest()}, its one file")
    with open(os.environ["GITHUB_OUTPUT"], "a", encoding="utf-8") as output:
        output.write(f"says={says}\n")


if __name__ == "__main__":
    main(*sys.argv[1:])
