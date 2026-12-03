//! go.mod reading: which modules exist, where they live, which modules each
//! one requires, and which module an import path leads into or a require
//! names.
//!
//! A require names its module by module path alone. `replace` directives stay
//! unread, so a require whose module is replaced still names the module of
//! the repository that declares its path, and only that one.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use cutaway_architecture::{Colour, MarkLabel, PackageName, PathSegment};
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DirectoryMark, GapReason, OtherManifests,
};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourceFile, SourcePath};

/// One module a go.mod declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredModule {
    /// The module path the `module` directive gives, the name under which
    /// every import of this module's code starts.
    pub path: PackageName,
    /// The go.mod that declares the module.
    pub manifest: SourcePath,
    /// The module paths the go.mod's `require` directives name, indirect
    /// ones included, in the order written.
    pub requires: Vec<PackageName>,
}

impl DiscoveredModule {
    /// The directory the go.mod sits in, which holds the module's code: the
    /// repository root for a go.mod at the root.
    pub fn directory(&self) -> DirectoryPath {
        self.manifest.directory()
    }

    /// The mark the go.mod puts on its directory.
    fn mark(&self) -> DirectoryMark {
        DirectoryMark {
            directory: self.directory(),
            label: MarkLabel::new("go module").expect("the label is not empty"),
            package: self.path.clone(),
            colour: Colour {
                red: 0,
                green: 173,
                blue: 216,
            },
        }
    }
}

/// Every module of the repository, ordered by module path and then by
/// manifest, so each run reads them alike.
#[derive(Debug, Default)]
pub struct Modules {
    discovered: Vec<DiscoveredModule>,
    /// The segments of each module's directory -> the module. A directory
    /// holds one go.mod at most.
    by_directory: BTreeMap<Vec<PathSegment>, usize>,
    /// Module path -> every module declaring it, in module order.
    by_path: BTreeMap<String, Vec<usize>>,
}

/// Which module an import path leads into.
#[derive(Debug, PartialEq, Eq)]
pub enum ModuleMatch<'a> {
    /// One module: the import names its code, `remainder` the path below the
    /// module's directory, empty for the module root.
    Unique { module: usize, remainder: &'a str },
    /// Several go.mod files declare the module path the import leads
    /// through, and nothing tells which of them the import means.
    Shared(&'a PackageName),
    /// The import leaves the repository: the standard library or a module
    /// no go.mod of the repository declares.
    Outside,
}

/// Which module a require names.
#[derive(Debug, PartialEq, Eq)]
pub enum RequiredModule {
    /// The one go.mod of the repository declaring the required module path.
    Unique(usize),
    /// Several go.mod files declare the required module path, and nothing
    /// tells which of them the require means.
    Shared,
    /// No go.mod of the repository declares the required module path.
    Outside,
}

impl Modules {
    /// Orders the modules by module path and then by manifest.
    fn new(mut modules: Vec<DiscoveredModule>) -> Self {
        modules.sort_by(|a, b| {
            a.path
                .cmp(&b.path)
                .then_with(|| a.manifest.cmp(&b.manifest))
        });
        let mut by_directory = BTreeMap::new();
        let mut by_path: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (index, module) in modules.iter().enumerate() {
            by_directory.insert(module.directory().segments().to_vec(), index);
            by_path
                .entry(module.path.as_str().to_owned())
                .or_default()
                .push(index);
        }
        Self {
            discovered: modules,
            by_directory,
            by_path,
        }
    }

    pub fn get(&self, index: usize) -> &DiscoveredModule {
        &self.discovered[index]
    }

    pub fn iter(&self) -> impl Iterator<Item = &DiscoveredModule> {
        self.discovered.iter()
    }

    /// The marks every go.mod puts on its directory.
    pub fn marks(&self) -> Vec<DirectoryMark> {
        self.discovered.iter().map(DiscoveredModule::mark).collect()
    }

    /// The module whose directory holds `directory`, preferring the most
    /// deeply nested one: a nested go.mod carves its subtree out of the
    /// enclosing module.
    pub fn owning(&self, directory: &DirectoryPath) -> Option<usize> {
        let segments = directory.segments();
        (0..=segments.len())
            .rev()
            .find_map(|depth| self.by_directory.get(&segments[..depth]).copied())
    }

    /// The module an import path leads into. Nested modules carve their own
    /// subtree out, so the longest module path the import starts with wins:
    /// the whole import path, else the part before one of its slashes.
    pub fn leading<'a>(&'a self, import_path: &'a str) -> ModuleMatch<'a> {
        let boundaries = import_path.match_indices('/').map(|(slash, _)| slash).rev();
        let widest = std::iter::once(import_path.len())
            .chain(boundaries)
            .find_map(|length| {
                let declaring = self.by_path.get(&import_path[..length])?;
                Some((length, declaring.as_slice()))
            });
        match widest {
            None => ModuleMatch::Outside,
            Some((length, [module])) => ModuleMatch::Unique {
                module: *module,
                remainder: import_path.get(length + 1..).unwrap_or(""),
            },
            Some((_, declaring)) => ModuleMatch::Shared(&self.discovered[declaring[0]].path),
        }
    }

    /// The module a require names. A module path is the module's identity,
    /// so a require names exactly the module declaring that very path.
    pub fn required(&self, module_path: &PackageName) -> RequiredModule {
        match self.by_path.get(module_path.as_str()).map(Vec::as_slice) {
            None => RequiredModule::Outside,
            Some([index]) => RequiredModule::Unique(*index),
            Some(_) => RequiredModule::Shared,
        }
    }

    /// One gap at every go.mod declaring a module path that imports or
    /// requires led through, naming the other go.mod files that declare it
    /// too.
    pub fn shared_path_gaps(&self, named: &BTreeSet<PackageName>) -> Vec<AnalysisGap> {
        let mut gaps = Vec::new();
        for module in &self.discovered {
            if !named.contains(&module.path) {
                continue;
            }
            let others = OtherManifests::new(
                self.discovered
                    .iter()
                    .filter(|other| other.path == module.path && other.manifest != module.manifest)
                    .map(|other| other.manifest.clone()),
            )
            .expect(
                "an import or a require leads through a shared module path only where two go.mod \
                 declare it",
            );
            gaps.push(AnalysisGap {
                path: module.manifest.clone(),
                reason: GapReason::SharedPackageName {
                    name: module.path.clone(),
                    others,
                },
            });
        }
        gaps
    }
}

/// Finds every `go.mod` and reads its `module` and `require` directives,
/// together with the gap left by every manifest that could not be read. A
/// go.mod without a module directive naming one module path declares
/// nothing the go tool can build, so it is a broken manifest rather than an
/// absent module: the module it would have named is missing from the
/// picture, and the gap says so. A
/// require that cannot be read is a gap of its own at its go.mod, and the
/// module and its other requires still stand. Every other manifest of the
/// tree is read regardless.
pub fn discover_modules(files: &[SourceFile]) -> (Modules, Vec<AnalysisGap>) {
    let mut modules = Vec::new();
    let mut gaps = Vec::new();
    for file in files {
        if file.path.file_name().as_str() != "go.mod" {
            continue;
        }
        let Ok(text) = std::str::from_utf8(&file.contents) else {
            gaps.push(AnalysisGap {
                path: file.path.clone(),
                reason: GapReason::NonUtf8Text,
            });
            continue;
        };
        let path = match module_directive(text) {
            Ok(path) => path,
            Err(unreadable) => {
                gaps.push(AnalysisGap {
                    path: file.path.clone(),
                    reason: GapReason::ManifestUnreadable {
                        detail: unreadable.to_string(),
                    },
                });
                continue;
            }
        };
        let requires = requires(text);
        gaps.extend(requires.unreadable.iter().map(|unreadable| AnalysisGap {
            path: file.path.clone(),
            reason: GapReason::ManifestPartUnreadable {
                detail: unreadable.to_string(),
            },
        }));
        modules.push(DiscoveredModule {
            path,
            manifest: file.path.clone(),
            requires: requires.modules,
        });
    }
    (Modules::new(modules), gaps)
}

/// Why a go.mod yields no module path. Lines count from one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnreadableModule {
    /// No line holds a `module` directive.
    Absent,
    /// The single-line directive holds something other than one module path.
    Directive { line: usize },
    /// The block opened on this line holds no module path, several, or
    /// something other than a module path.
    Block { line: usize },
    /// The block opened on this line is never closed.
    UnterminatedBlock { line: usize },
}

impl fmt::Display for UnreadableModule {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Absent => write!(f, "it declares no module path"),
            Self::Directive { line } => write!(
                f,
                "the module directive at line {line} names no module path"
            ),
            Self::Block { line } => write!(
                f,
                "the module block opened at line {line} does not hold exactly one module path"
            ),
            Self::UnterminatedBlock { line } => {
                write!(f, "the module block opened at line {line} is never closed")
            }
        }
    }
}

/// Reads the module path out of a go.mod, from the first `module`
/// directive. The go tool reads the directive on one line
/// (`module example.com/x`) or as a block holding one line
/// (`module (` ... `)`), and go.mod quotes a path only when it holds
/// characters the plain form cannot carry, so both forms appear in the wild.
fn module_directive(text: &str) -> Result<PackageName, UnreadableModule> {
    let mut lines = text
        .lines()
        .map(|line| line.split("//").next().unwrap_or(line).trim())
        .enumerate()
        .map(|(index, line)| (index + 1, line));
    while let Some((number, line)) = lines.next() {
        let Some(rest) = line.strip_prefix("module") else {
            continue;
        };
        // `modulepath` is one word, not the directive followed by its
        // argument.
        if !(rest.is_empty() || rest.starts_with(char::is_whitespace)) {
            continue;
        }
        let rest = rest.trim();
        if rest != "(" {
            return module_path(rest).ok_or(UnreadableModule::Directive { line: number });
        }
        let mut entries = Vec::new();
        loop {
            match lines.next() {
                None => return Err(UnreadableModule::UnterminatedBlock { line: number }),
                Some((_, ")")) => break,
                Some((_, "")) => {}
                Some((_, entry)) => entries.push(entry),
            }
        }
        return match entries[..] {
            [entry] => module_path(entry),
            _ => None,
        }
        .ok_or(UnreadableModule::Block { line: number });
    }
    Err(UnreadableModule::Absent)
}

/// A module path as go.mod writes it: plain, or quoted where it holds
/// characters the plain form cannot carry. No module path is empty or holds
/// whitespace, a quote or a parenthesis.
fn module_path(written: &str) -> Option<PackageName> {
    let unquoted = unquoted(written, '"')
        .or_else(|| unquoted(written, '`'))
        .unwrap_or(written);
    if unquoted
        .chars()
        .any(|c| c.is_whitespace() || matches!(c, '"' | '`' | '(' | ')'))
    {
        return None;
    }
    PackageName::new(unquoted).ok()
}

fn unquoted(path: &str, quote: char) -> Option<&str> {
    path.strip_prefix(quote).and_then(|p| p.strip_suffix(quote))
}

/// What the `require` directives of one go.mod name, and every place among
/// them that could not be read.
#[derive(Debug, Default)]
struct Requires {
    modules: Vec<PackageName>,
    unreadable: Vec<UnreadableRequire>,
}

/// One place in a go.mod where requires could not be read. Lines count from
/// one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UnreadableRequire {
    /// A require that is not a module path followed by a version.
    Entry { line: usize },
    /// A block opened on this line is never closed, so where it ends, and
    /// whether a require follows it, is unknown.
    UnterminatedBlock { line: usize },
}

impl fmt::Display for UnreadableRequire {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Entry { line } => write!(
                f,
                "the require at line {line} is not a module path followed by a version"
            ),
            Self::UnterminatedBlock { line } => write!(
                f,
                "the block opened at line {line} is never closed, so no require after it is read"
            ),
        }
    }
}

/// The block of directives a go.mod line stands in, by the line that opened
/// it.
#[derive(Debug, Clone, Copy)]
enum Block {
    Require {
        opened: usize,
    },
    /// A block of any other directive, whose lines name no requirement.
    Other {
        opened: usize,
    },
}

/// Reads every module the `require` directives of a go.mod name, in the
/// single-line form (`require example.com/engine v1.2.3`) and the block form
/// (`require ( ... )`). A comment, `// indirect` among them, is no part of a
/// require.
fn requires(text: &str) -> Requires {
    let mut read = Requires::default();
    let mut block = None;
    for (index, line) in text.lines().enumerate() {
        let number = index + 1;
        let line = line.split("//").next().unwrap_or(line).trim();
        match block {
            Some(_) if line == ")" => block = None,
            Some(_) if line.is_empty() => {}
            Some(Block::Require { .. }) => read.entry(line, number),
            Some(Block::Other { .. }) => {}
            None => {
                if let Some(rest) = line.strip_prefix("require") {
                    if rest.trim() == "(" {
                        block = Some(Block::Require { opened: number });
                    } else if rest.is_empty() || rest.starts_with(char::is_whitespace) {
                        read.entry(rest, number);
                    }
                    // Anything else is one longer word, not the directive.
                } else if line.ends_with('(') {
                    block = Some(Block::Other { opened: number });
                }
            }
        }
    }
    if let Some(Block::Require { opened } | Block::Other { opened }) = block {
        read.unreadable
            .push(UnreadableRequire::UnterminatedBlock { line: opened });
    }
    read
}

impl Requires {
    /// Reads one require: a module path followed by a version.
    fn entry(&mut self, entry: &str, line: usize) {
        let mut words = entry.split_whitespace();
        match (
            words.next().and_then(module_path),
            words.next(),
            words.next(),
        ) {
            (Some(path), Some(_version), None) => self.modules.push(path),
            _ => self.unreadable.push(UnreadableRequire::Entry { line }),
        }
    }
}
