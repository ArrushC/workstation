//! The records of `ws runs` and `ws bench`: one private directory a run or a benchmark,
//! never shared, never indexed, never locked (phase 2 plan, "2.5: the plan", C, L and N).
//!
//! - `store`: where records are, how one is made (an exclusive directory, its name the
//!   time and a suffix), saved (whole, by a temporary file and a rename, 0600) and read
//!   back (strictly: what cannot be read is said to be so and never taken for another).
//!
//! The Python (`scripts/ws/wslib/history.py`) reads and writes the same files, and goes on
//! reading them while `ws resume` is its own: what is written here is what it writes.

pub mod store;
