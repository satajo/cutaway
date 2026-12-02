//! Builds the architecture model from a project's sources.
//!
//! This is the application core for inspecting a project. It reads sources
//! through the [`ports::source_tree::SourceTree`] port and builds an
//! [`cutaway_architecture::ArchitectureGraph`] whose structure is the
//! directory tree itself: every directory and every file stands in the graph
//! under its name on disk, the root included, whatever any analyzer reads.
//! Each [`ports::source_analyzer::SourceAnalyzer`] only adds to that tree -
//! marks on directories, declarations inside files, and dependencies - and
//! every addition carries the analyzer's name. Analysis never fails: what an
//! analyzer cannot read is a gap it declares, and the gaps come out beside
//! the graph. Adapters implement the ports; this crate performs no I/O
//! itself and names no concrete technology.

mod inspector;
pub mod ports;
mod tree;

pub use inspector::{DeclaredGap, Inspection, InspectionError, Missing, inspect};
