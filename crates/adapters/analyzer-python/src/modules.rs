//! The module catalogue: which files and directories are modules, which
//! directories an absolute import resolves from, and where a module name
//! leads.
//!
//! A module is a `.py` file, a directory holding an `__init__.py` (the file
//! stands for it), or a directory holding `.py` files somewhere beneath it
//! but no `__init__.py` of its own (a namespace package, which no file stands
//! for). A directory holding no `.py` file at all is no module: data and
//! documents sit in directories whose names collide with packages from
//! outside the repository.
//!
//! Nothing in a repository declares where absolute imports resolve from, so
//! the roots are inferred from the layout: the repository root; every
//! directory holding a `pyproject.toml`, and the `src` directory beside it
//! where there is one; and the directory above the topmost directory of every
//! chain of directories holding `__init__.py`.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::iter;
use std::num::NonZeroUsize;

use cutaway_inspection::ports::source_analyzer::{
    DeclarationRef, DependencyEnd, ImportCandidate, ImportCandidates,
};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

use crate::bindings::{Bindings, Bound};
use crate::declarations::DeclarationIndex;
use crate::manifest;

/// The file that makes a directory a regular package and stands for it.
const PACKAGE_INIT: &str = "__init__.py";

/// The directory beside a `pyproject.toml` that holds the package's modules
/// in the layout that keeps them apart from everything else of the project.
const SOURCE_LAYOUT: &str = "src";

/// Whether the file at `path` is source this analyzer reads. Stubs (`.pyi`)
/// restate modules that are usually present as well, and are not read.
pub fn is_source(path: &SourcePath) -> bool {
    path.extension() == Some("py")
}

/// Whether `path` lies anywhere beneath `directory`.
pub fn lies_within(path: &SourcePath, directory: &DirectoryPath) -> bool {
    path.directory()
        .segments()
        .starts_with(directory.segments())
}

/// One name as Python writes it: an identifier, never empty.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Identifier(String);

impl Identifier {
    pub fn new(text: &str) -> Option<Self> {
        (!text.is_empty()).then(|| Self(text.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// Whether the name is kept to its own module or class by convention:
    /// it starts with an underscore, which covers the dunder names.
    pub fn is_private(&self) -> bool {
        self.0.starts_with('_')
    }
}

/// A dotted module name, `engine.physics.body`: one identifier or more.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ModuleName(Vec<Identifier>);

impl ModuleName {
    pub fn new(segments: Vec<Identifier>) -> Option<Self> {
        (!segments.is_empty()).then_some(Self(segments))
    }

    pub fn single(name: Identifier) -> Self {
        Self(vec![name])
    }

    /// The first segment, which names a top-level module.
    pub fn first(&self) -> &Identifier {
        self.0
            .first()
            .expect("a module name holds at least one segment")
    }

    /// The leading segments, which name directories, and the last one,
    /// which names the module itself.
    fn split_last(&self) -> (&Identifier, &[Identifier]) {
        self.0
            .split_last()
            .expect("a module name holds at least one segment")
    }
}

impl fmt::Display for ModuleName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let segments: Vec<&str> = self.0.iter().map(Identifier::as_str).collect();
        f.write_str(&segments.join("."))
    }
}

/// A directory absolute imports resolve from.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Root(DirectoryPath);

/// Where a module name leads inside the repository.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum ResolvedModule {
    /// A directory holding an `__init__.py`, by that file.
    Package(SourcePath),
    /// A `.py` file of its own.
    File(SourcePath),
    /// A directory holding `.py` files beneath it but no `__init__.py`.
    Namespace(DirectoryPath),
}

impl ResolvedModule {
    /// The module itself as the end of a dependency.
    pub fn end(&self) -> DependencyEnd {
        match self {
            Self::Package(path) | Self::File(path) => DependencyEnd::File(path.clone()),
            Self::Namespace(directory) => DependencyEnd::Directory(directory.clone()),
        }
    }

    fn candidate(&self) -> ImportCandidate {
        match self {
            Self::Package(path) | Self::File(path) => ImportCandidate::File(path.clone()),
            Self::Namespace(directory) => ImportCandidate::Directory(directory.clone()),
        }
    }

    /// The file whose top level the module's names are declared in.
    fn file(&self) -> Option<&SourcePath> {
        match self {
            Self::Package(path) | Self::File(path) => Some(path),
            Self::Namespace(_) => None,
        }
    }

    /// The directory the module's submodules stand in; a plain module file
    /// has none.
    fn submodule_directory(&self) -> Option<DirectoryPath> {
        match self {
            Self::Package(init) => Some(init.directory()),
            Self::File(_) => None,
            Self::Namespace(directory) => Some(directory.clone()),
        }
    }
}

/// Where an absolute module name leads from one importing file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Located {
    Within(ResolvedModule),
    /// Two or more modules answer in the same step, and nothing tells which
    /// of them the import means.
    Ambiguous(ImportCandidates),
    /// No module of the repository answers: the name belongs to the
    /// standard library or an installed package.
    Outside,
}

impl Located {
    /// The module the name leads to, when exactly one module of the
    /// repository answers.
    pub fn within(self) -> Option<ResolvedModule> {
        match self {
            Self::Within(module) => Some(module),
            Self::Ambiguous(_) | Self::Outside => None,
        }
    }
}

/// Where one name taken from a module leads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TakenName {
    /// A public declaration at the top level of a module's file: the
    /// module's own, or one its file passes on.
    Declaration(DeclarationRef),
    /// The name is a module: a submodule, or one a file passes on.
    Module(ResolvedModule),
    /// Something of this module that nothing more specific answers: a
    /// private declaration, a name bound some other way, a name bound to
    /// something outside the repository, a name nothing answers.
    Inside(ResolvedModule),
}

impl TakenName {
    pub fn end(&self) -> DependencyEnd {
        match self {
            Self::Declaration(declaration) => DependencyEnd::Declaration(declaration.clone()),
            Self::Module(module) | Self::Inside(module) => module.end(),
        }
    }
}

/// What every file offers at its top level beside its submodules: what it
/// declares, and what its imports bind.
#[derive(Clone, Copy)]
pub struct ModuleSurface<'a> {
    pub declarations: &'a DeclarationIndex,
    pub bindings: &'a Bindings,
}

/// The names of files one walk through passed-on names has followed.
type Followed = BTreeSet<(SourcePath, Identifier)>;

pub struct ModuleCatalogue {
    /// Every `.py` file.
    sources: BTreeSet<SourcePath>,
    /// Every directory holding an `__init__.py`.
    packages: BTreeSet<DirectoryPath>,
    /// Every directory holding a `.py` file, directly or anywhere beneath.
    holding_sources: BTreeSet<DirectoryPath>,
    /// The roots holding a module of each name directly: a `.py` file of
    /// that name, or a directory of that name holding `.py` files. Only
    /// these roots can answer an absolute import starting with the name.
    roots_by_module: BTreeMap<String, BTreeSet<Root>>,
}

impl ModuleCatalogue {
    pub fn build(files: &[SourceFile]) -> Self {
        let mut catalogue = Self {
            sources: BTreeSet::new(),
            packages: BTreeSet::new(),
            holding_sources: BTreeSet::new(),
            roots_by_module: BTreeMap::new(),
        };
        let mut roots = BTreeSet::from([Root(DirectoryPath::root())]);
        let mut directories = BTreeSet::new();
        let mut manifest_directories = Vec::new();
        for file in files {
            let directory = file.path.directory();
            insert_with_ancestors(&mut directories, &directory);
            if manifest::is_manifest(&file.path) {
                manifest_directories.push(directory.clone());
            }
            if !is_source(&file.path) {
                continue;
            }
            catalogue.sources.insert(file.path.clone());
            insert_with_ancestors(&mut catalogue.holding_sources, &directory);
            if file.path.file_name().as_str() == PACKAGE_INIT {
                catalogue.packages.insert(directory);
            }
        }

        for directory in manifest_directories {
            if let Some(source_layout) =
                subdirectory(&directory, SOURCE_LAYOUT).filter(|src| directories.contains(src))
            {
                roots.insert(Root(source_layout));
            }
            roots.insert(Root(directory));
        }
        // A package at the repository root has nothing above it inside the
        // repository; the root is a root in any case.
        roots.extend(
            catalogue
                .packages
                .iter()
                .filter_map(DirectoryPath::parent)
                .filter(|parent| !catalogue.packages.contains(parent))
                .map(Root),
        );

        let directory_modules = catalogue
            .holding_sources
            .iter()
            .filter_map(|directory| Some((directory.parent()?, directory.name()?.as_str())));
        let file_modules = catalogue.sources.iter().filter_map(|file| {
            let module = file.file_name().as_str().strip_suffix(".py")?;
            Some((file.directory(), module))
        });
        for (parent, module) in directory_modules.chain(file_modules) {
            if let Some(root) = roots.get(&Root(parent)) {
                catalogue
                    .roots_by_module
                    .entry(module.to_owned())
                    .or_default()
                    .insert(root.clone());
            }
        }
        catalogue
    }

    pub fn holds(&self, path: &SourcePath) -> bool {
        self.sources.contains(path)
    }

    /// Resolves an absolute module name written in the file at `from`. The
    /// roots that hold the file are tried first, because a repository holding
    /// several projects repeats names such as `utils` and `tests` in each,
    /// and a file almost always means the one of its own project. Only when
    /// none of them answers are the remaining roots tried, by the same rule.
    pub fn resolve_absolute(&self, from: &SourcePath, name: &ModuleName) -> Located {
        let Some(holding) = self.roots_by_module.get(name.first().as_str()) else {
            return Located::Outside;
        };
        let own: Vec<&Root> = iter::successors(Some(from.directory()), DirectoryPath::parent)
            .filter_map(|directory| holding.get(&Root(directory)))
            .collect();
        self.found_under(own.iter().copied(), name)
            .or_else(|| self.found_under(holding.iter().filter(|root| !own.contains(root)), name))
            .unwrap_or(Located::Outside)
    }

    /// What `name` leads to under one step of roots; None when no root of
    /// the step answers.
    fn found_under<'a>(
        &self,
        roots: impl Iterator<Item = &'a Root>,
        name: &ModuleName,
    ) -> Option<Located> {
        let mut candidates: BTreeSet<ResolvedModule> = roots
            .filter_map(|Root(directory)| self.module_under(directory, name))
            .collect();
        match candidates.len() {
            0 => None,
            1 => candidates.pop_first().map(Located::Within),
            _ => Some(Located::Ambiguous(
                ImportCandidates::new(candidates.iter().map(ResolvedModule::candidate))
                    .expect("distinct modules are distinct candidates"),
            )),
        }
    }

    /// Resolves a relative module reference written in the file at `from`:
    /// from the file's own directory, one directory up for each level beyond
    /// the first, and no root involved. Without a module name the reference
    /// is that directory itself, as in `from . import x`.
    pub fn resolve_relative(
        &self,
        from: &SourcePath,
        levels: NonZeroUsize,
        name: Option<&ModuleName>,
    ) -> Option<ResolvedModule> {
        let mut base = from.directory();
        for _ in 1..levels.get() {
            base = base.parent()?;
        }
        match name {
            Some(name) => self.module_under(&base, name),
            None => self.module_at(&base),
        }
    }

    /// What a name taken from a module leads to: the declaration of that
    /// name at the top level of the module's file, else what that file
    /// passes on under it, else the submodule of that name, else the module
    /// itself.
    pub fn resolve_name(
        &self,
        module: &ResolvedModule,
        name: &Identifier,
        surface: ModuleSurface<'_>,
    ) -> TakenName {
        self.name_in(module, name, surface, &mut Followed::new())
    }

    /// What a dotted name leads to past `taken`: while it stands at a
    /// module, each further name resolves inside that module. Past
    /// anything else - a declaration, something its module does not tell -
    /// the remaining names reach no further, as they name members of a
    /// value.
    pub fn descend(
        &self,
        taken: TakenName,
        names: &[Identifier],
        surface: ModuleSurface<'_>,
    ) -> TakenName {
        names.iter().fold(taken, |taken, name| match taken {
            TakenName::Module(module) => self.resolve_name(&module, name, surface),
            TakenName::Declaration(_) | TakenName::Inside(_) => taken,
        })
    }

    /// What a name a file binds by an import leads to; None for a name
    /// bound to nothing the repository holds.
    pub fn follow(&self, bound: &Bound, surface: ModuleSurface<'_>) -> Option<TakenName> {
        self.followed_binding(bound, surface, &mut Followed::new())
    }

    /// What the star imports of the file at `file` bring in under `name`:
    /// what the first of them that offers the name offers. A star brings in
    /// no name starting with an underscore.
    pub fn starred(
        &self,
        file: &SourcePath,
        name: &Identifier,
        surface: ModuleSurface<'_>,
    ) -> Option<TakenName> {
        self.through_stars(file, name, surface, &mut Followed::new())
    }

    fn name_in(
        &self,
        module: &ResolvedModule,
        name: &Identifier,
        surface: ModuleSurface<'_>,
        followed: &mut Followed,
    ) -> TakenName {
        self.offered(module, name, surface, followed)
            .or_else(|| {
                module
                    .submodule_directory()
                    .and_then(|directory| {
                        self.module_under(&directory, &ModuleName::single(name.clone()))
                    })
                    .map(TakenName::Module)
            })
            .unwrap_or_else(|| TakenName::Inside(module.clone()))
    }

    /// What the file of `module` offers under `name`: its own declaration,
    /// else what it passes on. None when it offers nothing under the name.
    fn offered(
        &self,
        module: &ResolvedModule,
        name: &Identifier,
        surface: ModuleSurface<'_>,
        followed: &mut Followed,
    ) -> Option<TakenName> {
        let file = module.file()?;
        if let Some(declared) = surface.declarations.declaration(file, name) {
            return Some(if declared.public {
                TakenName::Declaration(declared.reference.clone())
            } else {
                TakenName::Inside(module.clone())
            });
        }
        // Files may pass a name on to each other, directly or in a ring, and
        // star imports may reach one file along many paths. One walk follows
        // each name of each file at most once. A name the walk reaches again
        // while still following it closes a ring, which ends at the module
        // where it closes. A name the walk has finished following offered
        // nothing: whatever offers something ends the whole walk.
        if !followed.insert((file.clone(), name.clone())) {
            return None;
        }
        self.passed_on(module, file, name, surface, followed)
    }

    /// What the file of `module` passes on under a name it does not
    /// declare: its own binding of the name, else what the first of its star
    /// imports that offers the name offers. A star passes on no name
    /// starting with an underscore. A binding that leads nowhere the picture
    /// holds ends at `module`.
    fn passed_on(
        &self,
        module: &ResolvedModule,
        file: &SourcePath,
        name: &Identifier,
        surface: ModuleSurface<'_>,
        followed: &mut Followed,
    ) -> Option<TakenName> {
        if let Some(bound) = surface.bindings.bound(file, name) {
            return Some(
                self.followed_binding(bound, surface, followed)
                    .unwrap_or_else(|| TakenName::Inside(module.clone())),
            );
        }
        self.through_stars(file, name, surface, followed)
    }

    fn followed_binding(
        &self,
        bound: &Bound,
        surface: ModuleSurface<'_>,
        followed: &mut Followed,
    ) -> Option<TakenName> {
        match bound {
            Bound::Name { module, name } => Some(self.name_in(module, name, surface, followed)),
            Bound::Module(module) => Some(TakenName::Module(module.clone())),
            Bound::Unresolved => None,
        }
    }

    fn through_stars(
        &self,
        file: &SourcePath,
        name: &Identifier,
        surface: ModuleSurface<'_>,
        followed: &mut Followed,
    ) -> Option<TakenName> {
        if name.is_private() {
            return None;
        }
        surface
            .bindings
            .stars(file)
            .iter()
            .find_map(|source| self.offered(source, name, surface, followed))
    }

    /// The module a dotted name leads to under one base directory. Its
    /// leading segments are directories; its last is the directory's
    /// `__init__.py` where there is one, else a `.py` file of that name,
    /// else the directory itself as a namespace package. A directory with an
    /// `__init__.py` wins over a file of the same name because Python reads
    /// it that way.
    fn module_under(&self, base: &DirectoryPath, name: &ModuleName) -> Option<ResolvedModule> {
        let (last, leading) = name.split_last();
        let mut directory = base.clone();
        for segment in leading {
            directory = subdirectory(&directory, segment.as_str())?;
        }
        let package = subdirectory(&directory, last.as_str());
        if let Some(package) = package
            .as_ref()
            .filter(|package| self.packages.contains(*package))
        {
            return self.module_at(package);
        }
        if let Some(file) = file_in(&directory, &format!("{}.py", last.as_str()))
            .filter(|file| self.sources.contains(file))
        {
            return Some(ResolvedModule::File(file));
        }
        package.and_then(|package| self.module_at(&package))
    }

    /// The module a directory is: a regular package, a namespace package,
    /// or none when no `.py` file lies beneath it.
    fn module_at(&self, directory: &DirectoryPath) -> Option<ResolvedModule> {
        if self.packages.contains(directory) {
            return file_in(directory, PACKAGE_INIT).map(ResolvedModule::Package);
        }
        self.holding_sources
            .contains(directory)
            .then(|| ResolvedModule::Namespace(directory.clone()))
    }
}

/// Inserts `directory` and every directory above it. A directory already
/// present has all of its ancestors present too.
fn insert_with_ancestors(set: &mut BTreeSet<DirectoryPath>, directory: &DirectoryPath) {
    let mut current = Some(directory.clone());
    while let Some(directory) = current {
        current = directory.parent();
        if !set.insert(directory) {
            break;
        }
    }
}

// A name that forms no path segment names nothing the tree can hold, so the
// two joins below answer None for it, which resolution reads as "not here".

fn subdirectory(directory: &DirectoryPath, name: &str) -> Option<DirectoryPath> {
    DirectoryPath::new(joined(directory, name)).ok()
}

fn file_in(directory: &DirectoryPath, name: &str) -> Option<SourcePath> {
    SourcePath::new(joined(directory, name)).ok()
}

fn joined(directory: &DirectoryPath, name: &str) -> String {
    if directory.as_str().is_empty() {
        name.to_owned()
    } else {
        format!("{directory}/{name}")
    }
}
