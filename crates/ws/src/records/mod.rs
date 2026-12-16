//! The records of `ws runs` and `ws bench`: one private directory a run or a benchmark,
//! never shared, never indexed, never locked (phase 2 plan, "2.5: the plan", C, L and N).
//!
//! - `args`: the command lines of `ws runs` and `ws bench`, read as the Python's argparse
//!   reads them.
//! - `casefold`: Python's full case folding (`runs search`) and the characters its
//!   `lower()` makes ASCII (`runs list <query>`), generated from the pinned Python.
//! - `show`: values, line endings and failures, written as the Python writes them.
//! - `runs`: the command `ws runs`.
//! - `signals`, `supervise`: the one command a run or benchmark starts, watched until it
//!   ends, interrupts acted on, its status recorded truthfully.
//! - `bench`: the command `ws bench`.
//! - `store`: where records are, how one is made (an exclusive directory, its name the
//!   time and a suffix), saved (whole, by a temporary file and a rename, 0600) and read
//!   back (strictly: what cannot be read is said to be so and never taken for another).
//! - `context`: the members that say where and when a record was made, and the native
//!   `platform` with the one comparison that sets the Python's libc suffix aside.
//! - `live`: whether a record's run can still be running: its supervisor's identity,
//!   collected when the run starts and checked when it is read; for a record from before,
//!   its pid (validated before the system is asked) and its start against the record's.
//!
//! The Python (`scripts/ws/wslib/history.py`) reads and writes the same files, and goes on
//! reading them while `ws resume` is its own: what is written here is what it writes.

pub mod args;
pub mod bench;
// Generated (`tests/support/casefold_table.py`): kept as the generator prints it.
#[rustfmt::skip]
pub mod casefold;
pub mod context;
pub mod live;
pub mod runs;
pub mod show;
pub mod signals;
pub mod store;
pub mod supervise;
