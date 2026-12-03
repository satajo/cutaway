# The architecture model

Cutaway's model of a project is its directory tree, together with what
analyzers read from the files in it.

## The tree is the one structure

Every directory and every file of the inspected tree is an element. It is
named as it is named on disk and contains what it contains on disk. The
repository root is a directory like the others: the one element that contains
everything else.

Nothing an analyzer reads changes the tree. A file and a directory of the same
stem (`physics.rs` and `physics/`) are two elements. A manifest in a directory
creates no element around that directory and gives it no other name.

The reason: the directory tree is the structure every language and every
project shares, and the one a reader already knows. A second structure beside
it, made of what the languages call packages and modules, forces the reader to
work out which structure is in front of them before they can read it.

We do not want packages, modules or projects as elements, as the names of
elements, or as part of what identifies an element.

## Identity

A directory or file is identified by its path. A declaration inside a file is
identified by the path of its file, its kind and its name.

Nothing a file says changes the identity of anything. So:

- Renaming a package in its manifest changes no identity.
- Two packages of the same name in one repository are not a conflict.
- A file that moves or is renamed is a different element.

## Analyzers add to the tree

An analyzer reads one ecosystem and adds its results to the tree. It never
reshapes the tree. Every result belongs to the analyzer that produced it and
to one of the kinds below.

What an ecosystem's analyzer reads, where that took deciding, has a document
of its own: [bazel.md](bazel.md), [python.md](python.md).

### Marks

A mark is a fact about a directory: it is a package that a manifest declares,
under this name. A Cargo package, a Go module and an npm package are marks.

A directory can carry several marks, from one analyzer or from several. A
directory can be a Rust crate and, to another analyzer, a Bazel package. Marks
never compete.

A module gets no mark. The name of its file or directory already says it.

### Declarations

What is written inside a file: types, functions, and modules written inline.

### Dependencies

There are two kinds, and every dependency says which it is:

- An import: code in a file uses something.
- A declared dependency: a manifest declares that its package depends on
  another package. Every section of a manifest counts alike (development,
  build and peer dependencies included).

A dependency starts at the file that says it, or at the declaration in that
file that says it. A declared dependency starts at the manifest file.

A dependency ends at the most specific thing it names: a declaration, else a
file, else the directory that carries the mark of the package it names. An
import of a Go package ends at that package's directory. A declared dependency
ends at the directory marked as the package it names, or at a file where the
manifest names one.

Only what lies inside the repository is a dependency's end.

Where a name cannot be resolved because two packages of one ecosystem share
it, no dependency is drawn for it, and the analyzer declares that it could not
tell them apart.
