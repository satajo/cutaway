use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{
    ArchitectureGraph, Element, ElementName, Fingerprint, GraphError, Mark, Relation, RelationKind,
};

use crate::ports::source_tree::{DirectoryPath, ProjectName, SourceFile};

/// The directory tree of a list of files - the root, every directory a file
/// lies in at any depth, and the files themselves - with the marks gathered
/// for its directories.
pub(crate) struct Tree<'a> {
    directories: BTreeMap<DirectoryPath, BTreeSet<Mark>>,
    files: &'a [SourceFile],
}

impl<'a> Tree<'a> {
    pub(crate) fn of(files: &'a [SourceFile]) -> Self {
        let mut directories = BTreeMap::from([(DirectoryPath::root(), BTreeSet::new())]);
        for file in files {
            let mut directory = Some(file.path.directory());
            while let Some(current) = directory {
                directory = current.parent();
                directories.entry(current).or_default();
            }
        }
        Self { directories, files }
    }

    /// The marks of a directory the tree holds; None for a directory it does
    /// not hold.
    pub(crate) fn marks_of(&mut self, directory: &DirectoryPath) -> Option<&mut BTreeSet<Mark>> {
        self.directories.get_mut(directory)
    }

    /// The tree as a graph: the root named `name`, every directory with its
    /// marks, every file with the fingerprint of its contents, and each of
    /// them contained in the directory it lies in.
    pub(crate) fn into_graph(self, name: &ProjectName) -> Result<ArchitectureGraph, GraphError> {
        let mut graph = ArchitectureGraph::new();
        let mut contains = Vec::new();
        for (directory, marks) in self.directories {
            let directory_name = match directory.name() {
                Some(segment) => ElementName::from(segment.clone()),
                None => ElementName::new(name.as_str()).expect("a project name is never empty"),
            };
            graph.add_element(Element::directory(
                directory.element_id(),
                directory_name,
                marks,
            ))?;
            if let Some(parent) = directory.parent() {
                contains.push(Relation {
                    from: parent.element_id(),
                    to: directory.element_id(),
                    kind: RelationKind::Contains,
                });
            }
        }
        for file in self.files {
            graph.add_element(Element::file(
                file.path.element_id(),
                ElementName::from(file.path.file_name().clone()),
                Some(Fingerprint::of(&file.contents)),
            ))?;
            contains.push(Relation {
                from: file.path.directory().element_id(),
                to: file.path.element_id(),
                kind: RelationKind::Contains,
            });
        }
        for relation in contains {
            graph.add_relation(relation)?;
        }
        Ok(graph)
    }
}
