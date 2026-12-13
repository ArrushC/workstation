# The two hyperfine exports

`hyperfine-2.0.0.json` is **recorded**: the export the pinned hyperfine (2.0.0, the
`hyperfine` pin in `config.toml`) wrote on 2026-12-13 for
`hyperfine --runs 3 --warmup 1 --export-json <file> -- 'sleep 0.01'`, run in a scratch
directory on Linux. Byte for byte as hyperfine wrote it.

`hyperfine-legacy-constructed.json` is **constructed**, not recorded. No hyperfine 1.x
binary was run (the owner decided, 2026-12-13, that none is to be downloaded or run for
this). Its shape is hyperfine 1.20.0's, read from the source at the `v1.20.0` tag:

- `src/export/json.rs`: `HyperfineSummary { results }`, written with
  `serde_json::to_vec_pretty` (two spaces);
- `src/benchmark/benchmark_result.rs`: `BenchmarkResult`, whose members are, in order,
  `command`, `mean`, `stddev` (`Option`: `null` after a single run), `median`, `user`,
  `system`, `min`, `max` (all seconds), `times` (`Option<Vec<seconds>>`, left out when
  absent), `memory_usage_byte` (`Option<Vec<u64>>`, left out when absent), `exit_codes`
  (`Vec<Option<i32>>`) and `parameters` (left out when empty);
  `command_with_unused_parameters` is never written.

Its values are those of the recorded 2.0.0 run, moved into that shape:
`summary.time_wall_clock`'s `mean`, `stddev`, `median`, `min` and `max`;
`summary.time_user.mean` and `summary.time_system.mean` as `user` and `system`; each
measurement's `time_wall_clock.value` in `times`, its `memory_peak_resident.value` as a
whole number in `memory_usage_byte`, and its `exit_code` in `exit_codes`.
