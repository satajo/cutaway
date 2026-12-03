//! The import statements of one `.py` file: which modules it names, which
//! names it takes from each, and the names it binds.
//!
//! An import is read wherever the file writes it - at the top, inside a
//! function, under `if TYPE_CHECKING:`, in a `try` with an `ImportError`
//! fallback - because each one states that the file needs the module. One
//! written at the top level of the file, as [`crate::top_level`] reads it,
//! binds names of the module; one anywhere else binds names of the function
//! or class around it. A `from __future__ import` switches on a language
//! feature and names no module.

use std::num::NonZeroUsize;

use cutaway_syntax_treesitter::text_of;

use crate::modules::{Identifier, ModuleName};
use crate::top_level;

/// One module an import statement names, what it takes from it, and where
/// the names it binds belong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Import {
    pub scope: Scope,
    pub form: ImportForm,
}

/// Where the names an import binds belong.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The module itself: the names are the module's, and pass on to whoever
    /// imports them from it.
    Module,
    /// A function or class: the names are its own.
    Local,
}

/// What one import takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportForm {
    /// `import a.b`, under an alias or not: the module itself.
    Module(ModuleImport),
    /// `from m import ...`.
    From {
        module: ModuleReference,
        names: ImportedNames,
    },
}

/// One module an `import` statement names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModuleImport {
    pub name: ModuleName,
    pub alias: Option<Identifier>,
}

impl ModuleImport {
    /// The name the import binds and the module bound to it: `import a.b as
    /// ab` binds `ab` to `a.b`, while `import a.b` binds `a` to `a`.
    pub fn binding(&self) -> (Identifier, ModuleName) {
        if let Some(alias) = &self.alias {
            (alias.clone(), self.name.clone())
        } else {
            let head = self.name.first().clone();
            (head.clone(), ModuleName::single(head))
        }
    }
}

/// The module a `from` import names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModuleReference {
    /// `from a.b import ...`, resolved from the roots.
    Absolute(ModuleName),
    /// `from ..a.b import ...` or `from . import ...`, resolved from the
    /// importing file's directory: one level per dot.
    Relative {
        levels: NonZeroUsize,
        name: Option<ModuleName>,
    },
}

/// What a `from` import takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedNames {
    /// `from m import *`.
    Everything,
    /// `from m import a, b as c`, by the names the module offers.
    Listed(Vec<ImportedName>),
}

/// One name a `from` import takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImportedName {
    /// `name`, bound under `local`: the alias where there is one, else the
    /// name itself.
    Name { name: Identifier, local: Identifier },
    /// A dotted path where Python takes one name. The grammar admits it and
    /// Python does not; it names nothing inside the module and binds nothing.
    Dotted,
}

/// What an import binds one name to, before any module resolves.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Binding {
    /// A module: `import a.b as ab` binds `ab` to `a.b`, `import a.b` binds
    /// `a` to `a`.
    Module(ModuleName),
    /// A name of a module: `from m import n as k` binds `k` to `n` of `m`.
    Name {
        module: ModuleReference,
        name: Identifier,
    },
}

impl ImportForm {
    /// Every name the import binds by name, and what each is bound to. A star
    /// import binds no name of its own.
    pub fn bindings(&self) -> Vec<(Identifier, Binding)> {
        match self {
            Self::Module(module) => {
                let (local, name) = module.binding();
                vec![(local, Binding::Module(name))]
            }
            Self::From {
                module,
                names: ImportedNames::Listed(names),
            } => names
                .iter()
                .filter_map(|imported| match imported {
                    ImportedName::Name { name, local } => Some((
                        local.clone(),
                        Binding::Name {
                            module: module.clone(),
                            name: name.clone(),
                        },
                    )),
                    ImportedName::Dotted => None,
                })
                .collect(),
            Self::From {
                names: ImportedNames::Everything,
                ..
            } => Vec::new(),
        }
    }
}

/// Every import statement in the file, in source order.
pub fn read(root: tree_sitter::Node<'_>, text: &str) -> Vec<Import> {
    let mut imports = Vec::new();
    for statement in top_level::statements(root) {
        collect(statement, text, Scope::Module, &mut imports);
    }
    imports
}

/// The imports `node` is or holds. Whatever a statement that is no import
/// holds binds names of a function or class.
fn collect(node: tree_sitter::Node<'_>, text: &str, scope: Scope, imports: &mut Vec<Import>) {
    if let Some(forms) = forms(node, text) {
        imports.extend(forms.into_iter().map(|form| Import { scope, form }));
        return;
    }
    let mut cursor = node.walk();
    for child in node.named_children(&mut cursor) {
        collect(child, text, Scope::Local, imports);
    }
}

/// What the import statement `node` takes, one form per module it names;
/// None when `node` is no import statement.
pub fn forms(node: tree_sitter::Node<'_>, text: &str) -> Option<Vec<ImportForm>> {
    match node.kind() {
        "import_statement" => Some(module_imports(node, text)),
        "import_from_statement" => Some(from_import(node, text).into_iter().collect()),
        _ => None,
    }
}

/// `import a.b, c as d`: one import per module named.
fn module_imports(statement: tree_sitter::Node<'_>, text: &str) -> Vec<ImportForm> {
    let mut cursor = statement.walk();
    statement
        .children_by_field_name("name", &mut cursor)
        .filter_map(|name| {
            let (name, alias) = aliased(name, text)?;
            Some(ModuleImport {
                name: module_name(name, text)?,
                alias,
            })
        })
        .map(ImportForm::Module)
        .collect()
}

fn from_import(statement: tree_sitter::Node<'_>, text: &str) -> Option<ImportForm> {
    let module = statement.child_by_field_name("module_name")?;
    let module = match module.kind() {
        "dotted_name" => ModuleReference::Absolute(module_name(module, text)?),
        "relative_import" => relative(module, text)?,
        _ => return None,
    };
    let mut cursor = statement.walk();
    let names = if statement
        .named_children(&mut cursor)
        .any(|child| child.kind() == "wildcard_import")
    {
        ImportedNames::Everything
    } else {
        ImportedNames::Listed(
            statement
                .children_by_field_name("name", &mut cursor)
                .filter_map(|name| imported_name(name, text))
                .collect(),
        )
    };
    Some(ImportForm::From { module, names })
}

/// `..a.b` or `.`: the dots of the prefix and the module name after them.
fn relative(reference: tree_sitter::Node<'_>, text: &str) -> Option<ModuleReference> {
    let mut cursor = reference.walk();
    let mut levels = None;
    let mut name = None;
    for part in reference.named_children(&mut cursor) {
        match part.kind() {
            "import_prefix" => {
                levels = NonZeroUsize::new(text_of(part, text).matches('.').count());
            }
            "dotted_name" => name = Some(module_name(part, text)?),
            _ => {}
        }
    }
    Some(ModuleReference::Relative {
        levels: levels?,
        name,
    })
}

/// The dotted name an `as` clause renames and the alias it gives, or the
/// name itself without one.
fn aliased<'tree>(
    name: tree_sitter::Node<'tree>,
    text: &str,
) -> Option<(tree_sitter::Node<'tree>, Option<Identifier>)> {
    match name.kind() {
        "aliased_import" => Some((
            name.child_by_field_name("name")?,
            Some(Identifier::new(text_of(
                name.child_by_field_name("alias")?,
                text,
            ))?),
        )),
        _ => Some((name, None)),
    }
}

fn imported_name(name: tree_sitter::Node<'_>, text: &str) -> Option<ImportedName> {
    let (name, alias) = aliased(name, text)?;
    match identifiers(name, text)?.as_slice() {
        [] => None,
        [name] => Some(ImportedName::Name {
            local: alias.unwrap_or_else(|| name.clone()),
            name: name.clone(),
        }),
        [_, _, ..] => Some(ImportedName::Dotted),
    }
}

fn module_name(name: tree_sitter::Node<'_>, text: &str) -> Option<ModuleName> {
    ModuleName::new(identifiers(name, text)?)
}

/// The identifiers of a `dotted_name`, read one by one so that white space
/// or a comment between them (`a . b`) is no part of any.
fn identifiers(name: tree_sitter::Node<'_>, text: &str) -> Option<Vec<Identifier>> {
    if name.kind() != "dotted_name" {
        return None;
    }
    let mut cursor = name.walk();
    name.named_children(&mut cursor)
        .filter(|segment| segment.kind() == "identifier")
        .map(|segment| Identifier::new(text_of(segment, text)))
        .collect()
}
