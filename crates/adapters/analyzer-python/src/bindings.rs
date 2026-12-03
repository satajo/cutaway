//! What every file binds at its top level by importing, and so passes on to
//! whoever imports the name from its module.
//!
//! `from x import n` binds `n`, and `from x import n as k` binds `k`, to the
//! name `n` of `x`. `import a.b as ab` binds `ab` to the module `a.b`, and
//! `import a.b` binds `a` to the module `a`. Each module resolves from the
//! file that writes the import, as any import of that file does. Where a file
//! binds one name twice, the first binding in source order answers. `from x
//! import *` binds whatever `x` offers that the file binds no other way.

use std::collections::BTreeMap;

use cutaway_inspection::ports::source_tree::SourcePath;

use crate::imports::{Binding, Import, ImportForm, ImportedNames, ModuleReference, Scope};
use crate::modules::{Identifier, ModuleCatalogue, ResolvedModule};

/// What one name a file binds by an import leads to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Bound {
    /// A module of the repository.
    Module(ResolvedModule),
    /// A name inside a module of the repository.
    Name {
        module: ResolvedModule,
        name: Identifier,
    },
    /// A module outside the repository, or one several modules of the
    /// repository answer: the name leads nowhere the picture holds.
    Unresolved,
}

/// What `binding`, written in the file at `path`, leads to.
pub fn resolve(path: &SourcePath, binding: &Binding, catalogue: &ModuleCatalogue) -> Bound {
    match binding {
        Binding::Module(name) => catalogue
            .resolve_absolute(path, name)
            .within()
            .map_or(Bound::Unresolved, Bound::Module),
        Binding::Name { module, name } => {
            locate(path, module, catalogue).map_or(Bound::Unresolved, |module| Bound::Name {
                module,
                name: name.clone(),
            })
        }
    }
}

fn locate(
    path: &SourcePath,
    module: &ModuleReference,
    catalogue: &ModuleCatalogue,
) -> Option<ResolvedModule> {
    match module {
        ModuleReference::Absolute(name) => catalogue.resolve_absolute(path, name).within(),
        ModuleReference::Relative { levels, name } => {
            catalogue.resolve_relative(path, *levels, name.as_ref())
        }
    }
}

/// The top-level import bindings of every file.
#[derive(Debug, Default)]
pub struct Bindings {
    /// file -> bound name -> what it leads to.
    named: BTreeMap<SourcePath, BTreeMap<Identifier, Bound>>,
    /// The modules of each file's star imports, in source order. A star
    /// import of a module the repository does not hold brings in nothing.
    stars: BTreeMap<SourcePath, Vec<ResolvedModule>>,
}

impl Bindings {
    pub fn add(&mut self, path: &SourcePath, imports: &[Import], catalogue: &ModuleCatalogue) {
        for import in imports
            .iter()
            .filter(|import| import.scope == Scope::Module)
        {
            if let ImportForm::From {
                module,
                names: ImportedNames::Everything,
            } = &import.form
            {
                self.stars
                    .entry(path.clone())
                    .or_default()
                    .extend(locate(path, module, catalogue));
            }
            for (local, binding) in import.form.bindings() {
                self.named
                    .entry(path.clone())
                    .or_default()
                    .entry(local)
                    .or_insert_with(|| resolve(path, &binding, catalogue));
            }
        }
    }

    /// What the file at `path` binds under `name` by name, not counting its
    /// star imports.
    pub fn bound(&self, path: &SourcePath, name: &Identifier) -> Option<&Bound> {
        self.named.get(path)?.get(name)
    }

    /// The modules the star imports of the file at `path` name, in source
    /// order.
    pub fn stars(&self, path: &SourcePath) -> &[ResolvedModule] {
        self.stars.get(path).map_or(&[], Vec::as_slice)
    }
}
