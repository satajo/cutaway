//! The reference repository: a generated project of the size the budget is
//! stated for, about 11,000 elements and 54,000 dependencies.
//!
//! It nests as a real repository does. Four top-level directories hold 32
//! packages, each a marked directory with a manifest and a source tree a
//! few levels deep; every file declares a handful of types, functions and
//! inline modules, some of them written inside others. Most dependencies
//! stay inside their package, a good share cross into another, and the
//! packages near the front of the list are the ones the rest depend on.
//! Two analyzers read it, each its own packages, and both kinds of
//! dependency are there: the code's imports, and the packages each manifest
//! declares.
//!
//! The same seed always grows the same repository, so two runs time the
//! same work. [`Repository::evolved`] grows the next version of it for a
//! comparison: files leave and arrive, files change inside, dependencies
//! come and go, and one directory moves.

use std::collections::{BTreeSet, HashSet};

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, Colour, DeclarationKind, DependencyKind, DependencyOrigin,
    Element, ElementId, ElementName, Fingerprint, Mark, MarkLabel, PackageName, PathSegment,
    Relation, RelationKind,
};

/// How many dependencies the code of the grown version imports, on top of
/// the ones the manifests declare; the evolved version, which is the one
/// explored, loses some of them with the files it removes.
const IMPORTS: usize = 55_500;

/// The share of imports, in percent, that reach into another package.
const CROSSING: u64 = 40;

/// The top-level directories, how many packages each holds, and which
/// analyzer reads them.
const GROUPS: [(&str, usize, Analyzer); 4] = [
    ("crates", 12, Analyzer::Alpha),
    ("libs", 8, Analyzer::Alpha),
    ("services", 8, Analyzer::Beta),
    ("tools", 4, Analyzer::Beta),
];

const PACKAGE_NAMES: [&str; 12] = [
    "engine", "model", "storage", "network", "render", "query", "index", "codec", "config",
    "layout", "planner", "runtime",
];
const DIRECTORY_NAMES: [&str; 12] = [
    "core", "io", "api", "util", "domain", "adapters", "parse", "cache", "events", "graph",
    "schema", "support",
];
const FILE_NAMES: [&str; 16] = [
    "store", "reader", "writer", "session", "buffer", "parser", "token", "frame", "ledger",
    "signal", "router", "cursor", "builder", "handle", "registry", "pool",
];
const TYPE_NAMES: [&str; 16] = [
    "Config", "Store", "Index", "Session", "Reader", "Writer", "Cache", "Graph", "Layout", "Route",
    "Plan", "Query", "Event", "Buffer", "Parser", "Token",
];
const FUNCTION_NAMES: [&str; 16] = [
    "load", "save", "build", "parse", "render", "apply", "merge", "split", "open", "close",
    "fetch", "resolve", "update", "check", "flush", "encode",
];
const MODULE_NAMES: [&str; 4] = ["tests", "detail", "codec", "inner"];

/// The analyzers that read the repository.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Analyzer {
    Alpha,
    Beta,
}

impl Analyzer {
    fn name(self) -> AnalyzerName {
        AnalyzerName::new(match self {
            Self::Alpha => "Alpha",
            Self::Beta => "Beta",
        })
        .unwrap()
    }

    fn manifest(self) -> &'static str {
        match self {
            Self::Alpha => "Alpha.toml",
            Self::Beta => "beta.mod",
        }
    }

    fn mark(self, package: &str) -> Mark {
        let (label, colour) = match self {
            Self::Alpha => (
                "alpha package",
                Colour {
                    red: 0xde,
                    green: 0xa5,
                    blue: 0x84,
                },
            ),
            Self::Beta => (
                "beta module",
                Colour {
                    red: 0x00,
                    green: 0xad,
                    blue: 0xd8,
                },
            ),
        };
        Mark {
            analyzer: self.name(),
            label: MarkLabel::new(label).unwrap(),
            package: PackageName::new(package).unwrap(),
            colour,
        }
    }
}

/// A tiny deterministic generator: splitmix64.
struct Dice(u64);

impl Dice {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// One of `0..n`.
    fn below(&mut self, n: usize) -> usize {
        usize::try_from(self.next() % u64::try_from(n).unwrap()).unwrap()
    }

    /// One of `low..=high`.
    fn between(&mut self, low: usize, high: usize) -> usize {
        low + self.below(high - low + 1)
    }

    fn percent(&mut self, chance: u64) -> bool {
        self.next() % 100 < chance
    }

    /// One of `0..n`, the low end far more often than the high one.
    fn popular(&mut self, n: usize) -> usize {
        self.below(n).min(self.below(n)).min(self.below(n))
    }

    fn pick<'a>(&mut self, names: &[&'a str]) -> &'a str {
        names[self.below(names.len())]
    }
}

#[derive(Debug, Clone)]
struct Node {
    name: String,
    parent: Option<usize>,
    form: Form,
    package: Option<usize>,
    /// Gone from this version, together with everything inside it.
    gone: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Form {
    Directory,
    File { contents: u64 },
    Declaration(DeclarationKind),
}

#[derive(Debug, Clone)]
struct Package {
    directory: usize,
    manifest: usize,
    analyzer: Analyzer,
    name: String,
    /// The files and declarations of the package: what code depends from
    /// and on.
    ends: Vec<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
struct Dependency {
    from: usize,
    to: usize,
    kind: DependencyKind,
}

/// One version of the reference repository, as the tree it holds.
#[derive(Debug, Clone)]
pub(super) struct Repository {
    nodes: Vec<Node>,
    dependencies: Vec<Dependency>,
    packages: Vec<Package>,
}

impl Repository {
    /// The reference repository the seed grows.
    pub(super) fn grown(seed: u64) -> Self {
        let mut dice = Dice(seed);
        let mut repository = Self {
            nodes: vec![Node {
                name: "reference".to_owned(),
                parent: None,
                form: Form::Directory,
                package: None,
                gone: false,
            }],
            dependencies: Vec::new(),
            packages: Vec::new(),
        };
        repository.add(0, "README.md", Form::File { contents: 1 }, None);
        for (group, count, analyzer) in GROUPS {
            let directory = repository.add(0, group, Form::Directory, None);
            for number in 0..count {
                let name = format!("{}-{number}", PACKAGE_NAMES[number % PACKAGE_NAMES.len()]);
                repository.grow_package(&mut dice, directory, name, analyzer);
            }
        }
        repository.declare_manifests(&mut dice);
        repository.import(&mut dice, IMPORTS);
        repository
    }

    fn add(&mut self, parent: usize, name: &str, form: Form, package: Option<usize>) -> usize {
        self.nodes.push(Node {
            name: name.to_owned(),
            parent: Some(parent),
            form,
            package,
            gone: false,
        });
        self.nodes.len() - 1
    }

    fn grow_package(&mut self, dice: &mut Dice, group: usize, name: String, analyzer: Analyzer) {
        let package = self.packages.len();
        let directory = self.add(group, &name, Form::Directory, Some(package));
        let manifest = self.add(
            directory,
            analyzer.manifest(),
            Form::File {
                contents: dice.next(),
            },
            Some(package),
        );
        self.packages.push(Package {
            directory,
            manifest,
            analyzer,
            name,
            ends: vec![manifest],
        });
        let source = self.add(directory, "src", Form::Directory, Some(package));
        self.grow_directory(dice, source, package, 0);
    }

    fn grow_directory(&mut self, dice: &mut Dice, directory: usize, package: usize, depth: usize) {
        let directories = match depth {
            0 => dice.between(3, 4),
            1 | 2 => dice.between(0, 3),
            _ => 0,
        };
        let mut taken = HashSet::new();
        for _ in 0..directories {
            let name = unique(&mut taken, dice.pick(&DIRECTORY_NAMES));
            let inner = self.add(directory, &name, Form::Directory, Some(package));
            self.grow_directory(dice, inner, package, depth + 1);
        }
        for _ in 0..dice.between(2, 5) {
            self.grow_file(dice, directory, package, &mut taken);
        }
    }

    fn grow_file(
        &mut self,
        dice: &mut Dice,
        directory: usize,
        package: usize,
        taken: &mut HashSet<String>,
    ) -> usize {
        let name = format!("{}.src", unique(taken, dice.pick(&FILE_NAMES)));
        let file = self.add(
            directory,
            &name,
            Form::File {
                contents: dice.next(),
            },
            Some(package),
        );
        self.packages[package].ends.push(file);
        let mut declared = HashSet::new();
        for _ in 0..dice.between(1, 4) {
            let roll = dice.below(100);
            let (kind, names, inside): (_, &[&str], _) = if roll < 45 {
                (DeclarationKind::Type, &TYPE_NAMES, dice.between(0, 2))
            } else if roll < 85 {
                (DeclarationKind::Function, &FUNCTION_NAMES, 0)
            } else {
                (DeclarationKind::Module, &MODULE_NAMES, dice.between(1, 2))
            };
            let outer = self.declare(
                file,
                kind,
                &unique(&mut declared, dice.pick(names)),
                package,
            );
            let mut methods = HashSet::new();
            for _ in 0..inside {
                let name = unique(&mut methods, dice.pick(&FUNCTION_NAMES));
                self.declare(outer, DeclarationKind::Function, &name, package);
            }
        }
        file
    }

    fn declare(
        &mut self,
        holder: usize,
        kind: DeclarationKind,
        name: &str,
        package: usize,
    ) -> usize {
        let declaration = self.add(holder, name, Form::Declaration(kind), Some(package));
        self.packages[package].ends.push(declaration);
        declaration
    }

    /// Every manifest declares a few of the packages near the front of the
    /// list.
    fn declare_manifests(&mut self, dice: &mut Dice) {
        for package in 0..self.packages.len() {
            for _ in 0..dice.between(3, 6) {
                let other = dice.popular(self.packages.len());
                if other == package {
                    continue;
                }
                let dependency = Dependency {
                    from: self.packages[package].manifest,
                    to: self.packages[other].directory,
                    kind: DependencyKind::Declared,
                };
                if !self.dependencies.contains(&dependency) {
                    self.dependencies.push(dependency);
                }
            }
        }
    }

    /// Adds `count` imports no version held before.
    fn import(&mut self, dice: &mut Dice, count: usize) {
        let mut held: HashSet<Dependency> = self.dependencies.iter().copied().collect();
        let sizes: Vec<usize> = self.packages.iter().map(|p| p.ends.len()).collect();
        let total: usize = sizes.iter().sum();
        let mut added = 0;
        while added < count {
            let mut at = dice.below(total);
            let package = sizes
                .iter()
                .position(|size| {
                    if at < *size {
                        true
                    } else {
                        at -= size;
                        false
                    }
                })
                .unwrap();
            let from = self.packages[package].ends[at];
            let target = if dice.percent(CROSSING) {
                dice.popular(self.packages.len())
            } else {
                package
            };
            let ends = &self.packages[target].ends;
            let to = ends[dice.below(ends.len())];
            let dependency = Dependency {
                from,
                to,
                kind: DependencyKind::Import,
            };
            if from == to || self.nodes[from].gone || self.nodes[to].gone {
                continue;
            }
            if held.insert(dependency) {
                self.dependencies.push(dependency);
                added += 1;
            }
        }
    }

    /// The next version: the packages `changing` names lose files and gain
    /// new ones, some of their files change inside, dependencies among them
    /// come and go, and one directory of the first moves into another.
    pub(super) fn evolved(&self, seed: u64, changing: &[usize]) -> Self {
        let mut dice = Dice(seed);
        let mut next = self.clone();
        for &package in changing {
            let files: Vec<usize> = next.packages[package]
                .ends
                .iter()
                .copied()
                .filter(|end| matches!(next.nodes[*end].form, Form::File { .. }))
                .collect();
            for _ in 0..8 {
                let file = files[1 + dice.below(files.len() - 1)];
                next.nodes[file].gone = true;
            }
            for _ in 0..20 {
                let file = files[1 + dice.below(files.len() - 1)];
                if let Form::File { contents } = &mut next.nodes[file].form {
                    *contents = dice.next();
                }
            }
            for _ in 0..8 {
                let directory = next.nodes[files[1 + dice.below(files.len() - 1)]]
                    .parent
                    .unwrap();
                let mut taken = next.names_in(directory);
                next.grow_file(&mut dice, directory, package, &mut taken);
            }
        }
        let first = changing[0];
        let moved = next.directories_at(first, 1)[0];
        let into = *next
            .directories_at(first, 1)
            .iter()
            .find(|other| {
                **other != moved && !next.names_in(**other).contains(&next.nodes[moved].name)
            })
            .unwrap();
        next.nodes[moved].parent = Some(into);
        let changed: BTreeSet<usize> = changing.iter().copied().collect();
        let mut dropped = 0;
        next.dependencies.retain(|dependency| {
            let among = [dependency.from, dependency.to].iter().all(|end| {
                next.nodes[*end]
                    .package
                    .is_some_and(|p| changed.contains(&p))
            });
            let drop = among && dropped < 300 && dice.percent(10);
            dropped += usize::from(drop);
            !drop
        });
        let mut arrived = HashSet::new();
        while arrived.len() < 300 {
            let from_package = changing[dice.below(changing.len())];
            let to_package = changing[dice.below(changing.len())];
            let from = next.packages[from_package].ends
                [dice.below(next.packages[from_package].ends.len())];
            let to =
                next.packages[to_package].ends[dice.below(next.packages[to_package].ends.len())];
            let dependency = Dependency {
                from,
                to,
                kind: DependencyKind::Import,
            };
            if from != to && !next.dependencies.contains(&dependency) && arrived.insert(dependency)
            {
                next.dependencies.push(dependency);
            }
        }
        next
    }

    fn names_in(&self, directory: usize) -> HashSet<String> {
        self.nodes
            .iter()
            .filter(|node| node.parent == Some(directory))
            .map(|node| node.name.trim_end_matches(".src").to_owned())
            .collect()
    }

    /// The directories of one package at a depth below its source root.
    fn directories_at(&self, package: usize, depth: usize) -> Vec<usize> {
        (0..self.nodes.len())
            .filter(|index| {
                self.nodes[*index].package == Some(package)
                    && self.nodes[*index].form == Form::Directory
                    && self.depth_below_source(*index) == Some(depth)
            })
            .collect()
    }

    fn depth_below_source(&self, index: usize) -> Option<usize> {
        let mut depth = 0;
        let mut at = index;
        loop {
            if self.nodes[at].name == "src" && self.nodes[at].package.is_some() {
                return Some(depth);
            }
            at = self.nodes[at].parent?;
            depth += 1;
        }
    }

    /// The graph of this version, built as the inspection core builds one:
    /// the tree first, then the declarations nested where they are written,
    /// then every dependency under the analyzer that read it.
    pub(super) fn graph(&self) -> ArchitectureGraph {
        let ids = self.ids();
        let mut graph = ArchitectureGraph::new();
        for (index, id) in ids.iter().enumerate() {
            if let Some(id) = id {
                graph.add_element(self.element(index, id.clone())).unwrap();
            }
        }
        for (index, id) in ids.iter().enumerate() {
            if let (Some(id), Some(parent)) = (id, self.nodes[index].parent) {
                graph
                    .add_relation(Relation {
                        from: ids[parent].clone().unwrap(),
                        to: id.clone(),
                        kind: RelationKind::Contains,
                    })
                    .unwrap();
            }
        }
        for dependency in &self.dependencies {
            let (Some(from), Some(to)) = (&ids[dependency.from], &ids[dependency.to]) else {
                continue;
            };
            graph
                .record_dependency(
                    from.clone(),
                    to.clone(),
                    DependencyOrigin {
                        analyzer: self.analyzer_of(dependency.from).name(),
                        kind: dependency.kind,
                    },
                )
                .unwrap();
        }
        graph
    }

    fn analyzer_of(&self, index: usize) -> Analyzer {
        self.nodes[index]
            .package
            .map_or(Analyzer::Alpha, |package| self.packages[package].analyzer)
    }

    fn element(&self, index: usize, id: ElementId) -> Element {
        let node = &self.nodes[index];
        match node.form {
            Form::Directory => {
                let marks = node
                    .package
                    .filter(|package| self.packages[*package].directory == index)
                    .map(|package| {
                        let package = &self.packages[package];
                        package.analyzer.mark(&package.name)
                    })
                    .into_iter()
                    .collect();
                Element::directory(id, ElementName::new(node.name.clone()).unwrap(), marks)
            }
            Form::File { contents } => Element::file(
                id,
                ElementName::new(node.name.clone()).unwrap(),
                Some(Fingerprint::of(&contents.to_le_bytes())),
            ),
            Form::Declaration(kind) => Element::declaration(
                id,
                ElementName::new(self.qualified(index)).unwrap(),
                kind,
                Some(self.analyzer_of(index).name()),
            ),
        }
    }

    /// The name of a declaration qualified by the declarations around it.
    fn qualified(&self, index: usize) -> String {
        let mut names = vec![self.nodes[index].name.as_str()];
        let mut at = self.nodes[index].parent;
        while let Some(holder) = at {
            if !matches!(self.nodes[holder].form, Form::Declaration(_)) {
                break;
            }
            names.push(&self.nodes[holder].name);
            at = self.nodes[holder].parent;
        }
        names.reverse();
        names.join("::")
    }

    /// The id of every node this version holds, and None for one gone from
    /// it.
    fn ids(&self) -> Vec<Option<ElementId>> {
        let mut named = vec![Named::Unknown; self.nodes.len()];
        (0..self.nodes.len())
            .map(|index| self.id_of(index, &mut named))
            .collect()
    }

    fn id_of(&self, index: usize, named: &mut [Named]) -> Option<ElementId> {
        match &named[index] {
            Named::At(id) => return Some(id.clone()),
            Named::Gone => return None,
            Named::Unknown => {}
        }
        let node = &self.nodes[index];
        let id = if node.gone {
            None
        } else {
            match node.parent {
                None => Some(ElementId::root()),
                Some(parent) => self.id_of(parent, named).map(|parent_id| match node.form {
                    Form::Directory | Form::File { .. } => {
                        ElementId::child(&parent_id, &PathSegment::new(node.name.clone()).unwrap())
                    }
                    Form::Declaration(kind) => ElementId::declaration(
                        &self.file_id(index, named),
                        kind,
                        &ElementName::new(self.qualified(index)).unwrap(),
                    ),
                }),
            }
        };
        named[index] = id.clone().map_or(Named::Gone, Named::At);
        id
    }

    fn file_id(&self, index: usize, named: &mut [Named]) -> ElementId {
        let mut at = self.nodes[index].parent.unwrap();
        while !matches!(self.nodes[at].form, Form::File { .. }) {
            at = self.nodes[at].parent.unwrap();
        }
        self.id_of(at, named).unwrap()
    }

    pub(super) fn package_count(&self) -> usize {
        self.packages.len()
    }

    /// The directory of a package.
    pub(super) fn package(&self, package: usize) -> ElementId {
        self.id(self.packages[package].directory)
    }

    /// A top-level directory.
    pub(super) fn group(&self, name: &str) -> ElementId {
        let index = self
            .nodes
            .iter()
            .position(|node| node.parent == Some(0) && node.name == name)
            .unwrap();
        self.id(index)
    }

    /// The declaration of a package nested deepest in the tree, and its
    /// name.
    pub(super) fn deepest_declaration(&self, package: usize) -> (ElementId, String) {
        let deepest = self.packages[package]
            .ends
            .iter()
            .copied()
            .filter(|end| matches!(self.nodes[*end].form, Form::Declaration(_)))
            .max_by_key(|end| {
                std::iter::successors(Some(*end), |at| self.nodes[*at].parent).count()
            })
            .unwrap();
        (self.id(deepest), self.qualified(deepest))
    }

    /// A file of a package that declares something.
    pub(super) fn declaring_file(&self, package: usize) -> ElementId {
        let file = self.packages[package]
            .ends
            .iter()
            .copied()
            .find(|end| {
                matches!(self.nodes[*end].form, Form::File { .. })
                    && self.nodes.iter().any(|node| node.parent == Some(*end))
            })
            .unwrap();
        self.id(file)
    }

    fn id(&self, index: usize) -> ElementId {
        self.ids()[index].clone().unwrap()
    }
}

/// `name`, or `name` with the first number that makes it one `taken` does
/// not hold yet; taken from here on.
fn unique(taken: &mut HashSet<String>, name: &str) -> String {
    let mut candidate = name.to_owned();
    let mut number = 2;
    while taken.contains(&candidate) {
        candidate = format!("{name}{number}");
        number += 1;
    }
    taken.insert(candidate.clone());
    candidate
}

/// How far naming one node has come.
#[derive(Debug, Clone)]
enum Named {
    Unknown,
    Gone,
    At(ElementId),
}
