# The registry that is not there for a moment: experiments

This directory and `.github/workflows/investigate-registry-gap.yml` exist on the branch `investigate/registry-gap` alone. They are never merged.

One line beside them is changed too: `scripts/ci-scope.sh` has a rule for `investigate/`, because the repository's lint asks one for every path. It is no part of the product, and none of the four programs is built from this branch's own tree.

- `design.md`: what is asked, compared and counted, and what each result means. It was fixed before the first run.
- `stage`: `pilot` or `full`. With `pilot`, only the jobs `build` and `pilot` run.
- `recording.patch`, `registry_gap.rs`, `prepare.sh`: the recorder, the test, and how both versions get them.
- `manifest.py`, `run.sh`: the programs compared with what was built, then one runner's runs.
- `analyse.py`, `test_analyse.py`: `analyse.py <directory with every artifact, unpacked>` counts, compares and says which criterion holds.
