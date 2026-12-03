use std::collections::BTreeSet;

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, Colour, DeclarationKind, DependencyKind, DependencyOrigin,
    ElementId, ElementKind, ElementName, Mark, MarkLabel, PackageName, RelationKind,
};
use cutaway_inspection::ports::progress::Unobserved;
use cutaway_inspection::ports::source_analyzer::{DeclarationRef, GapReason, OtherManifests};
use cutaway_inspection::ports::source_tree::{
    DirectoryPath, ProjectName, SourceFile, SourcePath, SourceTree, SourceTreeError,
};
use cutaway_inspection::{DeclaredGap, Inspection, analyze, inspect};

use crate::GoSourceAnalyzer;

fn sources(files: &[(&str, &str)]) -> Vec<SourceFile> {
    files
        .iter()
        .map(|(path, contents)| SourceFile {
            path: SourcePath::new(*path).unwrap(),
            contents: contents.as_bytes().to_vec(),
        })
        .collect()
}

struct Fixture(Vec<SourceFile>);

impl SourceTree for Fixture {
    fn name(&self) -> ProjectName {
        ProjectName::new("fixture").unwrap()
    }

    fn files(&self) -> Result<Vec<SourceFile>, SourceTreeError> {
        Ok(self.0.clone())
    }
}

/// What the wired application reads out of these sources. Inspection fails
/// on any result naming something the tree does not hold, so every test
/// going through here also pins that the analyzer states only what exists.
fn inspection(files: &[(&str, &str)]) -> Inspection {
    inspect(&Fixture(sources(files)), &[&GoSourceAnalyzer], &Unobserved)
        .expect("the sources inspect")
}

fn inspected(files: &[(&str, &str)]) -> ArchitectureGraph {
    inspection(files).graph
}

/// Everywhere the analyzer could not read what the sources hold.
fn gaps(files: &[(&str, &str)]) -> Vec<DeclaredGap> {
    inspection(files).gaps
}

fn file(path: &str) -> ElementId {
    SourcePath::new(path).unwrap().element_id()
}

fn directory(path: &str) -> ElementId {
    DirectoryPath::new(path).unwrap().element_id()
}

fn declaration(file: &str, kind: DeclarationKind, name: &str) -> ElementId {
    DeclarationRef {
        file: SourcePath::new(file).unwrap(),
        kind,
        name: ElementName::new(name).unwrap(),
    }
    .element_id()
}

fn function(file: &str, name: &str) -> ElementId {
    declaration(file, DeclarationKind::Function, name)
}

fn declared_type(file: &str, name: &str) -> ElementId {
    declaration(file, DeclarationKind::Type, name)
}

fn dependencies(graph: &ArchitectureGraph) -> BTreeSet<(ElementId, ElementId)> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .map(|relation| (relation.from.clone(), relation.to.clone()))
        .collect()
}

/// Every dependency, once for each origin it has.
fn witnessed(graph: &ArchitectureGraph) -> BTreeSet<(ElementId, ElementId, DependencyOrigin)> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .flat_map(|relation| {
            graph
                .origins(relation)
                .iter()
                .map(|origin| (relation.from.clone(), relation.to.clone(), origin.clone()))
        })
        .collect()
}

fn go(kind: DependencyKind) -> DependencyOrigin {
    DependencyOrigin {
        analyzer: AnalyzerName::new("Go").unwrap(),
        kind,
    }
}

/// The dependency a require in the go.mod `manifest` declares on the module
/// whose go.mod sits in `module_directory`.
fn required(manifest: &str, module_directory: &str) -> (ElementId, ElementId, DependencyOrigin) {
    (
        file(manifest),
        directory(module_directory),
        go(DependencyKind::Declared),
    )
}

fn depends(graph: &ArchitectureGraph, from: &ElementId, to: &ElementId) -> bool {
    dependencies(graph).contains(&(from.clone(), to.clone()))
}

/// The element one element stands in.
fn holder(graph: &ArchitectureGraph, id: &ElementId) -> Option<ElementId> {
    graph
        .relations()
        .find(|relation| relation.kind == RelationKind::Contains && relation.to == *id)
        .map(|relation| relation.from.clone())
}

/// What one file holds directly, by name and kind.
fn declared_in(graph: &ArchitectureGraph, path: &str) -> BTreeSet<(String, ElementKind)> {
    let file = file(path);
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::Contains && relation.from == file)
        .map(|relation| {
            let element = graph
                .element(&relation.to)
                .expect("a relation's end stands");
            (element.name().as_str().to_owned(), element.kind())
        })
        .collect()
}

fn named(items: &[(&str, ElementKind)]) -> BTreeSet<(String, ElementKind)> {
    items
        .iter()
        .map(|(name, kind)| ((*name).to_owned(), *kind))
        .collect()
}

fn marks(graph: &ArchitectureGraph, path: &str) -> Vec<Mark> {
    graph
        .element(&directory(path))
        .unwrap_or_else(|| panic!("the directory {path:?} stands in the tree"))
        .marks()
        .iter()
        .cloned()
        .collect()
}

fn go_module(module_path: &str) -> Mark {
    Mark {
        analyzer: AnalyzerName::new("Go").unwrap(),
        label: MarkLabel::new("go module").unwrap(),
        package: PackageName::new(module_path).unwrap(),
        colour: Colour {
            red: 0,
            green: 173,
            blue: 216,
        },
    }
}

const ALPHA: (&str, &str) = ("alpha/go.mod", "module example.com/alpha\n\ngo 1.22\n");
const BETA: (&str, &str) = ("beta/go.mod", "module example.com/beta\n\ngo 1.22\n");

#[test]
fn every_go_mod_marks_its_directory_as_a_go_module() {
    let graph = inspected(&[ALPHA, BETA]);
    assert_eq!(marks(&graph, "alpha"), [go_module("example.com/alpha")]);
    assert_eq!(marks(&graph, "beta"), [go_module("example.com/beta")]);
    assert_eq!(marks(&graph, ""), [], "the root holds no go.mod");
}

#[test]
fn a_root_go_mod_marks_the_root_directory() {
    let graph = inspected(&[
        ("go.mod", "module example.com/whole\n"),
        ("main.go", "package main\n"),
    ]);
    assert_eq!(marks(&graph, ""), [go_module("example.com/whole")]);
}

#[test]
fn a_go_mod_adds_no_element_to_the_tree() {
    let graph = inspected(&[ALPHA, ("alpha/main.go", "package main\n")]);
    let elements: BTreeSet<ElementId> =
        graph.elements().map(|element| element.id.clone()).collect();
    assert_eq!(
        elements,
        BTreeSet::from([
            directory(""),
            directory("alpha"),
            file("alpha/go.mod"),
            file("alpha/main.go"),
        ]),
        "the module is a mark on its directory, not an element beside it"
    );
}

#[test]
fn a_package_directory_carries_no_mark_and_its_package_clause_names_nothing() {
    let graph = inspected(&[
        ALPHA,
        ("alpha/internal/store-v2/store.go", "package store\n"),
    ]);
    assert_eq!(marks(&graph, "alpha/internal/store-v2"), []);
    let element = graph
        .element(&directory("alpha/internal/store-v2"))
        .unwrap();
    assert_eq!(element.kind(), ElementKind::Directory);
    assert_eq!(element.name().as_str(), "store-v2");
    assert!(
        !graph
            .elements()
            .any(|element| element.name().as_str() == "store"),
        "the package clause name stands nowhere in the picture"
    );
}

#[test]
fn a_manifest_without_a_module_path_is_a_gap() {
    let declared = gaps(&[("go.mod", "go 1.22\n")]);
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].analyzer.as_str(), "Go");
    assert_eq!(declared[0].path.as_str(), "go.mod");
    assert!(matches!(
        declared[0].reason,
        GapReason::ManifestUnreadable { .. }
    ));
}

#[test]
fn a_module_directive_written_as_a_block_marks_its_directory() {
    let inspection = inspection(&[(
        "go.mod",
        "module (\n\t// the path\n\texample.com/whole\n)\n\nrequire (\n\texample.com/dep v1.0.0\n)\n",
    )]);
    assert_eq!(
        marks(&inspection.graph, ""),
        [go_module("example.com/whole")]
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_module_directive_naming_no_module_path_is_a_gap() {
    for (go_mod, detail) in [
        (
            "module\n",
            "the module directive at line 1 names no module path",
        ),
        (
            "module \"\"\n",
            "the module directive at line 1 names no module path",
        ),
        (
            "module )\n",
            "the module directive at line 1 names no module path",
        ),
        (
            "go 1.22\n\nmodule (\n)\n",
            "the module block opened at line 3 does not hold exactly one module path",
        ),
        (
            "module (\n\texample.com/one\n\texample.com/two\n)\n",
            "the module block opened at line 1 does not hold exactly one module path",
        ),
        (
            "module (\n\t(\n)\n",
            "the module block opened at line 1 does not hold exactly one module path",
        ),
        (
            "module (\n\texample.com/whole\n",
            "the module block opened at line 1 is never closed",
        ),
    ] {
        let inspection = inspection(&[("go.mod", go_mod)]);
        assert_eq!(marks(&inspection.graph, ""), [], "{go_mod:?}");
        let gaps: Vec<(&str, &GapReason)> = inspection
            .gaps
            .iter()
            .map(|gap| (gap.path.as_str(), &gap.reason))
            .collect();
        assert_eq!(
            gaps,
            [(
                "go.mod",
                &GapReason::ManifestUnreadable {
                    detail: detail.to_owned()
                }
            )],
            "{go_mod:?}"
        );
    }
}

#[test]
fn a_broken_manifest_leaves_the_other_modules_standing() {
    let inspection = inspection(&[
        ALPHA,
        ("alpha/main.go", "package main\n"),
        ("beta/go.mod", "go 1.22\n"),
    ]);
    assert_eq!(
        marks(&inspection.graph, "alpha"),
        [go_module("example.com/alpha")]
    );
    assert_eq!(marks(&inspection.graph, "beta"), []);
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(inspection.gaps[0].path.as_str(), "beta/go.mod");
}

#[test]
fn an_import_of_a_package_ends_at_its_directory() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nimport \"example.com/alpha/internal/store\"\n\nvar _ = store.Open\n",
        ),
        ("alpha/internal/store/store.go", "package store\n"),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &directory("alpha/internal/store")
    ));
}

#[test]
fn an_import_of_the_module_root_package_ends_at_the_directory_holding_go_mod() {
    let graph = inspected(&[
        ALPHA,
        BETA,
        (
            "alpha/main.go",
            "package main\n\nimport \"example.com/beta\"\n\nfunc main() { beta.Run() }\n",
        ),
        ("beta/run.go", "package beta\n\nfunc Run() {}\n"),
    ]);
    assert!(depends(&graph, &file("alpha/main.go"), &directory("beta")));
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &function("beta/run.go", "Run")
    ));
}

#[test]
fn an_import_of_the_root_modules_root_package_ends_at_the_repository_root() {
    let graph = inspected(&[
        ("go.mod", "module example.com/whole\n"),
        ("whole.go", "package whole\n\nfunc start() {}\n"),
        (
            "cmd/app/main.go",
            "package main\n\nimport \"example.com/whole\"\n\nfunc main() { whole.start() }\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([(file("cmd/app/main.go"), directory(""))])
    );
}

#[test]
fn a_file_importing_the_package_of_an_enclosing_directory_depends_on_that_directory() {
    let graph = inspected(&[
        ALPHA,
        ("alpha/a/a.go", "package a\n"),
        (
            "alpha/a/b/c/c.go",
            "package c\n\nimport \"example.com/alpha/a\"\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/a/b/c/c.go"),
        &directory("alpha/a")
    ));
}

const DUPLICATES: [(&str, &str); 4] = [
    ("one/go.mod", "module example.com/dup\n"),
    ("one/run.go", "package dup\n\nfunc Run() {}\n"),
    ("two/go.mod", "module example.com/dup\n"),
    ("two/run.go", "package dup\n\nfunc Run() {}\n"),
];

#[test]
fn an_import_through_a_module_path_two_go_mods_share_draws_nothing_and_declares_a_gap_at_each() {
    let mut files = DUPLICATES.to_vec();
    files.extend([
        ("app/go.mod", "module example.com/app\n"),
        (
            "app/main.go",
            "package main\n\nimport \"example.com/dup\"\n\nfunc main() { dup.Run() }\n",
        ),
        (
            "app/other.go",
            "package main\n\nimport \"example.com/dup\"\n",
        ),
    ]);
    let inspection = inspection(&files);

    assert!(
        dependencies(&inspection.graph).is_empty(),
        "nothing tells which of the two the import means: {:?}",
        dependencies(&inspection.graph)
    );
    let shared = |others: &str| GapReason::SharedPackageName {
        name: PackageName::new("example.com/dup").unwrap(),
        others: OtherManifests::new([SourcePath::new(others).unwrap()]).unwrap(),
    };
    let declared: Vec<(&str, &GapReason)> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.path.as_str(), &gap.reason))
        .collect();
    assert_eq!(
        declared,
        [
            ("one/go.mod", &shared("two/go.mod")),
            ("two/go.mod", &shared("one/go.mod")),
        ],
        "one gap per go.mod, however many imports lead through the path"
    );
}

#[test]
fn a_module_path_two_go_mods_share_declares_nothing_while_nothing_imports_it() {
    let inspection = inspection(&DUPLICATES);
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
    assert_eq!(
        marks(&inspection.graph, "one"),
        [go_module("example.com/dup")]
    );
    assert_eq!(
        marks(&inspection.graph, "two"),
        [go_module("example.com/dup")]
    );
}

const ENGINE: (&str, &str) = ("engine/go.mod", "module example.com/engine\n\ngo 1.22\n");
const STORE_MODULE: (&str, &str) = ("store/go.mod", "module example.com/store\n\ngo 1.22\n");

#[test]
fn a_require_of_another_module_of_the_repository_runs_from_the_go_mod_to_that_modules_directory() {
    let graph = inspected(&[
        ENGINE,
        (
            "app/go.mod",
            "module example.com/app\n\nrequire example.com/engine v1.2.3\n",
        ),
    ]);
    assert_eq!(
        witnessed(&graph),
        BTreeSet::from([required("app/go.mod", "engine")])
    );
}

#[test]
fn the_block_form_and_the_single_line_form_of_require_both_count() {
    let graph = inspected(&[
        ENGINE,
        STORE_MODULE,
        (
            "app/go.mod",
            "module example.com/app\n\
             \n\
             require example.com/engine v1.2.3\n\
             \n\
             require (\n\
             \texample.com/store v0.4.0\n\
             \tgithub.com/google/uuid v1.6.0\n\
             )\n",
        ),
    ]);
    assert_eq!(
        witnessed(&graph),
        BTreeSet::from([
            required("app/go.mod", "engine"),
            required("app/go.mod", "store"),
        ])
    );
}

#[test]
fn an_indirect_require_counts() {
    let graph = inspected(&[
        ENGINE,
        (
            "app/go.mod",
            "module example.com/app\n\nrequire (\n\texample.com/engine v1.2.3 // indirect\n)\n",
        ),
    ]);
    assert_eq!(
        witnessed(&graph),
        BTreeSet::from([required("app/go.mod", "engine")])
    );
}

#[test]
fn a_require_of_a_module_the_repository_does_not_hold_draws_nothing() {
    let inspection = inspection(&[
        ENGINE,
        (
            "app/go.mod",
            "module example.com/app\n\
             \n\
             require (\n\
             \tgithub.com/google/uuid v1.6.0\n\
             \texample.com/engine/v2 v2.0.0\n\
             )\n",
        ),
    ]);
    assert!(
        witnessed(&inspection.graph).is_empty(),
        "a module path names its module exactly, so a path below a module of the \
         repository is another module: {:?}",
        witnessed(&inspection.graph)
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_require_of_the_module_at_the_repository_root_ends_at_the_root() {
    let graph = inspected(&[
        ("go.mod", "module example.com/whole\n"),
        (
            "tools/go.mod",
            "module example.com/whole/tools\n\nrequire example.com/whole v0.0.0\n",
        ),
    ]);
    assert_eq!(
        witnessed(&graph),
        BTreeSet::from([required("tools/go.mod", "")])
    );
}

#[test]
fn a_go_mod_requiring_its_own_module_path_draws_nothing() {
    let inspection = inspection(&[(
        "app/go.mod",
        "module example.com/app\n\nrequire example.com/app v0.0.0\n",
    )]);
    assert!(witnessed(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_require_of_a_module_path_two_go_mods_share_draws_nothing_and_declares_a_gap_at_each() {
    let mut files = DUPLICATES.to_vec();
    files.extend([
        (
            "app/go.mod",
            "module example.com/app\n\nrequire example.com/dup v1.0.0\n",
        ),
        (
            "tools/go.mod",
            "module example.com/tools\n\nrequire example.com/dup v1.0.0\n",
        ),
        (
            "tools/main.go",
            "package main\n\nimport \"example.com/dup\"\n",
        ),
    ]);
    let inspection = inspection(&files);

    assert!(
        witnessed(&inspection.graph).is_empty(),
        "nothing tells which of the two the require means: {:?}",
        witnessed(&inspection.graph)
    );
    let shared = |others: &str| GapReason::SharedPackageName {
        name: PackageName::new("example.com/dup").unwrap(),
        others: OtherManifests::new([SourcePath::new(others).unwrap()]).unwrap(),
    };
    let declared: Vec<(&str, &GapReason)> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.path.as_str(), &gap.reason))
        .collect();
    assert_eq!(
        declared,
        [
            ("one/go.mod", &shared("two/go.mod")),
            ("two/go.mod", &shared("one/go.mod")),
        ],
        "one gap per go.mod, however many requires and imports lead through the path"
    );
}

#[test]
fn code_importing_a_package_of_the_required_module_gives_an_import_beside_the_declared_dependency()
{
    let graph = inspected(&[
        ENGINE,
        ("engine/engine.go", "package engine\n"),
        (
            "app/go.mod",
            "module example.com/app\n\nrequire example.com/engine v1.2.3\n",
        ),
        (
            "app/main.go",
            "package main\n\nimport \"example.com/engine\"\n",
        ),
    ]);
    assert_eq!(
        witnessed(&graph),
        BTreeSet::from([
            required("app/go.mod", "engine"),
            (
                file("app/main.go"),
                directory("engine"),
                go(DependencyKind::Import)
            ),
        ])
    );
}

#[test]
fn an_unreadable_require_is_a_gap_at_its_go_mod_while_the_rest_is_still_read() {
    let inspection = inspection(&[
        ENGINE,
        STORE_MODULE,
        (
            "app/go.mod",
            "module example.com/app\n\
             \n\
             require (\n\
             \texample.com/engine v1.2.3\n\
             \texample.com/broken\n\
             \texample.com/store v0.4.0\n\
             )\n",
        ),
    ]);

    assert_eq!(
        marks(&inspection.graph, "app"),
        [go_module("example.com/app")]
    );
    assert_eq!(
        witnessed(&inspection.graph),
        BTreeSet::from([
            required("app/go.mod", "engine"),
            required("app/go.mod", "store"),
        ])
    );
    assert_eq!(inspection.gaps.len(), 1, "{:?}", inspection.gaps);
    assert_eq!(inspection.gaps[0].path.as_str(), "app/go.mod");
    let GapReason::ManifestPartUnreadable { detail } = &inspection.gaps[0].reason else {
        panic!("{:?}", inspection.gaps[0].reason);
    };
    assert!(detail.contains("line 5"), "{detail}");
}

#[test]
fn a_require_block_never_closed_is_a_gap_at_its_go_mod_while_its_entries_are_still_read() {
    let inspection = inspection(&[
        ENGINE,
        (
            "app/go.mod",
            "module example.com/app\n\nrequire (\n\texample.com/engine v1.2.3\n",
        ),
    ]);

    assert_eq!(
        witnessed(&inspection.graph),
        BTreeSet::from([required("app/go.mod", "engine")])
    );
    assert_eq!(inspection.gaps.len(), 1, "{:?}", inspection.gaps);
    assert_eq!(inspection.gaps[0].path.as_str(), "app/go.mod");
    let GapReason::ManifestPartUnreadable { detail } = &inspection.gaps[0].reason else {
        panic!("{:?}", inspection.gaps[0].reason);
    };
    assert!(detail.contains("line 3"), "{detail}");
}

#[test]
fn the_lines_of_another_directives_block_name_no_requirement() {
    let inspection = inspection(&[
        ENGINE,
        (
            "app/go.mod",
            "module example.com/app\n\
             \n\
             replace (\n\
             \texample.com/engine => ../engine\n\
             )\n",
        ),
    ]);
    assert!(witnessed(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_qualified_reference_resolves_onto_the_exported_declaration() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nimport \"example.com/alpha/server\"\n\nfunc main() {\n\tvar h server.Handler\n\t_ = h\n}\n",
        ),
        (
            "alpha/server/server.go",
            "package server\n\ntype Handler struct{}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &declared_type("alpha/server/server.go", "Handler")
    ));
}

#[test]
fn an_aliased_import_resolves_references_through_the_alias() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nimport srv \"example.com/alpha/server\"\n\nfunc main() { srv.Start() }\n",
        ),
        (
            "alpha/server/server.go",
            "package server\n\nfunc Start() {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &function("alpha/server/server.go", "Start")
    ));
}

#[test]
fn an_import_binds_the_package_clause_name_over_the_last_path_segment() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nimport \"example.com/alpha/internal/store-v2\"\n\nfunc main() { store.Open() }\n",
        ),
        (
            "alpha/internal/store-v2/store.go",
            "package store\n\nfunc Open() {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &function("alpha/internal/store-v2/store.go", "Open")
    ));
}

#[test]
fn a_reference_to_an_unexported_name_ends_at_its_package_directory() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nimport \"example.com/alpha/server\"\n\nfunc main() { server.start() }\n",
        ),
        (
            "alpha/server/server.go",
            "package server\n\nfunc start() {}\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([(file("alpha/main.go"), directory("alpha/server"))])
    );
}

const STORE: (&str, &str) = (
    "alpha/store/store.go",
    "package store\n\nfunc Open() {}\n\nfunc Close() {}\n\ntype Handle struct{}\n\ntype Result struct{}\n\ntype Cache struct{}\n\ntype Closer interface{}\n",
);
const STORE_FILE: &str = STORE.0;

#[test]
fn a_qualified_reference_starts_at_the_declaration_whose_body_writes_it() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\nfunc Run() {\n\tstore.Open()\n}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &function("alpha/app/app.go", "Run"),
        &function(STORE_FILE, "Open")
    ));
    assert!(
        depends(&graph, &file("alpha/app/app.go"), &directory("alpha/store")),
        "the import itself is still the file's own plumbing"
    );
}

#[test]
fn the_functions_of_one_directory_wire_to_each_other() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/server.go",
            "package server\n\nfunc Outer() {\n\tInner()\n}\n\nfunc Inner() {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &function("alpha/server/server.go", "Outer"),
        &function("alpha/server/server.go", "Inner")
    ));
}

#[test]
fn a_reference_reaches_a_declaration_of_another_file_of_the_same_directory() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/build.go",
            "package server\n\nfunc Build() {\n\tPrepare()\n}\n",
        ),
        (
            "alpha/server/prepare.go",
            "package server\n\nfunc Prepare() {}\n",
        ),
    ]);
    assert!(
        depends(
            &graph,
            &function("alpha/server/build.go", "Build"),
            &function("alpha/server/prepare.go", "Prepare")
        ),
        "one directory is one namespace, so a sibling file needs no import"
    );
}

#[test]
fn a_reference_to_an_unexported_name_of_the_own_directory_says_nothing() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/build.go",
            "package server\n\nfunc Build() {\n\tprepare()\n}\n",
        ),
        (
            "alpha/server/prepare.go",
            "package server\n\nfunc prepare() {}\n",
        ),
    ]);
    assert!(
        dependencies(&graph).is_empty(),
        "an unexported name reaches no further than the directory both files sit in"
    );
}

#[test]
fn the_files_of_the_module_root_share_its_namespace() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nfunc main() {\n\tServe()\n\thelper()\n}\n",
        ),
        ("alpha/serve.go", "package main\n\nfunc Serve() {}\n"),
        ("alpha/util.go", "package main\n\nfunc helper() {}\n"),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &function("alpha/serve.go", "Serve")
    ));
    assert!(
        !depends(&graph, &file("alpha/main.go"), &directory("alpha")),
        "a name landing on the file's own directory restates where the file stands"
    );
}

#[test]
fn the_files_of_the_module_root_stand_in_the_directory_holding_go_mod() {
    let graph = inspected(&[
        ALPHA,
        ("alpha/main.go", "package main\n"),
        ("alpha/config.go", "package main\n\ntype Config struct{}\n"),
    ]);
    assert_eq!(
        holder(&graph, &declared_type("alpha/config.go", "Config")),
        Some(file("alpha/config.go"))
    );
    for path in ["alpha/main.go", "alpha/config.go"] {
        assert_eq!(holder(&graph, &file(path)), Some(directory("alpha")));
    }
}

#[test]
fn a_pointer_and_a_value_receiver_extend_the_same_plain_type() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\ntype Config struct{}\n\nfunc (c *Config) Load() { store.Open() }\n\ntype Cache struct{}\n\nfunc (c Cache) Warm() { store.Close() }\n",
        ),
    ]);
    assert_eq!(
        holder(&graph, &function("alpha/app/app.go", "Config.Load")),
        Some(declared_type("alpha/app/app.go", "Config")),
        "a pointer receiver extends the plain type"
    );
    assert_eq!(
        holder(&graph, &function("alpha/app/app.go", "Cache.Warm")),
        Some(declared_type("alpha/app/app.go", "Cache")),
        "a value receiver extends the same type"
    );
    assert!(depends(
        &graph,
        &function("alpha/app/app.go", "Config.Load"),
        &function(STORE_FILE, "Open")
    ));
    assert!(depends(
        &graph,
        &function("alpha/app/app.go", "Cache.Warm"),
        &function(STORE_FILE, "Close")
    ));
}

#[test]
fn a_method_on_a_generic_type_extends_the_plain_type() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\ntype Set[T any] struct{}\n\nfunc (s *Set[T]) Add(item T) { store.Open() }\n",
        ),
    ]);
    assert_eq!(
        holder(&graph, &function("alpha/app/app.go", "Set.Add")),
        Some(declared_type("alpha/app/app.go", "Set"))
    );
    assert!(depends(
        &graph,
        &function("alpha/app/app.go", "Set.Add"),
        &function(STORE_FILE, "Open")
    ));
}

#[test]
fn a_method_on_an_unexported_type_speaks_from_the_file() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\ntype cache struct{}\n\nfunc (c *cache) Load() { store.Open() }\n",
        ),
    ]);
    assert!(
        depends(
            &graph,
            &file("alpha/app/app.go"),
            &function(STORE_FILE, "Open")
        ),
        "an unexported type is no element, so what its methods write is the file's"
    );
}

#[test]
fn a_struct_field_type_is_the_structs_dependency() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\ntype Config struct {\n\tHandle store.Handle\n}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &declared_type("alpha/app/app.go", "Config"),
        &declared_type(STORE_FILE, "Handle")
    ));
}

#[test]
fn an_interface_depends_on_what_it_embeds_and_on_the_types_of_its_method_set() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\ntype Reader interface {\n\tstore.Closer\n\tRead(h store.Handle) store.Result\n}\n",
        ),
    ]);
    for target in ["Closer", "Handle", "Result"] {
        assert!(
            depends(
                &graph,
                &declared_type("alpha/app/app.go", "Reader"),
                &declared_type(STORE_FILE, target)
            ),
            "the interface speaks {target}"
        );
    }
}

#[test]
fn a_composite_literal_names_the_type_it_builds() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/server.go",
            "package server\n\ntype Config struct{}\n\nfunc Build() {\n\t_ = Config{}\n}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &function("alpha/server/server.go", "Build"),
        &declared_type("alpha/server/server.go", "Config")
    ));
}

#[test]
fn a_signature_a_variable_and_a_type_declaration_witness_the_types_they_name() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\ntype Alias store.Handle\n\nfunc Convert(in store.Handle) store.Result {\n\tvar c store.Cache\n\t_ = c\n\treturn store.Result{}\n}\n",
        ),
    ]);
    assert!(
        depends(
            &graph,
            &declared_type("alpha/app/app.go", "Alias"),
            &declared_type(STORE_FILE, "Handle")
        ),
        "the right side of a type declaration is the declared type's coupling"
    );
    for target in ["Handle", "Result", "Cache"] {
        assert!(
            depends(
                &graph,
                &function("alpha/app/app.go", "Convert"),
                &declared_type(STORE_FILE, target)
            ),
            "the body and signature of Convert speak {target}"
        );
    }
}

#[test]
fn a_reference_outside_every_declaration_starts_at_the_file() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\nvar shared = store.Open\n\nfunc Unrelated() {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/app/app.go"),
        &function(STORE_FILE, "Open")
    ));
    assert!(
        !depends(
            &graph,
            &function("alpha/app/app.go", "Unrelated"),
            &function(STORE_FILE, "Open")
        ),
        "a top-level reference belongs to no declaration"
    );
}

#[test]
fn an_unexported_declarations_references_start_at_the_file() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/app/app.go",
            "package app\n\nimport \"example.com/alpha/store\"\n\nfunc quietly() { store.Open() }\n\nfunc Shown() {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/app/app.go"),
        &function(STORE_FILE, "Open")
    ));
    assert!(
        !depends(
            &graph,
            &function("alpha/app/app.go", "Shown"),
            &function(STORE_FILE, "Open")
        ),
        "an unexported declaration is no element, so what it writes is the file's"
    );
}

#[test]
fn a_file_does_not_depend_on_what_it_declares() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/server.go",
            "package server\n\ntype Config struct{}\n\nvar defaults = Config{}\n",
        ),
    ]);
    assert!(
        dependencies(&graph).is_empty(),
        "the file holds Config, so naming it restates containment: {:?}",
        dependencies(&graph)
    );
}

#[test]
fn a_method_and_its_type_do_not_depend_on_each_other() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/config/config.go",
            "package config\n\ntype Config struct{}\n\nfunc (c *Config) Clone() Config { return Config{} }\n",
        ),
    ]);
    assert!(
        dependencies(&graph).is_empty(),
        "the type holds the method, so naming it restates containment: {:?}",
        dependencies(&graph)
    );
}

#[test]
fn exported_declarations_stand_in_the_tree_and_unexported_ones_stay_internals() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/server.go",
            "package server\n\nfunc Start() {}\n\nfunc stop() {}\n\ntype Handler struct{}\n\ntype (\n\tConfig struct{}\n\tOption = int\n\tsecret struct{}\n)\n\nconst Version = 1\n\nvar Registry map[string]int\n",
        ),
    ]);
    assert_eq!(
        declared_in(&graph, "alpha/server/server.go"),
        named(&[
            ("Start", ElementKind::Function),
            ("Handler", ElementKind::Type),
            ("Config", ElementKind::Type),
            ("Option", ElementKind::Type),
        ]),
        "only exported functions and types are the package's surface"
    );
}

#[test]
fn methods_stand_inside_their_type_rather_than_in_the_file() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/server.go",
            "package server\n\ntype Handler struct{}\n\nfunc (h *Handler) Serve() {}\n\nfunc (h Handler) Close() {}\n",
        ),
    ]);
    assert_eq!(
        declared_in(&graph, "alpha/server/server.go"),
        named(&[("Handler", ElementKind::Type)]),
        "a method belongs to its type, not to the package's namespace"
    );
    for method in ["Handler.Serve", "Handler.Close"] {
        let id = function("alpha/server/server.go", method);
        assert_eq!(
            holder(&graph, &id),
            Some(declared_type("alpha/server/server.go", "Handler"))
        );
        assert_eq!(
            graph.element(&id).unwrap().name().as_str(),
            method,
            "a method is named by its type and its own name"
        );
    }
}

#[test]
fn test_files_declare_nothing_but_their_imports_witness_dependencies() {
    let graph = inspected(&[
        ALPHA,
        ("alpha/server/server.go", "package server\n"),
        (
            "alpha/server/server_test.go",
            "package server\n\nimport \"example.com/alpha/internal/store\"\n\ntype Fixture struct{}\n\nfunc Helper() { store.Open() }\n",
        ),
        (
            "alpha/internal/store/store.go",
            "package store\n\nfunc Open() {}\n",
        ),
    ]);
    assert!(
        declared_in(&graph, "alpha/server/server_test.go").is_empty(),
        "nothing a test file declares can be imported, so nothing of it is surface"
    );
    assert!(depends(
        &graph,
        &file("alpha/server/server_test.go"),
        &directory("alpha/internal/store")
    ));
    assert!(depends(
        &graph,
        &file("alpha/server/server_test.go"),
        &function("alpha/internal/store/store.go", "Open")
    ));
}

#[test]
fn an_exported_declaration_stands_in_the_file_that_declares_it() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/serve.go",
            "package server\n\nfunc Serve() {}\n",
        ),
        (
            "alpha/server/routes.go",
            "package server\n\ntype Router struct{}\n\nfunc route() {}\n",
        ),
    ]);
    assert_eq!(
        declared_in(&graph, "alpha/server/serve.go"),
        named(&[("Serve", ElementKind::Function)])
    );
    assert_eq!(
        declared_in(&graph, "alpha/server/routes.go"),
        named(&[("Router", ElementKind::Type)])
    );
    assert_eq!(
        holder(&graph, &function("alpha/server/serve.go", "Serve")),
        Some(file("alpha/server/serve.go")),
        "a declaration stands where it is written, and Go writes it in a file"
    );
}

#[test]
fn an_import_starts_at_the_file_that_states_it() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/server/serve.go",
            "package server\n\nimport \"example.com/alpha/internal/store\"\n\nvar _ = store.Open\n",
        ),
        ("alpha/server/routes.go", "package server\n"),
        (
            "alpha/internal/store/store.go",
            "package store\n\nfunc Open() {}\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([
            (
                file("alpha/server/serve.go"),
                directory("alpha/internal/store")
            ),
            (
                file("alpha/server/serve.go"),
                function("alpha/internal/store/store.go", "Open")
            ),
        ]),
        "the directory states no import of its own; its files do"
    );
}

#[test]
fn standard_library_and_third_party_imports_draw_nothing() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nimport (\n\t\"fmt\"\n\t\"net/http\"\n\t\"github.com/spf13/cobra\"\n)\n\nfunc main() { fmt.Println(http.StatusOK, cobra.Command{}) }\n",
        ),
    ]);
    assert!(dependencies(&graph).is_empty());
}

#[test]
fn files_the_go_tool_excludes_declare_nothing() {
    let excluded = [
        "alpha/vendor/example.com/dep/dep.go",
        "alpha/testdata/golden/golden.go",
        "alpha/_tools/gen.go",
        "alpha/.hidden/hidden.go",
        "alpha/server/_ignored.go",
    ];
    let mut files = vec![ALPHA, ("alpha/main.go", "package main\n")];
    files.extend(
        excluded
            .iter()
            .map(|path| (*path, "package excluded\n\ntype Visible struct{}\n")),
    );
    let graph = inspected(&files);
    for path in excluded {
        assert!(declared_in(&graph, path).is_empty(), "{path} was read");
    }
}

#[test]
fn a_file_the_go_tool_excludes_is_never_parsed() {
    let declared = gaps(&[
        ALPHA,
        ("alpha/main.go", "package main\n"),
        ("alpha/vendor/example.com/dep/dep.go", "package dep func(\n"),
    ]);
    assert!(
        declared.is_empty(),
        "a broken vendored file is outside the build, so nothing about it was read or missed: {declared:?}"
    );
}

#[test]
fn an_import_of_a_package_the_tree_does_not_hold_ends_at_the_directory_holding_go_mod() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/cmd/main.go",
            "package main\n\nimport \"example.com/alpha/gen/proto\"\n",
        ),
        ("alpha/gen/gen.go", "package gen\n"),
    ]);
    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([(file("alpha/cmd/main.go"), directory("alpha"))]),
        "the package directory on the way is not what the import names"
    );
}

#[test]
fn a_name_qualified_through_a_package_the_tree_does_not_hold_ends_at_the_directory_holding_go_mod()
{
    let graph = inspected(&[
        ALPHA,
        ("alpha/alpha.go", "package alpha\n\nfunc Message() {}\n"),
        (
            "alpha/cmd/main.go",
            "package main\n\nimport p \"example.com/alpha/gen/proto\"\n\nfunc Run() { p.Message() }\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([
            (file("alpha/cmd/main.go"), directory("alpha")),
            (function("alpha/cmd/main.go", "Run"), directory("alpha")),
        ]),
        "a declaration of the module's root package is not what the name reaches"
    );
}

#[test]
fn an_import_naming_no_package_of_its_module_ends_at_the_directory_holding_go_mod() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/cmd/main.go",
            "package main\n\nimport \"example.com/alpha/missing\"\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([(file("alpha/cmd/main.go"), directory("alpha"))])
    );
}

#[test]
fn a_nested_module_carves_its_subtree_out_of_the_enclosing_module() {
    let graph = inspected(&[
        ("go.mod", "module example.com/outer\n"),
        ("tools/go.mod", "module example.com/outer/tools\n"),
        (
            "main.go",
            "package main\n\nimport \"example.com/outer/tools/gen\"\n\nfunc main() { gen.Run() }\n",
        ),
        ("tools/gen/gen.go", "package gen\n\nfunc Run() {}\n"),
    ]);
    assert_eq!(marks(&graph, ""), [go_module("example.com/outer")]);
    assert_eq!(
        marks(&graph, "tools"),
        [go_module("example.com/outer/tools")]
    );
    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([
            (file("main.go"), directory("tools/gen")),
            (file("main.go"), function("tools/gen/gen.go", "Run")),
        ])
    );
}

#[test]
fn a_file_with_a_syntax_error_still_yields_the_declarations_that_parsed() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nfunc Good() {}\n\nfunc broken( {\n",
        ),
    ]);
    assert_eq!(
        declared_in(&graph, "alpha/main.go"),
        named(&[("Good", ElementKind::Function)])
    );
}

#[test]
fn a_file_with_a_syntax_error_is_a_gap_at_the_failing_line() {
    let declared = gaps(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nfunc Good() {}\n\nfunc broken( {\n",
        ),
    ]);
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].path.as_str(), "alpha/main.go");
    assert!(
        matches!(declared[0].reason, GapReason::SyntaxErrors { line: 5, .. }),
        "the gap points at the broken construct, not at the file: {:?}",
        declared[0].reason
    );
}

#[test]
fn a_file_of_pure_garbage_stands_as_a_plain_file_and_a_gap() {
    let inspection = inspection(&[ALPHA, ("alpha/main.go", "\u{1}\u{2} not go at all ][\n")]);
    assert!(declared_in(&inspection.graph, "alpha/main.go").is_empty());
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(inspection.gaps[0].path.as_str(), "alpha/main.go");
    assert_eq!(
        holder(&inspection.graph, &file("alpha/main.go")),
        Some(directory("alpha")),
        "the file the language could not read still stands where the tree puts it"
    );
}

#[test]
fn a_reference_inside_a_broken_region_witnesses_nothing() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/store/store.go",
            "package store\n\ntype Item struct{}\n",
        ),
        // The same name twice: once where the grammar can read it, once
        // inside a region it cannot.
        (
            "alpha/main.go",
            "package main\n\nimport \"example.com/alpha/store\"\n\n\
             func Sound() {\n\tvar kept store.Item\n\t_ = kept\n}\n\n\
             func Broken() {\n\t@@@ store.Item @@@\n}\n",
        ),
    ]);
    let item = declared_type("alpha/store/store.go", "Item");
    assert!(
        depends(&graph, &function("alpha/main.go", "Sound"), &item),
        "the reading itself must still work, or the test below proves nothing: {:?}",
        dependencies(&graph)
    );
    assert!(
        !depends(&graph, &function("alpha/main.go", "Broken"), &item),
        "what stands inside a region the grammar could not read means nothing: {:?}",
        dependencies(&graph)
    );
}

#[test]
fn a_blank_or_dot_import_still_ends_at_the_package_directory() {
    let graph = inspected(&[
        ALPHA,
        (
            "alpha/main.go",
            "package main\n\nimport (\n\t_ \"example.com/alpha/internal/driver\"\n\t. \"example.com/alpha/internal/dsl\"\n)\n",
        ),
        ("alpha/internal/driver/driver.go", "package driver\n"),
        ("alpha/internal/dsl/dsl.go", "package dsl\n"),
    ]);
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &directory("alpha/internal/driver")
    ));
    assert!(depends(
        &graph,
        &file("alpha/main.go"),
        &directory("alpha/internal/dsl")
    ));
}

#[test]
fn go_files_outside_every_module_declare_nothing() {
    let graph = inspected(&[
        ALPHA,
        ("alpha/main.go", "package main\n"),
        (
            "scripts/loose.go",
            "package scripts\n\ntype Loose struct{}\n",
        ),
    ]);
    assert!(declared_in(&graph, "scripts/loose.go").is_empty());
}

#[test]
fn the_same_dependency_witnessed_by_import_and_reference_is_stated_once() {
    let structure = analyze(
        &GoSourceAnalyzer,
        &sources(&[
            ALPHA,
            (
                "alpha/main.go",
                "package main\n\nimport \"example.com/alpha/server\"\n\nfunc main() { server.unexported() }\n",
            ),
            (
                "alpha/server/server.go",
                "package server\n\nfunc unexported() {}\n",
            ),
        ]),
    )
    .expect("the machine starts threads");
    assert_eq!(
        structure.dependencies.len(),
        1,
        "{:?}",
        structure.dependencies
    );
}

#[test]
fn current_go_syntax_reaches_the_architecture() {
    let src = r#"//go:build linux && amd64

package server

import "fmt"

type Number interface {
	~int | ~float64
}

type Set[T comparable] struct {
	items map[T]struct{}
}

func Map[T, U any](in []T, f func(T) U) []U {
	out := make([]U, 0, len(in))
	for _, v := range in {
		out = append(out, f(v))
	}
	return out
}

func (s *Set[T]) Add(item T) { s.items[item] = struct{}{} }

func run(ctx interface{ Done() <-chan struct{} }) {
	select {
	case <-ctx.Done():
		fmt.Println("done")
	default:
	}
	go func() { defer func() { _ = recover() }() }()
	ch := make(chan int, 1)
	ch <- 1
	for i := range 10 {
		_ = i
	}
}
"#;
    let graph = inspected(&[ALPHA, ("alpha/server/server.go", src)]);
    assert_eq!(
        declared_in(&graph, "alpha/server/server.go"),
        named(&[
            ("Number", ElementKind::Type),
            ("Set", ElementKind::Type),
            ("Map", ElementKind::Function),
        ]),
        "build tags, type sets, and generics are ordinary Go, not a parse failure"
    );
}

#[test]
fn an_exported_methods_reference_starts_at_the_method() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/config/config.go",
            "package config\n\nimport \"example.com/alpha/store\"\n\ntype Config struct{}\n\nfunc (c *Config) Load() {\n\tstore.Open()\n}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &function("alpha/config/config.go", "Config.Load"),
        &function(STORE_FILE, "Open")
    ));
}

#[test]
fn an_unexported_methods_writing_stays_the_types_own() {
    let graph = inspected(&[
        ALPHA,
        STORE,
        (
            "alpha/config/config.go",
            "package config\n\nimport \"example.com/alpha/store\"\n\ntype Config struct{}\n\nfunc (c *Config) refresh() {\n\tstore.Open()\n}\n",
        ),
    ]);
    assert!(
        graph
            .element(&function("alpha/config/config.go", "Config.refresh"))
            .is_none(),
        "an unexported method is the type's internals, not an element"
    );
    assert!(depends(
        &graph,
        &declared_type("alpha/config/config.go", "Config"),
        &function(STORE_FILE, "Open")
    ));
}

#[test]
fn every_file_of_a_go_project_stands_in_the_picture() {
    let graph = inspected(&[
        ALPHA,
        ("alpha/main.go", "package main\n"),
        ("alpha/util/util.go", "package util\n"),
        ("alpha/vendor/dep/dep.go", "package dep\n"),
        ("alpha/notes.txt", "loose"),
    ]);

    for path in [
        "alpha/go.mod",
        "alpha/main.go",
        "alpha/util/util.go",
        "alpha/vendor/dep/dep.go",
        "alpha/notes.txt",
    ] {
        let element = graph
            .element(&file(path))
            .unwrap_or_else(|| panic!("{path} stands in the picture"));
        assert!(
            element.fingerprint().is_some(),
            "{path} must speak through its contents"
        );
    }
}
