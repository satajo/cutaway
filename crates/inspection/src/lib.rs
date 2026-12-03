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
//! An analyzer states five parts and the core runs them ([`analyze`]): a
//! survey of all files, which also says which files the analyzer reads; the
//! reading of each such file on its own; an index of what the readings say
//! across each other; the witness of each reading on its own against the
//! survey and the index; and the resolution of all of it into marks,
//! declarations and dependencies. The core owns the loops over the files
//! and reads and witnesses them on every core of the machine, telling a
//! [`ports::progress::ProgressObserver`] how far it has come.
//!
//! Analysis never fails on what the sources hold: what an analyzer cannot
//! read is a gap it declares, and the gaps come out beside the graph.
//! Adapters implement the ports; this crate performs no I/O itself and
//! names no concrete technology.

mod analysis;
mod inspector;
pub mod ports;
mod tree;

pub use analysis::{READING_STACK_SIZE, WorkerUnavailable, analyze};
pub use inspector::{DeclaredGap, Inspection, InspectionError, Missing, inspect};
