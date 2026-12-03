//! What a `.bzl` file binds at its top level, which of those bindings
//! declare something another file loads, and which declaration speaks for
//! each part of the file.
//!
//! A top-level `def` declares a function. A name bound to a call of `rule`,
//! `macro`, `aspect`, `repository_rule` or `module_extension` declares a
//! function too, because it is called like one; a name bound to a call of
//! `provider` declares a type, and so does the first of the two names a
//! `provider(init = ...)` is unpacked into. A name bound to another bare
//! name passes that name on. Every other value declares nothing. A name
//! bound twice answers with its first binding in source order.
//!
//! A name starting with an underscore is private to its file: it is bound
//! here like any other, so that what refers to it is known to end at the
//! file, but it declares nothing the picture shows under its own name. A
//! public name that passes names on, through any number of names of the
//! same file, to a private declaring binding declares what that binding
//! declares under the public name: `def _foo` with `foo = _foo` declares the
//! function `foo`, and so does `bar = _foo` beside it. Where a public
//! declaration stands along the way, the name stands for that declaration
//! and declares nothing of its own. A private declaration a public name
//! passes on is that public declaration to everything that refers to it.
//!
//! A public declaration speaks for its definition: the whole of a `def`,
//! the call of any other declaring binding. The definition of a private
//! declaration speaks as the public declaration that passes it on, the
//! first in source order where several do. Everything else speaks for the
//! file.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use cutaway_architecture::{DeclarationKind, ElementName};
use cutaway_inspection::ports::source_analyzer::{Declaration, DeclarationRef};
use cutaway_inspection::ports::source_tree::SourcePath;
use cutaway_syntax_treesitter::text_of;

use crate::starlark::called;

/// The functions whose result a name is called like a function under.
const FUNCTION_MAKERS: [&str; 5] = [
    "rule",
    "macro",
    "aspect",
    "repository_rule",
    "module_extension",
];

/// The function whose result is a type.
const TYPE_MAKER: &str = "provider";

/// The kinds of syntax a top-level assignment unpacks into several names
/// with.
const PATTERNS: [&str; 3] = ["pattern_list", "tuple_pattern", "list_pattern"];

/// What a top-level name of a file is bound to.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Binding {
    /// A declaration of the kind, defined by the code at the byte range.
    Declared {
        kind: DeclarationKind,
        definition: Range<usize>,
    },
    /// Whatever another name of the same file is: `foo = _foo`.
    PassedOn(String),
    /// Any other value.
    Other,
}

/// The first binding of a name, and where its name is written.
#[derive(Debug)]
struct Bound {
    at: usize,
    binding: Binding,
}

/// A declaration of the file the picture shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnDeclaration {
    pub kind: DeclarationKind,
    pub name: String,
}

impl OwnDeclaration {
    /// How a dependency names this declaration of `file`.
    pub fn reference(&self, file: &SourcePath) -> DeclarationRef {
        DeclarationRef {
            file: file.clone(),
            kind: self.kind,
            name: element_name(&self.name),
        }
    }

    fn declaration(&self, file: &SourcePath) -> Declaration {
        Declaration {
            file: file.clone(),
            kind: self.kind,
            name: element_name(&self.name),
            enclosing: None,
        }
    }
}

/// What a top-level name of a file stands for inside that file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Standing {
    /// A declaration of the file the picture shows: the name's own, or the
    /// one it passes on to.
    Declaration(OwnDeclaration),
    /// The name passes on to the name held here, which no top-level
    /// statement of the file binds: what a `load()` bound under it, if
    /// anything, answers.
    Loaded(String),
    /// Nothing beyond the file: any other value, a private declaration no
    /// public name passes on, or names passing each other on in a ring.
    File,
}

/// Every name a file binds at its top level, what it stands for there, and
/// which declaration speaks for each part of the file.
#[derive(Debug, Default, Clone)]
pub struct TopLevel {
    standings: BTreeMap<String, Standing>,
    speakers: Speakers,
}

impl TopLevel {
    /// The top-level bindings of the file under `root`. A region the grammar
    /// could not read binds nothing.
    pub fn read(root: tree_sitter::Node<'_>, text: &str) -> Self {
        Bindings::read(root, text).resolve()
    }

    /// What the file's top-level binding of `name` stands for, where it
    /// binds the name at the top level at all.
    pub fn standing(&self, name: &str) -> Option<&Standing> {
        self.standings.get(name)
    }

    /// The declarations of the file the picture shows: each public name
    /// standing for a declaration under its own name.
    pub fn declarations<'s>(&'s self, file: &'s SourcePath) -> impl Iterator<Item = Declaration> {
        self.standings
            .iter()
            .filter_map(move |(name, standing)| match standing {
                Standing::Declaration(declaration) if declaration.name == *name => {
                    Some(declaration.declaration(file))
                }
                Standing::Declaration(_) | Standing::Loaded(_) | Standing::File => None,
            })
    }

    /// The declaration that speaks for the code at the byte offset, where
    /// one does: else the file speaks.
    pub fn speaker_at(&self, offset: usize) -> Option<&OwnDeclaration> {
        self.speakers.speaker_at(offset)
    }
}

/// Which declaration speaks for each part of a file: the definitions of the
/// declarations, as disjoint byte ranges in source order.
#[derive(Debug, Default, Clone)]
struct Speakers(Vec<(Range<usize>, OwnDeclaration)>);

impl Speakers {
    fn speaker_at(&self, offset: usize) -> Option<&OwnDeclaration> {
        let starting_before = self.0.partition_point(|(span, _)| span.start <= offset);
        self.0[..starting_before]
            .last()
            .filter(|(span, _)| span.contains(&offset))
            .map(|(_, declaration)| declaration)
    }
}

/// The first binding of every name a file binds at its top level.
#[derive(Debug, Default)]
struct Bindings(BTreeMap<String, Bound>);

/// Where the names passed on from one name lead within its file.
struct Chain<'s> {
    end: ChainEnd<'s>,
    /// The last public name along the chain before its end, the start
    /// included.
    last_public: Option<&'s str>,
}

enum ChainEnd<'s> {
    /// A binding declaring the kind under the name.
    Declaring {
        name: &'s str,
        kind: DeclarationKind,
    },
    /// A name no top-level statement of the file binds.
    Unbound(&'s str),
    /// Any other value, or a ring of names.
    Nothing,
}

impl Bindings {
    fn read(root: tree_sitter::Node<'_>, text: &str) -> Self {
        let mut bindings = Self::default();
        let mut cursor = root.walk();
        for statement in root.named_children(&mut cursor) {
            match statement.kind() {
                "function_definition" => {
                    if let Some(name) = statement.child_by_field_name("name") {
                        bindings.bind(
                            name,
                            text,
                            Binding::Declared {
                                kind: DeclarationKind::Function,
                                definition: statement.byte_range(),
                            },
                        );
                    }
                }
                "expression_statement" => {
                    if let Some(assignment) = statement
                        .named_child(0)
                        .filter(|expression| expression.kind() == "assignment")
                    {
                        bindings.assignment(assignment, text);
                    }
                }
                _ => {}
            }
        }
        bindings
    }

    fn assignment(&mut self, assignment: tree_sitter::Node<'_>, text: &str) {
        let Some(left) = assignment.child_by_field_name("left") else {
            return;
        };
        let right = assignment.child_by_field_name("right");
        let call = right.filter(|right| right.kind() == "call");
        let maker = call.and_then(|call| called(call, text));
        let declared = |kind| {
            call.map(|call| Binding::Declared {
                kind,
                definition: call.byte_range(),
            })
        };
        match left.kind() {
            "identifier" => {
                let binding = match maker {
                    Some(maker) if FUNCTION_MAKERS.contains(&maker) => {
                        declared(DeclarationKind::Function)
                    }
                    Some(TYPE_MAKER) => declared(DeclarationKind::Type),
                    _ => right
                        .filter(|right| right.kind() == "identifier")
                        .map(|right| Binding::PassedOn(text_of(right, text).to_owned())),
                };
                self.bind(left, text, binding.unwrap_or(Binding::Other));
            }
            kind if PATTERNS.contains(&kind) => {
                // `provider(init = ...)` answers with the type and the
                // function constructing its values, in that order.
                let mut cursor = left.walk();
                let unpacked: Vec<_> = left.named_children(&mut cursor).collect();
                let names_a_type = maker == Some(TYPE_MAKER)
                    && unpacked.len() == 2
                    && unpacked.iter().all(|name| name.kind() == "identifier");
                for (index, name) in unpacked.into_iter().enumerate() {
                    if names_a_type
                        && index == 0
                        && let Some(binding) = declared(DeclarationKind::Type)
                    {
                        self.bind(name, text, binding);
                    } else {
                        self.bind_unpacked(name, text);
                    }
                }
            }
            _ => {}
        }
    }

    /// Binds every name a pattern unpacks into to a value that is no
    /// declaration.
    fn bind_unpacked(&mut self, pattern: tree_sitter::Node<'_>, text: &str) {
        if PATTERNS.contains(&pattern.kind()) {
            let mut cursor = pattern.walk();
            for name in pattern.named_children(&mut cursor) {
                self.bind_unpacked(name, text);
            }
        } else {
            self.bind(pattern, text, Binding::Other);
        }
    }

    fn bind(&mut self, name: tree_sitter::Node<'_>, text: &str, binding: Binding) {
        // A name the grammar had to invent to go on reading is none the
        // file writes.
        if name.kind() != "identifier" || name.is_missing() {
            return;
        }
        self.0
            .entry(text_of(name, text).to_owned())
            .or_insert(Bound {
                at: name.start_byte(),
                binding,
            });
    }

    /// Follows the names passed on from `name` until one is bound to
    /// anything else, is bound by no top-level statement, or comes round
    /// again.
    fn follow<'s>(&'s self, name: &'s str) -> Chain<'s> {
        let mut current = name;
        let mut last_public = None;
        let mut followed = BTreeSet::new();
        let end = loop {
            if !followed.insert(current) {
                break ChainEnd::Nothing;
            }
            match self.0.get(current).map(|bound| &bound.binding) {
                None => break ChainEnd::Unbound(current),
                Some(Binding::Other) => break ChainEnd::Nothing,
                Some(Binding::Declared { kind, .. }) => {
                    break ChainEnd::Declaring {
                        name: current,
                        kind: *kind,
                    };
                }
                Some(Binding::PassedOn(next)) => {
                    if is_public(current) {
                        last_public = Some(current);
                    }
                    current = next;
                }
            }
        };
        Chain { end, last_public }
    }

    fn resolve(self) -> TopLevel {
        let chains: BTreeMap<&str, Chain<'_>> = self
            .0
            .keys()
            .map(|name| (name.as_str(), self.follow(name)))
            .collect();

        // The public name each private declaring binding is declared under
        // where several are: the first in source order.
        let mut passers: BTreeMap<&str, (usize, &str)> = BTreeMap::new();
        for (name, chain) in &chains {
            if let ChainEnd::Declaring { name: behind, .. } = chain.end
                && !is_public(behind)
                && chain.last_public == Some(*name)
            {
                let passer = (self.0[*name].at, *name);
                passers
                    .entry(behind)
                    .and_modify(|first| *first = (*first).min(passer))
                    .or_insert(passer);
            }
        }

        let standings: BTreeMap<String, Standing> = chains
            .iter()
            .map(|(name, chain)| ((*name).to_owned(), standing(chain, &passers)))
            .collect();

        let mut speakers: Vec<(Range<usize>, OwnDeclaration)> = self
            .0
            .iter()
            .filter_map(
                |(name, bound)| match (&bound.binding, standings.get(name)) {
                    (
                        Binding::Declared { definition, .. },
                        Some(Standing::Declaration(speaker)),
                    ) => Some((definition.clone(), speaker.clone())),
                    _ => None,
                },
            )
            .collect();
        speakers.sort_by_key(|(definition, _)| definition.start);

        TopLevel {
            standings,
            speakers: Speakers(speakers),
        }
    }
}

/// What a name whose chain of names passed on is `chain` stands for.
/// `passers` holds the public name each private declaring binding is
/// declared under, where one is.
fn standing(chain: &Chain<'_>, passers: &BTreeMap<&str, (usize, &str)>) -> Standing {
    match chain.end {
        ChainEnd::Declaring { name, kind } => {
            let declared_under = if is_public(name) {
                Some(name)
            } else {
                chain
                    .last_public
                    .or_else(|| passers.get(name).map(|(_, passer)| *passer))
            };
            declared_under.map_or(Standing::File, |name| {
                Standing::Declaration(OwnDeclaration {
                    kind,
                    name: name.to_owned(),
                })
            })
        }
        ChainEnd::Unbound(name) => Standing::Loaded(name.to_owned()),
        ChainEnd::Nothing => Standing::File,
    }
}

/// Whether other files may load the name: one starting with an underscore
/// is private to its file.
pub fn is_public(name: &str) -> bool {
    !name.starts_with('_')
}

fn element_name(name: &str) -> ElementName {
    ElementName::new(name).expect("an identifier the file writes is never empty")
}
