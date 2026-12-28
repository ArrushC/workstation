"""ws-pinned-release.py: the released ws that a checkout pins, fetched and verified, for a CI job
that is going to run it (ws-ci.yml: notice-on-python-3-6).

    python3 -I scripts/ws-pinned-release.py <checkout> <directory to make>

The pin is the line that ws-pin.sh writes in config.toml, and mise.lock's linux-x64 entry for it. A
pull request may have written both, so they are data: they choose one of this repository's own
releases, and nothing else. Where it is, who has to have built it and what it holds stand here,
and the checkout has to agree with that. Then, each before the next:

  the tag ws-v<version>   names the commit (asked of GitHub)
  the archive             has the SHA-256 in mise.lock
  its attestation         is ws-release.yml's, on main, from that commit, on GitHub's own runner,
                          for an archive of that name (so of that version) with that SHA-256
  <directory>/ws          is the archive's one file, taken from the bytes that were hashed

`says` in $GITHUB_OUTPUT is what that program has to answer to --version. Nothing here starts it.
Whatever does not hold ends this with its reason and exit 1, and no directory is made: there is no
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
LINUX = "ws-{{version}}-x86_64-unknown-linux-musl.tar.gz"
WINDOWS = "ws-{{version}}-x86_64-pc-windows-msvc.zip"
READ_BY_MISE = ("config*.toml", "conf.d/*.toml", "mise*.toml", ".mise*.toml", "mise*.lock")
SIGNER = f"https://github.com/{REPO}/.github/workflows/ws-release.yml@refs/heads/main"


def must(held, why):
    if not held:
        sys.exit(f"ws-pinned-release: refused: {why}")


def pin(tree):
    """The version, its asset, the asset's URL and its SHA-256, as config.toml and mise.lock have them."""
    pinned = {}
    for path in sorted(p for pattern in READ_BY_MISE for p in tree.glob(pattern)):
        document = tomllib.loads(path.read_text(encoding="utf-8"))
        if path in (tree / "config.toml", tree / "mise.lock"):  # conf.d may have a config.toml too
            pinned[path.name] = document.get("tools", {}).pop(TOOL, None)
        # An alias, a second entry, another spelling or backend: mise might follow it.
        must(REPO.lower() not in json.dumps(document, default=str).lower(),
             f"{path.name!r} names {REPO} in another place than the pin")
    config, entries = pinned.get("config.toml"), pinned.get("mise.lock")
    must(isinstance(config, dict), "config.toml: no pin")
    must(isinstance(entries, list), "mise.lock: no entries for the pin")

    version = config.get("version")
    must(isinstance(version, str) and re.fullmatch(r"(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}", version),
         f"config.toml: no plain version: {version!r}")
    must(config == {"version": version, "version_prefix": "ws-v", "platforms": {
        "linux-x64": {"asset_pattern": LINUX}, "windows-x64": {"asset_pattern": WINDOWS}}},
         "config.toml: the pin is not as ws-pin.sh writes it")

    must(all((e.get("version"), e.get("backend"), e.get("specifiers", [version])) == (version, TOOL, [version])
             for e in entries), f"mise.lock: another version or backend than config.toml's {version}")
    linux = [(key, e) for e in entries for key in e if key.startswith("platforms.linux-x64")]
    must([key for key, _ in linux] == ["platforms.linux-x64"], f"mise.lock: {len(linux)} entries for linux-x64, not the one")
    entry = linux[0][1]
    release, options = entry["platforms.linux-x64"], entry.get("options", {})
    must(options.get("asset_pattern", LINUX).replace(" ", "") == LINUX and options.get("version_prefix", "ws-v") == "ws-v",
         "mise.lock: another tag or asset than config.toml's")
    asset = LINUX.replace("{{version}}", version)
    url = f"https://github.com/{REPO}/releases/download/ws-v{version}/{asset}"
    must(release.get("url") == url, f"mise.lock: the URL is not {url}")
    api = release.get("url_api")
    must(api is None or re.fullmatch(rf"https://api\.github\.com/repos/{REPO}/releases/assets/[0-9]+", api),
         f"mise.lock: the asset is not this repository's: {api!r}")
    must(release.get("provenance") == "github-attestations", "mise.lock: no attestation is recorded")
    checksum = re.fullmatch(r"sha256:([0-9a-f]{64})", release.get("checksum", ""))
    must(checksum, "mise.lock: no SHA-256")
    return version, asset, url, checksum[1]


def run(*argv):
    """A program's standard output. What it says of a failure is on standard error already."""
    done = subprocess.run(argv, stdout=subprocess.PIPE, text=True)
    must(done.returncode == 0, f"{argv[0]} {argv[1]} failed ({done.returncode})")
    return done.stdout


def main(tree, directory):
    output = os.environ["GITHUB_OUTPUT"]
    version, asset, url, sha256 = pin(Path(tree))
    tag = json.loads(run("gh", "api", f"repos/{REPO}/git/ref/tags/ws-v{version}"))
    commit = tag["object"]["sha"]
    must((tag["ref"], tag["object"]["type"]) == (f"refs/tags/ws-v{version}", "commit") and
         re.fullmatch("[0-9a-f]{40}", commit), f"the tag ws-v{version} names no commit: {tag}")

    with tempfile.TemporaryDirectory() as scratch:
        path = Path(scratch, asset)
        run("curl", "-fsSL", "--proto", "=https", "--max-time", "300", "-o", str(path), url)
        archive = path.read_bytes()
        got = hashlib.sha256(archive).hexdigest()
        must(got == sha256, f"the archive is sha256:{got}, and mise.lock has sha256:{sha256}")
        attested = json.loads(run(
            "gh", "attestation", "verify", str(path), "--repo", REPO, "--cert-identity", SIGNER, "--source-ref",
            "refs/heads/main", "--source-digest", commit, "--deny-self-hosted-runners", "--format", "json"))
    subjects = [s for one in attested for s in one["verificationResult"]["statement"]["subject"]]
    must({"name": asset, "digest": {"sha256": sha256}} in subjects, f"the attestation is not for {asset}: {subjects}")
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
    with open(output, "a", encoding="utf-8") as file:
        file.write(f"says={says}\n")


if __name__ == "__main__":
    try:
        main(*sys.argv[1:])
    except Exception as error:  # one line says what it was, whatever it was
        sys.exit(f"ws-pinned-release: refused: {type(error).__name__}: {error}")
