use std::collections::BTreeSet;

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, Colour, DeclarationKind, DependencyKind, DependencyOrigin,
    ElementId, ElementKind, ElementName, Mark, MarkLabel, PackageName, RelationKind,
};
use cutaway_inspection::ports::progress::Unobserved;
use cutaway_inspection::ports::source_analyzer::{
    DeclarationRef, GapReason, OtherManifests, SourceAnalyzer,
};
use cutaway_inspection::ports::source_tree::{
    DirectoryPath, ProjectName, SourceFile, SourcePath, SourceTree, SourceTreeError,
};
use cutaway_inspection::{DeclaredGap, Inspection, inspect};

use crate::RustSourceAnalyzer;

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
/// on a result naming anything the tree does not hold, and so does every
/// test reading through here.
fn inspection(files: &[(&str, &str)]) -> Inspection {
    inspect(
        &Fixture(sources(files)),
        &[&RustSourceAnalyzer],
        &Unobserved,
    )
    .expect("the sources inspect")
}

fn inspected(files: &[(&str, &str)]) -> ArchitectureGraph {
    inspection(files).graph
}

/// Everywhere the analyzer could not read what the sources hold.
fn gaps(files: &[(&str, &str)]) -> Vec<DeclaredGap> {
    inspection(files).gaps
}

fn file(path: &str) -> SourcePath {
    SourcePath::new(path).unwrap()
}

fn directory(path: &str) -> DirectoryPath {
    DirectoryPath::new(path).unwrap()
}

/// The element of a file.
fn at(path: &str) -> ElementId {
    file(path).element_id()
}

/// The element of a directory.
fn dir(path: &str) -> ElementId {
    directory(path).element_id()
}

fn declared(path: &str, kind: DeclarationKind, name: &str) -> ElementId {
    DeclarationRef {
        file: file(path),
        kind,
        name: ElementName::new(name).unwrap(),
    }
    .element_id()
}

fn function_in(path: &str, name: &str) -> ElementId {
    declared(path, DeclarationKind::Function, name)
}

fn type_in(path: &str, name: &str) -> ElementId {
    declared(path, DeclarationKind::Type, name)
}

fn module_in(path: &str, name: &str) -> ElementId {
    declared(path, DeclarationKind::Module, name)
}

/// Every dependency of the graph, as (from, to).
fn dependencies(graph: &ArchitectureGraph) -> BTreeSet<(ElementId, ElementId)> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .map(|relation| (relation.from.clone(), relation.to.clone()))
        .collect()
}

/// Every dependency the sources witness, as (from, to).
fn witnessed(files: &[(&str, &str)]) -> BTreeSet<(ElementId, ElementId)> {
    dependencies(&inspected(files))
}

/// Every dependency of the graph the Rust analyzer read as `kind`, as
/// (from, to).
fn dependencies_of_kind(
    graph: &ArchitectureGraph,
    kind: DependencyKind,
) -> BTreeSet<(ElementId, ElementId)> {
    let origin = DependencyOrigin {
        analyzer: AnalyzerName::new("Rust").unwrap(),
        kind,
    };
    graph
        .relations()
        .filter(|relation| {
            relation.kind == RelationKind::DependsOn && graph.origins(relation).contains(&origin)
        })
        .map(|relation| (relation.from.clone(), relation.to.clone()))
        .collect()
}

/// Every dependency the manifests declare, as (from, to).
fn declared_dependencies(files: &[(&str, &str)]) -> BTreeSet<(ElementId, ElementId)> {
    dependencies_of_kind(&inspected(files), DependencyKind::Declared)
}

/// Every declared gap as (path, detail), each one a manifest the analyzer
/// could only partly read.
fn unreadable_manifest_parts(files: &[(&str, &str)]) -> Vec<(String, String)> {
    gaps(files)
        .into_iter()
        .map(|gap| match gap.reason {
            GapReason::ManifestPartUnreadable { detail } => (gap.path.as_str().to_owned(), detail),
            other => panic!("{} is a gap in one part of a manifest: {other:?}", gap.path),
        })
        .collect()
}

/// What an element of the graph directly contains.
fn contents(graph: &ArchitectureGraph, holder: &ElementId) -> BTreeSet<ElementId> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::Contains && relation.from == *holder)
        .map(|relation| relation.to.clone())
        .collect()
}

fn marks(graph: &ArchitectureGraph, path: &str) -> Vec<Mark> {
    graph
        .element(&directory(path).element_id())
        .unwrap_or_else(|| panic!("the directory {path:?} stands"))
        .marks()
        .iter()
        .cloned()
        .collect()
}

fn rust_crate(package: &str) -> Mark {
    Mark {
        analyzer: AnalyzerName::new("Rust").unwrap(),
        label: MarkLabel::new("rust crate").unwrap(),
        package: PackageName::new(package).unwrap(),
        colour: Colour {
            red: 222,
            green: 165,
            blue: 132,
        },
    }
}

const MANIFEST_A: (&str, &str) = (
    "crates/a/Cargo.toml",
    "[package]\nname = \"a\"\n\n[dependencies]\nb-lib = { path = \"../b\" }\nserde = \"1\"\n",
);
const MANIFEST_B: (&str, &str) = ("crates/b/Cargo.toml", "[package]\nname = \"b-lib\"\n");

#[test]
fn the_analyzer_is_named_rust() {
    assert_eq!(RustSourceAnalyzer.name().as_str(), "Rust");
}

#[test]
fn every_package_a_manifest_declares_marks_the_directory_of_its_manifest() {
    let graph = inspected(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\"]\n"),
        MANIFEST_A,
        MANIFEST_B,
    ]);

    assert_eq!(marks(&graph, "crates/a"), [rust_crate("a")]);
    assert_eq!(marks(&graph, "crates/b"), [rust_crate("b-lib")]);
    assert_eq!(marks(&graph, "crates"), []);
}

#[test]
fn a_root_manifest_marks_the_root_directory() {
    let graph = inspected(&[("Cargo.toml", "[package]\nname = \"root\"\n"), MANIFEST_A]);

    assert_eq!(marks(&graph, ""), [rust_crate("root")]);
    assert_eq!(
        marks(&graph, "crates/a"),
        [rust_crate("a")],
        "a package nested in another marks its own directory"
    );
}

#[test]
fn a_workspace_manifest_that_names_no_package_marks_nothing() {
    let graph = inspected(&[
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\"]\n"),
        MANIFEST_A,
    ]);

    assert_eq!(marks(&graph, ""), []);
    assert_eq!(marks(&graph, "crates/a"), [rust_crate("a")]);
}

#[test]
fn a_package_and_its_modules_are_no_elements_beside_the_tree() {
    let graph = inspected(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod foo;\n"),
        ("crates/a/src/foo.rs", ""),
    ]);

    let ids: BTreeSet<&str> = graph
        .elements()
        .map(|element| element.id.as_str())
        .collect();
    assert_eq!(
        ids,
        BTreeSet::from([
            ".",
            "crates",
            "crates/a",
            "crates/a/Cargo.toml",
            "crates/a/src",
            "crates/a/src/lib.rs",
            "crates/a/src/foo.rs",
        ])
    );
    assert_eq!(
        graph
            .element(&at("crates/a/Cargo.toml"))
            .map(cutaway_architecture::Element::kind),
        Some(ElementKind::File),
        "the manifest is a file of the directory it marks"
    );
}

#[test]
fn a_renamed_package_changes_no_element_id() {
    let with_name = |name: &str| {
        inspected(&[
            (
                "crates/b/Cargo.toml",
                &format!("[package]\nname = \"{name}\"\n"),
            ),
            ("crates/b/src/lib.rs", "pub struct Session;\n"),
        ])
    };
    let ids = |graph: &ArchitectureGraph| -> BTreeSet<ElementId> {
        graph.elements().map(|element| element.id.clone()).collect()
    };

    let before = with_name("b-lib");
    let after = with_name("b-renamed");

    assert_eq!(ids(&before), ids(&after));
    assert_eq!(marks(&after, "crates/b"), [rust_crate("b-renamed")]);
}

#[test]
fn a_path_dependency_runs_from_the_manifest_file_to_the_packages_directory() {
    let graph = inspected(&[MANIFEST_A, MANIFEST_B]);
    let relations: Vec<_> = graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .collect();

    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([(at("crates/a/Cargo.toml"), dir("crates/b"))]),
        "a dependency no code exercises still stands, and serde lies outside the tree"
    );
    assert_eq!(
        graph.origins(relations[0]),
        &BTreeSet::from([DependencyOrigin {
            analyzer: AnalyzerName::new("Rust").unwrap(),
            kind: DependencyKind::Declared,
        }])
    );
}

#[test]
fn every_dependency_section_counts_alike_the_target_specific_ones_included() {
    let package = |name: &str| {
        (
            format!("crates/{name}/Cargo.toml"),
            format!("[package]\nname = \"{name}\"\n"),
        )
    };
    let owned: Vec<(String, String)> = ["b", "c", "d", "e", "f", "g", "h"]
        .into_iter()
        .map(package)
        .collect();
    let mut files: Vec<(&str, &str)> = owned
        .iter()
        .map(|(path, text)| (path.as_str(), text.as_str()))
        .collect();
    files.push((
        "crates/a/Cargo.toml",
        "[package]\nname = \"a\"\n\n\
         [dependencies]\nb = { path = \"../b\" }\n\n\
         [dev-dependencies]\nc = { path = \"../c\" }\n\n\
         [build-dependencies]\nd = { path = \"../d\" }\n\n\
         [target.'cfg(unix)'.dependencies]\ne = { path = \"../e\" }\n\n\
         [target.'cfg(windows)'.dev-dependencies]\nf = { path = \"../f\" }\n\n\
         [target.x86_64-unknown-linux-gnu.build-dependencies]\ng = { path = \"../g\" }\n",
    ));

    assert_eq!(
        declared_dependencies(&files),
        ["b", "c", "d", "e", "f", "g"]
            .into_iter()
            .map(|name| (at("crates/a/Cargo.toml"), dir(&format!("crates/{name}"))))
            .collect(),
        "h is in the tree but nothing names it"
    );
}

#[test]
fn an_inherited_dependency_follows_the_path_of_the_workspace_roots_entry() {
    let declared = declared_dependencies(&[
        (
            "rust/Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n\n\
             [workspace.dependencies]\nengine = { path = \"crates/engine\" }\n",
        ),
        (
            "rust/crates/cli/Cargo.toml",
            "[package]\nname = \"cli\"\n\n[dependencies]\nengine.workspace = true\n\n\
             [dev-dependencies]\nengine = { workspace = true, features = [\"test\"] }\n",
        ),
        (
            "rust/crates/engine/Cargo.toml",
            "[package]\nname = \"engine\"\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(at("rust/crates/cli/Cargo.toml"), dir("rust/crates/engine"))]),
        "the root's path leads from the root's directory, not from the member's"
    );
}

#[test]
fn a_dependency_without_a_path_draws_nothing_even_when_a_package_of_that_name_is_in_the_tree() {
    let files = [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n\n\
             [workspace.dependencies]\nb-lib = \"1\"\n",
        ),
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n\n\
             [dependencies]\nb-lib = \"1\"\n\n\
             [dev-dependencies]\nb-lib = { version = \"1\" }\n\n\
             [build-dependencies]\nb-lib = { git = \"https://example.invalid/b\" }\n\n\
             [target.'cfg(unix)'.dependencies]\nb-lib.workspace = true\n",
        ),
        MANIFEST_B,
    ];

    assert_eq!(declared_dependencies(&files), BTreeSet::new());
    assert_eq!(gaps(&files), []);
}

#[test]
fn a_path_to_a_directory_holding_no_package_draws_nothing() {
    let files = [
        ("Cargo.toml", "[workspace]\nmembers = [\"crates/a\"]\n"),
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n\n[dependencies]\n\
             helpers = { path = \"../helpers\" }\n\
             tools = { path = \"../..\" }\n\
             missing = { path = \"../missing\" }\n",
        ),
        ("crates/helpers/src/lib.rs", "pub fn help() {}\n"),
    ];

    assert_eq!(declared_dependencies(&files), BTreeSet::new());
    assert_eq!(gaps(&files), []);
}

#[test]
fn a_path_leaving_the_repository_draws_nothing() {
    let files = [
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n\n[dependencies]\n\
             vendored = { path = \"../../../vendor/b\" }\n\
             absolute = { path = \"/opt/vendor/b\" }\n",
        ),
        MANIFEST_B,
    ];

    assert_eq!(declared_dependencies(&files), BTreeSet::new());
    assert_eq!(gaps(&files), []);
}

#[test]
fn a_manifest_naming_its_own_package_draws_nothing() {
    assert_eq!(
        declared_dependencies(&[(
            "crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n\n[dev-dependencies]\na = { path = \".\" }\n",
        )]),
        BTreeSet::new()
    );
}

#[test]
fn a_dependency_on_the_package_at_the_repository_root_ends_at_the_root() {
    let declared = declared_dependencies(&[
        (
            "Cargo.toml",
            "[package]\nname = \"app\"\n\n[workspace]\nmembers = [\"crates/cli\"]\n",
        ),
        (
            "crates/cli/Cargo.toml",
            "[package]\nname = \"cli\"\n\n[dependencies]\napp = { path = \"../..\" }\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(at("crates/cli/Cargo.toml"), dir(""))])
    );
}

#[test]
fn a_package_named_in_several_sections_is_one_dependency() {
    let graph = inspected(&[
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n\n\
             [dependencies]\nb-lib = { path = \"../b\" }\n\n\
             [dev-dependencies]\nb-lib = { path = \"../b\", features = [\"test\"] }\n\n\
             [target.'cfg(unix)'.dependencies]\nunix-b = { path = \"../b\", package = \"b-lib\" }\n",
        ),
        MANIFEST_B,
    ]);

    let relations: Vec<_> = graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .collect();
    assert_eq!(relations.len(), 1);
    assert_eq!(
        (relations[0].from.clone(), relations[0].to.clone()),
        (at("crates/a/Cargo.toml"), dir("crates/b"))
    );
    assert_eq!(graph.origins(relations[0]).len(), 1);
}

#[test]
fn code_importing_a_declared_package_gives_an_import_beside_the_declared_dependency() {
    let graph = inspected(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Thing;\n"),
        ("crates/b/src/lib.rs", "pub struct Thing;\n"),
    ]);

    assert_eq!(
        dependencies_of_kind(&graph, DependencyKind::Declared),
        BTreeSet::from([(at("crates/a/Cargo.toml"), dir("crates/b"))])
    );
    assert_eq!(
        dependencies_of_kind(&graph, DependencyKind::Import),
        BTreeSet::from([(
            at("crates/a/src/lib.rs"),
            type_in("crates/b/src/lib.rs", "Thing")
        )])
    );
}

#[test]
fn a_malformed_dependency_entry_is_a_gap_at_its_manifest_while_the_rest_is_still_read() {
    let files = [
        (
            "Cargo.toml",
            "[workspace]\nmembers = [\"crates/*\"]\n\n\
             [workspace.dependencies]\nshared = 7\n",
        ),
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n\n[dependencies]\n\
             bare = 5\n\
             b-lib = { path = \"../b\" }\n\
             crooked = { path = 7 }\n\
             orphan = { workspace = true }\n\
             shared = { workspace = true }\n\
             undecided = { workspace = false }\n",
        ),
        MANIFEST_B,
    ];
    let graph = inspected(&files);

    assert_eq!(marks(&graph, "crates/a"), [rust_crate("a")]);
    assert_eq!(
        dependencies_of_kind(&graph, DependencyKind::Declared),
        BTreeSet::from([(at("crates/a/Cargo.toml"), dir("crates/b"))])
    );
    let unreadable = unreadable_manifest_parts(&files);
    let at_manifest = |path: &str| -> Vec<&str> {
        unreadable
            .iter()
            .filter(|(at, _)| at == path)
            .map(|(_, detail)| detail.as_str())
            .collect()
    };
    let named = |details: &[&str], entry: &str| {
        details
            .iter()
            .filter(|detail| detail.contains(&format!("dependency {entry} ")))
            .count()
    };
    let member = at_manifest("crates/a/Cargo.toml");
    for entry in ["bare", "crooked", "orphan", "undecided"] {
        assert_eq!(named(&member, entry), 1, "{entry} is one gap: {member:?}");
    }
    assert_eq!(
        member.len(),
        4,
        "an inherited entry the root cannot read is the root's gap: {member:?}"
    );
    let root = at_manifest("Cargo.toml");
    assert_eq!(named(&root, "shared"), 1, "{root:?}");
    assert_eq!(root.len(), 1, "{root:?}");
}

#[test]
fn an_inherited_dependency_with_no_workspace_root_is_a_gap_at_its_manifest() {
    let files = [
        (
            "crates/a/Cargo.toml",
            "[package]\nname = \"a\"\n\n[dependencies]\nb-lib.workspace = true\n",
        ),
        MANIFEST_B,
    ];

    assert_eq!(declared_dependencies(&files), BTreeSet::new());
    let unreadable = unreadable_manifest_parts(&files);
    assert_eq!(unreadable.len(), 1);
    assert_eq!(unreadable[0].0, "crates/a/Cargo.toml");
    assert!(unreadable[0].1.contains("b-lib"), "{unreadable:?}");
}

#[test]
fn a_dependency_code_witnesses_is_an_import_of_the_rust_analyzer() {
    let graph = inspected(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod foo;\nuse foo::Bar;\n"),
        ("crates/a/src/foo.rs", "pub struct Bar;\n"),
    ]);
    let relations: Vec<_> = graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .collect();

    assert_eq!(relations.len(), 1);
    assert_eq!(
        graph.origins(relations[0]),
        &BTreeSet::from([DependencyOrigin {
            analyzer: AnalyzerName::new("Rust").unwrap(),
            kind: DependencyKind::Import,
        }])
    );
}

#[test]
fn a_qualified_path_in_a_function_body_witnesses_the_dependency() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        (
            "crates/a/src/lib.rs",
            "pub fn go() {\n    b_lib::util::init();\n}\n",
        ),
        ("crates/b/src/lib.rs", "pub mod util;\n"),
        ("crates/b/src/util.rs", "pub fn init() {}\n"),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/lib.rs", "go"),
        function_in("crates/b/src/util.rs", "init")
    )));
}

#[test]
fn a_qualified_path_in_a_type_position_witnesses_the_dependency() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        (
            "crates/a/src/lib.rs",
            "pub fn go(thing: b_lib::util::Thing) {\n    let _ = thing;\n}\n",
        ),
        ("crates/b/src/lib.rs", "pub mod util;\n"),
        ("crates/b/src/util.rs", "pub struct Thing;\n"),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/lib.rs", "go"),
        type_in("crates/b/src/util.rs", "Thing")
    )));
}

#[test]
fn a_qualified_path_to_a_child_module_witnesses_the_use_within_the_package() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "mod foo;\npub fn go() {\n    foo::helper();\n}\n",
        ),
        ("crates/a/src/foo.rs", "pub fn helper() {}\n"),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/lib.rs", "go"),
        function_in("crates/a/src/foo.rs", "helper")
    )));
}

#[test]
fn a_qualified_macro_invocation_ends_at_the_crate_root_file_it_names() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        (
            "crates/a/src/lib.rs",
            "pub fn go() {\n    b_lib::mac!();\n}\n",
        ),
        (
            "crates/b/src/lib.rs",
            "#[macro_export]\nmacro_rules! mac {\n    () => {};\n}\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/lib.rs", "go"),
        at("crates/b/src/lib.rs")
    )));
}

#[test]
fn a_file_module_and_the_directory_of_its_name_both_stand_in_the_tree() {
    let graph = inspected(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod physics;\n"),
        ("crates/a/src/physics.rs", "pub mod body;\n"),
        ("crates/a/src/physics/body.rs", "pub struct Body;\n"),
    ]);

    assert_eq!(
        contents(&graph, &dir("crates/a/src")),
        BTreeSet::from([
            at("crates/a/src/lib.rs"),
            at("crates/a/src/physics.rs"),
            dir("crates/a/src/physics"),
        ])
    );
    assert_eq!(
        contents(&graph, &dir("crates/a/src/physics")),
        BTreeSet::from([at("crates/a/src/physics/body.rs")])
    );
    assert_eq!(
        graph
            .element(&dir("crates/a/src/physics"))
            .map(cutaway_architecture::Element::kind),
        Some(ElementKind::Directory)
    );
}

#[test]
fn an_import_of_a_module_beside_its_directory_ends_at_the_file_defining_it() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod physics;\nmod app;\n"),
        ("crates/a/src/physics.rs", "pub mod body;\n"),
        ("crates/a/src/physics/body.rs", "pub struct Body;\n"),
        (
            "crates/a/src/app.rs",
            "use crate::physics;\nuse crate::physics::body::Body;\n",
        ),
    ]);
    assert!(witnessed.contains(&(at("crates/a/src/app.rs"), at("crates/a/src/physics.rs"))));
    assert!(witnessed.contains(&(
        at("crates/a/src/app.rs"),
        type_in("crates/a/src/physics/body.rs", "Body")
    )));
}

#[test]
fn an_import_of_a_module_written_as_mod_rs_ends_at_that_file() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod render;\nmod app;\n"),
        ("crates/a/src/render/mod.rs", "pub mod frame;\n"),
        ("crates/a/src/render/frame.rs", "pub struct Frame;\n"),
        (
            "crates/a/src/app.rs",
            "use crate::render;\nuse crate::render::frame::Frame;\n",
        ),
    ]);
    assert!(witnessed.contains(&(at("crates/a/src/app.rs"), at("crates/a/src/render/mod.rs"))));
    assert!(witnessed.contains(&(
        at("crates/a/src/app.rs"),
        type_in("crates/a/src/render/frame.rs", "Frame")
    )));
}

#[test]
fn the_crate_roots_declarations_stand_in_the_crate_root_file() {
    let graph = inspected(&[MANIFEST_B, ("crates/b/src/lib.rs", "pub struct Session;\n")]);

    assert_eq!(
        contents(&graph, &at("crates/b/src/lib.rs")),
        BTreeSet::from([type_in("crates/b/src/lib.rs", "Session")])
    );
    assert_eq!(
        type_in("crates/b/src/lib.rs", "Session").as_str(),
        "crates/b/src/lib.rs#type:Session"
    );
}

#[test]
fn code_in_the_crate_root_starts_at_the_crate_root_file() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod foo;\nuse crate::foo::Bar;\n"),
        ("crates/a/src/foo.rs", "pub struct Bar;\n"),
    ]);
    assert_eq!(
        witnessed,
        BTreeSet::from([(
            at("crates/a/src/lib.rs"),
            type_in("crates/a/src/foo.rs", "Bar")
        )])
    );
}

#[test]
fn a_main_file_without_a_library_is_the_crate_root() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/main.rs", "mod foo;\nuse crate::foo::Bar;\n"),
        ("crates/a/src/foo.rs", "pub struct Bar;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/main.rs"),
        type_in("crates/a/src/foo.rs", "Bar")
    )));
}

/// A library package at the repository root, and a binary package nested in
/// a subdirectory of it.
const BINARY_BESIDE_A_ROOT_LIBRARY: [(&str, &str); 6] = [
    ("Cargo.toml", "[package]\nname = \"root\"\n"),
    ("src/lib.rs", "pub mod tasks;\n"),
    ("src/tasks.rs", "pub struct Build;\n"),
    ("xtask/Cargo.toml", "[package]\nname = \"xtask\"\n"),
    (
        "xtask/src/main.rs",
        "mod tasks;\nuse crate::tasks::Build;\npub struct Helper;\n",
    ),
    (
        "xtask/src/tasks.rs",
        "use super::Helper;\npub struct Build;\n",
    ),
];

#[test]
fn a_binary_package_beside_a_library_package_around_it_has_its_main_file_as_crate_root() {
    let witnessed = witnessed(&BINARY_BESIDE_A_ROOT_LIBRARY);
    assert!(
        witnessed.contains(&(
            at("xtask/src/main.rs"),
            type_in("xtask/src/tasks.rs", "Build")
        )),
        "crate paths start at the main file: {witnessed:?}"
    );
    assert!(
        witnessed.contains(&(
            at("xtask/src/tasks.rs"),
            type_in("xtask/src/main.rs", "Helper")
        )),
        "super paths climb to the main file: {witnessed:?}"
    );
}

#[test]
fn a_nested_packages_crate_paths_never_reach_the_files_of_the_package_around_it() {
    let witnessed = witnessed(&BINARY_BESIDE_A_ROOT_LIBRARY);
    assert!(
        !witnessed.iter().any(
            |(from, to)| from.as_str().starts_with("xtask/") && to.as_str().starts_with("src/")
        ),
        "{witnessed:?}"
    );
}

#[test]
fn an_import_ending_at_another_crate_root_ends_at_its_root_file() {
    let witnessed = witnessed(&[
        ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Undeclared;\n"),
        ("crates/b/src/lib.rs", ""),
    ]);
    assert!(witnessed.contains(&(at("crates/a/src/lib.rs"), at("crates/b/src/lib.rs"))));
}

#[test]
fn an_import_of_a_crate_with_no_root_file_ends_at_its_directory() {
    let graph = inspected(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Thing;\n"),
    ]);
    assert_eq!(
        dependencies_of_kind(&graph, DependencyKind::Import),
        BTreeSet::from([(at("crates/a/src/lib.rs"), dir("crates/b"))])
    );
}

#[test]
fn use_crate_paths_resolve_onto_the_declared_item() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "mod foo;\nuse crate::foo::bar::Baz;\n",
        ),
        ("crates/a/src/foo.rs", "pub mod bar;\n"),
        ("crates/a/src/foo/bar.rs", "pub struct Baz;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/a/src/foo/bar.rs", "Baz")
    )));
}

#[test]
fn an_import_of_an_undeclared_name_stops_at_the_deepest_file_module() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "mod foo;\nuse crate::foo::bar::Reexported;\n",
        ),
        ("crates/a/src/foo.rs", "pub mod bar;\n"),
        ("crates/a/src/foo/bar.rs", "pub use other::Reexported;\n"),
    ]);
    assert!(witnessed.contains(&(at("crates/a/src/lib.rs"), at("crates/a/src/foo/bar.rs"))));
}

#[test]
fn an_import_through_a_facade_reexport_resolves_onto_the_declared_item() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Element;\n"),
        (
            "crates/b/src/lib.rs",
            "mod element;\npub use element::{Element, ElementId};\n",
        ),
        (
            "crates/b/src/element.rs",
            "pub struct Element;\npub struct ElementId;\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/b/src/element.rs", "Element")
    )));
}

#[test]
fn a_renamed_reexport_resolves_onto_the_item_it_forwards_to() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Widget;\n"),
        (
            "crates/b/src/lib.rs",
            "mod inner;\npub use inner::Thing as Widget;\n",
        ),
        ("crates/b/src/inner.rs", "pub struct Thing;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/b/src/inner.rs", "Thing")
    )));
}

#[test]
fn a_chain_of_reexports_resolves_onto_the_item_at_its_end() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Thing;\n"),
        (
            "crates/b/src/lib.rs",
            "mod middle;\npub use middle::Thing;\n",
        ),
        (
            "crates/b/src/middle.rs",
            "mod deep;\npub use deep::Thing;\n",
        ),
        ("crates/b/src/middle/deep.rs", "pub struct Thing;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/b/src/middle/deep.rs", "Thing")
    )));
}

#[test]
fn reexports_pointing_at_each_other_stop_at_the_module_closing_the_cycle() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::one::Thing;\n"),
        ("crates/b/src/lib.rs", "mod one;\nmod two;\n"),
        ("crates/b/src/one.rs", "pub use crate::two::Thing;\n"),
        ("crates/b/src/two.rs", "pub use crate::one::Thing;\n"),
    ]);
    assert!(witnessed.contains(&(at("crates/a/src/lib.rs"), at("crates/b/src/one.rs"))));
}

#[test]
fn a_wildcard_reexport_forwards_a_name_its_module_does_not_declare() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Thing;\n"),
        ("crates/b/src/lib.rs", "mod inner;\npub use inner::*;\n"),
        ("crates/b/src/inner.rs", "pub struct Thing;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/b/src/inner.rs", "Thing")
    )));
}

#[test]
fn a_private_use_keeps_the_name_out_of_the_modules_surface() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::Thing;\n"),
        ("crates/b/src/lib.rs", "mod inner;\nuse inner::Thing;\n"),
        ("crates/b/src/inner.rs", "pub struct Thing;\n"),
    ]);
    assert!(witnessed.contains(&(at("crates/a/src/lib.rs"), at("crates/b/src/lib.rs"))));
    assert!(!witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/b/src/inner.rs", "Thing")
    )));
}

#[test]
fn a_path_starting_at_an_item_of_the_importing_module_resolves_onto_it() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod foo;\nuse foo::Bar;\n"),
        ("crates/a/src/foo.rs", "pub struct Bar;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/a/src/foo.rs", "Bar")
    )));
}

#[test]
fn an_import_into_an_inline_module_stops_at_that_module() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "mod foo;\nuse crate::foo::inner::Deep;\n",
        ),
        (
            "crates/a/src/foo.rs",
            "pub mod inner { pub struct Deep; }\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        module_in("crates/a/src/foo.rs", "inner")
    )));
}

#[test]
fn use_of_another_workspace_package_resolves_into_its_declarations() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "use b_lib::util::Thing;\n"),
        ("crates/b/src/lib.rs", "pub mod util;\n"),
        ("crates/b/src/util.rs", "pub struct Thing;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/lib.rs"),
        type_in("crates/b/src/util.rs", "Thing")
    )));
}

#[test]
fn super_paths_resolve_within_the_module_tree() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod foo;\n"),
        ("crates/a/src/foo.rs", "pub mod bar;\npub mod baz;\n"),
        ("crates/a/src/foo/bar.rs", "use super::baz::X;\n"),
        ("crates/a/src/foo/baz.rs", "pub struct X;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/foo/bar.rs"),
        type_in("crates/a/src/foo/baz.rs", "X")
    )));
}

#[test]
fn integration_tests_are_their_own_crate_roots_using_the_package_by_name() {
    let files = [
        MANIFEST_B,
        ("crates/b/src/lib.rs", "pub mod util;\n"),
        ("crates/b/src/util.rs", "pub struct Thing;\n"),
        ("crates/b/tests/smoke.rs", "use b_lib::util::Thing;\n"),
    ];
    let graph = inspected(&files);
    assert!(dependencies(&graph).contains(&(
        at("crates/b/tests/smoke.rs"),
        type_in("crates/b/src/util.rs", "Thing")
    )));
    assert!(
        contents(&graph, &dir("crates/b/tests")).contains(&at("crates/b/tests/smoke.rs")),
        "the test file stands where the tree puts it"
    );
}

#[test]
fn a_bare_name_a_use_brought_in_speaks_from_the_declaration_using_it() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "pub mod caller;\npub mod callee;\n"),
        (
            "crates/a/src/caller.rs",
            "use crate::callee::serve;\n\npub fn drive() {\n    serve();\n}\n",
        ),
        ("crates/a/src/callee.rs", "pub fn serve() {}\n"),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/caller.rs", "drive"),
        function_in("crates/a/src/callee.rs", "serve")
    )));
}

#[test]
fn a_qualified_call_through_a_use_bound_name_resolves_onto_the_item() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        (
            "crates/a/src/lib.rs",
            "use b_lib::util;\n\npub fn go() {\n    util::init();\n}\n",
        ),
        ("crates/b/src/lib.rs", "pub mod util;\n"),
        ("crates/b/src/util.rs", "pub fn init() {}\n"),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/lib.rs", "go"),
        function_in("crates/b/src/util.rs", "init")
    )));
}

#[test]
fn the_functions_of_one_file_wire_to_each_other() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "pub fn outer() {\n    inner();\n}\npub fn inner() {}\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/b/src/lib.rs", "outer"),
        function_in("crates/b/src/lib.rs", "inner")
    )));
}

#[test]
fn a_signature_witnesses_the_types_it_speaks() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "pub struct Input;\npub struct Output;\npub fn convert(input: Input) -> Output {\n    let _ = input;\n    Output\n}\n",
        ),
    ]);
    for target in ["Input", "Output"] {
        assert!(
            witnessed.contains(&(
                function_in("crates/b/src/lib.rs", "convert"),
                type_in("crates/b/src/lib.rs", target)
            )),
            "convert speaks {target} in its signature; the view has {witnessed:?}"
        );
    }
}

#[test]
fn a_struct_field_witnesses_the_type_it_holds() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "pub struct Part;\npub struct Holder {\n    part: Part,\n}\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        type_in("crates/b/src/lib.rs", "Holder"),
        type_in("crates/b/src/lib.rs", "Part")
    )));
}

#[test]
fn an_enum_variant_witnesses_the_type_it_carries() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "pub struct Payload;\npub enum Message {\n    Carrying(Payload),\n}\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        type_in("crates/b/src/lib.rs", "Message"),
        type_in("crates/b/src/lib.rs", "Payload")
    )));
}

#[test]
fn a_public_methods_reference_speaks_from_the_method() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "pub mod store;\npub struct Config;\nimpl Config {\n    pub fn load() {\n        crate::store::fetch();\n    }\n}\n",
        ),
        ("crates/a/src/store.rs", "pub fn fetch() {}\n"),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/lib.rs", "Config::load"),
        function_in("crates/a/src/store.rs", "fetch")
    )));
}

#[test]
fn a_trait_impl_couples_the_type_to_the_trait() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "pub trait Draw {}\npub struct Shape;\nimpl Draw for Shape {}\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        type_in("crates/b/src/lib.rs", "Shape"),
        type_in("crates/b/src/lib.rs", "Draw")
    )));
}

#[test]
fn a_private_declarations_references_start_at_its_file() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "pub mod caller;\npub mod callee;\n"),
        (
            "crates/a/src/caller.rs",
            "fn quietly() {\n    crate::callee::serve();\n}\n",
        ),
        ("crates/a/src/callee.rs", "pub fn serve() {}\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/caller.rs"),
        function_in("crates/a/src/callee.rs", "serve")
    )));
}

#[test]
fn a_reference_outside_every_declaration_starts_at_its_file() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "pub mod holder;\npub mod parts;\n"),
        (
            "crates/a/src/holder.rs",
            "use crate::parts::Part;\n\npub static FIXED: Part = Part;\npub fn unrelated() {}\n",
        ),
        ("crates/a/src/parts.rs", "pub struct Part;\n"),
    ]);
    assert!(witnessed.contains(&(
        at("crates/a/src/holder.rs"),
        type_in("crates/a/src/parts.rs", "Part")
    )));
    assert!(
        !witnessed.contains(&(
            function_in("crates/a/src/holder.rs", "unrelated"),
            type_in("crates/a/src/parts.rs", "Part")
        )),
        "a top-level reference belongs to no declaration"
    );
}

#[test]
fn a_declaration_naming_its_own_files_internals_says_nothing() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "pub fn run() {\n    helper();\n}\nfn helper() {}\n",
        ),
    ]);
    assert!(
        witnessed.is_empty(),
        "a private sibling is the file's internals, not a dependency: {witnessed:?}"
    );
}

#[test]
fn std_and_third_party_imports_stay_outside_the_architecture() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "use std::fmt;\nuse serde::Serialize;\n",
        ),
    ]);
    assert!(witnessed.is_empty());
}

#[test]
fn top_level_declarations_stand_in_their_file() {
    let graph = inspected(&[
        MANIFEST_B,
        ("crates/b/src/lib.rs", "mod api;\n"),
        (
            "crates/b/src/api.rs",
            "pub fn connect() {}\npub struct Session;\npub mod inner {}\n",
        ),
    ]);
    assert_eq!(
        contents(&graph, &at("crates/b/src/api.rs")),
        BTreeSet::from([
            function_in("crates/b/src/api.rs", "connect"),
            type_in("crates/b/src/api.rs", "Session"),
            module_in("crates/b/src/api.rs", "inner"),
        ])
    );
    let inner = graph
        .element(&module_in("crates/b/src/api.rs", "inner"))
        .unwrap();
    assert_eq!(inner.kind(), ElementKind::Module);
    assert_eq!(inner.name().as_str(), "inner");
    assert_eq!(inner.analyzer().map(AnalyzerName::as_str), Some("Rust"));
}

#[test]
fn declarations_without_a_visibility_modifier_stay_out_of_the_architecture() {
    let graph = inspected(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "pub fn run() {}\nfn helper() {}\nstruct Secret;\nmod tests {}\n",
        ),
    ]);
    assert_eq!(
        contents(&graph, &at("crates/b/src/lib.rs")),
        BTreeSet::from([function_in("crates/b/src/lib.rs", "run")])
    );
}

#[test]
fn a_declaration_written_once_per_configuration_stands_once() {
    let graph = inspected(&[
        MANIFEST_B,
        (
            "crates/b/src/lib.rs",
            "#[cfg(unix)]\npub fn open() {}\n#[cfg(not(unix))]\npub fn open() {}\n",
        ),
    ]);
    assert_eq!(
        contents(&graph, &at("crates/b/src/lib.rs")),
        BTreeSet::from([function_in("crates/b/src/lib.rs", "open")])
    );
}

#[test]
fn an_import_of_a_private_item_ends_at_the_file_declaring_it() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "mod foo;\nmod bar;\nfn secret() {}\n",
        ),
        (
            "crates/a/src/foo.rs",
            "use super::secret;\nuse crate::bar::hidden;\n",
        ),
        ("crates/a/src/bar.rs", "fn hidden() {}\n"),
    ]);
    assert!(
        witnessed.contains(&(at("crates/a/src/foo.rs"), at("crates/a/src/lib.rs"))),
        "a private item of the crate root ends at the crate root file: {witnessed:?}"
    );
    assert!(
        witnessed.contains(&(at("crates/a/src/foo.rs"), at("crates/a/src/bar.rs"))),
        "a private item of a module ends at the module's file: {witnessed:?}"
    );
}

#[test]
fn a_file_module_declaration_declares_nothing_in_the_declaring_file() {
    let graph = inspected(&[
        MANIFEST_B,
        ("crates/b/src/lib.rs", "pub mod util;\n"),
        ("crates/b/src/util.rs", ""),
    ]);
    assert_eq!(
        contents(&graph, &at("crates/b/src/lib.rs")),
        BTreeSet::new()
    );
}

#[test]
fn a_module_two_files_define_is_a_gap_at_both_and_is_not_followed() {
    let files = [
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "pub struct Thing;\n"),
        ("crates/b/src/lib.rs", "pub mod util;\npub mod other;\n"),
        ("crates/b/src/util.rs", "use a::Thing;\n\npub struct One;\n"),
        ("crates/b/src/util/mod.rs", "pub struct Two;\n"),
        ("crates/b/src/other.rs", "use crate::util::One;\n"),
    ];
    let inspection = inspection(&files);
    let graph = &inspection.graph;
    let witnessed = dependencies(graph);

    assert!(
        contents(graph, &at("crates/b/src/util.rs"))
            .contains(&type_in("crates/b/src/util.rs", "One"))
            && contents(graph, &at("crates/b/src/util/mod.rs"))
                .contains(&type_in("crates/b/src/util/mod.rs", "Two")),
        "the conflict is about the module, not about what the files write"
    );
    assert!(
        witnessed.contains(&(
            at("crates/b/src/util.rs"),
            type_in("crates/a/src/lib.rs", "Thing")
        )),
        "a file of a conflict still witnesses what it writes: {witnessed:?}"
    );
    assert!(
        !witnessed.iter().any(|(_, to)| to.as_str().contains("util")),
        "a path through a module two files define reaches neither file: {witnessed:?}"
    );
    assert!(
        witnessed.contains(&(at("crates/b/src/other.rs"), at("crates/b/src/lib.rs"))),
        "a path into a module nobody defines alone stops at the deepest file module \
         that does exist, as any unresolvable path does: {witnessed:?}"
    );

    let conflicts: Vec<(&str, &GapReason)> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.path.as_str(), &gap.reason))
        .collect();
    assert_eq!(
        conflicts,
        [
            (
                "crates/b/src/util.rs",
                &GapReason::ConflictingDefinitions {
                    other: file("crates/b/src/util/mod.rs")
                }
            ),
            (
                "crates/b/src/util/mod.rs",
                &GapReason::ConflictingDefinitions {
                    other: file("crates/b/src/util.rs")
                }
            ),
        ]
    );
}

#[test]
fn an_import_through_a_shared_package_name_draws_nothing_and_is_a_gap_at_each_manifest() {
    let inspection = inspection(&[
        MANIFEST_A,
        ("crates/x/Cargo.toml", "[package]\nname = \"util\"\n"),
        ("crates/y/Cargo.toml", "[package]\nname = \"util\"\n"),
        (
            "crates/a/src/lib.rs",
            "use util::Thing;\n\npub fn go() {\n    util::other::run();\n}\n",
        ),
        ("crates/x/src/lib.rs", "pub struct Thing;\n"),
        ("crates/y/src/lib.rs", "pub struct Thing;\n"),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    let shared = |name: &str, other: &str| GapReason::SharedPackageName {
        name: PackageName::new(name).unwrap(),
        others: OtherManifests::new([file(other)]).unwrap(),
    };
    let declared: Vec<(&str, &GapReason)> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.path.as_str(), &gap.reason))
        .collect();
    assert_eq!(
        declared,
        [
            (
                "crates/x/Cargo.toml",
                &shared("util", "crates/y/Cargo.toml")
            ),
            (
                "crates/y/Cargo.toml",
                &shared("util", "crates/x/Cargo.toml")
            ),
        ],
        "one gap per manifest, however many imports name the package"
    );
}

#[test]
fn a_shared_package_name_nothing_names_is_no_conflict() {
    let graph_gaps = gaps(&[
        ("crates/x/Cargo.toml", "[package]\nname = \"util\"\n"),
        ("crates/y/Cargo.toml", "[package]\nname = \"util\"\n"),
        ("crates/x/src/lib.rs", "pub struct Thing;\n"),
        ("crates/y/src/lib.rs", "pub struct Thing;\n"),
    ]);
    assert_eq!(graph_gaps, []);
}

#[test]
fn a_package_reaches_its_own_library_by_a_shared_name() {
    let inspection = inspection(&[
        ("crates/x/Cargo.toml", "[package]\nname = \"util\"\n"),
        ("crates/y/Cargo.toml", "[package]\nname = \"util\"\n"),
        ("crates/x/src/lib.rs", "pub struct Thing;\n"),
        ("crates/x/tests/smoke.rs", "use util::Thing;\n"),
    ]);
    assert_eq!(
        dependencies(&inspection.graph),
        BTreeSet::from([(
            at("crates/x/tests/smoke.rs"),
            type_in("crates/x/src/lib.rs", "Thing")
        )])
    );
    assert_eq!(inspection.gaps, []);
}

#[test]
fn paths_inside_the_own_package_are_untouched_by_a_shared_package_name() {
    let inspection = inspection(&[
        ("crates/x/Cargo.toml", "[package]\nname = \"util\"\n"),
        ("crates/y/Cargo.toml", "[package]\nname = \"util\"\n"),
        (
            "crates/x/src/lib.rs",
            "mod parts;\nuse crate::parts::Part;\n",
        ),
        ("crates/x/src/parts.rs", "pub struct Part;\n"),
    ]);
    assert_eq!(
        dependencies(&inspection.graph),
        BTreeSet::from([(
            at("crates/x/src/lib.rs"),
            type_in("crates/x/src/parts.rs", "Part")
        )])
    );
    assert_eq!(inspection.gaps, []);
}

#[test]
fn a_file_with_a_syntax_error_still_yields_the_declarations_that_parsed() {
    let graph = inspected(&[
        MANIFEST_B,
        ("crates/b/src/lib.rs", "pub mod good;\n"),
        (
            "crates/b/src/good.rs",
            "pub struct Kept;\n\npub fn broken( {\n",
        ),
    ]);
    assert!(
        contents(&graph, &at("crates/b/src/good.rs"))
            .contains(&type_in("crates/b/src/good.rs", "Kept"))
    );
}

#[test]
fn a_file_with_a_syntax_error_is_a_gap_at_the_failing_line() {
    let declared = gaps(&[
        MANIFEST_B,
        ("crates/b/src/lib.rs", "pub mod good;\n"),
        (
            "crates/b/src/good.rs",
            "pub struct Kept;\n\npub fn broken( {\n",
        ),
    ]);
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].path.as_str(), "crates/b/src/good.rs");
    assert_eq!(declared[0].analyzer.as_str(), "Rust");
    assert!(
        matches!(declared[0].reason, GapReason::SyntaxErrors { line: 3, .. }),
        "the gap points at the broken construct, not at the file: {:?}",
        declared[0].reason
    );
}

#[test]
fn a_file_of_pure_garbage_stands_as_a_plain_file_and_a_gap() {
    let inspection = inspection(&[
        MANIFEST_B,
        ("crates/b/src/lib.rs", "pub mod junk;\n"),
        ("crates/b/src/junk.rs", "\u{1}\u{2} not rust at all ][\n"),
    ]);
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(inspection.gaps[0].path.as_str(), "crates/b/src/junk.rs");
    assert!(
        contents(&inspection.graph, &dir("crates/b/src")).contains(&at("crates/b/src/junk.rs")),
        "the file the language could not read still stands where the tree puts it"
    );
}

#[test]
fn a_file_that_is_not_utf8_stands_as_a_plain_file_and_a_gap() {
    let mut files = sources(&[MANIFEST_B, ("crates/b/src/lib.rs", "pub mod junk;\n")]);
    files.push(SourceFile {
        path: file("crates/b/src/junk.rs"),
        contents: vec![0xff, 0xfe],
    });
    let inspection = inspect(&Fixture(files), &[&RustSourceAnalyzer], &Unobserved).unwrap();

    assert!(
        inspection
            .graph
            .element(&at("crates/b/src/junk.rs"))
            .is_some()
    );
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(inspection.gaps[0].reason, GapReason::NonUtf8Text);
}

/// What the sources with `crates/b/Cargo.toml` written as `manifest` yield:
/// the marks on `crates/b`, the declared dependencies, and every gap as
/// (path, reason).
fn read_with_manifest_b(manifest: &str) -> (Vec<Mark>, usize, Vec<(String, GapReason)>) {
    let inspection = inspection(&[
        ("crates/a/Cargo.toml", "[package]\nname = \"a\"\n"),
        ("crates/b/Cargo.toml", manifest),
    ]);
    let declared = dependencies_of_kind(&inspection.graph, DependencyKind::Declared).len();
    let gaps = inspection
        .gaps
        .into_iter()
        .map(|gap| (gap.path.as_str().to_owned(), gap.reason))
        .collect();
    (marks(&inspection.graph, "crates/b"), declared, gaps)
}

fn manifest_b_unreadable(detail: &str) -> Vec<(String, GapReason)> {
    vec![(
        "crates/b/Cargo.toml".to_owned(),
        GapReason::ManifestUnreadable {
            detail: detail.to_owned(),
        },
    )]
}

#[test]
fn a_package_entry_that_is_no_table_is_a_gap_and_its_dependencies_go_with_it() {
    let (marks, declared, gaps) =
        read_with_manifest_b("package = \"b\"\n\n[dependencies]\na = { path = \"../a\" }\n");
    assert_eq!(marks, []);
    assert_eq!(declared, 0);
    assert_eq!(gaps, manifest_b_unreadable("[package] is not a table"));
}

#[test]
fn a_package_section_without_a_name_is_a_gap_and_its_dependencies_go_with_it() {
    let (marks, declared, gaps) = read_with_manifest_b(
        "[package]\nversion = \"1.0.0\"\n\n[dependencies]\na = { path = \"../a\" }\n",
    );
    assert_eq!(marks, []);
    assert_eq!(declared, 0);
    assert_eq!(gaps, manifest_b_unreadable("[package] declares no name"));
}

#[test]
fn a_package_name_that_is_no_string_is_a_gap_and_its_dependencies_go_with_it() {
    let (marks, declared, gaps) =
        read_with_manifest_b("[package]\nname = 3\n\n[dependencies]\na = { path = \"../a\" }\n");
    assert_eq!(marks, []);
    assert_eq!(declared, 0);
    assert_eq!(
        gaps,
        manifest_b_unreadable("the name in [package] is not a string")
    );
}

#[test]
fn a_workspace_only_manifest_is_no_gap() {
    let (marks, declared, gaps) = read_with_manifest_b("[workspace]\nmembers = [\"../a\"]\n");
    assert_eq!(marks, []);
    assert_eq!(declared, 0);
    assert_eq!(gaps, []);
}

#[test]
fn a_manifest_naming_its_package_with_nothing_is_a_gap() {
    let inspection = inspection(&[
        MANIFEST_A,
        ("crates/b/Cargo.toml", "[package]\nname = \"\"\n"),
        ("crates/b/src/lib.rs", "pub struct Kept;\n"),
    ]);
    assert_eq!(
        marks(&inspection.graph, "crates/b"),
        [],
        "a package nothing can name is no package"
    );
    assert_eq!(marks(&inspection.graph, "crates/a"), [rust_crate("a")]);
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(inspection.gaps[0].path.as_str(), "crates/b/Cargo.toml");
    assert!(matches!(
        inspection.gaps[0].reason,
        GapReason::ManifestUnreadable { .. }
    ));
    assert!(
        inspection
            .graph
            .element(&at("crates/b/src/lib.rs"))
            .is_some(),
        "the rest of the tree stands whatever one manifest fails to say"
    );
}

#[test]
fn a_broken_manifest_leaves_the_other_packages_standing() {
    let inspection = inspection(&[
        MANIFEST_A,
        ("crates/b/Cargo.toml", "[package\nname = \"b-lib\"\n"),
    ]);
    assert_eq!(marks(&inspection.graph, "crates/a"), [rust_crate("a")]);
    assert_eq!(marks(&inspection.graph, "crates/b"), []);
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(inspection.gaps[0].path.as_str(), "crates/b/Cargo.toml");
    assert!(matches!(
        inspection.gaps[0].reason,
        GapReason::ManifestUnreadable { .. }
    ));
}

#[test]
fn a_reference_inside_a_broken_region_witnesses_nothing() {
    let witnessed = witnessed(&[
        MANIFEST_B,
        ("crates/b/src/lib.rs", "pub mod store;\npub mod app;\n"),
        ("crates/b/src/store.rs", "pub struct Item;\n"),
        // The same name twice: once where the grammar can read it, and once
        // in a declaration cut off mid-way, whose unclosed parenthesis
        // swallows the rest of the file into one broken region.
        (
            "crates/b/src/app.rs",
            "pub struct Sound(pub crate::store::Item);\n\npub struct Broken(crate::store::Item\n",
        ),
    ]);
    assert!(
        witnessed.contains(&(
            type_in("crates/b/src/app.rs", "Sound"),
            type_in("crates/b/src/store.rs", "Item")
        )),
        "the reading itself must still work, or the test below proves nothing: {witnessed:?}"
    );
    assert!(
        !witnessed.contains(&(
            at("crates/b/src/app.rs"),
            type_in("crates/b/src/store.rs", "Item")
        )),
        "what stands inside a region the grammar could not read means nothing: {witnessed:?}"
    );
}

#[test]
fn a_public_method_stands_inside_its_type_under_its_qualified_name() {
    let graph = inspected(&[
        MANIFEST_A,
        (
            "crates/a/src/config.rs",
            "pub struct Config;\n\nimpl Config {\n    pub fn new() -> Self {\n        Config\n    }\n}\n",
        ),
        ("crates/a/src/lib.rs", "pub mod config;\n"),
    ]);
    let method = function_in("crates/a/src/config.rs", "Config::new");
    assert_eq!(
        contents(&graph, &type_in("crates/a/src/config.rs", "Config")),
        BTreeSet::from([method.clone()])
    );
    let element = graph.element(&method).unwrap();
    assert_eq!(element.kind(), ElementKind::Function);
    assert_eq!(element.name().as_str(), "Config::new");
}

#[test]
fn a_path_continuing_past_a_type_lands_on_its_method() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        MANIFEST_B,
        (
            "crates/a/src/lib.rs",
            "use b_lib::config::Config;\n\npub fn go() {\n    let _ = Config::fresh();\n}\n",
        ),
        ("crates/b/src/lib.rs", "pub mod config;\n"),
        (
            "crates/b/src/config.rs",
            "pub struct Config;\n\nimpl Config {\n    pub fn fresh() -> Self {\n        Config\n    }\n}\n",
        ),
    ]);
    assert!(witnessed.contains(&(
        function_in("crates/a/src/lib.rs", "go"),
        function_in("crates/b/src/config.rs", "Config::fresh")
    )));
}

#[test]
fn a_private_methods_writing_stays_the_types_own() {
    let graph = inspected(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "pub mod store;\n\npub struct Config;\n\nimpl Config {\n    fn refresh() {\n        crate::store::read();\n    }\n}\n",
        ),
        ("crates/a/src/store.rs", "pub fn read() {}\n"),
    ]);
    assert!(
        graph
            .element(&function_in("crates/a/src/lib.rs", "Config::refresh"))
            .is_none(),
        "a private method is the type's internals, not an element"
    );
    assert!(dependencies(&graph).contains(&(
        type_in("crates/a/src/lib.rs", "Config"),
        function_in("crates/a/src/store.rs", "read")
    )));
}

#[test]
fn a_trait_impls_methods_stay_the_types_own() {
    let graph = inspected(&[
        MANIFEST_A,
        (
            "crates/a/src/lib.rs",
            "pub mod store;\n\npub trait Show {\n    fn show(&self);\n}\n\npub struct Config;\n\nimpl Show for Config {\n    fn show(&self) {\n        crate::store::read();\n    }\n}\n",
        ),
        ("crates/a/src/store.rs", "pub fn read() {}\n"),
    ]);
    assert!(
        graph
            .element(&function_in("crates/a/src/lib.rs", "Config::show"))
            .is_none(),
        "two traits may hand a type same-named methods, which one name per method cannot tell apart"
    );
    assert!(dependencies(&graph).contains(&(
        type_in("crates/a/src/lib.rs", "Config"),
        function_in("crates/a/src/store.rs", "read")
    )));
}

#[test]
fn a_method_naming_its_own_type_says_nothing() {
    let witnessed = witnessed(&[
        MANIFEST_A,
        (
            "crates/a/src/config.rs",
            "pub struct Config;\n\nimpl Config {\n    pub fn new() -> Config {\n        Config\n    }\n}\n",
        ),
        ("crates/a/src/lib.rs", "pub mod config;\n"),
    ]);
    assert!(
        !witnessed.contains(&(
            function_in("crates/a/src/config.rs", "Config::new"),
            type_in("crates/a/src/config.rs", "Config")
        )),
        "the edge onto the holding type restates containment"
    );
}

#[test]
fn every_file_of_a_rust_project_stands_in_the_picture() {
    let graph = inspected(&[
        MANIFEST_A,
        ("crates/a/src/lib.rs", "mod foo;\n"),
        ("crates/a/src/foo.rs", ""),
        ("crates/a/tests/behaviour.rs", ""),
        ("crates/a/notes.txt", "loose"),
        ("README.md", "about"),
    ]);

    for path in [
        "crates/a/Cargo.toml",
        "crates/a/src/lib.rs",
        "crates/a/src/foo.rs",
        "crates/a/tests/behaviour.rs",
        "crates/a/notes.txt",
        "README.md",
    ] {
        let element = graph
            .element(&at(path))
            .unwrap_or_else(|| panic!("{path} stands in the picture"));
        assert!(
            element.fingerprint().is_some(),
            "{path} must speak through its contents"
        );
    }
}

#[test]
fn the_picture_shows_the_tree_a_listing_would() {
    let graph = inspected(&[
        MANIFEST_A,
        MANIFEST_B,
        ("crates/a/src/lib.rs", "mod foo;\n"),
        ("crates/a/src/foo.rs", ""),
    ]);

    assert_eq!(contents(&graph, &dir("")), BTreeSet::from([dir("crates")]));
    assert_eq!(
        contents(&graph, &dir("crates")),
        BTreeSet::from([dir("crates/a"), dir("crates/b")])
    );
    assert_eq!(
        contents(&graph, &dir("crates/a")),
        BTreeSet::from([at("crates/a/Cargo.toml"), dir("crates/a/src")])
    );
    assert_eq!(
        contents(&graph, &dir("crates/a/src")),
        BTreeSet::from([at("crates/a/src/lib.rs"), at("crates/a/src/foo.rs")])
    );
}
