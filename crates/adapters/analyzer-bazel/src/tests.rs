use std::collections::BTreeSet;

use cutaway_architecture::{
    AnalyzerName, Colour, DeclarationKind, DependencyKind, DependencyOrigin, ElementId,
    ElementKind, ElementName, Mark, MarkLabel, PackageName, RelationKind,
};
use cutaway_inspection::ports::progress::Unobserved;
use cutaway_inspection::ports::source_analyzer::{AnalysisGap, DeclarationRef, GapReason};
use cutaway_inspection::ports::source_tree::{
    DirectoryPath, ProjectName, SourceFile, SourcePath, SourceTree, SourceTreeError,
};
use cutaway_inspection::{Inspection, analyze, inspect};

use crate::BazelSourceAnalyzer;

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
/// on a result naming anything the tree does not hold, so every test going
/// through here also proves the analyzer names only what exists.
fn inspection(files: &[(&str, &str)]) -> Inspection {
    inspect(
        &Fixture(sources(files)),
        &[&BazelSourceAnalyzer],
        &Unobserved,
    )
    .expect("the sources inspect")
}

fn inspection_of(files: Vec<SourceFile>) -> Inspection {
    inspect(&Fixture(files), &[&BazelSourceAnalyzer], &Unobserved).expect("the sources inspect")
}

/// Everywhere the analyzer could not read what the sources hold.
fn gaps(files: &[SourceFile]) -> Vec<AnalysisGap> {
    analyze(&BazelSourceAnalyzer, files)
        .expect("the machine starts threads")
        .gaps
}

fn path(text: &str) -> SourcePath {
    SourcePath::new(text).unwrap()
}

fn file(text: &str) -> ElementId {
    path(text).element_id()
}

fn directory(text: &str) -> ElementId {
    DirectoryPath::new(text).unwrap().element_id()
}

fn declaration(file: &str, kind: DeclarationKind, name: &str) -> ElementId {
    DeclarationRef {
        file: path(file),
        kind,
        name: ElementName::new(name).unwrap(),
    }
    .element_id()
}

fn function_in(file: &str, name: &str) -> ElementId {
    declaration(file, DeclarationKind::Function, name)
}

fn type_in(file: &str, name: &str) -> ElementId {
    declaration(file, DeclarationKind::Type, name)
}

/// What stands in a file, as kinds and names.
fn declarations_in(inspection: &Inspection, file: &ElementId) -> BTreeSet<(ElementKind, String)> {
    inspection
        .graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::Contains && relation.from == *file)
        .map(|relation| {
            let element = inspection
                .graph
                .element(&relation.to)
                .expect("the graph holds both ends");
            (element.kind(), element.name().as_str().to_owned())
        })
        .collect()
}

/// Every dependency of the kind the analyzer drew, as the elements it runs
/// between.
fn drawn(inspection: &Inspection, kind: DependencyKind) -> BTreeSet<(ElementId, ElementId)> {
    let drawn_by_bazel = DependencyOrigin {
        analyzer: AnalyzerName::new("Bazel").unwrap(),
        kind,
    };
    inspection
        .graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .filter(|relation| inspection.graph.origins(relation).contains(&drawn_by_bazel))
        .map(|relation| (relation.from.clone(), relation.to.clone()))
        .collect()
}

/// Every declared dependency the analyzer drew, as the elements it runs
/// between.
fn declared(inspection: &Inspection) -> BTreeSet<(ElementId, ElementId)> {
    drawn(inspection, DependencyKind::Declared)
}

/// The imports drawn from these sources, as the elements they run between.
fn imported_in(files: &[(&str, &str)]) -> BTreeSet<(ElementId, ElementId)> {
    drawn(&inspection(files), DependencyKind::Import)
}

/// The declared dependencies drawn from these sources.
fn declared_in(files: &[(&str, &str)]) -> BTreeSet<(ElementId, ElementId)> {
    declared(&inspection(files))
}

fn nothing() -> BTreeSet<(ElementId, ElementId)> {
    BTreeSet::new()
}

fn marks_of(inspection: &Inspection, directory: &ElementId) -> BTreeSet<Mark> {
    inspection
        .graph
        .element(directory)
        .expect("the tree holds the directory")
        .marks()
        .clone()
}

fn bazel_package(name: &str) -> Mark {
    Mark {
        analyzer: AnalyzerName::new("Bazel").unwrap(),
        label: MarkLabel::new("bazel package").unwrap(),
        package: PackageName::new(name).unwrap(),
        colour: Colour {
            red: 118,
            green: 210,
            blue: 117,
        },
    }
}

fn bazel_module(name: &str) -> Mark {
    Mark {
        label: MarkLabel::new("bazel module").unwrap(),
        ..bazel_package(name)
    }
}

fn manifest_part_unreadable(at: &str, detail: &str) -> AnalysisGap {
    AnalysisGap {
        path: path(at),
        reason: GapReason::ManifestPartUnreadable {
            detail: detail.to_owned(),
        },
    }
}

/// The root of a workspace whose module file names no module, so it carries
/// no mark of its own.
const WORKSPACE_ROOT: (&str, &str) = ("MODULE.bazel", "");

/// A module of the tree, at `libs/engine`, that others depend on.
const ENGINE_MODULE: (&str, &str) = ("libs/engine/MODULE.bazel", "module(name = \"engine\")\n");
const ENGINE_LIB: (&str, &str) = ("libs/engine/lib/BUILD", "cc_library(name = \"lib\")\n");
const LIB: (&str, &str) = ("lib/BUILD", "cc_library(name = \"lib\")\n");

#[test]
fn a_tree_holding_nothing_the_analyzer_reads_yields_nothing() {
    let files = [("README.md", "# fixture\n"), ("docs/notes.txt", "notes\n")];
    let tree_alone =
        inspect(&Fixture(sources(&files)), &[], &Unobserved).expect("the sources inspect");

    let inspection = inspection(&files);

    assert_eq!(inspection.graph, tree_alone.graph);
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

// Workspaces, packages and their marks.

#[test]
fn a_directory_holding_a_build_file_is_a_bazel_package_named_by_its_label() {
    let inspection = inspection(&[WORKSPACE_ROOT, ("tools/lint/BUILD", "")]);

    assert_eq!(
        marks_of(&inspection, &directory("tools/lint")),
        BTreeSet::from([bazel_package("//tools/lint")])
    );
    assert_eq!(marks_of(&inspection, &directory("tools")), BTreeSet::new());
}

#[test]
fn a_directory_holding_a_build_bazel_file_is_a_bazel_package() {
    let inspection = inspection(&[WORKSPACE_ROOT, ("tools/lint/BUILD.bazel", "")]);

    assert_eq!(
        marks_of(&inspection, &directory("tools/lint")),
        BTreeSet::from([bazel_package("//tools/lint")])
    );
}

#[test]
fn the_package_at_the_workspace_root_is_named_by_two_slashes() {
    let inspection = inspection(&[WORKSPACE_ROOT, ("BUILD.bazel", "")]);

    assert_eq!(
        marks_of(&inspection, &directory("")),
        BTreeSet::from([bazel_package("//")])
    );
}

#[test]
fn a_package_of_a_nested_workspace_is_named_inside_that_workspace() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        ("examples/MODULE.bazel", ""),
        ("examples/BUILD", ""),
        ("examples/app/BUILD", ""),
    ]);

    assert_eq!(
        marks_of(&inspection, &directory("examples")),
        BTreeSet::from([bazel_package("//")])
    );
    assert_eq!(
        marks_of(&inspection, &directory("examples/app")),
        BTreeSet::from([bazel_package("//app")])
    );
}

#[test]
fn a_workspace_file_makes_its_directory_a_workspace_root_whatever_it_is_spelled() {
    for marker in ["WORKSPACE", "WORKSPACE.bazel", "MODULE.bazel"] {
        let marker_path = format!("nested/{marker}");
        let inspection = inspection(&[(marker_path.as_str(), ""), ("nested/app/BUILD", "")]);

        assert_eq!(
            marks_of(&inspection, &directory("nested/app")),
            BTreeSet::from([bazel_package("//app")]),
            "{marker} makes nested a workspace root"
        );
    }
}

#[test]
fn without_any_workspace_file_the_repository_root_stands_in_for_the_workspace() {
    let inspection = inspection(&[("services/api/BUILD", "")]);

    assert_eq!(
        marks_of(&inspection, &directory("services/api")),
        BTreeSet::from([bazel_package("//services/api")])
    );
}

#[test]
fn a_repo_file_makes_no_workspace_root_and_is_no_gap_whatever_it_holds() {
    let mut files = sources(&[
        WORKSPACE_ROOT,
        ("broken/REPO.bazel", "repo(default_visibility = [\n"),
        ("broken/app/BUILD", ""),
        ("binary/app/BUILD", ""),
    ]);
    files.push(SourceFile {
        path: path("binary/REPO.bazel"),
        contents: vec![0xff, 0xfe, 0x00],
    });

    let inspection = inspection_of(files.clone());

    for package in ["broken/app", "binary/app"] {
        assert_eq!(
            marks_of(&inspection, &directory(package)),
            BTreeSet::from([bazel_package(&format!("//{package}"))]),
            "{package} lies in the workspace at the repository root"
        );
    }
    assert_eq!(gaps(&files), Vec::new());
}

#[test]
fn a_directory_listed_in_bazelignore_is_read_like_any_other() {
    let files = [
        WORKSPACE_ROOT,
        LIB,
        (".bazelignore", "ignored\n"),
        (
            "ignored/BUILD",
            "cc_binary(name = \"app\", deps = [\"//lib\"])\n",
        ),
    ];

    let inspection = inspection(&files);

    assert_eq!(
        marks_of(&inspection, &directory("ignored")),
        BTreeSet::from([bazel_package("//ignored")])
    );
    assert_eq!(
        declared(&inspection),
        BTreeSet::from([(file("ignored/BUILD"), directory("lib"))])
    );
    assert_eq!(gaps(&sources(&files)), Vec::new());
}

#[test]
fn a_build_file_written_for_an_external_repository_is_no_package() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        ("third_party/zlib.BUILD", "cc_library(deps = [\"//lib\"])\n"),
        LIB,
    ]);

    assert_eq!(
        marks_of(&inspection, &directory("third_party")),
        BTreeSet::new()
    );
    assert_eq!(declared(&inspection), nothing());
}

#[test]
fn the_contents_of_a_workspace_file_are_not_read() {
    let files = vec![
        SourceFile {
            path: path("WORKSPACE"),
            contents: vec![0xff, 0xfe, b'(', b'"', b'/', b'/'],
        },
        SourceFile {
            path: path("WORKSPACE.bazel"),
            contents: b"local_repository(path = \"//lib\"\n".to_vec(),
        },
        SourceFile {
            path: path("lib/BUILD"),
            contents: Vec::new(),
        },
    ];

    let inspection = inspection_of(files.clone());

    assert_eq!(declared(&inspection), nothing());
    assert_eq!(gaps(&files), Vec::new());
}

#[test]
fn a_build_file_declares_nothing() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        (
            "app/BUILD",
            "MESSAGE = \"hello\"\n\ncc_library(name = \"app\")\n",
        ),
    ]);

    let held: Vec<_> = inspection
        .graph
        .relations()
        .filter(|relation| {
            relation.kind == RelationKind::Contains && relation.from == file("app/BUILD")
        })
        .collect();
    assert!(held.is_empty(), "{held:?}");
}

// Where a label ends.

#[test]
fn a_label_naming_a_target_of_another_package_ends_at_that_package_directory() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        (
            "app/BUILD",
            "cc_binary(name = \"app\", deps = [\"//lib:lib\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_naming_a_file_of_another_package_ends_at_that_file() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("lib/lib.h", "int lib(void);\n"),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", hdrs = [\"//lib:lib.h\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), file("lib/lib.h"))])
    );
}

#[test]
fn a_label_naming_a_file_below_its_package_directory_ends_at_that_file() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("lib/include/lib.h", "int lib(void);\n"),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", hdrs = [\"//lib:include/lib.h\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), file("lib/include/lib.h"))])
    );
}

#[test]
fn a_label_naming_a_file_of_a_subpackage_ends_at_the_directory_of_the_package_it_names() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("lib/include/BUILD", ""),
        ("lib/include/lib.h", "int lib(void);\n"),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", hdrs = [\"//lib:include/lib.h\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_naming_a_generated_file_ends_at_the_directory_of_its_package() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        (
            "app/BUILD",
            "cc_binary(name = \"app\", srcs = [\"//lib:generated.h\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_naming_only_a_package_ends_at_that_package_directory() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("lib/core/BUILD", ""),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", deps = [\"//lib/core\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("lib/core"))])
    );
}

#[test]
fn a_label_naming_a_package_at_the_workspace_root_ends_at_the_root() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("BUILD.bazel", ""),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", deps = [\"//:config\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory(""))])
    );
}

#[test]
fn a_label_into_a_directory_without_a_build_file_draws_nothing_and_declares_no_gap() {
    let files = [
        WORKSPACE_ROOT,
        ("lib/lib.h", "int lib(void);\n"),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", deps = [\"//lib:lib.h\", \"//missing:x\"])\n",
        ),
    ];

    assert_eq!(declared_in(&files), nothing());
    assert_eq!(gaps(&sources(&files)), Vec::new());
}

#[test]
fn a_label_into_the_files_own_package_draws_nothing() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("app/main.c", "int main(void) { return 0; }\n"),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", srcs = [\"//app:main.c\"], deps = [\"//app\", \"//app:util\"])\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_label_relative_to_the_files_own_package_draws_nothing() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("app/main.c", "int main(void) { return 0; }\n"),
        ("app/lib/BUILD", "cc_library(name = \"lib\")\n"),
        ("app/lib/lib.h", ""),
        (
            "app/BUILD",
            "cc_binary(\n\
             \x20   name = \"app\",\n\
             \x20   srcs = [\":main.c\", \"main.c\"],\n\
             \x20   deps = [\":lib\", \"lib\", \":lib/lib.h\", \"lib/lib.h\", \"//app/lib\"],\n\
             )\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("app/lib"))]),
        "only the label naming the package below draws"
    );
}

#[test]
fn the_same_package_named_twice_is_one_dependency() {
    let files = [
        WORKSPACE_ROOT,
        LIB,
        (
            "app/BUILD",
            "cc_binary(name = \"app\", deps = [\"//lib\", \"//lib:lib\", \"//lib:other\"])\n\
             cc_test(name = \"test\", deps = [\"//lib\"])\n",
        ),
    ];

    let structure =
        analyze(&BazelSourceAnalyzer, &sources(&files)).expect("the machine starts threads");

    assert_eq!(structure.dependencies.len(), 1, "{structure:?}");
    assert_eq!(
        declared_in(&files),
        BTreeSet::from([(file("app/BUILD"), directory("lib"))])
    );
}

// Workspaces and repositories.

#[test]
fn a_nested_workspace_resolves_its_own_labels() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("examples/MODULE.bazel", ""),
        ("examples/lib/BUILD", ""),
        (
            "examples/app/BUILD",
            "cc_binary(name = \"app\", deps = [\"//lib\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("examples/app/BUILD"), directory("examples/lib"))])
    );
}

#[test]
fn a_label_of_the_outer_workspace_does_not_reach_into_a_nested_workspace() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("examples/MODULE.bazel", ""),
        ("examples/lib/BUILD", ""),
        (
            "app/BUILD",
            "cc_binary(name = \"app\", deps = [\"//examples/lib\"])\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_label_naming_the_main_repository_resolves_in_the_outermost_workspace() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("examples/MODULE.bazel", ""),
        ("examples/lib/BUILD", ""),
        (
            "examples/app/BUILD",
            "cc_binary(name = \"app\", deps = [\"@//lib\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("examples/app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_naming_the_main_repository_by_its_canonical_empty_name_resolves_in_the_outermost_workspace()
 {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("examples/MODULE.bazel", ""),
        ("examples/lib/BUILD", ""),
        (
            "examples/app/BUILD",
            "cc_binary(name = \"app\", deps = [\"@@//lib\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("examples/app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_naming_another_repository_draws_nothing() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        (
            "app/BUILD",
            "cc_binary(name = \"app\", deps = [\"@zlib//lib\", \"@@zlib+//lib\", \"@lib\"])\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

// Which strings are labels.

#[test]
fn a_label_in_any_attribute_of_any_rule_is_a_declared_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("tools/BUILD", ""),
        ("data/BUILD", ""),
        (
            "app/BUILD",
            "my_custom_rule(\n\
             \x20   name = \"app\",\n\
             \x20   compiler = \"//tools:cc\",\n\
             \x20   inputs = {\"//data:table\": \"table\"},\n\
             )\n\
             genrule(name = \"gen\", srcs = [\"//lib\"], outs = [\"x\"], cmd = \"touch $@\")\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([
            (file("app/BUILD"), directory("lib")),
            (file("app/BUILD"), directory("tools")),
            (file("app/BUILD"), directory("data")),
        ])
    );
}

#[test]
fn every_branch_and_every_condition_of_a_select_is_a_declared_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("config/BUILD", ""),
        ("linux/BUILD", ""),
        ("portable/BUILD", ""),
        (
            "app/BUILD",
            "cc_binary(\n\
             \x20   name = \"app\",\n\
             \x20   deps = select({\n\
             \x20       \"//config:linux\": [\"//linux\"],\n\
             \x20       \"//conditions:default\": [\"//portable\"],\n\
             \x20   }),\n\
             )\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([
            (file("app/BUILD"), directory("config")),
            (file("app/BUILD"), directory("linux")),
            (file("app/BUILD"), directory("portable")),
        ])
    );
}

#[test]
fn a_label_passed_to_a_macro_is_a_declared_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("tools/BUILD", ""),
        ("tools/defs.bzl", "def service(name, deps):\n    pass\n"),
        (
            "app/BUILD",
            "load(\"//tools:defs.bzl\", \"service\")\n\n\
             service(name = \"app\", deps = [\"//lib\"] + [\"//lib:extra\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_in_visibility_is_no_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("consumers/BUILD", ""),
        (
            "app/BUILD",
            "cc_library(name = \"app\", visibility = [\"//consumers:__pkg__\"])\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_label_in_default_visibility_is_no_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("consumers/BUILD", ""),
        (
            "app/BUILD",
            "package(default_visibility = [\"//consumers:__subpackages__\"])\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn nothing_inside_a_package_group_is_a_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("consumers/BUILD", ""),
        (
            "app/BUILD",
            "package_group(\n\
             \x20   name = \"friends\",\n\
             \x20   packages = [\"//consumers\"],\n\
             \x20   includes = [\"//consumers:group\"],\n\
             )\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn the_label_a_load_names_is_no_declared_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        ("tools/BUILD", ""),
        ("tools/defs.bzl", "def service(name):\n    pass\n"),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn text_that_is_no_label_draws_nothing() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        (
            "app/BUILD",
            "cc_binary(\n\
             \x20   name = \"app\",\n\
             \x20   deps = [\"//lib/...\", \"//lib:{name}\", \"//lib:%s\", \"//lib: x\"],\n\
             \x20   doc = \"see //lib for details\",\n\
             \x20   cmd = \"$(location //lib)\",\n\
             )\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn only_a_plain_string_literal_is_read_as_a_label() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        (
            "app/BUILD",
            "cc_binary(\n\
             \x20   name = \"app\",\n\
             \x20   deps = [r\"//lib\", b\"//lib\", \"//lib:\" + suffix],\n\
             )\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_label_written_in_any_quoting_is_read() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("tools/BUILD", ""),
        ("data/BUILD", ""),
        (
            "app/BUILD",
            "cc_binary(name = 'app', deps = ['//lib', \"\"\"//tools\"\"\", '''//data'''])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([
            (file("app/BUILD"), directory("lib")),
            (file("app/BUILD"), directory("tools")),
            (file("app/BUILD"), directory("data")),
        ])
    );
}

#[test]
fn a_label_written_in_a_starlark_file_is_no_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        LIB,
        ("tools/BUILD", ""),
        (
            "tools/defs.bzl",
            "def service(name):\n    native.cc_binary(name = name, deps = [\"//lib\"])\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

// Which file is read.

#[test]
fn a_build_bazel_file_is_read_and_a_build_file_beside_it_is_not() {
    let files = vec![
        SourceFile {
            path: path("MODULE.bazel"),
            contents: Vec::new(),
        },
        SourceFile {
            path: path("lib/BUILD"),
            contents: Vec::new(),
        },
        SourceFile {
            path: path("tools/BUILD"),
            contents: Vec::new(),
        },
        SourceFile {
            path: path("app/BUILD.bazel"),
            contents: b"cc_binary(name = \"app\", deps = [\"//lib\"])\n".to_vec(),
        },
        SourceFile {
            path: path("app/BUILD"),
            contents: [b"cc_binary(deps = [\"//tools\"]\n".as_slice(), &[0xff]].concat(),
        },
    ];

    let inspection = inspection_of(files.clone());

    assert_eq!(
        declared(&inspection),
        BTreeSet::from([(file("app/BUILD.bazel"), directory("lib"))])
    );
    assert_eq!(
        marks_of(&inspection, &directory("app")),
        BTreeSet::from([bazel_package("//app")])
    );
    assert_eq!(gaps(&files), Vec::new());
}

// Gaps.

#[test]
fn a_build_file_that_is_not_utf8_is_a_gap_and_its_package_still_stands() {
    let files = vec![
        SourceFile {
            path: path("MODULE.bazel"),
            contents: Vec::new(),
        },
        SourceFile {
            path: path("app/BUILD"),
            contents: vec![b'#', 0xff, b'\n'],
        },
    ];

    let inspection = inspection_of(files.clone());

    assert_eq!(
        gaps(&files),
        vec![AnalysisGap {
            path: path("app/BUILD"),
            reason: GapReason::NonUtf8Text,
        }]
    );
    assert_eq!(
        marks_of(&inspection, &directory("app")),
        BTreeSet::from([bazel_package("//app")])
    );
}

#[test]
fn broken_syntax_in_a_build_file_is_a_gap_and_the_labels_around_it_are_read() {
    let files = [
        WORKSPACE_ROOT,
        LIB,
        ("tools/BUILD", ""),
        (
            "app/BUILD",
            "cc_library(name = \"a\", deps = [\"//lib\"])\n\
             \n\
             cc_library(name = = \"b\")\n\
             \n\
             cc_library(name = \"c\", deps = [\"//tools\"])\n",
        ),
    ];

    let found = gaps(&sources(&files));

    assert!(
        matches!(
            found.as_slice(),
            [AnalysisGap {
                reason: GapReason::SyntaxErrors { line: 3, .. },
                ..
            }]
        ),
        "{found:?}"
    );
    assert_eq!(found[0].path, path("app/BUILD"));
    assert_eq!(
        declared_in(&files),
        BTreeSet::from([
            (file("app/BUILD"), directory("lib")),
            (file("app/BUILD"), directory("tools")),
        ])
    );
}

// Modules.

#[test]
fn a_module_file_naming_a_module_marks_its_directory_as_a_bazel_module() {
    let inspection = inspection(&[
        (
            "MODULE.bazel",
            "module(name = \"app\", version = \"1.0\")\n",
        ),
        ENGINE_MODULE,
    ]);

    assert_eq!(
        marks_of(&inspection, &directory("")),
        BTreeSet::from([bazel_module("app")])
    );
    assert_eq!(
        marks_of(&inspection, &directory("libs/engine")),
        BTreeSet::from([bazel_module("engine")])
    );
}

#[test]
fn a_module_file_naming_no_module_marks_nothing_and_declares_no_gap() {
    let files = [
        (
            "MODULE.bazel",
            "bazel_dep(name = \"rules_cc\", version = \"0.1\")\n",
        ),
        ("nameless/MODULE.bazel", "module(version = \"1.0\")\n"),
        ("empty/MODULE.bazel", "module(name = \"\")\n"),
    ];

    let inspection = inspection(&files);

    for at in ["", "nameless", "empty"] {
        assert_eq!(
            marks_of(&inspection, &directory(at)),
            BTreeSet::new(),
            "{at}"
        );
    }
    assert_eq!(gaps(&sources(&files)), Vec::new());
}

#[test]
fn only_the_first_module_call_of_a_module_file_is_read() {
    let files = [(
        "MODULE.bazel",
        "module(name = \"app\")\n\
         module(name = \"other\", repo_name = 1)\n",
    )];

    let inspection = inspection(&files);

    assert_eq!(
        marks_of(&inspection, &directory("")),
        BTreeSet::from([bazel_module("app")])
    );
    assert_eq!(gaps(&sources(&files)), Vec::new());
}

#[test]
fn a_directory_carries_both_its_module_mark_and_its_package_mark() {
    let inspection = inspection(&[
        ("MODULE.bazel", "module(name = \"app\")\n"),
        ("BUILD.bazel", ""),
    ]);

    assert_eq!(
        marks_of(&inspection, &directory("")),
        BTreeSet::from([bazel_module("app"), bazel_package("//")])
    );
}

// Dependencies between modules.

#[test]
fn a_bazel_dep_a_local_path_override_points_at_a_module_of_the_tree_is_a_declared_dependency() {
    let declared = declared_in(&[
        (
            "MODULE.bazel",
            "module(name = \"app\")\n\
             bazel_dep(name = \"engine\", version = \"1.0\")\n\
             local_path_override(module_name = \"engine\", path = \"libs/engine\")\n",
        ),
        ENGINE_MODULE,
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("MODULE.bazel"), directory("libs/engine"))])
    );
}

#[test]
fn a_local_path_override_is_read_relative_to_its_module_file_and_may_climb() {
    let declared = declared_in(&[
        ("MODULE.bazel", "module(name = \"app\")\n"),
        ENGINE_MODULE,
        (
            "examples/demo/MODULE.bazel",
            "bazel_dep(name = \"engine\")\n\
             local_path_override(module_name = \"engine\", path = \"../../libs/./engine/\")\n\
             bazel_dep(name = \"app\")\n\
             local_path_override(module_name = \"app\", path = \"../..\")\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([
            (file("examples/demo/MODULE.bazel"), directory("libs/engine")),
            (file("examples/demo/MODULE.bazel"), directory("")),
        ])
    );
}

#[test]
fn a_local_path_override_leaving_the_repository_draws_nothing() {
    let declared = declared_in(&[
        (
            "libs/app/MODULE.bazel",
            "bazel_dep(name = \"engine\")\n\
             local_path_override(module_name = \"engine\", path = \"../../../engine\")\n\
             bazel_dep(name = \"tools\")\n\
             local_path_override(module_name = \"tools\", path = \"/libs/engine\")\n",
        ),
        ENGINE_MODULE,
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_local_path_override_to_a_directory_naming_no_module_draws_nothing() {
    let declared = declared_in(&[
        (
            "MODULE.bazel",
            "bazel_dep(name = \"nameless\")\n\
             local_path_override(module_name = \"nameless\", path = \"libs/nameless\")\n\
             bazel_dep(name = \"plain\")\n\
             local_path_override(module_name = \"plain\", path = \"libs/plain\")\n",
        ),
        ("libs/nameless/MODULE.bazel", "module(version = \"1.0\")\n"),
        ("libs/plain/BUILD", ""),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_bazel_dep_without_a_local_path_override_draws_nothing() {
    let declared = declared_in(&[
        (
            "MODULE.bazel",
            "bazel_dep(name = \"engine\", version = \"1.0\")\n\
             local_path_override(module_name = \"other\", path = \"libs/engine\")\n",
        ),
        ENGINE_MODULE,
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn the_override_path_decides_the_end_whatever_the_module_there_is_named() {
    let declared = declared_in(&[
        (
            "MODULE.bazel",
            "bazel_dep(name = \"core\")\n\
             local_path_override(module_name = \"core\", path = \"libs/engine\")\n",
        ),
        ENGINE_MODULE,
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("MODULE.bazel"), directory("libs/engine"))])
    );
}

#[test]
fn a_module_depending_on_itself_draws_nothing() {
    let declared = declared_in(&[(
        "MODULE.bazel",
        "module(name = \"app\")\n\
         bazel_dep(name = \"app\")\n\
         local_path_override(module_name = \"app\", path = \".\")\n",
    )]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_bazel_dep_without_a_repository_is_no_dependency_and_no_gap() {
    let files = [
        (
            "MODULE.bazel",
            "bazel_dep(name = \"engine\", repo_name = None)\n\
             local_path_override(module_name = \"engine\", path = \"libs/engine\")\n",
        ),
        ENGINE_MODULE,
        ENGINE_LIB,
        ("app/BUILD", "cc_binary(deps = [\"@engine//lib\"])\n"),
    ];

    assert_eq!(declared_in(&files), nothing());
    assert_eq!(gaps(&sources(&files)), Vec::new());
}

// Labels naming repositories by name.

/// A workspace at the root depending on the engine module through a local
/// override, under the apparent name the `bazel_dep` gives it.
fn depending_on_engine(bazel_dep: &str) -> String {
    format!(
        "module(name = \"app\")\n\
         {bazel_dep}\n\
         local_path_override(module_name = \"engine\", path = \"libs/engine\")\n"
    )
}

#[test]
fn a_label_naming_a_local_dependency_resolves_in_the_directory_its_override_points_at() {
    let module = depending_on_engine("bazel_dep(name = \"engine\")");
    let declared = declared_in(&[
        ("MODULE.bazel", &module),
        ENGINE_MODULE,
        ENGINE_LIB,
        ("libs/engine/lib/lib.h", "int lib(void);\n"),
        (
            "app/BUILD",
            "cc_binary(deps = [\"@engine//lib\"], hdrs = [\"@engine//lib:lib.h\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([
            (file("MODULE.bazel"), directory("libs/engine")),
            (file("app/BUILD"), directory("libs/engine/lib")),
            (file("app/BUILD"), file("libs/engine/lib/lib.h")),
        ])
    );
}

#[test]
fn a_label_names_a_local_dependency_by_its_repo_name_where_one_is_given() {
    let module = depending_on_engine("bazel_dep(name = \"engine\", repo_name = \"motor\")");
    let declared = declared_in(&[
        ("MODULE.bazel", &module),
        ENGINE_MODULE,
        ENGINE_LIB,
        ("app/BUILD", "cc_binary(deps = [\"@motor//lib\"])\n"),
        ("tools/BUILD", "cc_binary(deps = [\"@engine//lib\"])\n"),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([
            (file("MODULE.bazel"), directory("libs/engine")),
            (file("app/BUILD"), directory("libs/engine/lib")),
        ])
    );
}

#[test]
fn a_label_into_a_local_dependency_needs_no_module_name_there() {
    let module = depending_on_engine("bazel_dep(name = \"engine\")");
    let declared = declared_in(&[
        ("MODULE.bazel", &module),
        ("libs/engine/MODULE.bazel", ""),
        ENGINE_LIB,
        ("app/BUILD", "cc_binary(deps = [\"@engine//lib\"])\n"),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("libs/engine/lib"))])
    );
}

#[test]
fn a_label_into_a_local_dependency_finds_only_the_packages_of_that_workspace() {
    let module = depending_on_engine("bazel_dep(name = \"engine\")");
    let declared = declared_in(&[
        ("MODULE.bazel", &module),
        ENGINE_MODULE,
        ("libs/engine/vendor/MODULE.bazel", ""),
        ("libs/engine/vendor/zlib/BUILD", ""),
        (
            "app/BUILD",
            "cc_binary(deps = [\"@engine//vendor/zlib\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("MODULE.bazel"), directory("libs/engine"))])
    );
}

#[test]
fn a_label_naming_a_bazel_dep_without_a_local_path_override_draws_nothing() {
    let declared = declared_in(&[
        ("MODULE.bazel", "bazel_dep(name = \"engine\")\n"),
        ENGINE_MODULE,
        ENGINE_LIB,
        ("app/BUILD", "cc_binary(deps = [\"@engine//lib\"])\n"),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_label_naming_the_files_own_module_resolves_in_its_own_workspace() {
    let declared = declared_in(&[
        ("MODULE.bazel", "module(name = \"app\")\n"),
        LIB,
        ("app/BUILD", "cc_binary(deps = [\"@app//lib\"])\n"),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_names_the_own_module_by_its_repo_name_where_one_is_given() {
    let declared = declared_in(&[
        (
            "MODULE.bazel",
            "module(name = \"app\", repo_name = \"main_app\")\n",
        ),
        LIB,
        ("tools/BUILD", ""),
        (
            "app/BUILD",
            "cc_binary(deps = [\"@main_app//lib\", \"@app//tools\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("app/BUILD"), directory("lib"))])
    );
}

#[test]
fn a_label_naming_a_repository_by_its_canonical_name_draws_nothing() {
    let module = depending_on_engine("bazel_dep(name = \"engine\")");
    let declared = declared_in(&[
        ("MODULE.bazel", &module),
        ENGINE_MODULE,
        ENGINE_LIB,
        LIB,
        (
            "app/BUILD",
            "cc_binary(deps = [\"@@engine//lib\", \"@@engine+//lib\", \"@@app//lib\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([(file("MODULE.bazel"), directory("libs/engine"))])
    );
}

#[test]
fn a_nested_workspace_resolves_named_repositories_through_its_own_module_file() {
    let outer = depending_on_engine("bazel_dep(name = \"engine\")");
    let declared = declared_in(&[
        ("MODULE.bazel", &outer),
        ENGINE_MODULE,
        ENGINE_LIB,
        ("libs/other/MODULE.bazel", ""),
        ("libs/other/lib/BUILD", ""),
        (
            "examples/MODULE.bazel",
            "bazel_dep(name = \"engine\")\n\
             local_path_override(module_name = \"engine\", path = \"../libs/other\")\n",
        ),
        (
            "examples/app/BUILD",
            "cc_binary(deps = [\"@engine//lib\", \"@app//lib\"])\n",
        ),
    ]);

    assert_eq!(
        declared,
        BTreeSet::from([
            (file("MODULE.bazel"), directory("libs/engine")),
            (file("examples/app/BUILD"), directory("libs/other/lib")),
        ])
    );
}

// What a module file says beyond modules and local overrides.

#[test]
fn a_module_file_is_read_only_for_its_module_its_bazel_deps_and_their_local_overrides() {
    let files = [
        (
            "MODULE.bazel",
            "module(name = \"app\")\n\
             include(\"//:deps.MODULE.bazel\")\n\
             bazel_dep(name = \"engine\")\n\
             archive_override(module_name = \"engine\", urls = [\"//libs/engine\"])\n\
             bazel_dep(name = \"tools\")\n\
             git_override(module_name = \"tools\", remote = \"//libs/tools\")\n\
             ext = use_extension(\"//libs/engine:ext.bzl\", \"ext\")\n\
             use_repo(ext, \"//libs/engine\", other = NAME)\n\
             register_toolchains(\"//libs/engine:all\")\n",
        ),
        (
            "deps.MODULE.bazel",
            "bazel_dep(name = \"engine\")\n\
             local_path_override(module_name = \"engine\", path = \"libs/engine\")\n",
        ),
        ENGINE_MODULE,
        ("libs/engine/BUILD", ""),
        ("libs/tools/MODULE.bazel", "module(name = \"tools\")\n"),
    ];

    assert_eq!(declared_in(&files), nothing());
    assert_eq!(gaps(&sources(&files)), Vec::new());
}

// Gaps in module files.

#[test]
fn a_module_file_argument_not_written_as_a_plain_string_is_a_gap_and_the_rest_is_read() {
    let files = [
        (
            "MODULE.bazel",
            "module(name = NAME)\n\
             bazel_dep(name = \"engine\", repo_name = \"en\" + \"gine\")\n\
             local_path_override(module_name = \"engine\", path = \"libs/engine\")\n\
             bazel_dep(name = ENGINE)\n\
             bazel_dep(name = \"tools\")\n\
             local_path_override(module_name = \"tools\", path = PATH)\n\
             local_path_override(module_name = r\"x\", path = \"libs/x\")\n",
        ),
        ENGINE_MODULE,
        ENGINE_LIB,
        ("libs/tools/MODULE.bazel", "module(name = \"tools\")\n"),
        ("app/BUILD", "cc_binary(deps = [\"@engine//lib\"])\n"),
    ];

    let inspection = inspection(&files);

    assert_eq!(
        gaps(&sources(&files)),
        vec![
            manifest_part_unreadable("MODULE.bazel", "the name of module() is not a plain string"),
            manifest_part_unreadable(
                "MODULE.bazel",
                "the repo_name of bazel_dep(name = \"engine\") is not a plain string"
            ),
            manifest_part_unreadable(
                "MODULE.bazel",
                "the name of a bazel_dep() is not a plain string"
            ),
            manifest_part_unreadable(
                "MODULE.bazel",
                "the path of local_path_override(module_name = \"tools\") is not a plain string"
            ),
            manifest_part_unreadable(
                "MODULE.bazel",
                "the module_name of a local_path_override() is not a plain string"
            ),
        ]
    );
    assert_eq!(marks_of(&inspection, &directory("")), BTreeSet::new());
    assert_eq!(
        declared(&inspection),
        BTreeSet::from([(file("MODULE.bazel"), directory("libs/engine"))])
    );
}

#[test]
fn a_module_file_that_is_not_utf8_is_a_gap_and_its_directory_is_still_a_workspace_root() {
    let files = vec![
        SourceFile {
            path: path("nested/MODULE.bazel"),
            contents: [b"module(name = \"nested\")\n".as_slice(), &[0xff]].concat(),
        },
        SourceFile {
            path: path("nested/app/BUILD"),
            contents: Vec::new(),
        },
    ];

    let inspection = inspection_of(files.clone());

    assert_eq!(
        gaps(&files),
        vec![AnalysisGap {
            path: path("nested/MODULE.bazel"),
            reason: GapReason::NonUtf8Text,
        }]
    );
    assert_eq!(marks_of(&inspection, &directory("nested")), BTreeSet::new());
    assert_eq!(
        marks_of(&inspection, &directory("nested/app")),
        BTreeSet::from([bazel_package("//app")])
    );
}

#[test]
fn broken_syntax_in_a_module_file_is_a_gap_and_the_calls_around_it_are_read() {
    let files = [
        (
            "MODULE.bazel",
            "module(name = \"app\")\n\
             \n\
             bazel_dep(name = = \"tools\")\n\
             local_path_override(module_name = \"tools\", path = \"libs/tools\")\n\
             \n\
             bazel_dep(name = \"engine\")\n\
             local_path_override(module_name = \"engine\", path = \"libs/engine\")\n",
        ),
        ENGINE_MODULE,
        ("libs/tools/MODULE.bazel", "module(name = \"tools\")\n"),
    ];

    let inspection = inspection(&files);
    let found = gaps(&sources(&files));

    assert!(
        matches!(
            found.as_slice(),
            [AnalysisGap {
                reason: GapReason::SyntaxErrors { line: 3, .. },
                ..
            }]
        ),
        "{found:?}"
    );
    assert_eq!(found[0].path, path("MODULE.bazel"));
    assert_eq!(
        marks_of(&inspection, &directory("")),
        BTreeSet::from([bazel_module("app")])
    );
    assert_eq!(
        declared(&inspection),
        BTreeSet::from([(file("MODULE.bazel"), directory("libs/engine"))])
    );
}

// What a .bzl file declares.

const TOOLS: (&str, &str) = ("tools/BUILD", "");
const SERVICE: (&str, &str) = (
    "tools/defs.bzl",
    "def service(name):\n    pass\n\nServiceInfo = provider()\n",
);

fn shown(kind: ElementKind, name: &str) -> (ElementKind, String) {
    (kind, name.to_owned())
}

#[test]
fn a_top_level_def_of_a_bzl_file_is_a_function() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        ("tools/defs.bzl", "def service(name):\n    pass\n"),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Function, "service")])
    );
}

#[test]
fn a_name_bound_to_a_rule_a_macro_an_aspect_a_repository_rule_or_a_module_extension_is_a_function()
{
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "my_rule = rule(implementation = _impl)\n\
             my_macro = macro(implementation = _impl)\n\
             my_aspect = aspect(implementation = _impl)\n\
             my_repository = repository_rule(implementation = _impl)\n\
             my_extension = module_extension(implementation = _impl)\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([
            shown(ElementKind::Function, "my_rule"),
            shown(ElementKind::Function, "my_macro"),
            shown(ElementKind::Function, "my_aspect"),
            shown(ElementKind::Function, "my_repository"),
            shown(ElementKind::Function, "my_extension"),
        ])
    );
}

#[test]
fn a_name_bound_to_a_provider_is_a_type() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "ServiceInfo = provider(fields = [\"port\"])\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Type, "ServiceInfo")])
    );
}

#[test]
fn a_provider_unpacked_with_its_constructor_is_a_type_under_the_first_name() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "ServiceInfo, _new_service_info = provider(init = _init)\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Type, "ServiceInfo")])
    );
}

#[test]
fn other_top_level_values_of_a_bzl_file_are_not_shown() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "VERSION = \"1.0\"\n\
             SETTINGS = struct(debug = True)\n\
             genrule = native.genrule\n\
             wrapped = _wrap(rule(implementation = _impl))\n\
             first, second = 1, 2\n\
             run = service\n\
             \n\
             def service(name):\n\
             \x20   def inner():\n\
             \x20       pass\n\
             \x20   local_rule = rule(implementation = inner)\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Function, "service")])
    );
}

#[test]
fn a_name_starting_with_an_underscore_is_not_shown() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def _impl(ctx):\n    pass\n\n\
             _my_rule = rule(implementation = _impl)\n\
             _ServiceInfo = provider()\n\
             my_rule = rule(implementation = _impl)\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Function, "my_rule")])
    );
}

#[test]
fn a_name_bound_twice_in_a_bzl_file_is_declared_once_by_its_first_binding() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def service(name):\n    pass\n\n\
             service = rule(implementation = _impl)\n\
             ServiceInfo = provider()\n\
             \n\
             def ServiceInfo():\n    pass\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([
            shown(ElementKind::Function, "service"),
            shown(ElementKind::Type, "ServiceInfo"),
        ])
    );
}

#[test]
fn a_build_file_declares_nothing_that_a_bzl_file_would_declare() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        (
            "app/BUILD",
            "def helper():\n    pass\n\n\
             my_rule = rule(implementation = helper)\n\
             ServiceInfo = provider()\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("app/BUILD")),
        BTreeSet::new()
    );
}

#[test]
fn a_bzl_file_that_is_not_utf8_is_a_gap_and_declares_nothing() {
    let mut files = sources(&[WORKSPACE_ROOT, TOOLS, ("tools/defs.bzl", "")]);
    files[2].contents = b"def service():\n    pass\n#\xff\n".to_vec();

    let inspection = inspection_of(files.clone());

    assert_eq!(
        gaps(&files),
        vec![AnalysisGap {
            path: path("tools/defs.bzl"),
            reason: GapReason::NonUtf8Text,
        }]
    );
    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::new()
    );
}

#[test]
fn broken_syntax_in_a_bzl_file_is_a_gap_and_the_declarations_around_it_are_read() {
    let files = [
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def first():\n    pass\n\nbroken = = 1\n\ndef last():\n    pass\n",
        ),
    ];

    let found = gaps(&sources(&files));

    assert!(
        matches!(
            found.as_slice(),
            [AnalysisGap {
                reason: GapReason::SyntaxErrors { line: 4, .. },
                ..
            }]
        ),
        "{found:?}"
    );
    assert_eq!(found[0].path, path("tools/defs.bzl"));
    assert_eq!(
        declarations_in(&inspection(&files), &file("tools/defs.bzl")),
        BTreeSet::from([
            shown(ElementKind::Function, "first"),
            shown(ElementKind::Function, "last"),
        ])
    );
}

// load().

#[test]
fn a_load_is_an_import_from_the_loading_file_to_the_declaration_of_each_name_it_loads() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        (
            "app/macros.bzl",
            "load(\"//tools:defs.bzl\", \"service\", \"ServiceInfo\")\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (
                file("app/macros.bzl"),
                function_in("tools/defs.bzl", "service")
            ),
            (
                file("app/macros.bzl"),
                type_in("tools/defs.bzl", "ServiceInfo")
            ),
        ])
    );
}

#[test]
fn a_load_in_a_build_file_is_an_import_from_the_build_file() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(file("app/BUILD"), function_in("tools/defs.bzl", "service"))])
    );
}

#[test]
fn the_label_a_load_in_a_bzl_file_names_is_no_declared_dependency() {
    let declared = declared_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        ("app/BUILD", ""),
        (
            "app/macros.bzl",
            "load(\"//tools:defs.bzl\", \"service\")\n",
        ),
    ]);

    assert_eq!(declared, nothing());
}

#[test]
fn a_load_of_a_name_the_file_does_not_declare_ends_at_the_file() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        ("tools/defs.bzl", "VERSION = \"1.0\"\n"),
        (
            "app/BUILD",
            "load(\"//tools:defs.bzl\", \"VERSION\", \"missing\")\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(file("app/BUILD"), file("tools/defs.bzl"))])
    );
}

#[test]
fn a_load_of_a_name_starting_with_an_underscore_ends_at_the_file() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        ("tools/defs.bzl", "def _helper():\n    pass\n"),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"_helper\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(file("app/BUILD"), file("tools/defs.bzl"))])
    );
}

#[test]
fn a_load_naming_a_declaration_and_a_name_reaching_none_ends_at_the_declaration_and_at_the_file() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        (
            "app/BUILD",
            "load(\"//tools:defs.bzl\", \"service\", \"missing\")\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (file("app/BUILD"), function_in("tools/defs.bzl", "service")),
            (file("app/BUILD"), file("tools/defs.bzl")),
        ])
    );
}

#[test]
fn a_name_loaded_under_a_local_name_ends_at_the_declaration_of_the_name_it_loads() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def service(name):\n    pass\n\ndef run(name):\n    pass\n",
        ),
        (
            "app/BUILD",
            "load(\"//tools:defs.bzl\", run = \"service\")\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(file("app/BUILD"), function_in("tools/defs.bzl", "service"))])
    );
}

#[test]
fn a_relative_load_reads_against_the_package_of_the_loading_file_not_its_directory() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        ("pkg/BUILD", ""),
        ("pkg/defs.bzl", "def service():\n    pass\n"),
        ("pkg/sub/defs.bzl", "def service():\n    pass\n"),
        ("pkg/sub/macros.bzl", "load(\":defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(
            file("pkg/sub/macros.bzl"),
            function_in("pkg/defs.bzl", "service")
        )])
    );
}

#[test]
fn a_relative_load_in_a_file_without_a_package_draws_nothing() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        ("tools/defs.bzl", "def service():\n    pass\n"),
        ("tools/macros.bzl", "load(\":defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(imported, nothing());
}

#[test]
fn a_load_through_a_local_override_ends_in_the_module_it_points_at() {
    let module = depending_on_engine("bazel_dep(name = \"engine\")");
    let imported = imported_in(&[
        ("MODULE.bazel", &module),
        ENGINE_MODULE,
        ENGINE_LIB,
        ("libs/engine/lib/defs.bzl", "def engine_rule():\n    pass\n"),
        (
            "app/BUILD",
            "load(\"@engine//lib:defs.bzl\", \"engine_rule\")\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(
            file("app/BUILD"),
            function_in("libs/engine/lib/defs.bzl", "engine_rule")
        )])
    );
}

#[test]
fn a_load_whose_label_names_no_file_of_the_tree_draws_nothing() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        ("nowhere/defs.bzl", "def service():\n    pass\n"),
        (
            "app/BUILD",
            "load(\"//tools:missing.bzl\", \"service\")\n\
             load(\"//nowhere:defs.bzl\", \"service\")\n\
             load(\"//tools\", \"service\")\n\
             load(\"@rules_cc//cc:defs.bzl\", \"cc_library\")\n",
        ),
    ]);

    assert_eq!(imported, nothing());
}

#[test]
fn a_load_of_a_file_that_is_no_bzl_file_draws_nothing() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        ("tools/defs.py", "def service():\n    pass\n"),
        ("app/BUILD", "load(\"//tools:defs.py\", \"service\")\n"),
    ]);

    assert_eq!(imported, nothing());
}

#[test]
fn a_load_of_a_bzl_file_of_the_same_package_ends_in_that_file() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        ("tools/more.bzl", ""),
        (
            "tools/BUILD.bazel",
            "load(\":defs.bzl\", \"service\")\n\
             load(\"//tools:more.bzl\", \"missing\")\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (
                file("tools/BUILD.bazel"),
                function_in("tools/defs.bzl", "service")
            ),
            (file("tools/BUILD.bazel"), file("tools/more.bzl")),
        ])
    );
}

#[test]
fn a_load_whose_label_is_no_plain_string_draws_nothing_and_declares_no_gap() {
    let files = [
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        (
            "app/BUILD",
            "load(r\"//tools:defs.bzl\", \"service\")\n\
             load(\"//tools:\" + \"defs.bzl\", \"service\")\n",
        ),
    ];

    assert_eq!(imported_in(&files), nothing());
    assert_eq!(gaps(&sources(&files)), Vec::new());
}

#[test]
fn a_load_of_the_loading_file_itself_draws_nothing() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "load(\":defs.bzl\", \"service\", \"missing\")\n\n\
             def service():\n    pass\n",
        ),
    ]);

    assert_eq!(imported, nothing());
}

#[test]
fn the_same_load_read_twice_is_one_dependency() {
    let structure = analyze(
        &BazelSourceAnalyzer,
        &sources(&[
            WORKSPACE_ROOT,
            TOOLS,
            SERVICE,
            (
                "app/BUILD",
                "load(\"//tools:defs.bzl\", \"service\", \"service\")\n\
             load(\"//tools:defs.bzl\", run = \"service\")\n",
            ),
        ]),
    )
    .expect("the machine starts threads");

    assert_eq!(structure.dependencies.len(), 1, "{structure:?}");
}

// Passing a name on.

#[test]
fn a_name_passed_on_to_a_declaration_of_the_same_file_ends_at_that_declaration() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def service():\n    pass\n\nrun = service\n",
        ),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"run\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(file("app/BUILD"), function_in("tools/defs.bzl", "service"))])
    );
}

#[test]
fn a_public_name_passing_on_a_private_def_is_a_function_under_the_public_name() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def _service():\n    pass\n\nservice = _service\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Function, "service")])
    );
}

#[test]
fn a_public_name_passing_on_a_private_provider_is_a_type_under_the_public_name() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "_ServiceInfo = provider()\nServiceInfo = _ServiceInfo\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Type, "ServiceInfo")])
    );
}

#[test]
fn a_load_of_a_public_name_passing_on_a_private_declaration_ends_at_the_declaration_under_that_name()
 {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def _service():\n    pass\n\nservice = _service\n",
        ),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(file("app/BUILD"), function_in("tools/defs.bzl", "service"))])
    );
}

#[test]
fn a_public_name_passing_on_a_private_declaration_through_private_names_declares_it() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "service = _middle\n_middle = _service\n\ndef _service():\n    pass\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Function, "service")])
    );
}

#[test]
fn every_public_name_passing_on_one_private_declaration_is_a_declaration_a_load_ends_at() {
    let files = [
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def _service():\n    pass\n\nservice = _service\nrun = _service\n",
        ),
        (
            "app/BUILD",
            "load(\"//tools:defs.bzl\", \"service\", \"run\")\n",
        ),
    ];

    assert_eq!(
        declarations_in(&inspection(&files), &file("tools/defs.bzl")),
        BTreeSet::from([
            shown(ElementKind::Function, "service"),
            shown(ElementKind::Function, "run"),
        ])
    );
    assert_eq!(
        imported_in(&files),
        BTreeSet::from([
            (file("app/BUILD"), function_in("tools/defs.bzl", "service")),
            (file("app/BUILD"), function_in("tools/defs.bzl", "run")),
        ])
    );
}

#[test]
fn a_public_name_passing_on_a_public_declaration_declares_nothing_of_its_own() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def service():\n    pass\n\nrun = service\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Function, "service")])
    );
}

#[test]
fn a_public_name_passing_on_a_public_name_that_declares_a_private_declaration_ends_at_that_name() {
    let files = [
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def _service():\n    pass\n\nservice = _service\nrun = service\n",
        ),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"run\")\n"),
    ];

    assert_eq!(
        declarations_in(&inspection(&files), &file("tools/defs.bzl")),
        BTreeSet::from([shown(ElementKind::Function, "service")])
    );
    assert_eq!(
        imported_in(&files),
        BTreeSet::from([(file("app/BUILD"), function_in("tools/defs.bzl", "service"))])
    );
}

#[test]
fn a_public_name_passing_on_a_private_value_declares_nothing_and_a_load_of_it_ends_at_the_file() {
    let files = [
        WORKSPACE_ROOT,
        TOOLS,
        ("tools/defs.bzl", "_VERSION = \"1.0\"\nVERSION = _VERSION\n"),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"VERSION\")\n"),
    ];

    assert_eq!(
        declarations_in(&inspection(&files), &file("tools/defs.bzl")),
        BTreeSet::new()
    );
    assert_eq!(
        imported_in(&files),
        BTreeSet::from([(file("app/BUILD"), file("tools/defs.bzl"))])
    );
}

#[test]
fn names_passing_each_other_on_in_a_ring_within_a_file_declare_nothing_and_end_at_the_file() {
    let files = [
        WORKSPACE_ROOT,
        TOOLS,
        ("tools/defs.bzl", "service = _run\n_run = service\n"),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"service\")\n"),
    ];

    assert_eq!(
        declarations_in(&inspection(&files), &file("tools/defs.bzl")),
        BTreeSet::new()
    );
    assert_eq!(
        imported_in(&files),
        BTreeSet::from([(file("app/BUILD"), file("tools/defs.bzl"))])
    );
}

#[test]
fn a_public_name_passing_on_a_loaded_name_declares_nothing() {
    let inspection = inspection(&[
        WORKSPACE_ROOT,
        TOOLS,
        LIB,
        ("lib/impl.bzl", "def service():\n    pass\n"),
        (
            "tools/defs.bzl",
            "load(\"//lib:impl.bzl\", _service = \"service\")\n\nservice = _service\n",
        ),
    ]);

    assert_eq!(
        declarations_in(&inspection, &file("tools/defs.bzl")),
        BTreeSet::new()
    );
}

#[test]
fn a_name_passed_on_from_a_load_ends_at_the_declaration_in_the_file_it_was_loaded_from() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        LIB,
        ("lib/impl.bzl", "def service():\n    pass\n"),
        (
            "tools/defs.bzl",
            "load(\"//lib:impl.bzl\", _service = \"service\")\n\nservice = _service\n",
        ),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (
                file("tools/defs.bzl"),
                function_in("lib/impl.bzl", "service")
            ),
            (file("app/BUILD"), function_in("lib/impl.bzl", "service")),
        ])
    );
}

#[test]
fn a_name_passed_on_through_two_files_ends_at_the_declaration_behind_both() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        LIB,
        ("lib/impl.bzl", "def service():\n    pass\n"),
        (
            "lib/public.bzl",
            "load(\":impl.bzl\", _service = \"service\")\n\nservice = _service\n",
        ),
        (
            "tools/defs.bzl",
            "load(\"//lib:public.bzl\", _service = \"service\")\n\nservice = _service\n",
        ),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (
                file("lib/public.bzl"),
                function_in("lib/impl.bzl", "service")
            ),
            (
                file("tools/defs.bzl"),
                function_in("lib/impl.bzl", "service")
            ),
            (file("app/BUILD"), function_in("lib/impl.bzl", "service")),
        ])
    );
}

#[test]
fn names_passed_on_in_a_ring_end_at_the_file_where_the_ring_closes() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/a.bzl",
            "load(\":b.bzl\", _service = \"service\")\n\nservice = _service\n",
        ),
        (
            "tools/b.bzl",
            "load(\":a.bzl\", _service = \"service\")\n\nservice = _service\n",
        ),
        ("app/BUILD", "load(\"//tools:a.bzl\", \"service\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (file("app/BUILD"), file("tools/a.bzl")),
            (file("tools/a.bzl"), file("tools/b.bzl")),
            (file("tools/b.bzl"), file("tools/a.bzl")),
        ])
    );
}

#[test]
fn a_name_a_file_only_loaded_is_not_passed_on_to_whoever_loads_it_from_there() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        LIB,
        ("lib/impl.bzl", "def service():\n    pass\n"),
        ("tools/defs.bzl", "load(\"//lib:impl.bzl\", \"service\")\n"),
        ("app/BUILD", "load(\"//tools:defs.bzl\", \"service\")\n"),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (
                file("tools/defs.bzl"),
                function_in("lib/impl.bzl", "service")
            ),
            (file("app/BUILD"), file("tools/defs.bzl")),
        ])
    );
}

#[test]
fn a_load_holding_broken_syntax_is_not_read_and_the_loads_around_it_are() {
    let files = [
        WORKSPACE_ROOT,
        TOOLS,
        SERVICE,
        ("tools/more.bzl", "def more():\n    pass\n"),
        (
            "app/macros.bzl",
            "load(\"//tools:defs.bzl\", \"service\")\n\
             load(\"//tools:more.bzl\", = \"more\")\n\
             load(\"//tools:defs.bzl\", \"ServiceInfo\")\n",
        ),
    ];

    let found = gaps(&sources(&files));

    assert!(
        matches!(
            found.as_slice(),
            [AnalysisGap {
                reason: GapReason::SyntaxErrors { line: 2, .. },
                ..
            }]
        ),
        "{found:?}"
    );
    assert_eq!(
        imported_in(&files),
        BTreeSet::from([
            (
                file("app/macros.bzl"),
                function_in("tools/defs.bzl", "service")
            ),
            (
                file("app/macros.bzl"),
                type_in("tools/defs.bzl", "ServiceInfo")
            ),
        ])
    );
}

// Uses of names.

/// A library of names other files load and use: a function, a type, and a
/// value that declares nothing.
const HELPERS: (&str, &str) = (
    "tools/helpers.bzl",
    "def helper(name):\n    pass\n\nHelperInfo = provider()\n\nCOMMON = {}\n",
);

/// A `.bzl` file of the app loading every name of [`HELPERS`] ahead of
/// `code`.
fn macros_using_helpers(code: &str) -> (&'static str, String) {
    (
        "app/macros.bzl",
        format!("load(\"//tools:helpers.bzl\", \"helper\", \"HelperInfo\", \"COMMON\")\n\n{code}"),
    )
}

/// The imports drawn when `app/macros.bzl` holds `code` after loading every
/// name of [`HELPERS`].
fn imported_using_helpers(code: &str) -> BTreeSet<(ElementId, ElementId)> {
    let (macros, contents) = macros_using_helpers(code);
    imported_in(&[WORKSPACE_ROOT, TOOLS, HELPERS, (macros, &contents)])
}

/// The ends of the imports drawn from `from`, when `app/macros.bzl` holds
/// `code` after loading every name of [`HELPERS`].
fn imported_by(from: &ElementId, code: &str) -> BTreeSet<ElementId> {
    imported_using_helpers(code)
        .into_iter()
        .filter(|(start, _)| start == from)
        .map(|(_, end)| end)
        .collect()
}

fn macro_function(name: &str) -> ElementId {
    function_in("app/macros.bzl", name)
}

/// What the `load()` of [`macros_using_helpers`] draws by itself.
fn the_load_of_helpers() -> BTreeSet<(ElementId, ElementId)> {
    BTreeSet::from([
        (
            file("app/macros.bzl"),
            function_in("tools/helpers.bzl", "helper"),
        ),
        (
            file("app/macros.bzl"),
            type_in("tools/helpers.bzl", "HelperInfo"),
        ),
        (file("app/macros.bzl"), file("tools/helpers.bzl")),
    ])
}

#[test]
fn a_loaded_macro_called_in_a_public_function_is_a_dependency_of_that_function_on_the_macro() {
    let imported = imported_by(
        &macro_function("build"),
        "def build(name):\n    helper(name = name)\n",
    );

    assert_eq!(
        imported,
        BTreeSet::from([function_in("tools/helpers.bzl", "helper")])
    );
}

#[test]
fn a_loaded_name_used_in_the_definition_of_a_rule_is_a_dependency_of_that_rule() {
    let imported = imported_by(
        &macro_function("my_rule"),
        "my_rule = rule(implementation = _impl, provides = [HelperInfo])\n",
    );

    assert_eq!(
        imported,
        BTreeSet::from([type_in("tools/helpers.bzl", "HelperInfo")])
    );
}

#[test]
fn a_loaded_name_used_in_the_definition_of_a_provider_is_a_dependency_of_that_provider() {
    let imported = imported_by(
        &declaration("app/macros.bzl", DeclarationKind::Type, "MyInfo"),
        "MyInfo, _new_my_info = provider(init = helper)\n",
    );

    assert_eq!(
        imported,
        BTreeSet::from([function_in("tools/helpers.bzl", "helper")])
    );
}

#[test]
fn a_public_function_calling_another_public_function_of_its_file_depends_on_it() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def build():\n    service()\n\ndef service():\n    pass\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(
            function_in("tools/defs.bzl", "build"),
            function_in("tools/defs.bzl", "service")
        )])
    );
}

#[test]
fn a_loaded_name_used_at_the_top_level_adds_nothing_beyond_the_load() {
    let imported = imported_using_helpers("helper(name = \"x\")\nALL = [HelperInfo, COMMON]\n");

    assert_eq!(imported, the_load_of_helpers());
}

#[test]
fn a_loaded_name_used_inside_a_private_function_no_public_name_passes_on_starts_at_the_file() {
    let imported = imported_using_helpers("def _build():\n    helper(HelperInfo, COMMON)\n");

    assert_eq!(imported, the_load_of_helpers());
}

#[test]
fn a_loaded_name_used_inside_a_private_function_a_public_name_passes_on_starts_at_that_name() {
    let imported = imported_by(
        &macro_function("build"),
        "def _build():\n    helper()\n\nbuild = _build\n",
    );

    assert_eq!(
        imported,
        BTreeSet::from([function_in("tools/helpers.bzl", "helper")])
    );
}

#[test]
fn a_private_definition_two_public_names_pass_on_speaks_as_the_first_of_them_in_source_order() {
    let code = "def _build():\n    helper()\n\nmake = _build\nbuild = _build\n";

    assert_eq!(
        imported_by(&macro_function("make"), code),
        BTreeSet::from([function_in("tools/helpers.bzl", "helper")])
    );
    assert_eq!(imported_by(&macro_function("build"), code), BTreeSet::new());
}

#[test]
fn a_loaded_name_its_file_declares_nothing_under_ends_at_that_file_from_the_function() {
    let imported = imported_by(
        &macro_function("build"),
        "def build():\n    return COMMON\n",
    );

    assert_eq!(imported, BTreeSet::from([file("tools/helpers.bzl")]));
}

#[test]
fn a_bare_name_is_a_use_in_any_expression_position() {
    let code = "def subscripted(ctx):\n    return ctx.attr.dep[HelperInfo]\n\n\
                def listed():\n    return [HelperInfo]\n\n\
                def passed():\n    return struct(implementation = helper)\n\n\
                def read_from():\n    return COMMON.get(\"x\")\n";

    assert_eq!(
        imported_by(&macro_function("subscripted"), code),
        BTreeSet::from([type_in("tools/helpers.bzl", "HelperInfo")])
    );
    assert_eq!(
        imported_by(&macro_function("listed"), code),
        BTreeSet::from([type_in("tools/helpers.bzl", "HelperInfo")])
    );
    assert_eq!(
        imported_by(&macro_function("passed"), code),
        BTreeSet::from([function_in("tools/helpers.bzl", "helper")])
    );
    assert_eq!(
        imported_by(&macro_function("read_from"), code),
        BTreeSet::from([file("tools/helpers.bzl")])
    );
}

#[test]
fn a_name_used_in_a_function_nested_in_a_public_function_is_a_use_of_the_public_function() {
    let imported = imported_by(
        &macro_function("build"),
        "def build():\n    def inner():\n        helper()\n    inner()\n",
    );

    assert_eq!(
        imported,
        BTreeSet::from([function_in("tools/helpers.bzl", "helper")])
    );
}

#[test]
fn a_use_of_a_private_name_of_the_same_file_draws_nothing() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def _impl(ctx):\n    pass\n\n_ATTRS = {}\n\n\
             my_rule = rule(implementation = _impl, attrs = _ATTRS)\n",
        ),
    ]);

    assert_eq!(imported, nothing());
}

#[test]
fn a_use_of_a_private_declaration_a_public_name_passes_on_ends_at_that_public_declaration() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        (
            "tools/defs.bzl",
            "def _impl(ctx):\n    pass\n\nimpl = _impl\n\n\
             my_rule = rule(implementation = _impl)\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(
            function_in("tools/defs.bzl", "my_rule"),
            function_in("tools/defs.bzl", "impl")
        )])
    );
}

#[test]
fn a_parameter_shadowing_a_loaded_name_is_no_use_of_it() {
    let imported = imported_by(
        &macro_function("build"),
        "def build(helper, HelperInfo = None, *COMMON):\n    helper(HelperInfo, COMMON)\n",
    );

    assert_eq!(imported, BTreeSet::new());
}

#[test]
fn a_parameter_default_is_read_around_its_function() {
    let imported = imported_by(
        &macro_function("build"),
        "def build(make = helper):\n    make()\n",
    );

    assert_eq!(
        imported,
        BTreeSet::from([function_in("tools/helpers.bzl", "helper")])
    );
}

#[test]
fn a_local_variable_shadowing_a_loaded_name_is_no_use_of_it_wherever_it_is_assigned() {
    let code = "def assigned_after():\n    helper()\n    helper = None\n\n\
                def unpacked():\n    HelperInfo, [COMMON] = None, [None]\n    return HelperInfo(COMMON)\n\n\
                def augmented():\n    COMMON += 1\n    return COMMON\n";

    for function in ["assigned_after", "unpacked", "augmented"] {
        assert_eq!(
            imported_by(&macro_function(function), code),
            BTreeSet::new(),
            "{function}"
        );
    }
}

#[test]
fn a_for_target_shadowing_a_loaded_name_is_no_use_of_it() {
    let imported = imported_by(
        &macro_function("build"),
        "def build(items):\n    for helper, HelperInfo in items:\n        helper(HelperInfo)\n",
    );

    assert_eq!(imported, BTreeSet::new());
}

#[test]
fn a_comprehension_variable_shadows_a_loaded_name_inside_the_comprehension_alone() {
    let imported = imported_by(
        &macro_function("build"),
        "def build(items):\n    return [helper for helper in items] + [HelperInfo]\n",
    );

    assert_eq!(
        imported,
        BTreeSet::from([type_in("tools/helpers.bzl", "HelperInfo")])
    );
}

#[test]
fn a_nested_def_or_a_lambda_parameter_shadowing_a_loaded_name_is_no_use_of_it() {
    let imported = imported_by(
        &macro_function("build"),
        "def build():\n    helper()\n    def helper():\n        pass\n    return lambda HelperInfo: HelperInfo\n",
    );

    assert_eq!(imported, BTreeSet::new());
}

#[test]
fn keyword_argument_names_and_attributes_after_a_dot_are_no_uses() {
    let imported = imported_by(
        &macro_function("build"),
        "def build(ctx):\n    ctx.helper(HelperInfo = 1)\n    return ctx.attr.COMMON\n",
    );

    assert_eq!(imported, BTreeSet::new());
}

#[test]
fn uses_in_a_build_file_add_nothing_beyond_its_loads() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        HELPERS,
        (
            "app/BUILD",
            "load(\"//tools:helpers.bzl\", \"helper\")\n\nhelper(name = \"x\", deps = COMMON)\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([(
            file("app/BUILD"),
            function_in("tools/helpers.bzl", "helper")
        )])
    );
}

#[test]
fn a_name_loaded_under_a_local_alias_is_used_through_the_alias() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        HELPERS,
        (
            "app/macros.bzl",
            "load(\"//tools:helpers.bzl\", make = \"helper\")\n\n\
             def build():\n    make()\n    helper()\n",
        ),
    ]);

    assert_eq!(
        imported,
        BTreeSet::from([
            (
                file("app/macros.bzl"),
                function_in("tools/helpers.bzl", "helper")
            ),
            (
                macro_function("build"),
                function_in("tools/helpers.bzl", "helper")
            ),
        ])
    );
}

#[test]
fn a_use_of_a_loaded_name_passed_on_ends_at_the_declaration_behind_it() {
    let imported = imported_in(&[
        WORKSPACE_ROOT,
        TOOLS,
        LIB,
        ("lib/impl.bzl", "def service():\n    pass\n"),
        (
            "tools/defs.bzl",
            "load(\"//lib:impl.bzl\", _service = \"service\")\n\nservice = _service\n",
        ),
        (
            "app/macros.bzl",
            "load(\"//tools:defs.bzl\", \"service\")\n\ndef build():\n    service()\n",
        ),
    ]);

    assert!(
        imported.contains(&(
            macro_function("build"),
            function_in("lib/impl.bzl", "service")
        )),
        "{imported:?}"
    );
}

#[test]
fn the_same_use_read_twice_is_one_dependency() {
    let (macros, contents) = macros_using_helpers("def build():\n    helper()\n    helper()\n");
    let structure = analyze(
        &BazelSourceAnalyzer,
        &sources(&[WORKSPACE_ROOT, TOOLS, HELPERS, (macros, &contents)]),
    )
    .expect("the machine starts threads");

    assert_eq!(
        structure.dependencies.len(),
        the_load_of_helpers().len() + 1,
        "{structure:?}"
    );
}

#[test]
fn a_use_inside_broken_syntax_is_not_read_and_the_uses_around_it_are() {
    let code = "def build():\n    helper()\n    x = = COMMON\n    return HelperInfo\n";
    let (macros, contents) = macros_using_helpers(code);

    let found = gaps(&sources(&[
        WORKSPACE_ROOT,
        TOOLS,
        HELPERS,
        (macros, &contents),
    ]));

    assert!(
        matches!(
            found.as_slice(),
            [AnalysisGap {
                reason: GapReason::SyntaxErrors { line: 5, .. },
                ..
            }]
        ),
        "{found:?}"
    );
    assert_eq!(
        imported_by(&macro_function("build"), code),
        BTreeSet::from([
            function_in("tools/helpers.bzl", "helper"),
            type_in("tools/helpers.bzl", "HelperInfo"),
        ])
    );
}
