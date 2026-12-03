// The step vocabulary of the Cutaway scenarios.
//
// The model the steps speak: the directory tree is the one structure. Every
// directory and every file of a fixture is a box under its name on disk,
// nested as on disk, inside one root box drawn with the name of the
// repository, "fixture". The analyzers "Rust", "Go", "TypeScript", "Python"
// and "Bazel" only add to the tree: marks on directories, declarations
// inside files, and dependencies, each an import or a declared dependency.
// "Boundary" is the scenarios' word for a box.
//
// Naming boxes
//
//   .                            the root box
//   crates/engine/src            a directory, by its path from the root
//   crates/engine/Cargo.toml     a file, by its path from the root
//   Engine in src/lib.rs         a declaration: its name, " in ", the path of
//                                its file
//   Engine::new in src/lib.rs    a declaration inside another, by the name
//                                its language qualifies it with
//
// A chain of directories each holding only one directory folds into one box,
// drawn as "crates/app"; naming any directory of the chain names that box,
// and every answer names it by the path of its deepest directory. Two
// declarations of one file sharing one name stop the scenario. An action on
// a box the picture does not draw fails the step, and so does a question
// about one. Lists in a step are separated by ", ".
//
// Fixtures
//
// A directory in a fixture step is a path from the root, the root being ".".
// Each step writes one manifest or BUILD file:
//
//   a Rust package "N" at "D"       D/Cargo.toml     [package] name = "N"
//   ... depending on "M" at "E"                      [dependencies]
//                                                    M = { path = <E from D> }
//   an npm package "N" at "D"       D/package.json   {"name": "N"}
//   ... depending on "M"                             "dependencies": {"M": "*"}
//   a Go module "N" at "D"          D/go.mod         module N
//   ... depending on "M"                             require M v0.0.0
//   a Python package "N" at "D"     D/pyproject.toml [project] name = "N"
//   ... depending on "M"                             dependencies = ["M"]
//   a Bazel package at "D"          D/BUILD.bazel    cc_library(name = "lib")
//   ... depending on "L"                             deps = ["L"]
//   a Bazel module "N" at "D"       D/MODULE.bazel   module(name = "N")
//
// A manifest or BUILD file declares the dependency and nothing more: an
// import, a .bzl file, and a BUILD file holding more than one rule call are
// each written as a source file of its own. A source file "P" that is not UTF-8 holds
// bytes no text decoding accepts. A fixture step starting "in version "V""
// lays its file down in that version instead of the explored project; a
// version is an independent tree, and a comparison reads two of them.
//
// Steps
//
//   Given a Rust package {string} at {string}
//   Given a Rust package {string} at {string} depending on {string} at {string}
//   Given an npm package {string} at {string}
//   Given an npm package {string} at {string} depending on {string}
//   Given a Go module {string} at {string}
//   Given a Go module {string} at {string} depending on {string}
//   Given a Python package {string} at {string}
//   Given a Python package {string} at {string} depending on {string}
//   Given a Bazel package at {string}
//   Given a Bazel package at {string} depending on {string}
//   Given a Bazel module {string} at {string}
//   Given a source file {string} containing: (docstring)
//   Given a source file {string} that is not UTF-8
//   Given in version {string} <any of the above>
//   When the project is inspected
//   When the boundaries are viewed
//   When the change from version {string} to version {string} is viewed
//   When every boundary is opened
//   When the boundary {string} is expanded | is opened fully | is collapsed
//   When the picture is focused on {string}
//   When the whole picture is shown again
//   When the {kind} of {string} are switched {setting}
//   When the analyzer {string} is switched {setting}
//   When the {kind} of every analyzer are switched {setting}
//   When the hit {string} of the search for {string} is revealed
//   When the connection from {string} to {string} is severed
//   When a connection is drawn from {string} to {string}
//   When the connection from {string} to {string} is annotated with {string}
//   When the removal of {string} is planned | is restored
//   When a {string} named {string} is planned inside {string}
//   When a {string} named {string} is attempted inside {string}
//   When the rename of {string} to {string} is planned | is attempted
//   When the split of {string} into {string} is planned
//   When the merge of {string} into {string} is planned
//   When the rework of {string} is planned
//   When the modification of {string} is discarded
//   When the element {string} is annotated with {string}
//   Then the boundaries are {string}
//   Then the boundaries include {string} | do not include {string}
//   Then the boundary {string} contains {string} | holds nothing
//   Then the boundary {string} is drawn as {string}
//   Then the boundary {string} carries the marks {string}
//   Then the boundary {string} carries the mark {string} | carries no marks
//   Then the boundary {string} cannot be expanded
//   Then the {kind} of {string} cannot be switched
//   Then the analyzer {string} cannot be switched
//   Then the {kind} of every analyzer cannot be switched
//   Then the boundary {string} reads as {string} | reads as unchanged
//   Then a connection goes from {string} to {string}
//   Then no connection goes from {string} to {string}
//   Then the picture draws no connections
//   Then the connection from {string} to {string} carries {string} dependencies
//   Then the connection from {string} to {string} reads as {string}
//   Then the connection from {string} to {string} carries the note {string}
//   Then searching for {string} finds {string} | finds nothing
//   Then the revealed hit shows as the boundary {string}
//   Then the reading declares a gap in {string} | declares no gaps
//   Then the reading declares no gap in {string}
//   Then the reading of version {string} declares a gap in {string}
//   Then the reading of version {string} declares no gaps
//   Then the plan modifies {string} by {string} | in no way
//   Then the element {string} carries the note {string}
//   Then the plan marks {string} for removal
//   Then the plan does not mark {string} for removal
//   Then the plan proposes an element {string} | proposes no element {string}
//   Then the plan marks the connection from {string} to {string} for removal
//   Then the plan leaves the connection from {string} to {string} alone
//   Then the plan proposes a connection from {string} to {string}
//   Then the saved plan equals the working plan
//
// {kind} is one of marks, declared dependencies, imports, types, functions,
// modules; {setting} is on or off. A switch no analyzer offers, because it
// found nothing of that kind, fails the step. A planned element's kind is
// "directory" or "file" inside a directory, "type" or "function" inside a
// file. A connection carries "import", "declared" or "declared, import"
// dependencies: the kinds behind it that are switched on. Searching finds
// boxes in ranking order. Declared gaps leave out those of an analyzer
// switched wholly off.
//
// A step no definition matches fails the run.

// Cucumber's step macros pass captured arguments by value; the signatures
// are the macro contract, not a style choice.
#![allow(clippy::needless_pass_by_value)]

use std::collections::BTreeSet;
use std::iter;
use std::str::FromStr;

use cucumber::{Parameter, World, gherkin::Step, given, then, when};
use cutaway_e2e::driver::{ApplicationDriver, InProcessDriver};
use cutaway_lenses::{ResultKind, Setting};
use cutaway_planning::PlannedKind;

#[derive(Debug, Default, World)]
struct CutawayWorld {
    driver: InProcessDriver,
    /// The box the last revealed search hit shows as.
    revealed: Option<String>,
}

/// Where a fixture step lays its file down: the explored project, or one
/// named version of it.
enum Sources<'a> {
    Project,
    Version(&'a str),
}

impl CutawayWorld {
    fn lay_down(&mut self, sources: &Sources<'_>, path: &str, contents: &str) {
        self.lay_down_bytes(sources, path, contents.as_bytes());
    }

    fn lay_down_bytes(&mut self, sources: &Sources<'_>, path: &str, contents: &[u8]) {
        match sources {
            Sources::Project => self.driver.add_source_file(path, contents),
            Sources::Version(version) => {
                self.driver
                    .add_source_file_in_version(version, path, contents);
            }
        }
    }
}

/// A kind of result an analyzer adds, by the plural a scenario speaks.
#[derive(Debug, Parameter)]
#[param(
    name = "kind",
    regex = "marks|declared dependencies|imports|types|functions|modules"
)]
struct SpokenKind(ResultKind);

impl FromStr for SpokenKind {
    type Err = String;

    fn from_str(spoken: &str) -> Result<Self, String> {
        Ok(Self(match spoken {
            "marks" => ResultKind::Marks,
            "declared dependencies" => ResultKind::DeclaredDependencies,
            "imports" => ResultKind::Imports,
            "types" => ResultKind::Types,
            "functions" => ResultKind::Functions,
            "modules" => ResultKind::Modules,
            other => return Err(format!("unknown kind of result {other}")),
        }))
    }
}

/// The position a switch is set to.
#[derive(Debug, Parameter)]
#[param(name = "setting", regex = "on|off")]
struct SpokenSetting(Setting);

impl FromStr for SpokenSetting {
    type Err = String;

    fn from_str(spoken: &str) -> Result<Self, String> {
        match spoken {
            "on" => Ok(Self(Setting::On)),
            "off" => Ok(Self(Setting::Off)),
            other => Err(format!("unknown setting {other}")),
        }
    }
}

/// The kind of element a plan adds, as a scenario names it.
fn planned_kind(spoken: &str) -> PlannedKind {
    match spoken {
        "directory" => PlannedKind::Directory,
        "file" => PlannedKind::File,
        "type" => PlannedKind::Type,
        "function" => PlannedKind::Function,
        other => panic!("a plan adds a directory, a file, a type or a function, not a {other}"),
    }
}

/// The path of a file in a directory, the root being `.`.
fn file_in(directory: &str, file: &str) -> String {
    if directory == "." {
        file.to_owned()
    } else {
        format!("{directory}/{file}")
    }
}

/// The names leading from the root to a directory; none for the root.
fn segments(directory: &str) -> Vec<&str> {
    if directory == "." {
        Vec::new()
    } else {
        directory.split('/').collect()
    }
}

/// The path leading from one directory to another, as a manifest writes it.
fn relative_path(from: &str, to: &str) -> String {
    let (from, to) = (segments(from), segments(to));
    let shared = from
        .iter()
        .zip(&to)
        .take_while(|(left, right)| left == right)
        .count();
    let steps: Vec<&str> = iter::repeat_n("..", from.len() - shared)
        .chain(to[shared..].iter().copied())
        .collect();
    if steps.is_empty() {
        ".".to_owned()
    } else {
        steps.join("/")
    }
}

fn cargo_manifest(name: &str) -> String {
    format!("[package]\nname = \"{name}\"\n")
}

fn cargo_manifest_depending_on(name: &str, directory: &str, on: &str, at: &str) -> String {
    format!(
        "{}\n[dependencies]\n{on} = {{ path = \"{}\" }}\n",
        cargo_manifest(name),
        relative_path(directory, at)
    )
}

fn npm_manifest(name: &str) -> String {
    format!("{{\"name\": \"{name}\"}}\n")
}

fn npm_manifest_depending_on(name: &str, on: &str) -> String {
    format!("{{\"name\": \"{name}\", \"dependencies\": {{\"{on}\": \"*\"}}}}\n")
}

fn go_manifest(name: &str) -> String {
    format!("module {name}\n\ngo 1.22\n")
}

fn go_manifest_depending_on(name: &str, on: &str) -> String {
    format!("{}\nrequire {on} v0.0.0\n", go_manifest(name))
}

fn python_manifest(name: &str) -> String {
    format!("[project]\nname = \"{name}\"\n")
}

fn python_manifest_depending_on(name: &str, on: &str) -> String {
    format!("{}dependencies = [\"{on}\"]\n", python_manifest(name))
}

const BAZEL_BUILD_FILE: &str = "cc_library(name = \"lib\")\n";

fn bazel_build_file_depending_on(label: &str) -> String {
    format!("cc_library(\n    name = \"lib\",\n    deps = [\"{label}\"],\n)\n")
}

fn bazel_module_file(name: &str) -> String {
    format!("module(name = \"{name}\")\n")
}

/// The body a docstring step carries.
fn docstring(step: &Step) -> &str {
    step.docstring
        .as_ref()
        .expect("the step carries a docstring")
        .trim_start_matches('\n')
}

/// A list a step speaks, its items separated by ", ".
fn listed(spoken: &str) -> Vec<String> {
    spoken.split(", ").map(str::to_owned).collect()
}

#[given(expr = "a Rust package {string} at {string}")]
fn a_rust_package(world: &mut CutawayWorld, name: String, directory: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "Cargo.toml"),
        &cargo_manifest(&name),
    );
}

#[given(expr = "in version {string} a Rust package {string} at {string}")]
fn a_rust_package_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "Cargo.toml"),
        &cargo_manifest(&name),
    );
}

#[given(expr = "a Rust package {string} at {string} depending on {string} at {string}")]
fn a_rust_package_depending_on(
    world: &mut CutawayWorld,
    name: String,
    directory: String,
    on: String,
    at: String,
) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "Cargo.toml"),
        &cargo_manifest_depending_on(&name, &directory, &on, &at),
    );
}

#[given(
    expr = "in version {string} a Rust package {string} at {string} depending on {string} at {string}"
)]
fn a_rust_package_depending_on_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
    on: String,
    at: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "Cargo.toml"),
        &cargo_manifest_depending_on(&name, &directory, &on, &at),
    );
}

#[given(expr = "an npm package {string} at {string}")]
fn an_npm_package(world: &mut CutawayWorld, name: String, directory: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "package.json"),
        &npm_manifest(&name),
    );
}

#[given(expr = "in version {string} an npm package {string} at {string}")]
fn an_npm_package_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "package.json"),
        &npm_manifest(&name),
    );
}

#[given(expr = "an npm package {string} at {string} depending on {string}")]
fn an_npm_package_depending_on(
    world: &mut CutawayWorld,
    name: String,
    directory: String,
    on: String,
) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "package.json"),
        &npm_manifest_depending_on(&name, &on),
    );
}

#[given(expr = "in version {string} an npm package {string} at {string} depending on {string}")]
fn an_npm_package_depending_on_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
    on: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "package.json"),
        &npm_manifest_depending_on(&name, &on),
    );
}

#[given(expr = "a Go module {string} at {string}")]
fn a_go_module(world: &mut CutawayWorld, name: String, directory: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "go.mod"),
        &go_manifest(&name),
    );
}

#[given(expr = "in version {string} a Go module {string} at {string}")]
fn a_go_module_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "go.mod"),
        &go_manifest(&name),
    );
}

#[given(expr = "a Go module {string} at {string} depending on {string}")]
fn a_go_module_depending_on(world: &mut CutawayWorld, name: String, directory: String, on: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "go.mod"),
        &go_manifest_depending_on(&name, &on),
    );
}

#[given(expr = "in version {string} a Go module {string} at {string} depending on {string}")]
fn a_go_module_depending_on_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
    on: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "go.mod"),
        &go_manifest_depending_on(&name, &on),
    );
}

#[given(expr = "a Bazel package at {string}")]
fn a_bazel_package(world: &mut CutawayWorld, directory: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "BUILD.bazel"),
        BAZEL_BUILD_FILE,
    );
}

#[given(expr = "in version {string} a Bazel package at {string}")]
fn a_bazel_package_in_version(world: &mut CutawayWorld, version: String, directory: String) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "BUILD.bazel"),
        BAZEL_BUILD_FILE,
    );
}

#[given(expr = "a Bazel package at {string} depending on {string}")]
fn a_bazel_package_depending_on(world: &mut CutawayWorld, directory: String, label: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "BUILD.bazel"),
        &bazel_build_file_depending_on(&label),
    );
}

#[given(expr = "in version {string} a Bazel package at {string} depending on {string}")]
fn a_bazel_package_depending_on_in_version(
    world: &mut CutawayWorld,
    version: String,
    directory: String,
    label: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "BUILD.bazel"),
        &bazel_build_file_depending_on(&label),
    );
}

#[given(expr = "a Bazel module {string} at {string}")]
fn a_bazel_module(world: &mut CutawayWorld, name: String, directory: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "MODULE.bazel"),
        &bazel_module_file(&name),
    );
}

#[given(expr = "in version {string} a Bazel module {string} at {string}")]
fn a_bazel_module_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "MODULE.bazel"),
        &bazel_module_file(&name),
    );
}

#[given(expr = "a Python package {string} at {string}")]
fn a_python_package(world: &mut CutawayWorld, name: String, directory: String) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "pyproject.toml"),
        &python_manifest(&name),
    );
}

#[given(expr = "in version {string} a Python package {string} at {string}")]
fn a_python_package_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "pyproject.toml"),
        &python_manifest(&name),
    );
}

#[given(expr = "a Python package {string} at {string} depending on {string}")]
fn a_python_package_depending_on(
    world: &mut CutawayWorld,
    name: String,
    directory: String,
    on: String,
) {
    world.lay_down(
        &Sources::Project,
        &file_in(&directory, "pyproject.toml"),
        &python_manifest_depending_on(&name, &on),
    );
}

#[given(expr = "in version {string} a Python package {string} at {string} depending on {string}")]
fn a_python_package_depending_on_in_version(
    world: &mut CutawayWorld,
    version: String,
    name: String,
    directory: String,
    on: String,
) {
    world.lay_down(
        &Sources::Version(&version),
        &file_in(&directory, "pyproject.toml"),
        &python_manifest_depending_on(&name, &on),
    );
}

#[given(expr = "a source file {string} containing:")]
fn a_source_file_containing(world: &mut CutawayWorld, path: String, step: &Step) {
    world.lay_down(&Sources::Project, &path, docstring(step));
}

#[given(expr = "in version {string} a source file {string} containing:")]
fn a_source_file_in_version_containing(
    world: &mut CutawayWorld,
    version: String,
    path: String,
    step: &Step,
) {
    world.lay_down(&Sources::Version(&version), &path, docstring(step));
}

/// Bytes no UTF-8 decoding accepts: 0xFF never occurs in UTF-8.
const NOT_UTF8: &[u8] = b"pub struct Force;\n\xff\xfe\n";

#[given(expr = "a source file {string} that is not UTF-8")]
fn a_source_file_not_utf8(world: &mut CutawayWorld, path: String) {
    world.lay_down_bytes(&Sources::Project, &path, NOT_UTF8);
}

#[given(expr = "in version {string} a source file {string} that is not UTF-8")]
fn a_source_file_in_version_not_utf8(world: &mut CutawayWorld, version: String, path: String) {
    world.lay_down_bytes(&Sources::Version(&version), &path, NOT_UTF8);
}

#[when("the project is inspected")]
fn the_project_is_inspected(world: &mut CutawayWorld) {
    world.driver.inspect_project().expect("inspection succeeds");
}

#[when("the boundaries are viewed")]
fn the_boundaries_are_viewed(world: &mut CutawayWorld) {
    world
        .driver
        .view_boundaries()
        .expect("the boundary view builds");
}

#[when(expr = "the change from version {string} to version {string} is viewed")]
fn the_change_between_versions_is_viewed(world: &mut CutawayWorld, before: String, after: String) {
    world
        .driver
        .compare_versions(&before, &after)
        .expect("the comparison builds");
}

#[then(expr = "the boundary {string} reads as {string}")]
fn the_boundary_reads_as(world: &mut CutawayWorld, name: String, reading: String) {
    assert_eq!(world.driver.change_reading_of(&name), Some(reading));
}

#[then(expr = "the boundary {string} reads as unchanged")]
fn the_boundary_reads_as_unchanged(world: &mut CutawayWorld, name: String) {
    assert_eq!(world.driver.change_reading_of(&name), None);
}

#[then(expr = "the connection from {string} to {string} reads as {string}")]
fn the_connection_reads_as(world: &mut CutawayWorld, from: String, to: String, reading: String) {
    assert_eq!(
        world.driver.connection_reading_of(&from, &to),
        Some(reading)
    );
}

#[when("every boundary is opened")]
fn every_boundary_is_opened(world: &mut CutawayWorld) {
    world
        .driver
        .open_all_boundaries()
        .expect("the boundaries open");
}

#[when(expr = "the {kind} of {string} are switched {setting}")]
fn a_result_is_switched(
    world: &mut CutawayWorld,
    kind: SpokenKind,
    analyzer: String,
    setting: SpokenSetting,
) {
    world
        .driver
        .switch_result(&analyzer, kind.0, setting.0)
        .expect("the switch is offered");
}

#[when(expr = "the analyzer {string} is switched {setting}")]
fn an_analyzer_is_switched(world: &mut CutawayWorld, analyzer: String, setting: SpokenSetting) {
    world
        .driver
        .switch_analyzer(&analyzer, setting.0)
        .expect("the analyzer offers switches");
}

#[when(expr = "the {kind} of every analyzer are switched {setting}")]
fn a_kind_is_switched(world: &mut CutawayWorld, kind: SpokenKind, setting: SpokenSetting) {
    world
        .driver
        .switch_kind(kind.0, setting.0)
        .expect("an analyzer offers the switch");
}

#[then(expr = "the {kind} of {string} cannot be switched")]
fn a_result_cannot_be_switched(world: &mut CutawayWorld, kind: SpokenKind, analyzer: String) {
    assert!(
        world
            .driver
            .switch_result(&analyzer, kind.0, Setting::Off)
            .is_err(),
        "expected {analyzer} to offer no switch for {:?}",
        kind.0
    );
}

#[then(expr = "the analyzer {string} cannot be switched")]
fn an_analyzer_cannot_be_switched(world: &mut CutawayWorld, analyzer: String) {
    assert!(
        world
            .driver
            .switch_analyzer(&analyzer, Setting::Off)
            .is_err(),
        "expected {analyzer} to offer no switch"
    );
}

#[then(expr = "the {kind} of every analyzer cannot be switched")]
fn a_kind_cannot_be_switched(world: &mut CutawayWorld, kind: SpokenKind) {
    assert!(
        world.driver.switch_kind(kind.0, Setting::Off).is_err(),
        "expected no analyzer to offer a switch for {:?}",
        kind.0
    );
}

#[when(expr = "the boundary {string} is expanded")]
fn the_boundary_is_expanded(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .expand_boundary(&name)
        .expect("the boundary expands");
}

#[when(expr = "the boundary {string} is opened fully")]
fn the_boundary_is_opened_fully(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .expand_boundary_fully(&name)
        .expect("the boundary opens");
}

#[when(expr = "the boundary {string} is collapsed")]
fn the_boundary_is_collapsed(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .collapse_boundary(&name)
        .expect("the boundary collapses");
}

#[when(expr = "the picture is focused on {string}")]
fn the_picture_is_focused_on(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .focus_boundary(&name)
        .expect("the picture focuses");
}

#[when("the whole picture is shown again")]
fn the_whole_picture_is_shown_again(world: &mut CutawayWorld) {
    world.driver.unfocus();
}

#[then(expr = "the boundary {string} cannot be expanded")]
fn the_boundary_cannot_be_expanded(world: &mut CutawayWorld, name: String) {
    assert!(
        world.driver.expand_boundary(&name).is_err(),
        "expected {name} to stay closed"
    );
}

#[when(expr = "the connection from {string} to {string} is severed")]
fn the_connection_is_severed(world: &mut CutawayWorld, from: String, to: String) {
    world
        .driver
        .sever_connection(&from, &to)
        .expect("severing succeeds");
}

#[when(expr = "a connection is drawn from {string} to {string}")]
fn a_connection_is_drawn(world: &mut CutawayWorld, from: String, to: String) {
    world
        .driver
        .draw_connection(&from, &to)
        .expect("drawing succeeds");
}

#[when(expr = "the connection from {string} to {string} is annotated with {string}")]
fn the_connection_is_annotated(world: &mut CutawayWorld, from: String, to: String, note: String) {
    world
        .driver
        .annotate_connection(&from, &to, &note)
        .expect("annotating succeeds");
}

#[when(expr = "the removal of {string} is planned")]
fn the_removal_of_an_element_is_planned(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .plan_element_removal(&name)
        .expect("planning the removal succeeds");
}

#[when(expr = "the removal of {string} is restored")]
fn the_removal_of_an_element_is_restored(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .restore_element(&name)
        .expect("restoring succeeds");
}

#[when(expr = "a {string} named {string} is planned inside {string}")]
fn an_element_is_planned_inside(
    world: &mut CutawayWorld,
    kind: String,
    name: String,
    parent: String,
) {
    world
        .driver
        .add_element_inside(&parent, planned_kind(&kind), &name)
        .expect("planning the element succeeds");
}

/// An act the application may refuse. The scenario states what the plan
/// holds afterwards, which is the behavior either way.
#[when(expr = "a {string} named {string} is attempted inside {string}")]
fn an_element_is_attempted_inside(
    world: &mut CutawayWorld,
    kind: String,
    name: String,
    parent: String,
) {
    let _ = world
        .driver
        .add_element_inside(&parent, planned_kind(&kind), &name);
}

#[when(expr = "the rename of {string} to {string} is planned")]
fn the_rename_of_an_element_is_planned(world: &mut CutawayWorld, name: String, to: String) {
    world
        .driver
        .plan_rename(&name, &to)
        .expect("planning the rename succeeds");
}

/// An act the application may refuse. The scenario states what the plan
/// holds afterwards, which is the behavior either way.
#[when(expr = "the rename of {string} to {string} is attempted")]
fn the_rename_of_an_element_is_attempted(world: &mut CutawayWorld, name: String, to: String) {
    let _ = world.driver.plan_rename(&name, &to);
}

#[when(expr = "the split of {string} into {string} is planned")]
fn the_split_of_an_element_is_planned(world: &mut CutawayWorld, name: String, parts: String) {
    let parts: Vec<&str> = parts.split(',').map(str::trim).collect();
    world
        .driver
        .plan_split(&name, &parts)
        .expect("planning the split succeeds");
}

#[when(expr = "the merge of {string} into {string} is planned")]
fn the_merge_of_an_element_is_planned(world: &mut CutawayWorld, name: String, into: String) {
    world
        .driver
        .plan_merge(&name, &into)
        .expect("planning the merge succeeds");
}

#[when(expr = "the rework of {string} is planned")]
fn the_rework_of_an_element_is_planned(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .plan_rework(&name)
        .expect("planning the rework succeeds");
}

#[when(expr = "the modification of {string} is discarded")]
fn the_modification_of_an_element_is_discarded(world: &mut CutawayWorld, name: String) {
    world
        .driver
        .discard_modification(&name)
        .expect("discarding succeeds");
}

#[when(expr = "the element {string} is annotated with {string}")]
fn the_element_is_annotated(world: &mut CutawayWorld, name: String, note: String) {
    world
        .driver
        .annotate_element(&name, &note)
        .expect("annotating succeeds");
}

#[when(expr = "the hit {string} of the search for {string} is revealed")]
fn a_search_hit_is_revealed(world: &mut CutawayWorld, hit: String, query: String) {
    let shown = world
        .driver
        .reveal_hit(&query, &hit)
        .expect("the hit reveals");
    world.revealed = Some(shown);
}

#[then(expr = "the revealed hit shows as the boundary {string}")]
fn the_revealed_hit_shows_as(world: &mut CutawayWorld, name: String) {
    assert_eq!(
        world.revealed.as_deref(),
        Some(name.as_str()),
        "expected the revealed hit to show as {name}"
    );
}

#[then(expr = "searching for {string} finds {string}")]
fn searching_finds(world: &mut CutawayWorld, query: String, expected: String) {
    assert_eq!(world.driver.search(&query), listed(&expected));
}

#[then(expr = "searching for {string} finds nothing")]
fn searching_finds_nothing(world: &mut CutawayWorld, query: String) {
    let found = world.driver.search(&query);
    assert!(
        found.is_empty(),
        "expected {query} to find nothing, it finds {found:?}"
    );
}

#[then(expr = "the plan modifies {string} by {string}")]
fn the_plan_modifies_an_element(world: &mut CutawayWorld, name: String, stated: String) {
    assert_eq!(world.driver.modification_of(&name), Some(stated));
}

#[then(expr = "the plan modifies {string} in no way")]
fn the_plan_modifies_an_element_in_no_way(world: &mut CutawayWorld, name: String) {
    assert_eq!(world.driver.modification_of(&name), None);
}

#[then(expr = "the element {string} carries the note {string}")]
fn the_element_carries_the_note(world: &mut CutawayWorld, name: String, note: String) {
    assert_eq!(world.driver.note_on_element(&name), Some(note));
}

#[then(expr = "the plan marks {string} for removal")]
fn the_plan_marks_an_element_for_removal(world: &mut CutawayWorld, name: String) {
    assert!(world.driver.element_removal_is_planned(&name));
}

#[then(expr = "the plan does not mark {string} for removal")]
fn the_plan_does_not_mark_an_element_for_removal(world: &mut CutawayWorld, name: String) {
    assert!(!world.driver.element_removal_is_planned(&name));
}

#[then(expr = "the plan proposes an element {string}")]
fn the_plan_proposes_an_element(world: &mut CutawayWorld, name: String) {
    assert!(world.driver.element_addition_is_planned(&name));
}

#[then(expr = "the plan proposes no element {string}")]
fn the_plan_proposes_no_element(world: &mut CutawayWorld, name: String) {
    assert!(!world.driver.element_addition_is_planned(&name));
}

#[then(expr = "the boundary {string} contains {string}")]
fn the_boundary_contains(world: &mut CutawayWorld, frame: String, inside: String) {
    let contents = world.driver.contents_of(&frame);
    assert!(
        contents.contains(&inside),
        "expected {frame} to contain {inside}, it holds {contents:?}"
    );
}

#[then(expr = "the boundary {string} holds nothing")]
fn the_boundary_holds_nothing(world: &mut CutawayWorld, frame: String) {
    let contents = world.driver.contents_of(&frame);
    assert!(
        contents.is_empty(),
        "expected {frame} to hold nothing, it holds {contents:?}"
    );
}

#[then(expr = "the boundary {string} is drawn as {string}")]
fn the_boundary_is_drawn_as(world: &mut CutawayWorld, name: String, drawn: String) {
    assert_eq!(world.driver.drawn_name_of(&name), drawn);
}

#[then(expr = "the boundary {string} carries the marks {string}")]
fn the_boundary_carries_the_marks(world: &mut CutawayWorld, name: String, expected: String) {
    let mut marks = world.driver.marks_of(&name);
    marks.sort();
    let mut expected = listed(&expected);
    expected.sort();
    assert_eq!(marks, expected);
}

#[then(expr = "the boundary {string} carries the mark {string}")]
fn the_boundary_carries_the_mark(world: &mut CutawayWorld, name: String, mark: String) {
    let marks = world.driver.marks_of(&name);
    assert!(
        marks.contains(&mark),
        "expected {name} to carry the mark {mark}, it carries {marks:?}"
    );
}

#[then(expr = "the boundary {string} carries no marks")]
fn the_boundary_carries_no_marks(world: &mut CutawayWorld, name: String) {
    let marks = world.driver.marks_of(&name);
    assert!(
        marks.is_empty(),
        "expected {name} to carry no marks, it carries {marks:?}"
    );
}

#[then(expr = "the boundaries are {string}")]
fn the_boundaries_are(world: &mut CutawayWorld, expected: String) {
    let mut names = world.driver.boundary_names();
    names.sort();
    let mut expected = listed(&expected);
    expected.sort();
    assert_eq!(names, expected);
}

#[then(expr = "the boundaries include {string}")]
fn the_boundaries_include(world: &mut CutawayWorld, expected: String) {
    let names = world.driver.boundary_names();
    assert!(
        names.contains(&expected),
        "expected a boundary {expected}, the view has {names:?}"
    );
}

#[then(expr = "the boundaries do not include {string}")]
fn the_boundaries_do_not_include(world: &mut CutawayWorld, expected: String) {
    let names = world.driver.boundary_names();
    assert!(
        !names.contains(&expected),
        "expected no boundary {expected}, the view has {names:?}"
    );
}

/// A gap speaks as one line: the file, then what stood in the way there. A
/// scenario names the file and asks that something stood in the way, leaving
/// the wording of the reason to the reading.
fn assert_gap_declared(declared: &[String], path: &str) {
    assert!(
        declared
            .iter()
            .any(|gap| gap.starts_with(&format!("{path}: "))),
        "expected a gap in {path}, the reading declares {declared:?}"
    );
}

fn assert_nothing_declared(declared: &[String]) {
    assert!(
        declared.is_empty(),
        "expected the sources to be read whole, the reading declares {declared:?}"
    );
}

#[then(expr = "the reading declares a gap in {string}")]
fn the_reading_declares_a_gap(world: &mut CutawayWorld, path: String) {
    assert_gap_declared(&world.driver.analysis_gaps(), &path);
}

#[then(expr = "the reading declares no gap in {string}")]
fn the_reading_declares_no_gap_in(world: &mut CutawayWorld, path: String) {
    let declared = world.driver.analysis_gaps();
    assert!(
        !declared
            .iter()
            .any(|gap| gap.starts_with(&format!("{path}: "))),
        "expected no gap in {path}, the reading declares {declared:?}"
    );
}

#[then("the reading declares no gaps")]
fn the_reading_declares_no_gaps(world: &mut CutawayWorld) {
    assert_nothing_declared(&world.driver.analysis_gaps());
}

#[then(expr = "the reading of version {string} declares a gap in {string}")]
fn the_reading_of_a_version_declares_a_gap(
    world: &mut CutawayWorld,
    version: String,
    path: String,
) {
    assert_gap_declared(&world.driver.analysis_gaps_in_version(&version), &path);
}

#[then(expr = "the reading of version {string} declares no gaps")]
fn the_reading_of_a_version_declares_no_gaps(world: &mut CutawayWorld, version: String) {
    assert_nothing_declared(&world.driver.analysis_gaps_in_version(&version));
}

#[then(expr = "a connection goes from {string} to {string}")]
fn a_connection_goes(world: &mut CutawayWorld, from: String, to: String) {
    let connections = world.driver.connections();
    assert!(
        connections.contains(&(from.clone(), to.clone())),
        "expected a connection {from} -> {to}, the view has {connections:?}"
    );
}

#[then(expr = "no connection goes from {string} to {string}")]
fn no_connection_goes(world: &mut CutawayWorld, from: String, to: String) {
    let connections = world.driver.connections();
    assert!(
        !connections.contains(&(from.clone(), to.clone())),
        "expected no connection {from} -> {to}, the view has {connections:?}"
    );
}

#[then("the picture draws no connections")]
fn the_picture_draws_no_connections(world: &mut CutawayWorld) {
    let connections = world.driver.connections();
    assert!(
        connections.is_empty(),
        "expected no connections, the view has {connections:?}"
    );
}

#[then(expr = "the connection from {string} to {string} carries {string} dependencies")]
fn the_connection_carries_dependencies(
    world: &mut CutawayWorld,
    from: String,
    to: String,
    kinds: String,
) {
    let expected: BTreeSet<String> = listed(&kinds).into_iter().collect();
    assert_eq!(
        world.driver.dependency_kinds_of(&from, &to),
        Some(expected),
        "expected a connection {from} -> {to} carrying {kinds} dependencies"
    );
}

#[then(expr = "the plan marks the connection from {string} to {string} for removal")]
fn the_plan_marks_for_removal(world: &mut CutawayWorld, from: String, to: String) {
    assert!(world.driver.removal_is_planned(&from, &to));
}

#[then(expr = "the plan leaves the connection from {string} to {string} alone")]
fn the_plan_leaves_a_connection_alone(world: &mut CutawayWorld, from: String, to: String) {
    assert!(!world.driver.removal_is_planned(&from, &to));
}

#[then(expr = "the plan proposes a connection from {string} to {string}")]
fn the_plan_proposes(world: &mut CutawayWorld, from: String, to: String) {
    assert!(world.driver.addition_is_planned(&from, &to));
}

#[then(expr = "the connection from {string} to {string} carries the note {string}")]
fn the_connection_carries_the_note(
    world: &mut CutawayWorld,
    from: String,
    to: String,
    note: String,
) {
    assert_eq!(world.driver.note_on_connection(&from, &to), Some(note));
}

#[then("the saved plan equals the working plan")]
fn the_saved_plan_equals_the_working_plan(world: &mut CutawayWorld) {
    assert_eq!(
        world.driver.saved_plan().as_ref(),
        Some(&world.driver.working_plan())
    );
}

#[tokio::main]
async fn main() {
    CutawayWorld::cucumber()
        .fail_on_skipped()
        .run_and_exit("features")
        .await;
}
