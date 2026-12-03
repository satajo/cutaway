# Bazel

What Cutaway reads from a repository built with Bazel. The kinds of result
named here (marks, declarations, imports, declared dependencies) are those of
[model.md](model.md).

## One analyzer

One analyzer, named "Bazel", reads `BUILD` files, `MODULE.bazel` and `.bzl`
files. Starlark is not an analyzer of its own.

The reason: a `load()` names its file by a Bazel label, so reading Starlark
already takes Bazel's rules for packages and labels. The switches over kinds
of result separate the two layers: marks and declared dependencies are the
package graph, functions, types and imports are the Starlark code.

## Packages and modules

A `BUILD` file marks its directory as a Bazel package. A `MODULE.bazel` marks
its directory as a Bazel module, under the name the file gives it.

## Targets are not in the picture

A target is not an element, and a `BUILD` file does not open to show its
targets. Dependencies are read between packages, not between targets.

The reason: the picture is made of directories and files, and the package is
where Bazel's structure meets the directory tree. An arrow's detail says that
one package's `BUILD` file depends on another package, not which target on
which, and we accept that.

## Dependencies between packages

Every label written literally in a `BUILD` file is a declared dependency of
that file, wherever in the file it stands: in any attribute of any rule, in
every branch of a `select()`, in the arguments of a macro. Labels in
`visibility` are the exception; they say who may depend on the package, not
what it depends on. The label of a `load()` is the other exception: a `load()`
is an import, and it draws as that alone.

A label that names a file in another package ends at that file. Any other
label ends at the directory of the package it names. A label into the file's
own package draws nothing.

The reason for reading every literal label: it needs no evaluation of the
file and no list of known rules or attribute names, which every custom rule
would break.

Two things are missed, and they are not declared as gaps, because they cannot
be detected reliably:

- a label that code builds (`"//foo:" + name`),
- a dependency that a macro adds inside its `.bzl` file.

A label written in a `.bzl` file is not a dependency. A `.bzl` file is code,
not a manifest, and a label in it belongs to whoever calls the macro or rule,
not to the package the `.bzl` file sits in.

## Workspaces

`//` means the nearest directory above the file that holds a `MODULE.bazel`
or a `WORKSPACE` file, so a workspace nested in the repository resolves its
own labels.

A `bazel_dep` that a `local_path_override` points into the repository is a
declared dependency of the `MODULE.bazel` on that directory. Every other
`bazel_dep` lies outside the repository and draws nothing.

The contents of a `WORKSPACE` file are not read.

## Starlark

A `.bzl` file opens to show what it defines for others to load:

- a `def` is a function,
- a top-level name bound to `rule()`, `macro()`, `aspect()`,
  `repository_rule()` or `module_extension()` is a function, because it is
  called like one,
- a top-level name bound to `provider()` is a type.

Other top-level values are not shown. A name that starts with an underscore
is not shown.

A `load()` is an import. It ends at the declaration of each name it loads,
else at the `.bzl` file. Where the loaded file only passes a name on
(`foo = _foo`), the import ends at the declaration behind it.

A `load()` statement starts at its file. A loaded name used inside a function
starts at that function, so an open `.bzl` file shows which of its functions
uses what.

The reason for both: this is how the other languages are read, and a language
read more thinly than its neighbours makes the picture uneven.
