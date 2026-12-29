//! Independent headless differential oracle for verifying `gmuxd` and `gmux` CLI strictly
//! over Wire Protocol v1 (`gmux-proto`) with zero dependency on daemon internals.

pub mod grid;
pub mod suite;

pub use suite::{run_suite, CheckOutcome, OracleConfig};
