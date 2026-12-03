use std::collections::BTreeSet;

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, Colour, DeclarationKind, DependencyKind, DependencyOrigin,
    ElementId, ElementKind, ElementName, Mark, MarkLabel, PackageName, RelationKind,
};
use cutaway_inspection::ports::progress::Unobserved;
use cutaway_inspection::ports::source_analyzer::{
    DeclarationRef, DeclaredEnd, Dependency, GapReason, ImportCandidate, ImportCandidates,
    OtherManifests,
};
use cutaway_inspection::ports::source_tree::{
    DirectoryPath, ProjectName, SourceFile, SourcePath, SourceTree, SourceTreeError,
};
use cutaway_inspection::{Inspection, analyze, inspect};

use crate::PythonSourceAnalyzer;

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
        &[&PythonSourceAnalyzer],
        &Unobserved,
    )
    .expect("the sources inspect")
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

fn dependencies(graph: &ArchitectureGraph) -> BTreeSet<(ElementId, ElementId)> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .map(|relation| (relation.from.clone(), relation.to.clone()))
        .collect()
}

/// The dependencies of the manifest at `manifest` on each of `directories`.
fn declared_on(manifest: &str, directories: &[&str]) -> BTreeSet<(ElementId, ElementId)> {
    directories
        .iter()
        .map(|to| (file(manifest), directory(to)))
        .collect()
}

fn marks_of(graph: &ArchitectureGraph, directory: &ElementId) -> BTreeSet<Mark> {
    graph
        .element(directory)
        .expect("the tree holds the directory")
        .marks()
        .clone()
}

/// Every mark anywhere in the graph.
fn all_marks(graph: &ArchitectureGraph) -> BTreeSet<Mark> {
    graph
        .elements()
        .flat_map(|element| element.marks().iter().cloned())
        .collect()
}

fn python_package(name: &str) -> Mark {
    Mark {
        analyzer: AnalyzerName::new("Python").unwrap(),
        label: MarkLabel::new("python package").unwrap(),
        package: PackageName::new(name).unwrap(),
        colour: Colour {
            red: 255,
            green: 212,
            blue: 59,
        },
    }
}

/// The gaps of an inspection as the path each stands at and its reason.
fn gaps(inspection: &Inspection) -> Vec<(&str, GapReason)> {
    inspection
        .gaps
        .iter()
        .map(|gap| (gap.path.as_str(), gap.reason.clone()))
        .collect()
}

fn part_unreadable(detail: &str) -> GapReason {
    GapReason::ManifestPartUnreadable {
        detail: detail.to_owned(),
    }
}

fn unreadable(detail: &str) -> GapReason {
    GapReason::ManifestUnreadable {
        detail: detail.to_owned(),
    }
}

/// A `pyproject.toml` declaring the package `name` and nothing else.
fn package(directory: &str, name: &str) -> (String, String) {
    let manifest = if directory.is_empty() {
        "pyproject.toml".to_owned()
    } else {
        format!("{directory}/pyproject.toml")
    };
    (manifest, format!("[project]\nname = \"{name}\"\n"))
}

/// The manifest of the package `app` in `packages/app`, `rest` written after
/// its name.
fn app(rest: &str) -> (String, String) {
    (
        "packages/app/pyproject.toml".to_owned(),
        format!("[project]\nname = \"app\"\n{rest}"),
    )
}

const APP: &str = "packages/app/pyproject.toml";

/// What the wired application reads out of these sources, given as owned
/// paths and contents.
fn inspection_of(files: &[(String, String)]) -> Inspection {
    let borrowed: Vec<(&str, &str)> = files
        .iter()
        .map(|(path, contents)| (path.as_str(), contents.as_str()))
        .collect();
    inspection(&borrowed)
}

#[test]
fn a_tree_holding_nothing_the_analyzer_reads_yields_nothing() {
    let files = [("README.md", "# fixture\n"), ("docs/notes.txt", "notes\n")];
    let tree_alone =
        inspect(&Fixture(sources(&files)), &[], &Unobserved).expect("the sources inspect");

    let inspection = inspection(&files);

    assert_eq!(inspection.graph, tree_alone.graph);
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_project_name_marks_the_manifests_directory_as_a_python_package_under_the_name_as_written() {
    let inspection = inspection_of(&[package("packages/engine", "Acme_Physics.Engine")]);

    let engine = inspection
        .graph
        .element(&directory("packages/engine"))
        .unwrap();
    assert_eq!(engine.kind(), ElementKind::Directory);
    assert_eq!(
        engine.name().as_str(),
        "engine",
        "the mark gives the directory no other name"
    );
    assert_eq!(
        engine.marks(),
        &BTreeSet::from([python_package("Acme_Physics.Engine")])
    );
    assert!(
        inspection
            .graph
            .elements()
            .all(|element| matches!(element.kind(), ElementKind::Directory | ElementKind::File)),
        "nothing but the tree stands for a package"
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_root_manifest_marks_the_root() {
    let inspection = inspection_of(&[package("", "whole"), package("packages/app", "app")]);

    assert_eq!(
        marks_of(&inspection.graph, &ElementId::root()),
        BTreeSet::from([python_package("whole")])
    );
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/app")),
        BTreeSet::from([python_package("app")])
    );
}

#[test]
fn a_manifest_without_a_project_name_contributes_nothing_whatever_it_lists() {
    let inspection = inspection_of(&[
        (
            "pyproject.toml".to_owned(),
            "[project]\n\
             dependencies = [\"core\", \"./not-a-requirement\", 7]\n\
             [project.optional-dependencies]\n\
             cli = \"core\"\n\
             [dependency-groups]\n\
             dev = [\"core\"]\n\
             [build-system]\n\
             requires = [\"core\"]\n\
             [tool.ruff]\n\
             line-length = 100\n"
                .to_owned(),
        ),
        (
            "tools/pyproject.toml".to_owned(),
            "[tool.black]\n".to_owned(),
        ),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert!(
        dependencies(&inspection.graph).is_empty(),
        "{:?}",
        dependencies(&inspection.graph)
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_directory_holding_an_init_file_gets_no_mark() {
    let inspection = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/physics/__init__.py", "from .body import Body\n"),
    ]);

    assert!(all_marks(&inspection.graph).is_empty());
}

#[test]
fn setup_py_setup_cfg_and_requirements_txt_are_read_as_no_manifest() {
    let inspection = inspection(&[
        (
            "packages/app/setup.py",
            "from setuptools import setup\nsetup(name=\"app\", install_requires=[\"core\"])\n",
        ),
        (
            "packages/app/setup.cfg",
            "[metadata]\nname = app\n[options]\ninstall_requires =\n    core\n",
        ),
        ("packages/app/requirements.txt", "core\n"),
        (
            "packages/core/pyproject.toml",
            "[project]\nname = \"core\"\n",
        ),
    ]);

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn tool_tables_are_not_read() {
    let inspection = inspection_of(&[
        (
            APP.to_owned(),
            "[tool.poetry]\n\
             name = \"app\"\n\
             [tool.poetry.dependencies]\n\
             core = { path = \"../core\" }\n"
                .to_owned(),
        ),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_requirement_naming_another_package_of_the_repository_runs_from_the_manifest_to_its_directory()
{
    let inspection = inspection_of(&[
        app("dependencies = [\"core>=1.0\"]\n"),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(APP, &["packages/core"])
    );
    let relation = inspection
        .graph
        .relations()
        .find(|relation| relation.kind == RelationKind::DependsOn)
        .expect("the dependency is drawn");
    assert_eq!(
        inspection.graph.origins(relation),
        &BTreeSet::from([DependencyOrigin {
            analyzer: AnalyzerName::new("Python").unwrap(),
            kind: DependencyKind::Declared,
        }])
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn every_requirement_list_counts_alike() {
    let inspection = inspection_of(&[
        app("dependencies = [\"a\"]\n\
             [project.optional-dependencies]\n\
             cli = [\"b\"]\n\
             docs = [\"c\"]\n\
             [dependency-groups]\n\
             test = [\"d\"]\n\
             lint = [\"e\"]\n\
             [build-system]\n\
             requires = [\"f\"]\n\
             build-backend = \"f.build\"\n"),
        package("packages/a", "a"),
        package("packages/b", "b"),
        package("packages/c", "c"),
        package("packages/d", "d"),
        package("packages/e", "e"),
        package("packages/f", "f"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(
            APP,
            &[
                "packages/a",
                "packages/b",
                "packages/c",
                "packages/d",
                "packages/e",
                "packages/f"
            ]
        )
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_package_named_in_several_lists_is_one_dependency() {
    let structure = analyze(
        &PythonSourceAnalyzer,
        &sources(&[
            (
                APP,
                "[project]\n\
             name = \"app\"\n\
             dependencies = [\"core\", \"core[extra]\"]\n\
             [project.optional-dependencies]\n\
             cli = [\"Core>=2\"]\n\
             [build-system]\n\
             requires = [\"core\"]\n",
            ),
            (
                "packages/core/pyproject.toml",
                "[project]\nname = \"core\"\n",
            ),
        ]),
    )
    .expect("the machine starts threads");

    assert_eq!(
        structure.dependencies,
        [Dependency::Declared {
            manifest: path(APP),
            to: DeclaredEnd::Package(DirectoryPath::new("packages/core").unwrap()),
        }]
    );
}

#[test]
fn an_include_group_entry_is_no_requirement_and_no_gap() {
    let inspection = inspection_of(&[
        app("[dependency-groups]\n\
             test = [\"core\"]\n\
             dev = [{ include-group = \"test\" }, \"tooling\"]\n"),
        package("packages/core", "core"),
        package("packages/tooling", "tooling"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(APP, &["packages/core", "packages/tooling"])
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_requirement_naming_its_own_package_draws_nothing() {
    let inspection = inspection_of(&[app("dependencies = [\"App[cli]\"]\n\
         [project.optional-dependencies]\n\
         cli = [\"app\"]\n")]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_requirement_naming_no_package_of_the_repository_draws_nothing() {
    let inspection = inspection_of(&[
        app("dependencies = [\"requests>=2\", \"numpy\"]\n\
             [build-system]\n\
             requires = [\"hatchling\"]\n"),
        package("packages/core", "core"),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_dependency_on_the_package_at_the_repository_root_ends_at_the_root() {
    let inspection = inspection_of(&[package("", "whole"), app("dependencies = [\"whole\"]\n")]);

    assert_eq!(
        dependencies(&inspection.graph),
        BTreeSet::from([(file(APP), ElementId::root())])
    );
}

#[test]
fn extras_versions_markers_and_urls_after_the_name_do_not_change_the_package_named() {
    let inspection = inspection_of(&[
        app("dependencies = [\n\
               \"a[cli,docs]\",\n\
               \"b>=1.0,<2\",\n\
               \"c (==1.0)\",\n\
               \"d ; python_version < '3.11'\",\n\
               \"e @ https://example.com/e-1.0.tar.gz\",\n\
               \"f~=1.4\",\n\
               \"g!=1.3\",\n\
               \"h<3\",\n\
               \"i@file:///somewhere/i\",\n\
               \"  j\",\n\
               \"k\",\n\
             ]\n"),
        package("packages/a", "a"),
        package("packages/b", "b"),
        package("packages/c", "c"),
        package("packages/d", "d"),
        package("packages/e", "e"),
        package("packages/f", "f"),
        package("packages/g", "g"),
        package("packages/h", "h"),
        package("packages/i", "i"),
        package("packages/j", "j"),
        package("packages/k", "k"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(
            APP,
            &[
                "packages/a",
                "packages/b",
                "packages/c",
                "packages/d",
                "packages/e",
                "packages/f",
                "packages/g",
                "packages/h",
                "packages/i",
                "packages/j",
                "packages/k",
            ]
        )
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn names_match_whatever_their_case_and_however_their_separators_are_written() {
    let inspection = inspection_of(&[
        app("dependencies = [\"Foo_Bar\", \"zope--interface\", \"ruamel_yaml\"]\n"),
        package("packages/foo", "foo-bar"),
        package("packages/zope", "Zope.Interface"),
        package("packages/ruamel", "ruamel.yaml"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(APP, &["packages/foo", "packages/zope", "packages/ruamel"])
    );
}

#[test]
fn a_requirement_with_no_readable_name_is_a_gap_while_the_rest_is_still_read() {
    let inspection = inspection_of(&[
        app("dependencies = [\"-e ../core\", \"core\", \"./local\"]\n\
             [build-system]\n\
             requires = [\"git+https://example.com/tool.git\", \"\"]\n"),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(APP, &["packages/core"])
    );
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/app")),
        BTreeSet::from([python_package("app")])
    );
    assert_eq!(
        gaps(&inspection),
        [
            (
                APP,
                part_unreadable(
                    "the requirement \"-e ../core\" in project.dependencies names no package"
                )
            ),
            (
                APP,
                part_unreadable(
                    "the requirement \"./local\" in project.dependencies names no package"
                )
            ),
            (
                APP,
                part_unreadable(
                    "the requirement \"git+https://example.com/tool.git\" in \
                     build-system.requires names no package"
                )
            ),
            (
                APP,
                part_unreadable("the requirement \"\" in build-system.requires names no package")
            ),
        ]
    );
}

#[test]
fn a_requirement_list_of_the_wrong_shape_is_a_gap_while_the_rest_is_still_read() {
    let inspection = inspection_of(&[
        app("dependencies = \"core\"\n\
             [project.optional-dependencies]\n\
             cli = \"core\"\n\
             docs = [\"a\"]\n\
             [dependency-groups]\n\
             test = { include-group = \"dev\" }\n\
             lint = [\"b\"]\n\
             [build-system]\n\
             requires = \"c\"\n"),
        package("packages/core", "core"),
        package("packages/a", "a"),
        package("packages/b", "b"),
        package("packages/c", "c"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(APP, &["packages/a", "packages/b"])
    );
    assert_eq!(
        gaps(&inspection),
        [
            (APP, part_unreadable("project.dependencies is not an array")),
            (
                APP,
                part_unreadable("project.optional-dependencies.cli is not an array")
            ),
            (
                APP,
                part_unreadable("dependency-groups.test is not an array")
            ),
            (
                APP,
                part_unreadable("build-system.requires is not an array")
            ),
        ]
    );
}

#[test]
fn a_table_of_requirement_lists_of_the_wrong_shape_is_a_gap_while_the_rest_is_still_read() {
    let inspection = inspection_of(&[
        app("dependencies = [\"core\"]\n\
             optional-dependencies = [\"a\"]\n\
             dependency-groups = 1\n\
             build-system = \"b\"\n"),
        package("packages/core", "core"),
        package("packages/a", "a"),
    ]);
    let top_level_shapes = inspection_of(&[
        (
            APP.to_owned(),
            "dependency-groups = [\"a\"]\nbuild-system = \"a\"\n\
             [project]\nname = \"app\"\ndependencies = [\"core\"]\n"
                .to_owned(),
        ),
        package("packages/core", "core"),
        package("packages/a", "a"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(APP, &["packages/core"]),
        "keys of [project] that are no requirement list are not read"
    );
    assert_eq!(
        gaps(&inspection),
        [(
            APP,
            part_unreadable("[project.optional-dependencies] is not a table")
        )]
    );
    assert_eq!(
        dependencies(&top_level_shapes.graph),
        declared_on(APP, &["packages/core"])
    );
    assert_eq!(
        gaps(&top_level_shapes),
        [
            (APP, part_unreadable("[dependency-groups] is not a table")),
            (APP, part_unreadable("[build-system] is not a table")),
        ]
    );
}

#[test]
fn a_requirement_entry_of_the_wrong_shape_is_a_gap_while_the_rest_is_still_read() {
    let inspection = inspection_of(&[
        app("dependencies = [1, \"a\"]\n\
             [project.optional-dependencies]\n\
             cli = [[\"core\"], \"b\"]\n\
             [dependency-groups]\n\
             test = [true, { include = \"dev\" }, { include-group = 3 }, \"c\"]\n\
             [build-system]\n\
             requires = [{ name = \"core\" }, \"d\"]\n"),
        package("packages/core", "core"),
        package("packages/a", "a"),
        package("packages/b", "b"),
        package("packages/c", "c"),
        package("packages/d", "d"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(
            APP,
            &["packages/a", "packages/b", "packages/c", "packages/d"]
        )
    );
    assert_eq!(
        gaps(&inspection),
        [
            (
                APP,
                part_unreadable("an entry in project.dependencies is not a string")
            ),
            (
                APP,
                part_unreadable("an entry in project.optional-dependencies.cli is not a string")
            ),
            (
                APP,
                part_unreadable(
                    "an entry in dependency-groups.test is neither a requirement string \
                     nor an include-group table"
                )
            ),
            (
                APP,
                part_unreadable(
                    "an entry in dependency-groups.test is neither a requirement string \
                     nor an include-group table"
                )
            ),
            (
                APP,
                part_unreadable(
                    "an entry in dependency-groups.test is neither a requirement string \
                     nor an include-group table"
                )
            ),
            (
                APP,
                part_unreadable("an entry in build-system.requires is not a string")
            ),
        ]
    );
}

#[test]
fn a_manifest_that_is_not_toml_is_a_gap_and_leaves_the_other_packages_standing() {
    let inspection = inspection_of(&[
        (
            APP.to_owned(),
            "[project]\nname = \"app\"\ndependencies = [\"core\"\n".to_owned(),
        ),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert!(dependencies(&inspection.graph).is_empty());
    assert_eq!(inspection.gaps.len(), 1, "{:?}", inspection.gaps);
    assert_eq!(inspection.gaps[0].path.as_str(), APP);
    assert!(
        matches!(
            inspection.gaps[0].reason,
            GapReason::ManifestUnreadable { .. }
        ),
        "{:?}",
        inspection.gaps[0].reason
    );
}

#[test]
fn a_manifest_that_is_not_utf8_is_a_gap() {
    let mut files = sources(&[(
        "packages/core/pyproject.toml",
        "[project]\nname = \"core\"\n",
    )]);
    files.push(SourceFile {
        path: path(APP),
        contents: b"[project]\nname = \"app\xff\"\n".to_vec(),
    });

    let inspection = inspect(&Fixture(files), &[&PythonSourceAnalyzer], &Unobserved)
        .expect("the sources inspect");

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert_eq!(gaps(&inspection), [(APP, GapReason::NonUtf8Text)]);
}

#[test]
fn a_project_that_is_not_a_table_is_a_gap_and_declares_nothing() {
    let inspection = inspection_of(&[
        (APP.to_owned(), "project = \"app\"\n".to_owned()),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert_eq!(
        gaps(&inspection),
        [(APP, unreadable("[project] is not a table"))]
    );
}

#[test]
fn a_project_name_that_is_not_a_string_is_a_gap_and_declares_nothing() {
    let inspection = inspection_of(&[
        (
            APP.to_owned(),
            "[project]\nname = 7\ndependencies = [\"core\"]\n".to_owned(),
        ),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert!(dependencies(&inspection.graph).is_empty());
    assert_eq!(
        gaps(&inspection),
        [(APP, unreadable("the name in [project] is not a string"))]
    );
}

#[test]
fn a_project_name_that_is_no_package_name_is_a_gap_and_declares_nothing() {
    let inspection = inspection_of(&[
        (
            APP.to_owned(),
            "[project]\nname = \"my app\"\ndependencies = [\"core\"]\n".to_owned(),
        ),
        (
            "packages/empty/pyproject.toml".to_owned(),
            "[project]\nname = \"\"\ndependencies = [\"core\"]\n".to_owned(),
        ),
        package("packages/core", "core"),
    ]);

    assert_eq!(
        all_marks(&inspection.graph),
        BTreeSet::from([python_package("core")])
    );
    assert!(dependencies(&inspection.graph).is_empty());
    assert_eq!(
        gaps(&inspection),
        [
            (
                APP,
                unreadable("the name \"my app\" in [project] is not a package name")
            ),
            (
                "packages/empty/pyproject.toml",
                unreadable("the name \"\" in [project] is not a package name")
            ),
        ]
    );
}

#[test]
fn a_requirement_naming_a_name_two_packages_share_draws_nothing_and_declares_a_gap_at_each_manifest()
 {
    let inspection = inspection_of(&[
        app("dependencies = [\"util\"]\n\
             [dependency-groups]\n\
             dev = [\"UTIL\"]\n"),
        package("packages/left", "util"),
        package("packages/right", "Util"),
    ]);

    assert!(
        dependencies(&inspection.graph).is_empty(),
        "nothing tells which util the manifest means: {:?}",
        dependencies(&inspection.graph)
    );
    let declared: Vec<_> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.analyzer.as_str(), gap.path.as_str(), gap.reason.clone()))
        .collect();
    let shared = |name: &str, others: &str| GapReason::SharedPackageName {
        name: PackageName::new(name).unwrap(),
        others: OtherManifests::new([path(others)]).unwrap(),
    };
    assert_eq!(
        declared,
        [
            (
                "Python",
                "packages/left/pyproject.toml",
                shared("util", "packages/right/pyproject.toml")
            ),
            (
                "Python",
                "packages/right/pyproject.toml",
                shared("Util", "packages/left/pyproject.toml")
            ),
        ],
        "one gap at each manifest, under the name it writes, however many requirements name it"
    );
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/right")),
        BTreeSet::from([python_package("Util")]),
        "a shared name still marks every directory it declares"
    );
}

#[test]
fn two_packages_of_one_name_nothing_names_declare_nothing() {
    let inspection = inspection_of(&[
        app("dependencies = [\"core\"]\n"),
        package("packages/core", "core"),
        package("packages/left", "util"),
        package("packages/right", "util"),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        declared_on(APP, &["packages/core"])
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

fn declared(file: &str, kind: DeclarationKind, name: &str) -> ElementId {
    DeclarationRef {
        file: path(file),
        kind,
        name: ElementName::new(name).unwrap(),
    }
    .element_id()
}

fn type_in(file: &str, name: &str) -> ElementId {
    declared(file, DeclarationKind::Type, name)
}

fn function_in(file: &str, name: &str) -> ElementId {
    declared(file, DeclarationKind::Function, name)
}

/// The element `id` stands in.
fn holder(graph: &ArchitectureGraph, id: &ElementId) -> Option<ElementId> {
    graph
        .relations()
        .find(|relation| relation.kind == RelationKind::Contains && relation.to == *id)
        .map(|relation| relation.from.clone())
}

/// Every declaration anywhere in the graph, as its id.
fn all_declarations(graph: &ArchitectureGraph) -> BTreeSet<ElementId> {
    graph
        .elements()
        .filter(|element| !matches!(element.kind(), ElementKind::Directory | ElementKind::File))
        .map(|element| element.id.clone())
        .collect()
}

/// Where the dependencies starting at `from` end.
fn ends_of(graph: &ArchitectureGraph, from: &ElementId) -> BTreeSet<ElementId> {
    dependencies(graph)
        .into_iter()
        .filter(|(start, _)| start == from)
        .map(|(_, end)| end)
        .collect()
}

fn ends(ids: impl IntoIterator<Item = ElementId>) -> BTreeSet<ElementId> {
    ids.into_iter().collect()
}

fn ambiguous(import: &str, candidates: impl IntoIterator<Item = ImportCandidate>) -> GapReason {
    GapReason::AmbiguousImport {
        import: import.to_owned(),
        candidates: ImportCandidates::new(candidates).unwrap(),
    }
}

fn file_candidate(text: &str) -> ImportCandidate {
    ImportCandidate::File(path(text))
}

#[test]
fn every_py_file_is_read_wherever_it_stands() {
    let graph = inspection(&[
        ("tool.py", "def run(): pass\n"),
        ("scripts/deep/down/job.py", "class Job: pass\n"),
        ("docs/conf.py", "def setup(app): pass\n"),
    ])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            function_in("tool.py", "run"),
            type_in("scripts/deep/down/job.py", "Job"),
            function_in("docs/conf.py", "setup"),
        ])
    );
}

#[test]
fn a_stub_file_is_not_read() {
    let inspection = inspection(&[
        (
            "engine/body.pyi",
            "class Body:\n    def mass(self) -> float: ...\n((\n",
        ),
        ("engine/body.py", "class Body:\n    pass\n"),
        ("app.py", "from engine.body import Body\n"),
    ]);

    assert_eq!(
        all_declarations(&inspection.graph),
        ends([type_in("engine/body.py", "Body")])
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_source_file_that_is_not_utf8_is_a_gap_and_the_other_files_are_read() {
    let mut files = sources(&[("engine/body.py", "class Body: pass\n")]);
    files.push(SourceFile {
        path: path("engine/broken.py"),
        contents: b"class Broken: pass\n# \xff\n".to_vec(),
    });

    let inspection = inspect(&Fixture(files), &[&PythonSourceAnalyzer], &Unobserved)
        .expect("the sources inspect");

    assert_eq!(
        all_declarations(&inspection.graph),
        ends([type_in("engine/body.py", "Body")])
    );
    assert_eq!(
        gaps(&inspection),
        [("engine/broken.py", GapReason::NonUtf8Text)]
    );
}

#[test]
fn broken_syntax_is_a_gap_and_the_rest_of_the_file_is_still_read() {
    let inspection = inspection(&[
        (
            "engine/body.py",
            "import engine.mass\n\nclass Body:\n    pass\n\ndef broken(:\n    pass\n\ndef after():\n    pass\n",
        ),
        ("engine/mass.py", ""),
    ]);

    assert!(
        all_declarations(&inspection.graph).contains(&type_in("engine/body.py", "Body")),
        "{:?}",
        all_declarations(&inspection.graph)
    );
    assert_eq!(
        ends_of(&inspection.graph, &file("engine/body.py")),
        ends([file("engine/mass.py")])
    );
    assert_eq!(inspection.gaps.len(), 1, "{:?}", inspection.gaps);
    assert_eq!(inspection.gaps[0].path.as_str(), "engine/body.py");
    assert!(
        matches!(
            inspection.gaps[0].reason,
            GapReason::SyntaxErrors { line: 6, .. }
        ),
        "{:?}",
        inspection.gaps[0].reason
    );
}

#[test]
fn a_top_level_class_is_a_type_and_a_top_level_function_is_a_function() {
    let graph = inspection(&[(
        "engine/body.py",
        "class Body:\n    pass\n\ndef make():\n    pass\n\nasync def fetch():\n    pass\n",
    )])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            type_in("engine/body.py", "Body"),
            function_in("engine/body.py", "make"),
            function_in("engine/body.py", "fetch"),
        ])
    );
    for declaration in all_declarations(&graph) {
        assert_eq!(holder(&graph, &declaration), Some(file("engine/body.py")));
    }
}

#[test]
fn a_decorated_class_or_function_is_declared_like_any_other() {
    let graph = inspection(&[(
        "engine/body.py",
        "@dataclass(frozen=True)\nclass Body:\n    mass: float\n\n\
         @cache\n@trace\ndef make():\n    pass\n\n@trace\nasync def fetch():\n    pass\n",
    )])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            type_in("engine/body.py", "Body"),
            function_in("engine/body.py", "make"),
            function_in("engine/body.py", "fetch"),
        ])
    );
}

#[test]
fn a_public_method_of_a_public_class_stands_inside_the_class_named_class_dot_method() {
    let graph = inspection(&[(
        "engine/body.py",
        "class Body:\n    def mass(self):\n        pass\n\n    @staticmethod\n    def unit():\n        pass\n\n    async def load(self):\n        pass\n",
    )])
    .graph;

    for method in ["Body.mass", "Body.unit", "Body.load"] {
        assert_eq!(
            holder(&graph, &function_in("engine/body.py", method)),
            Some(type_in("engine/body.py", "Body")),
            "{method}"
        );
    }
}

#[test]
fn a_name_starting_with_an_underscore_is_not_shown() {
    let graph = inspection(&[(
        "engine/body.py",
        "class Body:\n    def __init__(self):\n        pass\n\n    def _helper(self):\n        pass\n\n    def __eq__(self, other):\n        pass\n\n    def mass(self):\n        pass\n\n\
         class _Cache:\n    def get(self):\n        pass\n\n\
         def _private():\n    pass\n",
    )])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            type_in("engine/body.py", "Body"),
            function_in("engine/body.py", "Body.mass"),
        ])
    );
}

/// A module whose `__all__` leaves out its public `shown` and lists its
/// private `_hidden`.
const ENGINE_API: (&str, &str) = (
    "engine/api.py",
    "__all__ = ['_hidden']\n\ndef shown():\n    pass\n\ndef _hidden():\n    pass\n",
);

#[test]
fn dunder_all_changes_nothing_about_which_names_are_shown() {
    let graph = inspection(&[ENGINE_API]).graph;

    assert_eq!(
        all_declarations(&graph),
        ends([function_in("engine/api.py", "shown")])
    );
}

#[test]
fn a_star_import_passes_on_a_public_name_left_out_of_dunder_all_and_no_private_name_listed_in_it() {
    let graph = inspection(&[
        ENGINE_API,
        (
            "app.py",
            "from engine.api import *\n\ndef run():\n    shown()\n    _hidden()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([function_in("engine/api.py", "shown")])
    );
}

#[test]
fn nested_classes_and_functions_inside_functions_are_not_declarations() {
    let graph = inspection(&[(
        "engine/body.py",
        "class Body:\n    class Meta:\n        pass\n\n    def mass(self):\n        def inner():\n            pass\n        class Local:\n            pass\n\n\
         def make():\n    def inner():\n        pass\n    class Local:\n        pass\n",
    )])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            type_in("engine/body.py", "Body"),
            function_in("engine/body.py", "Body.mass"),
            function_in("engine/body.py", "make"),
        ])
    );
}

#[test]
fn a_definition_inside_a_module_level_if_try_or_with_counts_as_top_level() {
    let graph = inspection(&[(
        "engine/body.py",
        "if TYPE_CHECKING:\n    class Checked:\n        pass\nelif OTHER:\n    def elsewhere():\n        pass\nelse:\n    def fallback():\n        pass\n\n\
         try:\n    def fast():\n        pass\nexcept ImportError:\n    class Slow:\n        pass\nelse:\n    def done():\n        pass\nfinally:\n    def always():\n        pass\n\n\
         with context():\n    @trace\n    def inside():\n        pass\n",
    )])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            type_in("engine/body.py", "Checked"),
            function_in("engine/body.py", "elsewhere"),
            function_in("engine/body.py", "fallback"),
            function_in("engine/body.py", "fast"),
            type_in("engine/body.py", "Slow"),
            function_in("engine/body.py", "done"),
            function_in("engine/body.py", "always"),
            function_in("engine/body.py", "inside"),
        ])
    );
}

#[test]
fn a_name_bound_several_times_is_declared_once_per_file_and_kind() {
    let graph = inspection(&[(
        "engine/body.py",
        "@overload\ndef make(x: int) -> int: ...\n@overload\ndef make(x: str) -> str: ...\ndef make(x):\n    return x\n\n\
         if FAST:\n    class Body:\n        @property\n        def mass(self):\n            pass\n        @mass.setter\n        def mass(self, value):\n            pass\nelse:\n    class Body:\n        def mass(self):\n            pass\n",
    )])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            function_in("engine/body.py", "make"),
            type_in("engine/body.py", "Body"),
            function_in("engine/body.py", "Body.mass"),
        ])
    );
}

#[test]
fn a_class_and_a_function_of_one_name_in_one_file_are_both_declared() {
    let graph = inspection(&[(
        "engine/body.py",
        "try:\n    class Body:\n        pass\nexcept ImportError:\n    def Body():\n        pass\n",
    )])
    .graph;

    assert_eq!(
        all_declarations(&graph),
        ends([
            type_in("engine/body.py", "Body"),
            function_in("engine/body.py", "Body"),
        ])
    );
}

#[test]
fn an_imported_name_bound_as_both_a_class_and_a_function_ends_at_the_first_binding_in_source_order()
{
    let graph = inspection(&[
        (
            "engine/class_first.py",
            "class Body:\n    pass\ndef Body():\n    pass\n",
        ),
        (
            "engine/function_first.py",
            "def Body():\n    pass\nclass Body:\n    pass\n",
        ),
        (
            "app.py",
            "from engine.class_first import Body\nfrom engine.function_first import Body as Other\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            type_in("engine/class_first.py", "Body"),
            function_in("engine/function_first.py", "Body"),
        ])
    );
}

#[test]
fn an_absolute_import_resolves_from_the_repository_root() {
    let graph = inspection(&[
        ("engine/physics/body.py", "class Body: pass\n"),
        ("app/main.py", "import engine.physics.body\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app/main.py")),
        ends([file("engine/physics/body.py")])
    );
}

#[test]
fn an_absolute_import_resolves_from_a_directory_holding_a_pyproject_toml() {
    let graph = inspection(&[
        ("services/api/pyproject.toml", "[project]\nname = \"api\"\n"),
        ("services/api/handlers/user.py", "def get(): pass\n"),
        ("services/api/main.py", "import handlers.user\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("services/api/main.py")),
        ends([file("services/api/handlers/user.py")])
    );
}

#[test]
fn an_absolute_import_resolves_from_the_src_directory_beside_a_pyproject_toml() {
    let graph = inspection(&[
        ("services/api/pyproject.toml", "[project]\nname = \"api\"\n"),
        ("services/api/src/api/__init__.py", ""),
        ("services/api/src/api/handlers.py", "def get(): pass\n"),
        (
            "services/api/tests/test_handlers.py",
            "from api.handlers import get\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("services/api/tests/test_handlers.py")),
        ends([function_in("services/api/src/api/handlers.py", "get")])
    );
}

#[test]
fn a_pyproject_toml_naming_no_package_still_makes_its_directory_a_root() {
    let graph = inspection(&[
        (
            "services/api/pyproject.toml",
            "[tool.ruff]\nline-length = 100\n",
        ),
        ("services/api/handlers.py", "def get(): pass\n"),
        ("services/api/main.py", "from handlers import get\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("services/api/main.py")),
        ends([function_in("services/api/handlers.py", "get")])
    );
}

#[test]
fn an_absolute_import_resolves_from_the_directory_above_the_top_of_a_chain_of_init_files() {
    let graph = inspection(&[
        ("lib/python/acme/__init__.py", ""),
        ("lib/python/acme/core/__init__.py", ""),
        ("lib/python/acme/core/engine.py", "def run(): pass\n"),
        (
            "tools/run.py",
            "from acme.core.engine import run\nimport core.engine\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("tools/run.py")),
        ends([function_in("lib/python/acme/core/engine.py", "run")]),
        "the directory above a link inside the chain is no root"
    );
}

#[test]
fn a_directory_that_is_a_root_for_several_reasons_is_one_root() {
    let graph = inspection(&[
        ("pyproject.toml", "[project]\nname = \"whole\"\n"),
        ("acme/__init__.py", ""),
        ("acme/engine.py", "def run(): pass\n"),
        ("tools/run.py", "from acme.engine import run\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("tools/run.py")),
        ends([function_in("acme/engine.py", "run")])
    );
}

#[test]
fn a_directory_holding_init_wins_over_a_module_file_of_the_same_name() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine.py", ""),
        ("app.py", "import engine\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/__init__.py")])
    );
}

#[test]
fn an_import_of_a_dotted_module_ends_at_that_module_alone() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/physics.py", ""),
        (
            "app.py",
            "import engine.physics\nimport engine.physics as physics\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/physics.py")])
    );
}

#[test]
fn a_directory_holding_python_files_but_no_init_is_a_namespace_package_and_ends_an_import_of_it() {
    let graph = inspection(&[
        ("engine/physics/body.py", ""),
        ("app.py", "import engine\nimport engine.physics\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([directory("engine"), directory("engine/physics")])
    );
}

#[test]
fn a_directory_holding_no_python_file_answers_no_import() {
    let inspection = inspection(&[
        ("docs/index.md", "# docs\n"),
        ("docs/api/usage.txt", "usage\n"),
        (
            "app.py",
            "import docs\nimport docs.api\nimport json\nfrom os import path\n",
        ),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn an_import_resolving_nowhere_lies_outside_the_repository_and_draws_nothing() {
    let inspection = inspection(&[
        ("engine/__init__.py", ""),
        (
            "app.py",
            "import requests\nfrom numpy import array\nimport engine.missing\nfrom .missing import x\n",
        ),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn an_import_found_under_one_own_root_wins_over_another_projects_module_of_that_name() {
    let graph = inspection(&[
        ("projects/a/pyproject.toml", "[project]\nname = \"a\"\n"),
        ("projects/a/src/utils.py", ""),
        ("projects/a/src/app/main.py", "import utils\n"),
        ("projects/b/pyproject.toml", "[project]\nname = \"b\"\n"),
        ("projects/b/src/utils.py", ""),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("projects/a/src/app/main.py")),
        ends([file("projects/a/src/utils.py")])
    );
}

#[test]
fn an_import_found_under_no_own_root_falls_through_to_the_remaining_roots() {
    let graph = inspection(&[
        ("projects/a/pyproject.toml", "[project]\nname = \"a\"\n"),
        ("projects/a/src/app/main.py", "import shared\n"),
        (
            "libs/common/pyproject.toml",
            "[project]\nname = \"common\"\n",
        ),
        ("libs/common/src/shared.py", ""),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("projects/a/src/app/main.py")),
        ends([file("libs/common/src/shared.py")])
    );
}

#[test]
fn an_import_found_under_two_own_roots_draws_nothing_and_declares_a_gap_at_the_importing_file() {
    let inspection = inspection(&[
        ("app/pyproject.toml", "[project]\nname = \"app\"\n"),
        ("app/utils.py", ""),
        ("app/src/utils.py", ""),
        ("app/src/main.py", "import utils\nimport helpers\n"),
        ("app/src/helpers.py", ""),
    ]);

    assert_eq!(
        ends_of(&inspection.graph, &file("app/src/main.py")),
        ends([file("app/src/helpers.py")]),
        "the ambiguous import draws nothing and the file's other imports stand"
    );
    assert_eq!(
        gaps(&inspection),
        [(
            "app/src/main.py",
            ambiguous(
                "utils",
                [
                    file_candidate("app/utils.py"),
                    file_candidate("app/src/utils.py")
                ]
            )
        )]
    );
}

#[test]
fn an_import_found_under_two_remaining_roots_draws_nothing_and_declares_a_gap_at_the_importing_file()
 {
    let inspection = inspection(&[
        ("a/pyproject.toml", "[project]\nname = \"a\"\n"),
        ("a/utils.py", ""),
        ("b/pyproject.toml", "[project]\nname = \"b\"\n"),
        ("b/utils/__init__.py", ""),
        ("c/pyproject.toml", "[project]\nname = \"c\"\n"),
        ("c/utils/helpers.py", ""),
        ("tools/run.py", "import utils\n"),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert_eq!(
        gaps(&inspection),
        [(
            "tools/run.py",
            ambiguous(
                "utils",
                [
                    file_candidate("a/utils.py"),
                    file_candidate("b/utils/__init__.py"),
                    ImportCandidate::Directory(DirectoryPath::new("c/utils").unwrap()),
                ]
            )
        )]
    );
}

#[test]
fn an_ambiguous_import_declares_one_gap_however_often_the_file_writes_it() {
    let inspection = inspection(&[
        ("a/pyproject.toml", "[project]\nname = \"a\"\n"),
        ("a/utils.py", "def helper(): pass\n"),
        ("b/pyproject.toml", "[project]\nname = \"b\"\n"),
        ("b/utils.py", "def helper(): pass\n"),
        (
            "tools/run.py",
            "import utils\nimport utils as u\nfrom utils import helper\n\ndef main():\n    import utils\n",
        ),
        ("tools/other.py", "import utils\n"),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    let candidates = || [file_candidate("a/utils.py"), file_candidate("b/utils.py")];
    assert_eq!(
        gaps(&inspection),
        [
            ("tools/other.py", ambiguous("utils", candidates())),
            ("tools/run.py", ambiguous("utils", candidates())),
        ]
    );
}

#[test]
fn ambiguity_is_judged_on_the_module_a_from_import_names() {
    let inspection = inspection(&[
        ("a/pyproject.toml", "[project]\nname = \"a\"\n"),
        ("a/pkg/__init__.py", ""),
        ("a/pkg/utils.py", "def helper(): pass\n"),
        ("b/pyproject.toml", "[project]\nname = \"b\"\n"),
        ("b/pkg/utils.py", ""),
        ("tools/run.py", "from pkg.utils import helper\n"),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert_eq!(
        gaps(&inspection),
        [(
            "tools/run.py",
            ambiguous(
                "pkg.utils",
                [
                    file_candidate("a/pkg/utils.py"),
                    file_candidate("b/pkg/utils.py")
                ]
            )
        )]
    );
}

#[test]
fn a_relative_import_resolves_from_the_importing_files_directory() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/body.py", "class Body: pass\n"),
        ("engine/world.py", "from .body import Body\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("engine/world.py")),
        ends([type_in("engine/body.py", "Body")])
    );
}

#[test]
fn each_dot_beyond_the_first_goes_one_directory_up() {
    let graph = inspection(&[
        ("engine/common/units.py", "def metres(): pass\n"),
        (
            "engine/physics/deep/body.py",
            "from ...common.units import metres\nfrom ..world import World\n",
        ),
        ("engine/physics/world.py", "class World: pass\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("engine/physics/deep/body.py")),
        ends([
            function_in("engine/common/units.py", "metres"),
            type_in("engine/physics/world.py", "World"),
        ])
    );
}

#[test]
fn from_dot_import_a_name_ends_at_the_sibling_module_of_that_name() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/body.py", ""),
        ("engine/world.py", "from . import body\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("engine/world.py")),
        ends([file("engine/body.py")])
    );
}

#[test]
fn from_two_dots_import_a_name_ends_at_the_module_of_that_name_in_the_parent_directory() {
    let graph = inspection(&[
        ("engine/__init__.py", "def configure(): pass\n"),
        ("engine/units.py", ""),
        ("engine/physics/__init__.py", ""),
        (
            "engine/physics/body.py",
            "from .. import units, configure\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("engine/physics/body.py")),
        ends([
            file("engine/units.py"),
            function_in("engine/__init__.py", "configure"),
        ])
    );
}

#[test]
fn a_relative_import_resolves_under_no_root() {
    let inspection = inspection(&[
        ("utils.py", "def helper(): pass\n"),
        ("app/main.py", "from .utils import helper\n"),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_relative_import_climbing_above_the_repository_root_draws_nothing() {
    let inspection = inspection(&[
        ("utils.py", ""),
        (
            "app/main.py",
            "from ... import utils\nfrom ...utils import helper\n",
        ),
    ]);

    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn from_a_module_import_a_declared_name_ends_at_that_declaration_alone() {
    let graph = inspection(&[
        ("engine/body.py", "class Body: pass\ndef make(): pass\n"),
        ("app.py", "from engine.body import Body, make as build\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            type_in("engine/body.py", "Body"),
            function_in("engine/body.py", "make"),
        ])
    );
}

#[test]
fn from_a_module_import_an_underscore_name_ends_at_the_modules_file() {
    let graph = inspection(&[
        ("engine/body.py", "def _scale(): pass\n"),
        ("engine/_scale.py", ""),
        ("engine/__init__.py", "def _private(): pass\n"),
        ("engine/_private.py", ""),
        (
            "app.py",
            "from engine.body import _scale\nfrom engine import _private\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/body.py"), file("engine/__init__.py")])
    );
}

#[test]
fn from_a_package_import_a_submodule_ends_at_the_submodule() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/body.py", ""),
        ("engine/physics/__init__.py", ""),
        ("engine/units/metric.py", ""),
        ("app.py", "from engine import body, physics, units\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            file("engine/body.py"),
            file("engine/physics/__init__.py"),
            directory("engine/units"),
        ])
    );
}

#[test]
fn a_declaration_of_the_package_init_wins_over_a_submodule_of_the_same_name() {
    let graph = inspection(&[
        ("engine/__init__.py", "def body(): pass\n"),
        ("engine/body.py", ""),
        ("app.py", "from engine import body\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([function_in("engine/__init__.py", "body")])
    );
}

#[test]
fn from_a_module_import_a_name_it_does_not_declare_ends_at_the_module() {
    let graph = inspection(&[
        ("engine/body.py", "GRAVITY = 9.81\n"),
        ("app.py", "from engine.body import GRAVITY\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/body.py")])
    );
}

#[test]
fn a_statement_with_a_name_reaching_nothing_more_specific_ends_at_the_module_as_well() {
    let graph = inspection(&[
        ("engine/__init__.py", "class Engine: pass\nGRAVITY = 9.81\n"),
        ("engine/body.py", ""),
        ("app.py", "from engine import Engine, body, GRAVITY\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            type_in("engine/__init__.py", "Engine"),
            file("engine/body.py"),
            file("engine/__init__.py"),
        ])
    );
}

#[test]
fn from_a_namespace_package_import_a_name_that_is_no_submodule_ends_at_its_directory() {
    let graph = inspection(&[
        ("engine/physics/body.py", ""),
        ("app.py", "from engine.physics import body, gravity\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/physics/body.py"), directory("engine/physics")])
    );
}

#[test]
fn a_star_import_ends_at_the_module() {
    let graph = inspection(&[
        ("engine/body.py", "class Body: pass\n"),
        ("engine/world.py", "from .body import *\n"),
        ("app.py", "from engine.body import *\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/body.py")])
    );
    assert_eq!(
        ends_of(&graph, &file("engine/world.py")),
        ends([file("engine/body.py")])
    );
}

#[test]
fn an_import_starts_at_its_file_wherever_in_the_file_it_is_written() {
    let graph = inspection(&[
        ("engine/body.py", ""),
        ("engine/world.py", ""),
        ("engine/fast.py", ""),
        ("engine/units.py", ""),
        (
            "app.py",
            "from typing import TYPE_CHECKING\n\
             if TYPE_CHECKING:\n    import engine.body\n\
             try:\n    import engine.fast\nexcept ImportError:\n    pass\n\
             class App:\n    def run(self):\n        import engine.world\n\
             def main():\n    from engine import units\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            file("engine/body.py"),
            file("engine/fast.py"),
            file("engine/world.py"),
            file("engine/units.py"),
        ])
    );
    assert!(ends_of(&graph, &type_in("app.py", "App")).is_empty());
    assert!(ends_of(&graph, &function_in("app.py", "main")).is_empty());
}

#[test]
fn an_import_of_the_importing_file_or_of_its_own_declarations_draws_nothing() {
    let graph = inspection(&[
        ("engine/__init__.py", "from engine import Engine\nclass Engine: pass\n"),
        (
            "engine/body.py",
            "import engine.body\nfrom engine.body import Body, GRAVITY\nclass Body: pass\nGRAVITY = 1\n",
        ),
    ])
    .graph;

    assert!(
        dependencies(&graph).is_empty(),
        "{:?}",
        dependencies(&graph)
    );
}

#[test]
fn an_import_ending_at_a_directory_that_holds_the_importing_file_draws_nothing() {
    let graph = inspection(&[(
        "engine/physics/body.py",
        "import engine\nimport engine.physics\nfrom . import gravity\n",
    )])
    .graph;

    assert!(
        dependencies(&graph).is_empty(),
        "{:?}",
        dependencies(&graph)
    );
}

#[test]
fn a_dotted_path_where_a_from_import_takes_a_name_ends_at_the_module() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/physics/body.py", ""),
        ("app.py", "from engine import physics.body\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/__init__.py")])
    );
}

#[test]
fn an_import_carries_the_python_analyzer_as_its_origin() {
    let graph = inspection(&[("engine/body.py", ""), ("app.py", "import engine.body\n")]).graph;

    let relation = graph
        .relations()
        .find(|relation| relation.kind == RelationKind::DependsOn)
        .expect("the import is drawn");
    assert_eq!(
        graph.origins(relation),
        &BTreeSet::from([DependencyOrigin {
            analyzer: AnalyzerName::new("Python").unwrap(),
            kind: DependencyKind::Import,
        }])
    );
}

#[test]
fn a_name_an_init_file_imports_is_importable_from_its_package_and_ends_at_the_declaration_behind_it()
 {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .impl import Foo\n"),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/impl.py", "Foo")])
    );
}

#[test]
fn a_passed_on_name_is_followed_through_any_number_of_files() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from pkg.api import Foo\n"),
        ("pkg/api.py", "from .impl import Foo\n"),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/impl.py", "Foo")])
    );
}

#[test]
fn a_name_passed_on_under_an_alias_is_importable_by_the_alias() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .impl import Foo as Bar\n"),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Bar\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/impl.py", "Foo")])
    );
}

#[test]
fn a_module_a_file_imports_from_its_package_is_passed_on_as_that_module() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from . import impl\n"),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("app.py", "from pkg import impl\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("pkg/impl.py")])
    );
}

#[test]
fn a_module_imported_under_an_alias_is_passed_on_under_the_alias() {
    let graph = inspection(&[
        ("engine/physics/__init__.py", ""),
        ("engine/physics/body.py", ""),
        ("facade.py", "import engine.physics.body as body\n"),
        ("app.py", "from facade import body\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/physics/body.py")])
    );
}

#[test]
fn a_dotted_module_imported_without_an_alias_passes_on_its_first_segment_as_that_module() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/body.py", ""),
        ("facade.py", "import engine.body\n"),
        ("app.py", "from facade import engine\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/__init__.py")])
    );
}

#[test]
fn an_own_declaration_wins_over_a_name_the_file_passes_on() {
    let graph = inspection(&[
        (
            "pkg/__init__.py",
            "from .impl import Foo\nclass Foo: pass\n",
        ),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/__init__.py", "Foo")])
    );
}

#[test]
fn a_passed_on_name_wins_over_a_submodule_of_the_same_name() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .impl import util\n"),
        ("pkg/impl.py", "def util(): pass\n"),
        ("pkg/util.py", ""),
        ("app.py", "from pkg import util\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([function_in("pkg/impl.py", "util")])
    );
}

#[test]
fn a_star_import_passes_on_every_public_declaration_of_its_module() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .impl import *\n"),
        ("pkg/impl.py", "class Foo: pass\ndef make(): pass\n"),
        ("app.py", "from pkg import Foo, make\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            type_in("pkg/impl.py", "Foo"),
            function_in("pkg/impl.py", "make")
        ])
    );
}

#[test]
fn a_star_import_passes_on_no_name_starting_with_an_underscore() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .impl import *\n"),
        (
            "pkg/impl.py",
            "def _hidden(): pass\nfrom .other import _Inner\n",
        ),
        ("pkg/other.py", "class _Inner: pass\n"),
        ("app.py", "from pkg import _hidden, _Inner\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("pkg/__init__.py")])
    );
}

#[test]
fn a_star_import_is_followed_through_another_star_import() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .api import *\n"),
        ("pkg/api.py", "from .impl import *\n"),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/impl.py", "Foo")])
    );
}

#[test]
fn a_star_import_passes_on_the_names_its_module_passes_on() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .api import *\n"),
        ("pkg/api.py", "from .impl import Foo\n"),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/impl.py", "Foo")])
    );
}

#[test]
fn an_explicit_binding_wins_over_a_star_import_written_before_it() {
    let graph = inspection(&[
        (
            "pkg/__init__.py",
            "from .first import *\nfrom .second import Foo\n",
        ),
        ("pkg/first.py", "class Foo: pass\n"),
        ("pkg/second.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/second.py", "Foo")])
    );
}

#[test]
fn among_several_star_imports_the_first_in_source_order_that_has_the_name_answers() {
    let graph = inspection(&[
        (
            "pkg/__init__.py",
            "from .first import *\nfrom .second import *\nfrom .third import *\n",
        ),
        ("pkg/first.py", "class Other: pass\n"),
        ("pkg/second.py", "class Foo: pass\n"),
        ("pkg/third.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/second.py", "Foo")])
    );
}

#[test]
fn two_modules_passing_a_name_on_to_each_other_end_at_the_module_where_the_ring_closes() {
    let graph = inspection(&[
        ("a/__init__.py", "from b import Foo\n"),
        ("b/__init__.py", "from a import Foo\n"),
        ("app.py", "from a import Foo\n"),
        ("tool.py", "from b import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("a/__init__.py")])
    );
    assert_eq!(
        ends_of(&graph, &file("tool.py")),
        ends([file("b/__init__.py")])
    );
}

#[test]
fn a_ring_of_star_imports_gives_way_to_a_later_star_import_that_has_the_name() {
    let graph = inspection(&[
        ("a/__init__.py", "from b import *\nfrom a.impl import *\n"),
        ("a/impl.py", "class Foo: pass\n"),
        ("b/__init__.py", "from a import *\n"),
        ("app.py", "from a import Foo\n"),
        ("tool.py", "from b import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("a/impl.py", "Foo")])
    );
    assert_eq!(
        ends_of(&graph, &file("tool.py")),
        ends([type_in("a/impl.py", "Foo")])
    );
}

/// A lattice of star imports `depth` levels deep: each `m<i>.py` star-imports
/// `a<i>` and `b<i>`, both of which star-import `m<i+1>`, so the deepest
/// module, `m<depth>.py` holding `deepest`, lies at the end of 2^depth paths
/// from `m0`.
fn star_lattice(depth: usize, deepest: &str) -> Vec<(String, String)> {
    let mut files: Vec<(String, String)> = (0..depth)
        .flat_map(|level| {
            let below = format!("from m{} import *\n", level + 1);
            [
                (
                    format!("m{level}.py"),
                    format!("from a{level} import *\nfrom b{level} import *\n"),
                ),
                (format!("a{level}.py"), below.clone()),
                (format!("b{level}.py"), below),
            ]
        })
        .collect();
    files.push((format!("m{depth}.py"), deepest.to_owned()));
    files
}

#[test]
fn a_name_reached_through_a_deep_lattice_of_star_imports_ends_at_its_declaration() {
    let mut files = star_lattice(40, "class Deep:\n    pass\n");
    files.push((
        "app.py".to_owned(),
        "from m0 import *\n\ndef run():\n    Deep()\n".to_owned(),
    ));

    let graph = inspection_of(&files).graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([type_in("m40.py", "Deep")])
    );
}

#[test]
fn a_name_no_module_of_a_deep_lattice_of_star_imports_offers_draws_nothing() {
    let mut files = star_lattice(40, "class Deep:\n    pass\n");
    files.push((
        "app.py".to_owned(),
        "from m0 import *\n\ndef run():\n    missing()\n    print()\n    len()\n".to_owned(),
    ));

    let graph = inspection_of(&files).graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

#[test]
fn an_import_inside_a_function_or_class_passes_no_name_on() {
    let graph = inspection(&[
        (
            "pkg/__init__.py",
            "def load():\n    from .impl import Foo\n\
             class Holder:\n    from .impl import Bar\n",
        ),
        ("pkg/impl.py", "class Foo: pass\nclass Bar: pass\n"),
        ("app.py", "from pkg import Foo, Bar\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("pkg/__init__.py")])
    );
}

#[test]
fn an_import_inside_a_module_level_if_try_or_with_passes_its_name_on() {
    let graph = inspection(&[
        (
            "pkg/__init__.py",
            "if True:\n    from .impl import Foo\n\
             try:\n    from .impl import Bar\nexcept ImportError:\n    pass\n\
             with lock:\n    from .impl import make\n",
        ),
        (
            "pkg/impl.py",
            "class Foo: pass\nclass Bar: pass\ndef make(): pass\n",
        ),
        ("app.py", "from pkg import Foo, Bar, make\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            type_in("pkg/impl.py", "Foo"),
            type_in("pkg/impl.py", "Bar"),
            function_in("pkg/impl.py", "make"),
        ])
    );
}

#[test]
fn where_a_file_binds_a_name_twice_the_first_binding_is_passed_on() {
    let graph = inspection(&[
        (
            "pkg/__init__.py",
            "from .first import Foo\nfrom .second import Foo\n",
        ),
        ("pkg/first.py", "class Foo: pass\n"),
        ("pkg/second.py", "class Foo: pass\n"),
        ("app.py", "from pkg import Foo\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/first.py", "Foo")])
    );
}

#[test]
fn a_name_passed_on_from_outside_the_repository_ends_at_the_module_even_beside_a_submodule_of_that_name()
 {
    let graph = inspection(&[
        ("pkg/__init__.py", "from os import path\n"),
        ("pkg/path.py", ""),
        ("app.py", "from pkg import path\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("pkg/__init__.py")])
    );
}

#[test]
fn a_name_passed_on_from_an_ambiguous_module_ends_at_the_module_and_the_gap_stays_at_the_file_writing_it()
 {
    let inspection = inspection(&[
        ("a/pyproject.toml", "[project]\nname = \"a\"\n"),
        ("a/utils.py", "def helper(): pass\n"),
        ("b/pyproject.toml", "[project]\nname = \"b\"\n"),
        ("b/utils.py", "def helper(): pass\n"),
        ("pkg/__init__.py", "from utils import helper\n"),
        ("app.py", "from pkg import helper\n"),
    ]);

    assert_eq!(
        ends_of(&inspection.graph, &file("app.py")),
        ends([file("pkg/__init__.py")])
    );
    assert_eq!(
        gaps(&inspection),
        [(
            "pkg/__init__.py",
            ambiguous(
                "utils",
                [file_candidate("a/utils.py"), file_candidate("b/utils.py")]
            )
        )]
    );
}

#[test]
fn a_name_passed_on_that_its_module_does_not_declare_ends_at_that_module() {
    let graph = inspection(&[
        ("pkg/__init__.py", "from .settings import GRAVITY\n"),
        ("pkg/settings.py", "GRAVITY = 9.81\n"),
        ("app.py", "from pkg import GRAVITY\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("pkg/settings.py")])
    );
}

#[test]
fn a_statement_whose_names_all_reach_something_through_passing_on_ends_there_alone() {
    let graph = inspection(&[
        (
            "pkg/__init__.py",
            "from .impl import Foo\nfrom . import tools\n",
        ),
        ("pkg/impl.py", "class Foo: pass\n"),
        ("pkg/tools.py", ""),
        ("app.py", "from pkg import Foo, tools\n"),
        ("tool.py", "from pkg import Foo, GRAVITY\n"),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([type_in("pkg/impl.py", "Foo"), file("pkg/tools.py")])
    );
    assert_eq!(
        ends_of(&graph, &file("tool.py")),
        ends([type_in("pkg/impl.py", "Foo"), file("pkg/__init__.py")])
    );
}

/// A module of the package `engine` declaring the functions `make`, `build`,
/// `size` and `weigh` and the class `Body`.
const ENGINE_BODY: (&str, &str) = (
    "engine/body.py",
    "def make():\n    pass\n\ndef build():\n    pass\n\ndef size():\n    pass\n\ndef weigh():\n    pass\n\nclass Body:\n    def create(self):\n        pass\n",
);

fn in_body(name: &str) -> ElementId {
    function_in("engine/body.py", name)
}

#[test]
fn a_call_in_a_function_body_starts_at_the_function() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make\n\ndef run():\n    make()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_body("make")])
    );
}

#[test]
fn a_base_class_and_a_metaclass_start_at_the_class() {
    let graph = inspection(&[
        (
            "engine/kinds.py",
            "class Base:\n    pass\n\nclass Meta(type):\n    pass\n",
        ),
        (
            "app.py",
            "from engine.kinds import Base, Meta\n\nclass Car(Base, metaclass=Meta):\n    pass\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &type_in("app.py", "Car")),
        ends([
            type_in("engine/kinds.py", "Base"),
            type_in("engine/kinds.py", "Meta"),
        ])
    );
}

#[test]
fn a_decorator_called_or_not_starts_at_the_declaration_it_decorates() {
    let graph = inspection(&[
        (
            "engine/hooks.py",
            "def trace(function):\n    return function\n\ndef route(path):\n    return trace\n",
        ),
        (
            "app.py",
            "from engine.hooks import trace, route\n\n@trace\ndef run():\n    pass\n\n@route('/')\nclass Page:\n    pass\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([function_in("engine/hooks.py", "trace")])
    );
    assert_eq!(
        ends_of(&graph, &type_in("app.py", "Page")),
        ends([function_in("engine/hooks.py", "route")])
    );
}

#[test]
fn names_in_parameter_and_return_annotations_start_at_the_function_through_subscripts_and_unions() {
    let graph = inspection(&[
        (
            "engine/kinds.py",
            "class Body:\n    pass\nclass Unit:\n    pass\nclass Mass:\n    pass\nclass Force:\n    pass\n",
        ),
        (
            "app.py",
            "from typing import Optional\nfrom engine.kinds import Body, Unit, Mass\nimport engine.kinds as kinds\n\n\
             def weigh(items: list[Body], unit: Optional[Unit] = None) -> Mass | kinds.Force:\n    pass\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "weigh")),
        ends([
            type_in("engine/kinds.py", "Body"),
            type_in("engine/kinds.py", "Unit"),
            type_in("engine/kinds.py", "Mass"),
            type_in("engine/kinds.py", "Force"),
        ])
    );
}

#[test]
fn an_annotated_assignment_is_read_where_it_is_written() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import Body\n\nclass Car:\n    body: Body\n\ndef run():\n    spare: dict[str, Body] = {}\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &type_in("app.py", "Car")),
        ends([type_in("engine/body.py", "Body")])
    );
    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([type_in("engine/body.py", "Body")])
    );
}

#[test]
fn a_string_annotation_is_not_read() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import Body\n\ndef run(body: 'Body') -> \"Body\":\n    pass\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

#[test]
fn a_public_method_speaks_for_itself() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make\n\nclass Car:\n    def drive(self):\n        make()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "Car.drive")),
        ends([in_body("make")])
    );
    assert!(ends_of(&graph, &type_in("app.py", "Car")).is_empty());
}

#[test]
fn underscore_named_methods_and_the_rest_of_the_class_body_speak_as_the_class() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make, build, size\n\nclass Car:\n    WHEELS = size()\n\n\
             \x20   def __init__(self):\n        make()\n\n    def _helper(self):\n        build()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &type_in("app.py", "Car")),
        ends([in_body("make"), in_body("build"), in_body("size")])
    );
}

#[test]
fn top_level_code_speaks_as_the_file() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "import engine.body\nfrom engine.body import make\n\nmake()\nif __name__ == '__main__':\n    engine.body.build()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([file("engine/body.py"), in_body("make"), in_body("build")])
    );
}

#[test]
fn code_inside_an_underscore_named_function_or_class_speaks_as_the_file() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make, build\n\ndef _private():\n    make()\n\n\
             class _Hidden:\n    def run(self):\n        build()\n",
        ),
    ])
    .graph;

    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([
            (file("app.py"), in_body("make")),
            (file("app.py"), in_body("build")),
        ])
    );
}

#[test]
fn every_binding_of_a_name_bound_several_times_speaks_as_its_one_declaration() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make, build, size\n\n\
             if FAST:\n    def run():\n        make()\nelse:\n    def run():\n        build()\n\n\
             if FAST:\n    class Car:\n        def drive(self):\n            make()\n\
             else:\n    class Car:\n        def drive(self):\n            build()\n        def park(self):\n            size()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_body("make"), in_body("build")])
    );
    assert_eq!(
        ends_of(&graph, &function_in("app.py", "Car.drive")),
        ends([in_body("make"), in_body("build")])
    );
    assert_eq!(
        ends_of(&graph, &type_in("app.py", "Car")),
        ends([in_body("size")]),
        "a method only a later binding writes is no declaration and speaks as the class"
    );
}

#[test]
fn an_own_declaration_wins_over_a_top_level_import_of_the_same_name() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make\n\ndef make():\n    pass\n\ndef run():\n    make()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([function_in("app.py", "make")])
    );
}

#[test]
fn a_name_imported_under_an_alias_is_read_under_the_alias() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make as build_it\n\ndef run():\n    build_it()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_body("make")])
    );
}

#[test]
fn an_import_inside_a_function_binds_for_that_function_alone() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "def run():\n    from engine.body import make\n    import engine.body as body\n    make()\n    body.build()\n\n\
             def walk():\n    make()\n    body.build()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_body("make"), in_body("build")])
    );
    assert!(ends_of(&graph, &function_in("app.py", "walk")).is_empty());
}

#[test]
fn a_name_imported_inside_a_function_wins_there_over_an_own_declaration() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "def make():\n    pass\n\ndef run():\n    make()\n    from engine.body import make\n\ndef walk():\n    make()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_body("make")])
    );
    assert_eq!(
        ends_of(&graph, &function_in("app.py", "walk")),
        ends([function_in("app.py", "make")])
    );
}

#[test]
fn a_name_a_star_import_brings_in_ends_at_the_declaration_behind_it() {
    let graph = inspection(&[
        (
            "engine/body.py",
            "def make():\n    pass\n\ndef _hidden():\n    pass\n",
        ),
        (
            "app.py",
            "from engine.body import *\n\ndef run():\n    make()\n    _hidden()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_body("make")])
    );
}

#[test]
fn an_attribute_of_a_module_imported_under_an_alias_ends_inside_that_module() {
    let graph = inspection(&[
        ("engine/physics/body.py", "def go():\n    pass\n"),
        (
            "app.py",
            "import engine.physics.body as body\n\ndef run():\n    body.go()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([function_in("engine/physics/body.py", "go")])
    );
}

#[test]
fn a_dotted_name_after_a_plain_import_follows_the_submodules_to_the_name_inside_the_last() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/physics/__init__.py", ""),
        ("engine/physics/body.py", "def go():\n    pass\n"),
        (
            "app.py",
            "import engine.physics.body\n\ndef run():\n    engine.physics.body.go()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([function_in("engine/physics/body.py", "go")])
    );
}

#[test]
fn an_attribute_of_a_module_taken_by_a_from_import_ends_inside_that_module() {
    let graph = inspection(&[
        ("engine/__init__.py", ""),
        ("engine/body.py", "def go():\n    pass\n"),
        (
            "app.py",
            "from engine import body\n\ndef run():\n    body.go()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([function_in("engine/body.py", "go")])
    );
}

#[test]
fn a_module_a_function_uses_with_nothing_more_specific_after_it_is_the_end() {
    let graph = inspection(&[
        ("engine/body.py", "GRAVITY = 1\n"),
        (
            "app.py",
            "import engine.body as body\n\ndef run():\n    body.GRAVITY.scale()\n    body.missing()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([file("engine/body.py")])
    );
}

#[test]
fn a_method_called_on_a_parameter_or_a_local_draws_nothing() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "import engine.body as body\nimport engine.body as engine\n\n\
             class Car:\n    def drive(self, body):\n        body.make()\n        self.park()\n        engine = load()\n        engine.make()\n\n\
             \x20   def park(self):\n        pass\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "Car.drive")).is_empty());
    assert!(ends_of(&graph, &type_in("app.py", "Car")).is_empty());
}

#[test]
fn a_method_called_on_a_class_ends_at_the_class() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import Body\n\ndef run():\n    Body.create()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([type_in("engine/body.py", "Body")])
    );
}

#[test]
fn a_parameter_shadows_a_name_of_the_module() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make, build, size, weigh\n\n\
             def run(make, build: int = 0, *size, **weigh):\n    make()\n    build()\n    size()\n    weigh()\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

#[test]
fn a_local_assignment_shadows_a_name_even_where_it_is_used_before_the_assignment() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make\n\ndef run():\n    make()\n    make = 1\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

#[test]
fn every_way_a_function_binds_a_name_shadows_it() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make, build, size, weigh, Body\n\n\
             def run(items):\n    make()\n    build()\n    size()\n    weigh()\n    Body()\n    items()\n\
             \x20   first, (make, *rest) = 1, (2, 3)\n\
             \x20   with open() as build:\n        pass\n\
             \x20   try:\n        pass\n    except Exception as size:\n        pass\n\
             \x20   if (weigh := 1):\n        pass\n\
             \x20   class Body:\n        pass\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

/// Where the function `run` of `app.py` leads when it calls `make` of
/// `engine/body.py` and then writes `rest`.
fn run_calling_make_then(rest: &str) -> BTreeSet<ElementId> {
    let app = format!("from engine.body import make\n\ndef run(items):\n    make()\n{rest}");
    let graph = inspection(&[ENGINE_BODY, ("app.py", &app)]).graph;
    ends_of(&graph, &function_in("app.py", "run"))
}

#[test]
fn a_global_declaration_shadows_a_name() {
    assert!(run_calling_make_then("    global make\n").is_empty());
}

#[test]
fn a_nonlocal_declaration_shadows_a_name_in_the_function_declaring_it() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make\n\n\
             def run():\n    def inner():\n        nonlocal make\n        make()\n    return inner\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

#[test]
fn a_del_statement_shadows_a_name() {
    assert!(run_calling_make_then("    del make\n").is_empty());
}

#[test]
fn an_augmented_assignment_shadows_a_name() {
    assert!(run_calling_make_then("    make += 1\n").is_empty());
}

#[test]
fn a_for_target_shadows_a_name() {
    assert!(run_calling_make_then("    for make in items:\n        pass\n").is_empty());
}

#[test]
fn every_way_a_match_pattern_captures_a_name_shadows_it() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make, build, size, weigh, Body\n\n\
             def run(subject):\n    make()\n    build()\n    size()\n    weigh()\n    Body()\n\
             \x20   match subject:\n\
             \x20       case [make, *build]:\n            pass\n\
             \x20       case {'key': 1, **size}:\n            pass\n\
             \x20       case Shape(width=weigh) as Body:\n            pass\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

#[test]
fn a_dotted_value_in_a_match_pattern_binds_nothing() {
    let graph = inspection(&[
        (
            "shapes.py",
            "class Color:\n    pass\n\nclass Point:\n    pass\n",
        ),
        (
            "app.py",
            "from shapes import Color, Point\n\n\
             def run(subject):\n    Color()\n    Point()\n    match subject:\n        case Color.RED:\n            pass\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([type_in("shapes.py", "Color"), type_in("shapes.py", "Point")])
    );
}

#[test]
fn the_keyword_of_a_match_keyword_pattern_binds_nothing() {
    let graph = inspection(&[
        (
            "shapes.py",
            "class Color:\n    pass\n\nclass Point:\n    pass\n",
        ),
        (
            "app.py",
            "from shapes import Color, Point\n\n\
             def run(subject):\n    Color()\n    match subject:\n        case Point(Color=found):\n            pass\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([type_in("shapes.py", "Color"), type_in("shapes.py", "Point")])
    );
}

#[test]
fn the_key_of_a_match_mapping_pattern_binds_nothing() {
    let graph = inspection(&[
        (
            "shapes.py",
            "class Color:\n    pass\n",
        ),
        (
            "app.py",
            "from shapes import Color\n\n\
             def run(subject):\n    Color()\n    match subject:\n        case {Color.RED: found}:\n            pass\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([type_in("shapes.py", "Color")])
    );
}

#[test]
fn a_comprehension_variable_shadows_a_name_inside_the_comprehension_alone() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make\n\ndef run(makers):\n    return [make() for make in makers]\n\n\
             def walk(makers):\n    [make for make in makers]\n    make()\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
    assert_eq!(
        ends_of(&graph, &function_in("app.py", "walk")),
        ends([in_body("make")])
    );
}

#[test]
fn a_nested_function_sees_the_names_the_function_around_it_binds() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make, build\n\n\
             def run():\n    make = build\n    def inner():\n        make()\n        build()\n    return inner\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_body("build")])
    );
}

#[test]
fn what_a_class_body_binds_is_not_seen_by_its_methods() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import make\n\nclass Car:\n    make = None\n\n    def drive(self):\n        make()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "Car.drive")),
        ends([in_body("make")])
    );
}

#[test]
fn a_function_using_another_function_of_its_file_depends_on_it() {
    let graph = inspection(&[(
        "app.py",
        "def run():\n    walk()\n\ndef walk():\n    pass\n",
    )])
    .graph;

    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([(function_in("app.py", "run"), function_in("app.py", "walk"))])
    );
}

#[test]
fn a_method_using_a_function_of_its_file_depends_on_it() {
    let graph = inspection(&[(
        "app.py",
        "def helper():\n    pass\n\nclass Car:\n    def drive(self):\n        helper()\n",
    )])
    .graph;

    assert_eq!(
        dependencies(&graph),
        BTreeSet::from([(
            function_in("app.py", "Car.drive"),
            function_in("app.py", "helper")
        )])
    );
}

#[test]
fn a_declaration_using_itself_its_class_or_a_private_name_of_its_file_draws_nothing() {
    let graph = inspection(&[(
        "app.py",
        "class Car:\n    def clone(self) -> Car:\n        return Car()\n\n    def again(self):\n        return Car.again()\n\n\
         def run():\n    run()\n    _helper()\n\ndef _helper():\n    pass\n",
    )])
    .graph;

    assert!(
        dependencies(&graph).is_empty(),
        "{:?}",
        dependencies(&graph)
    );
}

#[test]
fn a_use_of_a_private_declaration_of_another_file_ends_at_that_file() {
    let graph = inspection(&[
        ("engine/body.py", "def _helper():\n    pass\n"),
        (
            "app.py",
            "from engine.body import _helper\n\ndef run():\n    _helper()\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([file("engine/body.py")])
    );
}

#[test]
fn a_name_imported_from_outside_the_repository_draws_nothing() {
    let graph = inspection(&[(
        "app.py",
        "import numpy as np\nfrom requests import get\n\ndef run() -> np.ndarray:\n    np.array()\n    get()\n",
    )])
    .graph;

    assert!(
        dependencies(&graph).is_empty(),
        "{:?}",
        dependencies(&graph)
    );
}

#[test]
fn a_use_through_a_passed_on_name_ends_at_the_declaration_behind_it() {
    let graph = inspection(&[
        ("engine/__init__.py", "from .body import Body\n"),
        ("engine/body.py", "class Body:\n    pass\n"),
        (
            "app.py",
            "from engine import Body\nimport engine\n\ndef run():\n    Body()\n\ndef walk():\n    engine.Body()\n",
        ),
    ])
    .graph;

    for user in ["run", "walk"] {
        assert_eq!(
            ends_of(&graph, &function_in("app.py", user)),
            ends([type_in("engine/body.py", "Body")]),
            "{user}"
        );
    }
}

#[test]
fn a_name_where_it_may_mean_any_value_is_not_read() {
    let graph = inspection(&[
        ENGINE_BODY,
        (
            "app.py",
            "from engine.body import Body, make\n\ndef run():\n    use(Body, key=make)\n    factory = make\n    print(Body.size)\n    return Body\n",
        ),
    ])
    .graph;

    assert!(ends_of(&graph, &function_in("app.py", "run")).is_empty());
}

#[test]
fn an_isinstance_check_an_except_clause_and_a_raise_name_classes() {
    let graph = inspection(&[
        (
            "engine/errors.py",
            "class Broken(Exception):\n    pass\nclass Lost(Exception):\n    pass\nclass Shape:\n    pass\nclass Round:\n    pass\n",
        ),
        (
            "app.py",
            "from engine.errors import Broken, Lost, Shape, Round\n\n\
             def run(item):\n    if isinstance(item, (Shape, Round)):\n        raise Broken\n    try:\n        pass\n    except Lost as error:\n        raise error\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends(["Broken", "Lost", "Shape", "Round"].map(|name| type_in("engine/errors.py", name)))
    );
}

/// A module of the package `engine` declaring the classes `Shape` and
/// `Round`.
const ENGINE_SHAPES: (&str, &str) = (
    "engine/shapes.py",
    "class Shape:\n    pass\n\nclass Round:\n    pass\n",
);

fn in_shapes(name: &str) -> ElementId {
    type_in("engine/shapes.py", name)
}

#[test]
fn an_issubclass_check_names_a_class() {
    let graph = inspection(&[
        ENGINE_SHAPES,
        (
            "app.py",
            "from engine.shapes import Shape\n\ndef run(kind):\n    return issubclass(kind, Shape)\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_shapes("Shape")])
    );
}

#[test]
fn a_match_class_pattern_names_a_class() {
    let graph = inspection(&[
        ENGINE_SHAPES,
        (
            "app.py",
            "from engine.shapes import Shape\n\n\
             def run(item):\n    match item:\n        case Shape(size=0):\n            pass\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_shapes("Shape")])
    );
}

#[test]
fn the_names_on_the_right_of_a_type_alias_statement_are_read() {
    let graph = inspection(&[
        ENGINE_SHAPES,
        (
            "app.py",
            "import engine.shapes as shapes\n\ntype Shapes = list[shapes.Shape] | shapes.Round\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &file("app.py")),
        ends([
            file("engine/shapes.py"),
            in_shapes("Shape"),
            in_shapes("Round")
        ])
    );
}

#[test]
fn the_bound_of_a_type_parameter_is_read() {
    let graph = inspection(&[
        ENGINE_SHAPES,
        (
            "app.py",
            "from engine.shapes import Shape\n\ndef run[T: Shape](item: T) -> T:\n    return item\n",
        ),
    ])
    .graph;

    assert_eq!(
        ends_of(&graph, &function_in("app.py", "run")),
        ends([in_shapes("Shape")])
    );
}

#[test]
fn a_name_used_several_times_is_one_dependency() {
    let structure = analyze(
        &PythonSourceAnalyzer,
        &sources(&[
            ENGINE_BODY,
            (
                "app.py",
                "from engine.body import make\n\ndef run():\n    make()\n    make()\n",
            ),
        ]),
    )
    .expect("the machine starts threads");

    assert_eq!(
        structure.dependencies.len(),
        2,
        "{:?}",
        structure.dependencies
    );
}
