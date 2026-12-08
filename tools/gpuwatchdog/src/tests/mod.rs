//! The watchdog's tests, against a machine that exists only in memory.
//!
//! `support` is that machine and the helpers every test shares. The script's
//! own 85 tests are in `attribution`, `stages`, `walks`, `safety` and
//! `pieces`, each under the name it had in `tools/test_gpuwatchdog.py` less
//! its `test_`, one test for one, so that the two lists can be compared by
//! machine: no other `fn name()` belongs in those five files. What the 85
//! do not pin goes in `extra`.
//!
//! No test here runs notify-send, sends a signal, locks memory or writes
//! outside a directory of its own under the temp dir. (The tests of what
//! each module is by itself, the service's world among them, are in that
//! module's own file.)

pub(crate) mod support;

mod attribution;
mod extra;
mod pieces;
mod safety;
mod stages;
mod walks;
