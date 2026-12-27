"""The manifest: which programs were built, where, from what (controls 4 and 5 of design.md).

manifest.py write <manifest> --prepared <file> --rustc <file> --patch <file>
                  --built <version>=<cargo's messages> (four times)
manifest.py check <manifest> --prepared <file> --patch <file> --table <new file>

A program knows the path it was built at. So each later job has to have each program at exactly
that path, with exactly those bytes, and trees made ready in the same way (prepare.sh's file).
`check` compares all of it, and only when all of it is right does it write the table that run.sh
starts programs from: version, role, path and working directory, tab-separated. Exit 1: something
is missing, elsewhere or another, and nothing may be started.

Standard library only.
"""

import argparse
import hashlib
import json
import re
import sys
from pathlib import Path

VERSIONS = ("now", "now-raw", "old", "old-raw")
# The test program of each version: the kit's, or T7's own.
TESTS = {
    "now": "registry_gap",
    "old": "registry_gap",
    "now-raw": "registry_lock",
    "old-raw": "registry_lock",
}
ROLES = ("test", "ws", "wsfake")
FORMAT = 1


class Stop(Exception):
    """Something is not as it has to be: what."""


def look(path, marker):
    """The SHA-256 of a program, its size, and whether the patch's marker is in its bytes."""
    if path.is_symlink() or not path.is_file():
        raise Stop(f"missing: {path}")
    data = path.read_bytes()
    return {
        "sha256": hashlib.sha256(data).hexdigest(),
        "bytes": len(data),
        "marker": marker in data,
    }


def marker_of(patch):
    """The marker text that the patch puts into a program."""
    found = re.findall(
        r'^\+\s*pub const MARKER: &str = "([^"\\]+)";$',
        patch.read_text(encoding="utf-8"),
        re.MULTILINE,
    )
    if len(found) != 1:
        raise Stop(f"{patch} has {len(found)} marker texts, not one")
    return found[0].encode()


def marker_is_right(version, role, has):
    """Control 5: in what records, and in nothing that is raw. (A recorded version's stand-in has
    no code of `ws` in it, so nothing is asked of that one.)"""
    if version.endswith("-raw"):
        return not has
    return has or role == "wsfake"


def prepared_of(path):
    """What prepare.sh wrote: a name, a tab, a value."""
    pairs = {}
    for line in path.read_text(encoding="utf-8").splitlines():
        name, tab, value = line.partition("\t")
        if not tab or name in pairs:
            raise Stop(f"{path}: not prepare.sh's: {line!r}")
        pairs[name] = value
    for version in VERSIONS:
        if f"commit.{version}" not in pairs:
            raise Stop(f"{path} names no commit of {version}")
    return pairs


def programs_of(version, messages):
    """The programs that cargo says it built (`--message-format=json`), by role."""
    wanted = {TESTS[version]: "test", "ws": "ws", "wsfake": "wsfake"}
    found = {}
    for line in messages.read_text(encoding="utf-8").splitlines():
        if not line.startswith("{"):
            continue
        message = json.loads(line)
        if message.get("reason") != "compiler-artifact" or not message.get("executable"):
            continue
        target = message["target"]
        role = wanted.get(target["name"])
        kind = "test" if role == "test" else "bin"
        if role is None or kind not in target["kind"]:
            continue
        if role in found:
            raise Stop(f"{version}: cargo names two programs for {role}")
        found[role] = {
            "path": message["executable"],
            # Where cargo itself runs a test: the package's directory.
            "cwd": str(Path(message["manifest_path"]).parent),
        }
    if sorted(found) != sorted(ROLES):
        raise Stop(f"{version}: cargo names {sorted(found)}, not {sorted(ROLES)}")
    return found


def write(args):
    built = {}
    for pair in args.built:
        version, equals, messages = pair.partition("=")
        if not equals or version not in VERSIONS or version in built:
            raise Stop(f"--built {pair}: not one of {VERSIONS}, or twice")
        built[version] = programs_of(version, Path(messages))
    if sorted(built) != sorted(VERSIONS):
        raise Stop(f"built: {sorted(built)}, not {sorted(VERSIONS)}")
    marker = marker_of(args.patch)
    programs = []
    for version in VERSIONS:
        for role in ROLES:
            program = built[version][role]
            if not Path(program["path"]).is_absolute():
                raise Stop(f"no absolute path: {program['path']}")
            seen = look(Path(program["path"]), marker)
            if not marker_is_right(version, role, seen["marker"]):
                raise Stop(
                    f"control 5: the marker is {'' if seen['marker'] else 'not '}in "
                    f"{version}'s {role}: {program['path']}"
                )
            programs.append({"version": version, "role": role, **program, **seen})
    if len({program["path"] for program in programs}) != len(programs):
        raise Stop("two programs have one path")
    manifest = {
        "format": FORMAT,
        "prepared": prepared_of(args.prepared),
        "rustc": args.rustc.read_text(encoding="utf-8").splitlines(),
        "marker": marker.decode(),
        "programs": programs,
    }
    with args.manifest.open("x", encoding="utf-8", newline="\n") as file:
        file.write(json.dumps(manifest, indent=1) + "\n")
    for program in programs:
        print(f"{program['sha256']}  {program['version']} {program['role']}: {program['path']}")
    print(f"manifest.py: {len(programs)} programs written down, with one compiler: "
          f"{manifest['rustc'][0]}")


def check(args):
    manifest = json.loads(args.manifest.read_text(encoding="utf-8"))
    if manifest.get("format") != FORMAT:
        raise Stop(f"{args.manifest} is of another format")
    wrong = []
    prepared = prepared_of(args.prepared)
    for name in sorted(set(prepared) | set(manifest["prepared"])):
        here, there = prepared.get(name), manifest["prepared"].get(name)
        if here != there:
            wrong.append(f"{name}: here {here}, where the programs were built {there}")
    marker = marker_of(args.patch)
    if marker.decode() != manifest["marker"]:
        wrong.append("the patch has another marker text")
    named = [(program["version"], program["role"]) for program in manifest["programs"]]
    if sorted(named) != sorted((v, r) for v in VERSIONS for r in ROLES):
        wrong.append(f"the manifest does not name each program once: {named}")
    for program in manifest["programs"]:
        which = f"{program['version']}'s {program['role']}"
        try:
            seen = look(Path(program["path"]), marker)
        except Stop as stop:
            wrong.append(f"{which}: {stop}")
            continue
        if seen["sha256"] != program["sha256"]:
            wrong.append(
                f"{which} is another: {program['path']}: {seen['sha256']}, "
                f"not {program['sha256']}"
            )
        if not marker_is_right(program["version"], program["role"], seen["marker"]):
            wrong.append(f"{which}: control 5: the marker is where it should not be, or missing")
    if wrong:
        raise Stop("; ".join(wrong))
    with args.table.open("x", encoding="utf-8", newline="\n") as file:
        for program in manifest["programs"]:
            row = (program["version"], program["role"], program["path"], program["cwd"])
            if any("\t" in field or "\n" in field for field in row):
                raise Stop(f"a path that a table cannot hold: {row}")
            file.write("\t".join(row) + "\n")
    print(f"manifest.py: controls 4 and 5 hold: {len(manifest['programs'])} programs, each at "
          "its path and with its SHA-256; the marker in the recorded ones and in no raw one")


def main(argv):
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    commands = parser.add_subparsers(dest="command", required=True)
    for name, does in (("write", write), ("check", check)):
        command = commands.add_parser(name)
        command.set_defaults(does=does)
        command.add_argument("manifest", type=Path)
        command.add_argument("--prepared", type=Path, required=True)
        command.add_argument("--patch", type=Path, required=True)
        if name == "write":
            command.add_argument("--rustc", type=Path, required=True)
            command.add_argument("--built", action="append", default=[], required=True)
        else:
            command.add_argument("--table", type=Path, required=True)
    args = parser.parse_args(argv)
    try:
        args.does(args)
    except Stop as stop:
        print(f"manifest.py: stopped: {stop}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
