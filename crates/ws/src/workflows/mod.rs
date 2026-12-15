//! The commands that hand their work to another program, which owns it: `ws backup`
//! (restic), `ws services` (process-compose), `ws debug` (rr). Native from 0.1.18 (stage
//! 2.6a), held to what the Python did (`tests/tools_reference.rs`) and to the owner's
//! decisions where they depart from it (phase 2 plan, "2.6: the plan", L, M and O).

pub mod args;
