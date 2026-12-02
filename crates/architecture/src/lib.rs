//! The architecture model of a software project.
//!
//! This crate is the innermost domain of Cutaway: a graph of architecture
//! elements and the relations between them. It performs no I/O and depends
//! on no framework.
//!
//! The directory tree of the project is the one structure of the model:
//! every directory and every file is an element under its name on disk, the
//! root included, and contains what it contains on disk. Analyzers only add
//! to that tree - marks on directories, declarations inside files, and
//! dependencies between elements - and every addition names the analyzer
//! that made it.

#[macro_use]
mod text;

mod analyzer;
mod element;
mod graph;
mod mark;
mod relation;

pub use analyzer::{AnalyzerName, InvalidAnalyzerName};
pub use element::{
    DeclarationKind, Element, ElementId, ElementKind, ElementName, Fingerprint, InvalidElementId,
    InvalidElementName, InvalidPathSegment, PathSegment,
};
pub use graph::{ArchitectureGraph, GraphError};
pub use mark::{Colour, InvalidMarkLabel, InvalidPackageName, Mark, MarkLabel, PackageName};
pub use relation::{DependencyKind, DependencyOrigin, Relation, RelationKind};
