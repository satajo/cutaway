# Cutaway — Codebase Guide

Cutaway is a desktop tool that visualises the architecture of software
projects: current state through lenses, deltas between versions, and
plans for future changes. See README.md for the product description.

## Commands

All development runs inside the nix dev shell, through Make:

```sh
nix develop            # enter the dev shell (or use direnv: `direnv allow`)
make check             # verify the entire project; must pass before commit
```

| Target           | Purpose                                          |
| ---------------- | ------------------------------------------------ |
| `make check`     | fmt-check + lint + all tests. The gate for every change. |
| `make fmt`       | Format the workspace.                            |
| `make lint`      | Clippy with warnings denied (pedantic enabled).  |
| `make test`      | All workspace tests, e2e included.               |
| `make e2e`       | Only the Cucumber e2e suite.                     |
| `make bench`     | Release build; times the actions on an open project against a generated reference graph and reports each against the 0.5 s budget. Run by hand, not part of `make check`; fails when an action is over budget. |
| `make run`       | Start the application.                           |

For ad-hoc tools not in the shell: `nix shell nixpkgs#<pkg> --command <cmd>`.

## Architecture

What the product should do, and why, is stated in `docs/design/`. Those
documents bind the code:

- `model.md` - the directory tree as the one structure, identity by path,
  and what analyzers add to the tree (marks, declarations, dependencies).
- `picture.md` - boxes, folding, marks as labels, arrows, and the switches
  over analyzers and kinds of result.
- `comparison.md` - what reads as a change between two versions, and what
  does not.
- `plans.md` - what a plan can add, and how it refers to elements.
- `responsiveness.md` - reading a version happens in the background on
  every core, and work on an open project answers at once, within a budget.

Strict hexagonal architecture, one crate per concern, named after the domain
concept it serves (screaming architecture):

```
crates/
  architecture/        Domain: the architecture model, a graph whose structure
                       is the directory tree. Every directory and file is an
                       element under its name on disk, the root included; a
                       file carries a fingerprint of its contents. Analyzers
                       add marks on directories, declarations inside files,
                       and dependencies (imports and declared dependencies),
                       each addition naming the analyzer that made it. The
                       graph enforces containment as a forest (at most one
                       container per element, no element inside itself) and
                       answers container, contents and ancestors by lookup.
  inspection/          Application core: builds the model from sources. The
                       core builds the tree from the files alone, adds what
                       each analyzer read, mints every id, and stamps the
                       analyzer's name on every result. An analyzer states
                       its parts (survey, per-file read, index, per-file
                       witness, resolve); the core runs the per-file parts on
                       every core, merges them in file order so the result
                       equals a one-worker run, and reports its progress
                       through a port. Inspection is total: what an analyzer
                       cannot read is a declared gap carried beside the graph
                       as `Inspection { graph, gaps }`.
    src/ports/         SourceTree, SourceAnalyzer, ProjectHistory,
                       ProgressObserver. One file per port.
  lenses/              Domain: the boundary lens - the tree as nested boxes
                       along a Cut, which holds the frontier of open
                       boundaries, the switches that are off, and an optional
                       scope. Dependencies roll up to the nearest drawn box,
                       each edge remembering the relations it stands for.
                       Folds single-directory chains into one box, and
                       searches the whole graph by name and by mark.
  comparison/          Domain: two versions held together - the delta, the
                       union graph a comparison picture lays out, and how each
                       drawn box reads (added, removed, modified). Elements
                       match by id, so a moved file is one removal and one
                       addition.
  planning/            Planning core: plans, change sets, modifications, notes,
                       annotations. A planned directory, file, type or
                       function carries the id inspection mints for it once it
                       exists.
    src/ports/         PlanStore.
  adapters/            Named role-first (<port concept>-<technology>), so the
                       adapters of one port sit together in any sorted listing.
    analyzer-bazel/    Driven adapter: Bazel ecosystem as a SourceAnalyzer
                       (BUILD and MODULE.bazel files and Starlark sources via
                       tree-sitter).
    analyzer-go/       Driven adapter: Go ecosystem as a SourceAnalyzer
                       (go.mod manifests, sources via tree-sitter).
    analyzer-python/   Driven adapter: Python ecosystem as a SourceAnalyzer
                       (pyproject.toml via toml, sources via tree-sitter).
    analyzer-rust/     Driven adapter: Rust ecosystem as a SourceAnalyzer
                       (Cargo manifests via toml, sources via tree-sitter).
    analyzer-typescript/ Driven adapter: TypeScript and JavaScript ecosystem as a
                       SourceAnalyzer (package.json via serde_json, sources via
                       tree-sitter).
    plan-file/         Driven adapter: PlanStore as cutaway.json in the root of
                       the planned repository. The format is the agent contract.
    source-git/        Driven adapter: git repository as a SourceTree and as a
                       ProjectHistory (gix); a version is a commit.
    syntax-treesitter/ Support for the analyzer adapters, no adapter of a
                       port: the tree-sitter parse and the syntax gap built
                       from what it could not read, taking the grammar as an
                       argument and naming no language.
    gui/               Driving adapter: eframe/egui shell with the boundary
                       canvas. Two modes on a left rail: Explore (read and
                       annotate one architecture) and Compare (two versions
                       against each other, the plan staying out). A switch
                       panel turns analyzers and kinds of result on and off.
                       Opening a repository and reading the versions of a
                       comparison run in the background behind a loader.
                       Holds the bench `make bench` runs.
  cutaway/             Composition root: wires adapters to the cores, starts the GUI.
  e2e/                 Cucumber suite + the ApplicationDriver port it drives.
```

### Rules

- Dependencies point inward only: adapters depend on the cores and the
  domain, never the reverse. The domain crates depend on nothing outside
  the workspace but `thiserror`.
- Every need a core has from the outside world is an explicit port: a trait
  in `src/ports/<port>.rs` together with the value and error types that cross
  the boundary. One file per port.
- Only the composition root (`crates/cutaway`) and the e2e driver know which
  concrete adapters exist.
- The GUI receives capabilities (`ProjectOpener`, the opened project's
  `PlanStore`) from the composition root; it never constructs adapters
  itself.
- Only the analyzer crates under `crates/adapters/` know which ecosystems
  exist, one ecosystem each. A new ecosystem = a new analyzer crate under
  `crates/adapters/` + wiring in the composition root.
- An analyzer only adds to the tree. It states what it read in terms of
  paths, declaration kinds and names; it never mints an id and never
  reshapes the tree.
- An analyzer states its parts and the inspection core runs them. An
  analyzer holds no threading and no progress code.
- The GUI names no ecosystem. The label and colour of a mark and the name
  of an analyzer are data the analyzer supplies; the GUI paints them.
- Element ids are deterministic and derive only from paths, declaration
  kinds and names, so graphs of different versions align. The scheme: `.`
  for the root, the path for a directory or file (`crates/engine/src`),
  and `<file path>#<kind>:<name>` for a declaration
  (`crates/engine/src/lib.rs#type:Config`). Only the inspection core and
  planning mint ids, through the constructors on `ElementId`; everything
  else compares ids and never reads them apart.

### Adding a port

1. Declare the trait and its boundary types in
   `crates/<core>/src/ports/<port>.rs`.
2. Implement it in an adapter crate under `crates/adapters/`.
3. Wire the adapter in `crates/cutaway/src/main.rs`.
4. Add an in-memory fake to `crates/e2e/src/fakes.rs` if scenarios need it.

## Practices

- Parse, don't validate: constructors enforce invariants (`ElementId`,
  `SourcePath`) and return typed errors. New concepts get their own types.
- Defaults are strict. Input that cannot be read degrades to a best-effort
  read with a declared, user-visible gap; the declaration is the strictness.
  Skipping a file silently or repairing it silently (lossy decoding, guessed
  syntax) is forbidden.
- Tests are named after the behavior they pin down
  (`a_relation_requires_both_of_its_endpoints_to_exist`), not after the code
  they call.
- E2e scenarios express domain behavior and talk only to `ApplicationDriver`;
  they must survive a GUI rewrite unchanged.
- `make check` must pass before every commit.
