//! Dogfood: the wired-together adapters inspect Cutaway's own repository,
//! as its committed HEAD stands.
//!
//! Ignored by default: the tests need the `.git` directory, which the nix
//! build sandbox strips from the source. Run them from a checkout with
//! `cargo test -p cutaway -- --ignored`.

use std::path::Path;

use cutaway_analyzer_bazel::BazelSourceAnalyzer;
use cutaway_analyzer_go::GoSourceAnalyzer;
use cutaway_analyzer_python::PythonSourceAnalyzer;
use cutaway_analyzer_rust::RustSourceAnalyzer;
use cutaway_analyzer_typescript::TypeScriptSourceAnalyzer;
use cutaway_architecture::{
    ArchitectureGraph, DependencyKind, ElementId, ElementKind, Relation, RelationKind,
};
use cutaway_inspection::inspect;
use cutaway_inspection::ports::progress::Unobserved;
use cutaway_lenses::{BoundaryView, Cut, ResultKind, Setting, Switchboard, boundary_view};
use cutaway_source_git::GitSourceTree;

fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("the crate sits two levels below the repository root")
}

fn cutaways_own_architecture() -> ArchitectureGraph {
    let tree = GitSourceTree::open(repository()).unwrap();
    inspect(
        &tree,
        &[
            &RustSourceAnalyzer,
            &GoSourceAnalyzer,
            &TypeScriptSourceAnalyzer,
            &PythonSourceAnalyzer,
            &BazelSourceAnalyzer,
        ],
        &Unobserved,
    )
    .unwrap()
    .graph
}

fn id(path: &str) -> ElementId {
    ElementId::new(path).unwrap()
}

/// Every element of the graph open, every switch on.
fn everything_open(graph: &ArchitectureGraph) -> Cut {
    Cut {
        open: graph.elements().map(|element| element.id.clone()).collect(),
        ..Cut::whole()
    }
}

fn drawn_name(view: &BoundaryView, box_id: &ElementId) -> String {
    view.graph
        .element(box_id)
        .unwrap_or_else(|| panic!("the picture draws {box_id}"))
        .name()
        .as_str()
        .to_owned()
}

fn holds(graph: &ArchitectureGraph, container: &ElementId, content: &ElementId) -> bool {
    graph.holds(&Relation {
        from: container.clone(),
        to: content.clone(),
        kind: RelationKind::Contains,
    })
}

fn dependencies(graph: &ArchitectureGraph) -> impl Iterator<Item = &Relation> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
}

#[test]
#[ignore = "needs the .git directory, absent in the nix build sandbox"]
fn the_closed_picture_is_the_repository_root_holding_the_first_layer_a_listing_shows() {
    let graph = cutaways_own_architecture();
    let view = boundary_view(&graph, &Cut::whole()).unwrap();
    let root = ElementId::root();

    let repository_name = repository().file_name().unwrap().to_str().unwrap();
    assert_eq!(drawn_name(&view, &root), repository_name);
    for entry in ["crates", "Makefile", "Cargo.toml", "flake.nix", "README.md"] {
        assert!(
            holds(&view.graph, &root, &id(entry)),
            "the root box holds {entry}"
        );
        assert_eq!(drawn_name(&view, &id(entry)), entry);
    }
}

#[test]
#[ignore = "needs the .git directory, absent in the nix build sandbox"]
fn a_crate_is_its_directory_carrying_the_crate_as_a_mark() {
    let graph = cutaways_own_architecture();
    let architecture = id("crates/architecture");

    let mut cut = Cut::whole();
    cut.open.insert(id("crates"));
    let view = boundary_view(&graph, &cut).unwrap();
    assert_eq!(drawn_name(&view, &architecture), "architecture");

    let marks: Vec<String> = view
        .graph
        .element(&architecture)
        .unwrap()
        .marks()
        .iter()
        .map(|mark| format!("{} {}", mark.label.as_str(), mark.package.as_str()))
        .collect();
    assert_eq!(marks, ["rust crate cutaway-architecture"]);

    let opened = boundary_view(&graph, &everything_open(&graph)).unwrap();
    for named in [&graph, &opened.graph] {
        assert!(
            named
                .elements()
                .all(|element| element.name().as_str() != "cutaway-architecture"),
            "a package name names no element"
        );
    }
}

#[test]
#[ignore = "needs the .git directory, absent in the nix build sandbox"]
fn a_directory_folds_only_where_it_holds_a_single_directory() {
    let graph = cutaways_own_architecture();
    let mut cut = Cut::whole();
    cut.open.extend([id("crates"), id("crates/inspection")]);
    let view = boundary_view(&graph, &cut).unwrap();

    let source = id("crates/inspection/src");
    assert!(
        holds(&view.graph, &id("crates/inspection"), &source),
        "src stands beside Cargo.toml inside its crate"
    );
    assert_eq!(drawn_name(&view, &source), "src");
    assert!(!view.folded.contains_key(&id("crates/inspection")));

    assert_eq!(view.folded.get(&id("docs")), Some(&id("docs/design")));
    assert!(holds(&view.graph, &ElementId::root(), &id("docs/design")));
    assert_eq!(drawn_name(&view, &id("docs/design")), "docs/design");
}

#[test]
#[ignore = "needs the .git directory, absent in the nix build sandbox"]
fn a_mod_rs_is_a_file_inside_its_directory_beside_the_files_it_declares() {
    let graph = cutaways_own_architecture();
    let ports = id("crates/inspection/src/ports");
    let mod_rs = id("crates/inspection/src/ports/mod.rs");
    let source_analyzer = id("crates/inspection/src/ports/source_analyzer.rs");

    assert_eq!(
        graph.element(&ports).unwrap().kind(),
        ElementKind::Directory
    );
    assert_eq!(graph.element(&mod_rs).unwrap().kind(), ElementKind::File);
    assert!(holds(&graph, &ports, &mod_rs));
    assert!(holds(&graph, &ports, &source_analyzer));
    assert!(
        !holds(&graph, &mod_rs, &source_analyzer),
        "a file holds only the declarations written in it"
    );
}

#[test]
#[ignore = "needs the .git directory, absent in the nix build sandbox"]
fn the_code_of_a_crate_root_starts_its_imports_at_lib_rs() {
    let graph = cutaways_own_architecture();
    let lib_rs = "crates/inspection/src/lib.rs";

    let from_lib_rs: Vec<&Relation> = dependencies(&graph)
        .filter(|relation| {
            let from = relation.from.as_str();
            from == lib_rs || from.starts_with(&format!("{lib_rs}#"))
        })
        .collect();
    assert!(
        from_lib_rs.iter().any(|relation| graph
            .origins(relation)
            .iter()
            .any(|origin| origin.kind == DependencyKind::Import)),
        "lib.rs imports what it re-exports: {from_lib_rs:?}"
    );

    for relation in dependencies(&graph) {
        for end in [&relation.from, &relation.to] {
            assert!(
                !end.as_str().starts_with("package:") && !end.as_str().starts_with("project:"),
                "{relation} ends at a package or a project"
            );
        }
    }
}

#[test]
#[ignore = "needs the .git directory, absent in the nix build sandbox"]
fn a_member_manifest_declares_a_dependency_on_the_crate_directory_it_names() {
    let graph = cutaways_own_architecture();
    let declared = Relation {
        from: id("crates/inspection/Cargo.toml"),
        to: id("crates/architecture"),
        kind: RelationKind::DependsOn,
    };

    assert!(
        graph
            .origins(&declared)
            .iter()
            .any(|origin| origin.kind == DependencyKind::Declared),
        "the workspace dependency resolves to the directory of cutaway-architecture"
    );
}

#[test]
#[ignore = "needs the .git directory, absent in the nix build sandbox"]
fn every_cut_through_the_crates_keeps_connections_in_the_picture() {
    let graph = cutaways_own_architecture();
    let board = Switchboard::of(&graph);

    // Every crate stands inside crates/ and the root manifest declares no
    // package, so the first layer alone holds every dependency inside one
    // box; the crates are the shallowest layer the connections run between.
    let mut crates = Cut::whole();
    crates.open.insert(id("crates"));
    let opened = everything_open(&graph);
    let mut without_declarations = opened.clone();
    for kind in [
        ResultKind::Types,
        ResultKind::Functions,
        ResultKind::Modules,
    ] {
        without_declarations.set_kind(&board, kind, Setting::Off);
    }
    for (reading, cut) in [
        ("crates", crates),
        ("opened", opened),
        ("opened without declarations", without_declarations),
    ] {
        let view = boundary_view(&graph, &cut).unwrap();
        assert!(
            !view.provenance.is_empty(),
            "the {reading} picture shows connections"
        );
    }
}
