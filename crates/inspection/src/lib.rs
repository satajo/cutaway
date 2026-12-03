//! Builds the architecture model from a project's sources.
//!
//! This is the application core for inspecting a project. It reads sources
//! through the [`ports::source_tree::SourceTree`] port and builds an
//! [`cutaway_architecture::ArchitectureGraph`] whose structure is the
//! directory tree itself: every directory and every file stands in the graph
//! under its name on disk, the root included, whatever any analyzer reads.
//! Each [`ports::source_analyzer::SourceAnalyzer`] only adds to that tree -
//! marks on directories, declarations inside files, and dependencies - and
//! every addition carries the analyzer's name.
//!
//! An analyzer states three parts and the core runs them ([`analyze`]): a
//! survey of all files, which also says which files the analyzer reads; the
//! reading of each such file on its own; and the resolution of the survey
//! and every reading into marks, declarations and dependencies. The core
//! owns the loop over the files.
//!
//! Analysis never fails: what an analyzer cannot read is a gap it declares,
//! and the gaps come out beside the graph. Adapters implement the ports;
//! this crate performs no I/O itself and names no concrete technology.

mod analysis;
mod inspector;
pub mod ports;
mod tree;

pub use analysis::analyze;
pub use inspector::{DeclaredGap, Inspection, InspectionError, Missing, inspect};
