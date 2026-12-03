# Python

What Cutaway reads from Python code. The kinds of result named here (marks,
declarations, imports, declared dependencies) are those of
[model.md](model.md).

## Packages

A `pyproject.toml` marks its directory as a Python package, under the name
the file gives it. A dependency it declares on another package of the
repository is a declared dependency.

A directory holding an `__init__.py` gets no mark. In the model's terms it is
a module, and its name on disk already says it.

`setup.py`, `setup.cfg` and `requirements.txt` are not read. A `setup.py` is
a program, and reading one without running it is guessing.

## Declarations

A `.py` file opens to show its classes, as types, and its functions. A name
that starts with an underscore is not shown.

## Imports

A relative import resolves from the place of the file that writes it.

An absolute import resolves from a root. Nothing in a Python repository
declares its roots reliably, so they are inferred. The roots are:

- the repository root,
- each directory that holds a `pyproject.toml`, and the `src/` directory in
  it,
- the directory above each topmost directory of a chain of directories
  holding `__init__.py`.

The roots that contain the importing file are tried first. If the import
resolves under exactly one of them, that is where it ends. If it resolves
under none of them, the remaining roots are tried by the same rule.

The reason: a monorepo repeats names such as `tests` and `utils` in every
project, and a file almost always means the one of its own project.

An import that resolves under more than one root in the same step draws
nothing, and the analyzer declares, at the importing file, that it could not
tell them apart.

## What starts and ends an arrow

An import statement starts at its file. A name used inside a class or a
function starts at that class or function, so an open file shows which of its
declarations uses what.

An import through a file that only passes a name on, as an `__init__.py`
often does, ends at the declaration behind it.

The reason for both: this is how the other languages are read, and a language
read more thinly than its neighbours makes the picture uneven.
