"""The bytes the Python writes for a record (stage 2.5, step 0):
`fixtures/phase2/records_bytes.json`.

    python records_bytes.py --write FILE
    python records_bytes.py --check FILE     (any Python 3.11+)

Each case is a record's value given to the Python's own `history.save` in a scratch
directory, and the bytes of the `record.json` it left. They are all ASCII (the Python
escapes everything else), so the record keeps them as text. What a native writer is held
to later: read `bytes`, write the value again, get `bytes`.

A case marked `not_json` is one the Python writes that is not JSON (`NaN`, `Infinity`):
recorded as what it does, not as something to reproduce. A case marked `lone_surrogate`
holds text that is not Unicode (an argument or a directory that was not UTF-8 reaches the
Python as lone surrogates, and it writes them as a `u` escape of `dcXX`): JSON by its grammar, and
refused by a reader that requires every string to be Unicode.
"""
import json
import sys
import tempfile
from pathlib import Path

REPO = Path(__file__).resolve().parents[4]
sys.path.insert(0, str(REPO / "scripts" / "ws"))

from wslib import history  # noqa: E402

FIXTURES = Path(__file__).resolve().parents[1] / "fixtures" / "phase2" / "records"


def run_record(**over):
    doc = {"cwd": "/home/someone/work", "host": "a-host", "platform": "Linux-6.1.0-test-x86_64-with-glibc2.34",
           "revision": "0123456789abcdef0123456789abcdef01234567", "branch": "main", "dirty": False,
           "started": "2026-01-02T03:04:05+00:00", "id": "20260102-030405-000001-0123456789ab",
           "argv": ["mise", "run", "test"], "label": "", "pid": 4242, "status": "finished", "exit_code": 0,
           "duration": 1.25, "ended": "2026-01-02T03:04:07+00:00"}
    doc.update(over)
    return doc


def bench_record(result, **over):
    doc = {"cwd": "/home/someone/work", "host": "a-host", "platform": "Linux-6.1.0-test-x86_64-with-glibc2.34",
           "revision": "", "branch": "", "dirty": False, "started": "2026-01-02T03:04:05+00:00",
           "id": "20260102-030405-000001-0123456789ab", "label": "", "command": "sleep 0.01", "runs": 10,
           "warmup": 1, "status": "finished", "exit_code": 0, "ended": "2026-01-02T03:04:07+00:00",
           "result": result}
    doc.update(over)
    return doc


def export(name):
    return json.loads((FIXTURES / name).read_text(encoding="utf-8"))["results"][0]


def cases():
    yield "a run", run_record(), False
    yield "a run still running", {k: v for k, v in run_record(status="running").items()
                                  if k not in ("exit_code", "duration", "ended")}, False
    yield "a run with an error", {**{k: v for k, v in run_record().items() if k not in ("exit_code", "duration", "ended")},
                                  "error": "[Errno 2] No such file or directory: 'job'", "exit_code": 127,
                                  "duration": 0.004, "ended": "2026-01-02T03:04:05+00:00"}, False
    yield "a run ended by a signal", run_record(exit_code=-15), False
    for n, seconds in enumerate([0.0, 7.020699558779597e-05, 1e-05, 0.0001, 0.001, 0.1, 0.30000000000000004,
                                 1.0, 100.0, 1e15, 1e16, 1.5e+16, 123456789.12345679, 1e22, 5e-324,
                                 1.7976931348623157e+308, 2.5e-07, 86400.5]):
        yield "duration %d" % n, run_record(duration=seconds), False
    yield "duration minus zero", run_record(duration=-0.0), False
    yield "argv empty", run_record(argv=[]), False
    yield "argv of odd words", run_record(argv=["job", "a b", "it's", 'q"q', "back\\slash", "sl/ash", "", "-x",
                                                  "--", "tab\there", "line\nbreak", "cr\rhere", "$HOME", "<&>"]), False
    yield "argv not ascii", run_record(argv=["caf\u00e9", "\u65e5\u672c\u8a9e", "\U0001f600", "\u2028", "\ufeff",
                                              "e\u0301"], label="\u00fcber"), False
    yield "argv control characters", run_record(argv=["\x00", "\x01\x1f", "\x7f", "\x80\x9f", "\x1b[31m"]), False
    yield "argv not unicode", run_record(argv=["\udcff", "ok\udc80\udcfe"], cwd="/home/someone/w\udce9rk"), False
    yield "label and cwd odd", run_record(label='a "label"\twith\\things', cwd="C:\\Users\\someone\\w\u00f6rk dir"), False
    yield "members of other kinds", run_record(pid=None, exit_code=True, duration=7, label=[], argv={}), False
    yield "numbers beyond 64 bits", run_record(pid=99999999999999999999, exit_code=-99999999999999999999), False
    yield "nested and empty", run_record(extra={"a": [], "b": {}, "c": [[]], "d": [{}], "e": [1, [2, [3]]],
                                                "f": {"g": {"h": None}}}), False
    yield "a benchmark, hyperfine 2.0.0 (recorded)", bench_record(export("hyperfine-2.0.0.json")), False
    yield "a benchmark, hyperfine 1.x (constructed)", bench_record(export("hyperfine-legacy-constructed.json")), False
    yield "a benchmark that failed", {k: v for k, v in bench_record(None, exit_code=1).items() if k != "result"}, False
    yield "a benchmark still running", {k: v for k, v in bench_record(None, status="running").items()
                                        if k not in ("exit_code", "ended", "result")}, False
    yield "a benchmark of many runs", bench_record(export("hyperfine-legacy-constructed.json"),
                                                   runs=99999999999999999999999999, warmup=0), False
    yield "not a number", run_record(duration=float("nan")), True
    yield "infinite", bench_record({"mean": float("inf"), "stddev": float("-inf")}), True


def written(value):
    with tempfile.TemporaryDirectory(prefix="ws-records-bytes-") as scratch:
        history.save(Path(scratch), value)
        return (Path(scratch) / "record.json").read_bytes()


def record():
    rows = []
    for name, value, not_json in cases():
        data = written(value)
        row = {"name": name, "bytes": data.decode("ascii")}
        if not_json:
            row["not_json"] = True
        if any(0xD800 <= ord(c) <= 0xDFFF for c in json.dumps(value, ensure_ascii=False)):
            row["lone_surrogate"] = True
        rows.append(row)
    return rows


def main(argv):
    if len(argv) != 2 or argv[0] not in ("--write", "--check"):
        sys.exit(__doc__)
    path = Path(argv[1])
    if argv[0] == "--write":
        path.write_text(json.dumps(record(), indent=1, ensure_ascii=True) + "\n", encoding="utf-8", newline="\n")
        return 0
    kept = json.loads(path.read_text(encoding="utf-8"))
    wrong = []
    if kept != record():
        wrong.append("the Python does not write what the record says")
    for row in kept:
        text = row["bytes"]
        # What the Python read back and wrote again is the same bytes: the record is a
        # fixed point of its own reader and writer.
        if written(json.loads(text)).decode("ascii") != text:
            wrong.append("%s: read and written again, it differs" % row["name"])
        if not text.endswith("}\n") or "\r" in text or not text.isascii():
            wrong.append("%s: not ASCII ending in one line break" % row["name"])
    if wrong:
        sys.exit("records_bytes: " + "; ".join(wrong))
    print("records_bytes: %d records, each what the Python writes and a fixed point of its reader and writer" % len(kept))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
