use std::fmt;

use crate::analyzer::AnalyzerName;
use crate::element::ElementId;

/// A directed relation between two elements of the same graph. A relation is
/// identified by its endpoints and its kind alone; who witnessed a
/// dependency is held beside it, as its [`DependencyOrigin`]s.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Relation {
    pub from: ElementId,
    pub to: ElementId,
    pub kind: RelationKind,
}

impl fmt::Display for Relation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let arrow = match self.kind {
            RelationKind::Contains => "contains",
            RelationKind::DependsOn => "depends on",
        };
        write!(f, "{} {arrow} {}", self.from, self.to)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RelationKind {
    /// `from` contains `to`: a directory its entries, a file the declarations
    /// written in it, a declaration the declarations written inside it.
    Contains,
    /// `from` needs `to`: a file imports from another, a manifest declares
    /// the package of a marked directory.
    DependsOn,
}

/// One witness of a dependency: the analyzer that read it, and what it read.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DependencyOrigin {
    pub analyzer: AnalyzerName,
    pub kind: DependencyKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum DependencyKind {
    /// Code in a file uses something.
    Import,
    /// A manifest declares that its package depends on another package, in
    /// any section of the manifest.
    Declared,
}
