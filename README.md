# Cutaway

Cutaway draws "cutaway drawings" of software projects: interactive views of a
project's architecture through different lenses. Point it at a git repository
and it builds an architecture model of the committed sources, which you can
then examine from three angles:

- **Lenses** — views of the current architecture at a chosen abstraction level.
- **Deltas** — what changed in the architecture between two versions.
- **Plans** — proposed changes drawn on top of the current architecture, to
  plan work before any code moves.

AI agents produce large codebases faster than people can read them. Cutaway
raises the abstraction level at which you work with such a codebase: instead
of reading files, you inspect, compare, and plan its architecture.

Cutaway is fully local and self-contained. It reads the repository on your
disk and talks to nothing else.

## Status

Early but usable. The application opens a git repository and draws the
directory tree of its `HEAD` commit as nested boxes: one box for every
directory and every file, named and nested as on disk, all inside one root
box. Opening a box reveals one layer of its contents; a file opens to show
the types, functions and inline modules declared in it. A directory holding
only one directory folds with it into a single box (`crates/app/`).

Analyzers for Rust, Go, TypeScript/JavaScript, Python, and Bazel add to that
tree without changing it. A directory whose manifest or BUILD file declares a
package carries a small label in its top right corner ("rust crate", "go
module", "npm package", "python package", "bazel package", "bazel module").
Imports between files and declarations, and dependencies declared in
manifests and BUILD files, draw as arrows that attach to the nearest visible box. Switches
turn each analyzer, and each kind of result (package labels, declared
dependencies, imports, types, functions, inline modules), on and off; the
directories and files always stay. Search finds a box by its name or by its
package, and opens the picture where it lives. Where an analyzer cannot read
a file, the application names the file and the reason instead of leaving it
out silently.

Existing connections are monochrome; severing one turns it red, drawing a
new one turns it green, and any connection or box can carry a note. A plan
can also add directories, files, types and functions. All markup saves
immediately to `cutaway.json` in the root of the inspected repository — a
versioned JSON work order ready to hand to an AI agent. A second mode
compares two commits of the repository in one picture: green for what
arrived, red for what went, amber for a boundary that stands in both and
changed inside itself.

## Installation

With Nix (flakes enabled):

```sh
nix profile add github:satajo/cutaway
```

Or run without installing:

```sh
nix run github:satajo/cutaway
```

## Development

The flake provides the complete toolchain:

```sh
nix develop
make check
```

`make check` verifies the whole project: formatting, lints, unit tests, and
the Cucumber e2e suite. See the [Makefile](Makefile) for the individual
targets and [CLAUDE.md](CLAUDE.md) for the codebase structure and practices.

## License

Copyright (C) 2026 Sami Jokela

This program is free software: you can redistribute it and/or modify it under
the terms of the GNU General Public License as published by the Free Software
Foundation, either version 3 of the License, or (at your option) any later
version.

This program is distributed in the hope that it will be useful, but WITHOUT
ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS
FOR A PARTICULAR PURPOSE. See the GNU General Public License for more details.

You should have received a copy of the GNU General Public License along with
this program. If not, see <https://www.gnu.org/licenses/>.

The full text is in [LICENSE](LICENSE).
