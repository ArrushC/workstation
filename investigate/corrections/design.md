# The corrections of 2026-12-30 for `ws` 0.3.1, on Windows

This branch is never merged. It shows on a hosted Windows runner what the findings of 2026-12-30 say, first on the
program as it is on the pull request (`88c542c9`), and then on a draft of the corrections. The pull request's own
branch is not changed by it. Written before the first run.

**First commit** (`stage`: `before`): the program of `88c542c9` with points for the tests alone (`#[cfg(test)]`: in no
other build, a debug one included) and the tests. No other line of the program is changed.

**Second commit** (`stage`: `corrected`): the draft of the corrections. The tests are the same, but for the changed
arguments of two functions. Then also the whole suite, and the breakages of `breakages/`.

What `shown.sh` runs, and what is expected on Windows before the corrections:

| Test | Before | Why |
|---|---|---|
| `what_is_put_back_is_called_so_only_once_it_was_read_again` | fails | A: `closed` and `a directory` are called a success |
| `no_more_are_read_to_put_one_back_than_are_named` | fails | C: the 33rd is read and put back |
| `a_dotfile_that_cannot_be_compared_stays` | fails | B: closed to readers, a link, larger than 16 MiB |
| `a_dotfile_that_cannot_be_compared_when_windows_tries_again_stays` | fails | B: a further try after a look that failed |
| `what_is_saved_right_before_the_change_is_neither_removed_nor_replaced` | fails | c8, and B through `execute` |
| `an_index_that_cannot_be_read_stops_a_change` | fails | decision 2 |
| `an_interrupted_index_stops_a_change_where_no_home_is_known` | fails | b9 |
| `a_state_directory_in_what_mise_copies_is_not_used` | fails | e2 |
| `a_file_on_another_file_system_is_not_written_beside_itself` | fails, if the runner has two | finding 25 |
| `a_dotfile_that_is_saved_meanwhile_stays` | passes | what was right already |
| `a_dotfile_that_is_saved_while_windows_tries_again_stays` | passes | what was right already |
| `a_large_dotfile_is_reconciled_as_before` | passes | what has to stay as it is |

After the corrections every one of them is expected to pass.
