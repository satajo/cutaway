//! TypeScript ecosystem adapter: implements
//! [`cutaway_inspection::ports::source_analyzer::SourceAnalyzer`] for
//! TypeScript and JavaScript projects.
//!
//! One adapter serves both languages because they are one ecosystem: the same
//! module system moves the same names between files, the same package.json
//! declares the packages, and the same grammar family reads the sources. A
//! project that mixes `.ts` and `.js` files has one architecture, not two.
//!
//! The directory tree is the structure of the picture, and this analyzer only
//! adds to it. A package.json naming a package marks the directory it stands
//! in - the root, for a manifest at the top of the tree - as an npm package
//! under that name. The mark changes nothing about the directory, and no
//! element stands for the package or for a file read as a module: a file is
//! a file, and what the analyzer reads in it are its declarations and its
//! dependencies.
//!
//! A package.json declares what its package depends on in its
//! `dependencies`, `devDependencies`, `peerDependencies` and
//! `optionalDependencies`, all alike. An entry naming a package of the
//! repository is a declared dependency from the package.json file to that
//! package's directory, however many sections name it. An entry whose value
//! is a path names its package by the directory the path leads to, whatever
//! its key; an entry whose value selects a version - a range, a tag, a
//! `workspace:` range - names the package carrying its key as its name, as
//! workspaces resolve it; a `workspace:<name>@<range>` alias names the
//! package `<name>`, whatever its key; an entry whose value fetches a
//! package from elsewhere - an `npm:` alias, a git or URL specifier, a
//! tarball - names nothing of the repository, whatever its key. A key no package of the
//! repository carries names a registry package, and a path to a directory no
//! manifest marks names no package; neither draws anything, and neither does
//! a manifest naming its own package.
//!
//! The source text witnesses what depends on what, through every specifier a
//! file names, every name it takes across that boundary, and every name the
//! rest of the file writes where a name can only mean a declaration: a call,
//! a constructor, a heritage clause, a type position, a JSX element. Such a
//! name resolves against the file's own declarations first, then through what
//! its imports bound.
//!
//! A dependency starts at the declaration that writes it: a call in a
//! function's body is the function's, a property's type the interface's, and
//! a component rendered in a component's body the renderer's. A public method
//! of an exported class is a declaration inside the class and speaks for
//! itself; a private member keeps speaking as the class. An import statement,
//! top-level code, and everything an unexported declaration writes start at
//! the file - an unexported declaration stands nowhere in the picture, so its
//! coupling is the file's own. A package's entry file is a file like any
//! other.
//!
//! A dependency ends at the most specific thing it names. A specifier names a
//! file, and a name taken from it the declaration behind that name when the
//! file exports it, else the file itself. A specifier naming a package enters
//! it through its entry file, so a name the entry exports ends at the
//! declaration behind it, while a bare import and a name the entry keeps
//! internal end at the entry file. Where no file of the package answers - its
//! entry is no file the repository holds, or a subpath names none - the
//! import ends at the package's directory. A file that re-exports a name
//! instead of declaring it forwards resolution onwards, so an import through
//! a barrel file reaches the declaration behind it. An import statement
//! every name of which reaches a declaration ends at those declarations
//! alone; a statement naming nothing more specific - a bare import, a
//! namespace import, a name that reaches no declaration - also ends where its
//! specifier leads. An edge that only
//! restates where something stands in its file - a declaration on its own
//! file or on the class around it - is no dependency.
//!
//! Targets outside the repository (npm dependencies, runtime builtins,
//! anything under `node_modules`) are no end of a dependency. Neither is a
//! package name two packages of the repository share: nothing tells which of
//! them an import or a manifest entry naming it means, so it draws nothing,
//! and every manifest declaring a name something names that way carries a
//! gap saying so.
//!
//! tsconfig.json path aliases stay out of scope on purpose: they are a
//! compiler configuration layer written over the module system, not the
//! module system itself.
//!
//! Nothing outside this crate knows any of this is TypeScript-specific.

mod declarations;
mod imports;
mod manifest;
mod modules;
mod reexports;

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{AnalyzerName, PackageName};
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, Declaration, DeclarationRef, DeclaredEnd, Dependency, DependencyEnd,
    DependencyStart, DirectoryMark, FileReading, GapReason, SourceAnalyzer, SourceStructure,
    Surveyed,
};
use cutaway_inspection::ports::source_tree::{SourceFile, SourcePath};

use crate::declarations::{Attributions, DeclarationIndex, FileSurface, NestedDeclaration};
use crate::imports::{Import, Reference};
use crate::manifest::{DiscoveredPackage, Manifests, Requirement};
use crate::modules::{ModuleCatalog, ModuleSurface, RequiredPackage, ResolvedSpecifier, Specified};
use crate::reexports::ReexportTable;

pub struct TypeScriptSourceAnalyzer;

/// What the manifests say of the project as a whole, and which files are its
/// modules.
pub struct Survey {
    marks: Vec<DirectoryMark>,
    requirements: Vec<Requirement>,
    catalog: ModuleCatalog,
}

/// What one source file contributes before specifiers resolve.
pub struct ParsedFile {
    path: SourcePath,
    /// The file's top-level declarations and what it exports as its default.
    surface: FileSurface,
    /// The public methods the file's exported classes declare.
    nested: Vec<NestedDeclaration>,
    /// Each declaration of `nested` -> the declaration it lies in.
    enclosing: BTreeMap<DeclarationRef, DeclarationRef>,
    imports: Vec<Import>,
    /// The names the file writes outside its import statements.
    references: Vec<Reference>,
    /// Which declaration speaks for each part of the file.
    attributions: Attributions,
}

impl ParsedFile {
    /// What of this file stands in the picture: what it exports and the
    /// public methods of its exported classes; unexported declarations are
    /// its internals. One file may bind the same name twice; the first
    /// binding in source order answers, as the declaration index does.
    fn stated_declarations(&self) -> Vec<Declaration> {
        let mut stated = BTreeSet::new();
        self.surface
            .declarations
            .iter()
            .filter(|declaration| declaration.exported)
            .map(|declaration| &declaration.stated)
            .chain(self.nested.iter().map(|declaration| &declaration.stated))
            .filter(|declaration| stated.insert(declaration.reference()))
            .cloned()
            .collect()
    }

    /// Whether a dependency of `from` on `to` only restates where one of
    /// them stands in this file: something on itself, a declaration on its
    /// file or on a declaration around it, or the other way round.
    fn restates_containment(&self, from: &DependencyStart, to: &DependencyEnd) -> bool {
        let from = match from {
            DependencyStart::File(path) => DependencyEnd::File(path.clone()),
            DependencyStart::Declaration(declaration) => {
                DependencyEnd::Declaration(declaration.clone())
            }
        };
        from == *to || self.holders(&from).contains(to) || self.holders(to).contains(&from)
    }

    /// Everything that holds `place` within this file, innermost first: the
    /// class around a method, then the file. Nothing for a place outside
    /// this file.
    fn holders(&self, place: &DependencyEnd) -> Vec<DependencyEnd> {
        let mut chain = Vec::new();
        let mut current = place.clone();
        while let Some(above) = self.holder_of(&current) {
            chain.push(above.clone());
            current = above;
        }
        chain
    }

    fn holder_of(&self, place: &DependencyEnd) -> Option<DependencyEnd> {
        let DependencyEnd::Declaration(declaration) = place else {
            return None;
        };
        if declaration.file != self.path {
            return None;
        }
        Some(match self.enclosing.get(declaration) {
            Some(enclosing) => DependencyEnd::Declaration(enclosing.clone()),
            None => DependencyEnd::File(self.path.clone()),
        })
    }
}

/// The declarations and re-exports of every file, which names resolve
/// against.
#[derive(Default)]
pub struct Index {
    declarations: DeclarationIndex,
    reexports: ReexportTable,
}

impl Index {
    fn surface(&self) -> ModuleSurface<'_> {
        ModuleSurface {
            declarations: &self.declarations,
            reexports: &self.reexports,
        }
    }
}

/// What one file's sources, or the manifests, witness: the dependencies
/// drawn, and the package names they went through that two packages or more
/// share.
#[derive(Default)]
pub struct Witnessed {
    dependencies: BTreeSet<Dependency>,
    /// The package names two packages or more share that an import or a
    /// manifest entry names.
    shared_names: BTreeSet<PackageName>,
}

impl Witnessed {
    fn depend(&mut self, file: &ParsedFile, from: DependencyStart, to: DependencyEnd) {
        if !file.restates_containment(&from, &to) {
            self.dependencies.insert(Dependency::Import { from, to });
        }
    }

    fn require(&mut self, requirement: &Requirement, catalog: &ModuleCatalog) {
        match catalog.resolve_required(&requirement.required) {
            RequiredPackage::Within(package) => {
                if package != requirement.manifest.directory() {
                    self.dependencies.insert(Dependency::Declared {
                        manifest: requirement.manifest.clone(),
                        to: DeclaredEnd::Package(package),
                    });
                }
            }
            RequiredPackage::Shared(name) => {
                self.shared_names.insert(name);
            }
            RequiredPackage::Outside => {}
        }
    }
}

impl SourceAnalyzer for TypeScriptSourceAnalyzer {
    type Survey = Survey;
    /// Nothing for a file that is not UTF-8.
    type Reading = Option<ParsedFile>;
    type Index = Index;
    type Witness = Witnessed;

    fn name(&self) -> AnalyzerName {
        AnalyzerName::new("TypeScript").expect("the analyzer name is not empty")
    }

    fn survey(&self, files: &[SourceFile]) -> Surveyed<Survey> {
        let Manifests {
            packages,
            requirements,
            gaps,
        } = manifest::read_manifests(files);
        let marks = packages.iter().map(DiscoveredPackage::mark).collect();
        let catalog = ModuleCatalog::build(packages, files);
        Surveyed {
            survey: Survey {
                marks,
                requirements,
                catalog,
            },
            gaps,
        }
    }

    fn reads(&self, survey: &Survey, path: &SourcePath) -> bool {
        survey.catalog.holds(path)
    }

    fn read(&self, _survey: &Survey, file: &SourceFile) -> FileReading<Option<ParsedFile>> {
        let Ok(text) = std::str::from_utf8(&file.contents) else {
            return FileReading {
                reading: None,
                gaps: vec![AnalysisGap {
                    path: file.path.clone(),
                    reason: GapReason::NonUtf8Text,
                }],
            };
        };
        let (tree, gap) =
            cutaway_syntax_treesitter::parse(text, &file.path, &grammar(file.path.extension()));
        let root = tree.root_node();
        let surface = declarations::top_level(root, text, &file.path);
        let nested = declarations::nested(root, text, &file.path, &surface.declarations);
        FileReading {
            reading: Some(ParsedFile {
                path: file.path.clone(),
                attributions: Attributions::of(&surface.declarations, &nested),
                enclosing: nested
                    .iter()
                    .filter_map(|declaration| {
                        let enclosing = declaration.stated.enclosing_reference()?;
                        Some((declaration.stated.reference(), enclosing))
                    })
                    .collect(),
                surface,
                nested,
                imports: imports::declared(root, text),
                references: imports::referenced(root, text),
            }),
            gaps: gap.into_iter().collect(),
        }
    }

    /// A name resolves against the declarations and re-exports of every
    /// file, indexed in file order so the first file to state a name answers
    /// for it.
    fn index(&self, _survey: &Survey, readings: &[Option<ParsedFile>]) -> Index {
        let mut index = Index::default();
        for file in readings.iter().flatten() {
            index.declarations.add(&file.path, &file.surface);
            index.reexports.add(&file.path, &file.imports);
        }
        index
    }

    fn witness(&self, survey: &Survey, index: &Index, reading: &Option<ParsedFile>) -> Witnessed {
        reading.as_ref().map_or_else(Witnessed::default, |file| {
            witness_dependencies(file, &survey.catalog, index.surface())
        })
    }

    fn resolve(
        &self,
        survey: Survey,
        _index: Index,
        readings: Vec<Option<ParsedFile>>,
        witnesses: Vec<Witnessed>,
    ) -> SourceStructure {
        let Survey {
            marks,
            requirements,
            catalog,
        } = survey;
        let declarations = readings
            .iter()
            .flatten()
            .flat_map(ParsedFile::stated_declarations)
            .collect();
        let mut manifests = Witnessed::default();
        for requirement in &requirements {
            manifests.require(requirement, &catalog);
        }
        let (dependencies, shared_names): (Vec<_>, Vec<_>) = witnesses
            .into_iter()
            .chain([manifests])
            .map(|witnessed| (witnessed.dependencies, witnessed.shared_names))
            .unzip();
        let dependencies: BTreeSet<Dependency> = dependencies.into_iter().flatten().collect();
        let shared_names: BTreeSet<PackageName> = shared_names.into_iter().flatten().collect();

        SourceStructure {
            marks,
            declarations,
            dependencies: dependencies.into_iter().collect(),
            gaps: catalog.shared_name_gaps(&shared_names),
        }
    }
}

/// Turns one file's imports and references into dependencies. An import
/// statement is the file's plumbing whatever wrote it, so it starts at the
/// file; a reference starts at the declaration enclosing it.
fn witness_dependencies(
    file: &ParsedFile,
    catalog: &ModuleCatalog,
    surface: ModuleSurface<'_>,
) -> Witnessed {
    let mut witnessed = Witnessed::default();
    let the_file = || DependencyStart::File(file.path.clone());

    // What the file's imports leave behind for the rest of it: a namespace
    // under its qualifier, and every other imported name bound to what it
    // ends at. The first binding of a name in source order answers, as
    // everywhere else.
    let mut qualifiers: BTreeMap<&str, ResolvedSpecifier> = BTreeMap::new();
    let mut bindings: BTreeMap<&str, DependencyEnd> = BTreeMap::new();
    for import in &file.imports {
        let target = match catalog.resolve_specifier(&file.path, &import.specifier) {
            Specified::Within(target) => target,
            Specified::Shared(name) => {
                witnessed.shared_names.insert(name);
                continue;
            }
            Specified::Outside => continue,
        };
        let ends: Vec<DependencyEnd> = import
            .names
            .iter()
            .map(|imported| {
                let to = catalog.resolve_name(&target, &imported.name, surface);
                if let Some(local) = &imported.local {
                    bindings.entry(local).or_insert_with(|| to.clone());
                }
                to
            })
            .collect();
        // The statement names its target as a whole unless every name it
        // takes reaches a declaration, which is the more specific end.
        let names_declarations_alone = import.namespace.is_none()
            && !ends.is_empty()
            && ends
                .iter()
                .all(|end| matches!(end, DependencyEnd::Declaration(_)));
        if !names_declarations_alone {
            witnessed.depend(file, the_file(), target.end());
        }
        for to in ends {
            witnessed.depend(file, the_file(), to);
        }
        if let Some(namespace) = &import.namespace {
            qualifiers.entry(namespace).or_insert(target);
        }
    }

    for reference in &file.references {
        let Some(to) = resolve_reference(file, reference, catalog, surface, &qualifiers, &bindings)
        else {
            continue;
        };
        let from = file
            .attributions
            .speaker_at(reference.span.start)
            .cloned()
            .map_or_else(the_file, DependencyStart::Declaration);
        witnessed.depend(file, from, to);
    }
    witnessed
}

/// Where one written name leads. A qualified name reads against the namespace
/// imports alone, because only a namespace import binds a qualifier that
/// stands for a module. A bare name is the file's own declaration first - a
/// declaration shadows anything an import brought in - and what an import
/// bound for it otherwise. A method is never a target: `obj.method()` reads
/// against a value, and without type inference the value's class is unknown,
/// so member access resolves no deeper than the class.
fn resolve_reference(
    file: &ParsedFile,
    reference: &Reference,
    catalog: &ModuleCatalog,
    surface: ModuleSurface<'_>,
    qualifiers: &BTreeMap<&str, ResolvedSpecifier>,
    bindings: &BTreeMap<&str, DependencyEnd>,
) -> Option<DependencyEnd> {
    if let Some(qualifier) = &reference.qualifier {
        let target = qualifiers.get(qualifier.as_str())?;
        return Some(catalog.resolve_name(target, &reference.name, surface));
    }
    if let Some(own) = surface
        .declarations
        .declaration(&file.path, &reference.name)
    {
        // An unexported declaration is the file's internals: what names it
        // says nothing beyond the file it already stands in.
        return Some(if own.exported {
            DependencyEnd::Declaration(own.reference.clone())
        } else {
            DependencyEnd::File(file.path.clone())
        });
    }
    bindings.get(reference.name.as_str()).cloned()
}

/// The grammar that reads a file, chosen by extension.
///
/// TSX is a superset of JavaScript with JSX, and plain JavaScript parses
/// identically under it, so one grammar reads every JavaScript dialect and
/// the `.tsx` files. The TypeScript grammar reads the extensions that forbid
/// JSX, where `<T>x` is a type assertion rather than an element.
fn grammar(extension: Option<&str>) -> tree_sitter::Language {
    match extension {
        Some("ts" | "mts" | "cts") => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
        _ => tree_sitter_typescript::LANGUAGE_TSX.into(),
    }
}

fn text_of(node: tree_sitter::Node<'_>, text: &str) -> String {
    node.utf8_text(text.as_bytes())
        .expect("node ranges lie within the parsed text")
        .to_owned()
}

#[cfg(test)]
mod tests;
