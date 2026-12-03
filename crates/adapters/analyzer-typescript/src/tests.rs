use std::collections::BTreeSet;

use cutaway_architecture::{
    AnalyzerName, ArchitectureGraph, Colour, DeclarationKind, DependencyKind, DependencyOrigin,
    ElementId, ElementKind, ElementName, Mark, MarkLabel, PackageName, RelationKind,
};
use cutaway_inspection::ports::progress::Unobserved;
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DeclarationRef, DeclaredEnd, Dependency, DependencyEnd, DependencyStart,
    GapReason, OtherManifests, SourceStructure,
};
use cutaway_inspection::ports::source_tree::{
    DirectoryPath, ProjectName, SourceFile, SourcePath, SourceTree, SourceTreeError,
};
use cutaway_inspection::{Inspection, inspect};

use crate::TypeScriptSourceAnalyzer;

fn sources(files: &[(&str, &str)]) -> Vec<SourceFile> {
    files
        .iter()
        .map(|(path, contents)| SourceFile {
            path: SourcePath::new(*path).unwrap(),
            contents: contents.as_bytes().to_vec(),
        })
        .collect()
}

fn analyze(files: &[(&str, &str)]) -> SourceStructure {
    cutaway_inspection::analyze(&TypeScriptSourceAnalyzer, &sources(files))
        .expect("the machine starts threads")
}

/// Everywhere the analyzer could not read what the sources hold.
fn gaps(files: &[(&str, &str)]) -> Vec<AnalysisGap> {
    analyze(files).gaps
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
        &[&TypeScriptSourceAnalyzer],
        &Unobserved,
    )
    .expect("the sources inspect")
}

fn inspected(files: &[(&str, &str)]) -> ArchitectureGraph {
    inspection(files).graph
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

/// What stands in a file, as kinds and names.
fn declarations_in(graph: &ArchitectureGraph, file: &ElementId) -> BTreeSet<(ElementKind, String)> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::Contains && relation.from == *file)
        .map(|relation| {
            let element = graph
                .element(&relation.to)
                .expect("the graph holds both ends");
            (element.kind(), element.name().as_str().to_owned())
        })
        .collect()
}

fn dependencies(graph: &ArchitectureGraph) -> Vec<(ElementId, ElementId)> {
    graph
        .relations()
        .filter(|relation| relation.kind == RelationKind::DependsOn)
        .map(|relation| (relation.from.clone(), relation.to.clone()))
        .collect()
}

fn depends(graph: &ArchitectureGraph, from: &ElementId, to: &ElementId) -> bool {
    dependencies(graph).contains(&(from.clone(), to.clone()))
}

fn marks_of(graph: &ArchitectureGraph, directory: &ElementId) -> BTreeSet<Mark> {
    graph
        .element(directory)
        .expect("the tree holds the directory")
        .marks()
        .clone()
}

fn npm_package(name: &str) -> Mark {
    Mark {
        analyzer: AnalyzerName::new("TypeScript").unwrap(),
        label: MarkLabel::new("npm package").unwrap(),
        package: PackageName::new(name).unwrap(),
        colour: Colour {
            red: 224,
            green: 108,
            blue: 117,
        },
    }
}

const MANIFEST_APP: (&str, &str) = (
    "packages/app/package.json",
    r#"{"name":"app","main":"src/index.ts"}"#,
);
const MANIFEST_CORE: (&str, &str) = (
    "packages/core/package.json",
    r#"{"name":"core","main":"src/index.ts"}"#,
);

#[test]
fn a_package_is_a_mark_on_its_manifests_directory_and_no_element() {
    let graph = inspected(&[
        ("package.json", r#"{"workspaces":["packages/*"]}"#),
        (
            "packages/engine/package.json",
            r#"{"name":"@acme/physics"}"#,
        ),
        MANIFEST_CORE,
    ]);

    let engine = graph.element(&directory("packages/engine")).unwrap();
    assert_eq!(engine.kind(), ElementKind::Directory);
    assert_eq!(
        engine.name().as_str(),
        "engine",
        "the mark gives the directory no other name"
    );
    assert_eq!(
        engine.marks(),
        &BTreeSet::from([npm_package("@acme/physics")])
    );
    assert_eq!(
        marks_of(&graph, &directory("packages/core")),
        BTreeSet::from([npm_package("core")])
    );
    assert!(
        graph
            .elements()
            .all(|element| matches!(element.kind(), ElementKind::Directory | ElementKind::File)),
        "nothing but the tree stands for a package"
    );
}

#[test]
fn a_manifest_without_a_name_contributes_nothing() {
    assert_eq!(
        analyze(&[("package.json", r#"{"private":true,"version":"1.0.0"}"#)]),
        SourceStructure::default()
    );
}

#[test]
fn a_root_manifest_marks_the_root() {
    let graph = inspected(&[
        ("package.json", r#"{"name":"whole","main":"index.ts"}"#),
        MANIFEST_APP,
    ]);

    assert_eq!(
        marks_of(&graph, &ElementId::root()),
        BTreeSet::from([npm_package("whole")])
    );
    assert_eq!(
        marks_of(&graph, &directory("packages/app")),
        BTreeSet::from([npm_package("app")]),
        "a package inside another's directory marks its own directory alone"
    );
}

#[test]
fn a_source_file_stands_as_a_file_and_holds_its_exported_declarations() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/utils/date.ts",
            "export const now = () => 1;\n",
        ),
    ]);

    let date = graph
        .element(&file("packages/app/src/utils/date.ts"))
        .unwrap();
    assert_eq!(date.kind(), ElementKind::File);
    assert_eq!(date.name().as_str(), "date.ts");
    assert_eq!(
        holder(
            &graph,
            &function_in("packages/app/src/utils/date.ts", "now")
        ),
        Some(file("packages/app/src/utils/date.ts"))
    );
}

#[test]
fn the_directories_of_a_package_come_from_the_tree() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "export const a = () => 1;\n"),
        ("packages/app/src/b.ts", "export const b = () => 1;\n"),
    ]);

    let src = graph.element(&directory("packages/app/src")).unwrap();
    assert_eq!(
        src.kind(),
        ElementKind::Directory,
        "a TypeScript directory is organization the author chose, and the \
         language reads nothing into it"
    );
    assert!(src.marks().is_empty());
    assert_eq!(
        holder(&graph, &directory("packages/app/src")),
        Some(directory("packages/app"))
    );
    assert_eq!(
        holder(&graph, &file("packages/app/src/a.ts")),
        Some(directory("packages/app/src"))
    );
}

#[test]
fn declarations_and_imports_name_their_file_whatever_holds_it() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/widgets/a.ts",
            "import { Widget } from \"./b\";\nexport function use() {}\n",
        ),
        ("packages/app/src/widgets/b.ts", "export class Widget {}\n"),
    ]);

    assert_eq!(
        holder(&graph, &function_in("packages/app/src/widgets/a.ts", "use")),
        Some(file("packages/app/src/widgets/a.ts"))
    );
    assert!(depends(
        &graph,
        &file("packages/app/src/widgets/a.ts"),
        &type_in("packages/app/src/widgets/b.ts", "Widget")
    ));
}

#[test]
fn everything_the_analyzer_reads_carries_its_name() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import { Widget } from \"./b\";\n"),
        ("packages/app/src/b.ts", "export class Widget {}\n"),
    ]);

    assert_eq!(
        graph
            .element(&type_in("packages/app/src/b.ts", "Widget"))
            .unwrap()
            .analyzer()
            .map(AnalyzerName::as_str),
        Some("TypeScript")
    );
    let relation = graph
        .relations()
        .find(|relation| relation.kind == RelationKind::DependsOn)
        .expect("the import is a dependency");
    assert_eq!(
        graph.origins(relation),
        &BTreeSet::from([DependencyOrigin {
            analyzer: AnalyzerName::new("TypeScript").unwrap(),
            kind: DependencyKind::Import,
        }])
    );
}

#[test]
fn code_in_a_packages_entry_file_starts_at_that_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/index.ts",
            "import { build } from \"./b\";\nbuild();\nexport function go() {\n  build();\n}\n",
        ),
        ("packages/app/src/b.ts", "export function build() {}\n"),
    ]);

    assert!(depends(
        &graph,
        &file("packages/app/src/index.ts"),
        &function_in("packages/app/src/b.ts", "build")
    ));
    assert!(depends(
        &graph,
        &function_in("packages/app/src/index.ts", "go"),
        &function_in("packages/app/src/b.ts", "build")
    ));
    assert_eq!(
        holder(&graph, &function_in("packages/app/src/index.ts", "go")),
        Some(file("packages/app/src/index.ts")),
        "the entry file holds its declarations like any other file"
    );
}

#[test]
fn a_named_import_of_a_package_ends_at_the_declaration_behind_its_entry() {
    let graph = inspected(&[
        MANIFEST_APP,
        MANIFEST_CORE,
        (
            "packages/app/src/index.ts",
            "import { Session } from \"core\";\n",
        ),
        (
            "packages/core/src/index.ts",
            "export { Session } from \"./thing\";\n",
        ),
        ("packages/core/src/thing.ts", "export class Session {}\n"),
    ]);

    assert_eq!(
        dependencies(&graph)
            .into_iter()
            .filter(|(from, _)| *from == file("packages/app/src/index.ts"))
            .collect::<Vec<_>>(),
        [(
            file("packages/app/src/index.ts"),
            type_in("packages/core/src/thing.ts", "Session")
        )],
        "the declaration is the most specific end, so the entry file is none"
    );
}

#[test]
fn a_side_effect_import_of_a_package_ends_at_its_entry_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        MANIFEST_CORE,
        ("packages/app/src/index.ts", "import \"core\";\n"),
        ("packages/core/src/index.ts", "export class Session {}\n"),
    ]);

    assert_eq!(
        dependencies(&graph),
        [(
            file("packages/app/src/index.ts"),
            file("packages/core/src/index.ts")
        )]
    );
}

#[test]
fn an_import_of_a_name_the_entry_keeps_internal_ends_at_the_entry_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        MANIFEST_CORE,
        (
            "packages/app/src/index.ts",
            "import { secret } from \"core\";\n",
        ),
        (
            "packages/core/src/index.ts",
            "function secret() {}\nexport class Session {}\n",
        ),
    ]);

    assert_eq!(
        dependencies(&graph),
        [(
            file("packages/app/src/index.ts"),
            file("packages/core/src/index.ts")
        )]
    );
}

#[test]
fn a_main_field_naming_the_built_output_finds_the_typescript_source() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/core/package.json",
            r#"{"name":"core","main":"./index.js"}"#,
        ),
        ("packages/core/index.ts", "export class Session {}\n"),
        ("packages/app/src/index.ts", "import \"core\";\n"),
    ]);

    assert_eq!(
        dependencies(&graph),
        [(
            file("packages/app/src/index.ts"),
            file("packages/core/index.ts")
        )]
    );
}

#[test]
fn an_import_of_a_package_with_no_entry_file_ends_at_its_directory() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/core/package.json",
            r#"{"name":"core","main":"dist/index.js"}"#,
        ),
        ("packages/core/lib/session.ts", "export class Session {}\n"),
        (
            "packages/app/src/index.ts",
            "import { Session } from \"core\";\n",
        ),
    ]);

    assert_eq!(
        dependencies(&graph),
        [(
            file("packages/app/src/index.ts"),
            directory("packages/core")
        )]
    );
}

#[test]
fn a_subpath_import_ends_at_the_file_it_names() {
    let graph = inspected(&[
        MANIFEST_APP,
        MANIFEST_CORE,
        ("packages/app/src/index.ts", "import \"core/src/thing\";\n"),
        ("packages/core/src/index.ts", ""),
        ("packages/core/src/thing.ts", "export class Session {}\n"),
    ]);

    assert_eq!(
        dependencies(&graph),
        [(
            file("packages/app/src/index.ts"),
            file("packages/core/src/thing.ts")
        )]
    );
}

#[test]
fn a_subpath_naming_no_file_ends_at_the_package_directory() {
    let graph = inspected(&[
        MANIFEST_APP,
        MANIFEST_CORE,
        ("packages/app/src/index.ts", "import \"core/missing\";\n"),
        ("packages/core/src/index.ts", ""),
    ]);

    assert_eq!(
        dependencies(&graph),
        [(
            file("packages/app/src/index.ts"),
            directory("packages/core")
        )]
    );
}

const LEFT_UTIL: (&str, &str) = ("packages/left/package.json", r#"{"name":"util"}"#);
const RIGHT_UTIL: (&str, &str) = ("packages/right/package.json", r#"{"name":"util"}"#);

#[test]
fn a_package_name_two_packages_share_draws_nothing_and_declares_a_gap_at_each_manifest() {
    let inspection = inspection(&[
        MANIFEST_APP,
        LEFT_UTIL,
        ("packages/left/index.ts", "export class Left {}\n"),
        RIGHT_UTIL,
        ("packages/right/index.ts", "export class Right {}\n"),
        (
            "packages/app/src/index.ts",
            "import { Left } from \"util\";\nimport \"util/index\";\n",
        ),
        (
            "packages/app/src/other.ts",
            "import * as util from \"util\";\nexport const make = () => new util.Right();\n",
        ),
    ]);

    assert!(
        dependencies(&inspection.graph).is_empty(),
        "nothing tells which util an import means: {:?}",
        dependencies(&inspection.graph)
    );
    let shared = |others: &str| GapReason::SharedPackageName {
        name: PackageName::new("util").unwrap(),
        others: OtherManifests::new([path(others)]).unwrap(),
    };
    let declared: Vec<_> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.analyzer.as_str(), gap.path.as_str(), gap.reason.clone()))
        .collect();
    assert_eq!(
        declared,
        [
            (
                "TypeScript",
                "packages/left/package.json",
                shared("packages/right/package.json")
            ),
            (
                "TypeScript",
                "packages/right/package.json",
                shared("packages/left/package.json")
            ),
        ],
        "one gap at each manifest, however many imports name the package"
    );
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/left")),
        BTreeSet::from([npm_package("util")]),
        "a shared name still marks every directory it declares"
    );
}

#[test]
fn two_packages_of_one_name_nothing_imports_declare_nothing() {
    let inspection = inspection(&[
        MANIFEST_APP,
        LEFT_UTIL,
        RIGHT_UTIL,
        ("packages/app/src/index.ts", "import \"./b\";\n"),
        ("packages/app/src/b.ts", ""),
    ]);

    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/left")),
        BTreeSet::from([npm_package("util")])
    );
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/right")),
        BTreeSet::from([npm_package("util")])
    );
}

fn declared_by_typescript() -> BTreeSet<DependencyOrigin> {
    BTreeSet::from([DependencyOrigin {
        analyzer: AnalyzerName::new("TypeScript").unwrap(),
        kind: DependencyKind::Declared,
    }])
}

fn imported_by_typescript() -> BTreeSet<DependencyOrigin> {
    BTreeSet::from([DependencyOrigin {
        analyzer: AnalyzerName::new("TypeScript").unwrap(),
        kind: DependencyKind::Import,
    }])
}

/// The origins of the dependency of `from` on `to`.
fn origins(
    graph: &ArchitectureGraph,
    from: &ElementId,
    to: &ElementId,
) -> BTreeSet<DependencyOrigin> {
    let relation = graph
        .relations()
        .find(|relation| {
            relation.kind == RelationKind::DependsOn && relation.from == *from && relation.to == *to
        })
        .expect("the dependency is drawn");
    graph.origins(relation).clone()
}

fn manifest_depending(sections: &str) -> (&'static str, String) {
    (
        "packages/app/package.json",
        format!(r#"{{"name":"app",{sections}}}"#),
    )
}

/// What the wired application reads out of these sources, the manifest of
/// the app package written separately.
fn inspected_with(app: &(&str, String), files: &[(&str, &str)]) -> Inspection {
    let mut all = vec![(app.0, app.1.as_str())];
    all.extend_from_slice(files);
    inspection(&all)
}

#[test]
fn a_dependency_on_another_package_of_the_repository_runs_from_the_manifest_to_its_directory() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"core":"^1.0.0"}"#),
        &[MANIFEST_CORE],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/core")
        )]
    );
    assert_eq!(
        origins(
            &inspection.graph,
            &file("packages/app/package.json"),
            &directory("packages/core")
        ),
        declared_by_typescript()
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn every_dependency_section_counts_alike() {
    let inspection = inspected_with(
        &manifest_depending(
            r#""dependencies":{"a":"1"},"devDependencies":{"b":"1"},
               "peerDependencies":{"c":"1"},"optionalDependencies":{"d":"1"}"#,
        ),
        &[
            ("packages/a/package.json", r#"{"name":"a"}"#),
            ("packages/b/package.json", r#"{"name":"b"}"#),
            ("packages/c/package.json", r#"{"name":"c"}"#),
            ("packages/d/package.json", r#"{"name":"d"}"#),
        ],
    );

    assert_eq!(
        dependencies(&inspection.graph)
            .into_iter()
            .collect::<BTreeSet<_>>(),
        ["a", "b", "c", "d"]
            .into_iter()
            .map(|package| (
                file("packages/app/package.json"),
                directory(&format!("packages/{package}"))
            ))
            .collect()
    );
}

#[test]
fn a_file_entry_names_its_directory_by_path_whatever_its_key() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"anything":"file:../core/"}"#),
        &[MANIFEST_CORE],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/core")
        )]
    );
}

#[test]
fn a_link_entry_names_its_directory_by_path_whatever_its_key() {
    let inspection = inspected_with(
        &manifest_depending(r#""devDependencies":{"anything":"link:./../core"}"#),
        &[MANIFEST_CORE],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/core")
        )]
    );
}

#[test]
fn a_workspace_entry_is_matched_by_its_name() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"core":"workspace:*"}"#),
        &[MANIFEST_CORE],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/core")
        )]
    );
}

#[test]
fn a_version_range_a_tag_and_a_workspace_range_are_matched_by_name() {
    for specifier in ["^1.0.0", "latest", "workspace:^", "catalog:"] {
        let inspection = inspected_with(
            &manifest_depending(&format!(r#""dependencies":{{"core":"{specifier}"}}"#)),
            &[MANIFEST_CORE],
        );

        assert_eq!(
            dependencies(&inspection.graph),
            [(
                file("packages/app/package.json"),
                directory("packages/core")
            )],
            "{specifier}"
        );
    }
}

#[test]
fn a_workspace_alias_names_the_package_it_writes_not_its_key() {
    for specifier in ["workspace:core@*", "workspace:core@^1.0.0"] {
        let inspection = inspected_with(
            &manifest_depending(&format!(r#""dependencies":{{"app-core":"{specifier}"}}"#)),
            &[
                MANIFEST_CORE,
                ("packages/app-core/package.json", r#"{"name":"app-core"}"#),
            ],
        );

        assert_eq!(
            dependencies(&inspection.graph),
            [(
                file("packages/app/package.json"),
                directory("packages/core")
            )],
            "{specifier}"
        );
        assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
    }
}

#[test]
fn a_workspace_alias_of_a_scoped_package_names_the_whole_scoped_name() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"core":"workspace:@acme/core@*"}"#),
        &[(
            "packages/acme-core/package.json",
            r#"{"name":"@acme/core"}"#,
        )],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/acme-core")
        )]
    );
}

#[test]
fn a_workspace_path_names_its_directory_by_path_whatever_its_key() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"anything":"workspace:../core"}"#),
        &[MANIFEST_CORE],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/core")
        )]
    );
}

#[test]
fn every_workspace_range_is_matched_by_the_entrys_key() {
    for specifier in [
        "workspace:*",
        "workspace:^",
        "workspace:~",
        "workspace:^1.2.0",
    ] {
        let inspection = inspected_with(
            &manifest_depending(&format!(r#""dependencies":{{"core":"{specifier}"}}"#)),
            &[MANIFEST_CORE],
        );

        assert_eq!(
            dependencies(&inspection.graph),
            [(
                file("packages/app/package.json"),
                directory("packages/core")
            )],
            "{specifier}"
        );
    }
}

#[test]
fn an_alias_to_another_package_draws_nothing_even_when_its_key_is_a_package_of_the_repository() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"core":"npm:lodash@4"}"#),
        &[MANIFEST_CORE],
    );

    assert!(
        dependencies(&inspection.graph).is_empty(),
        "{:?}",
        dependencies(&inspection.graph)
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_git_url_or_hosted_specifier_draws_nothing_even_when_its_key_is_a_package_of_the_repository() {
    for specifier in [
        "git+ssh://git@github.com/acme/core.git",
        "git://github.com/acme/core.git#v1",
        "http://example.com/core.tgz",
        "https://example.com/core.tgz",
        "github:acme/core",
        "gitlab:acme/core",
        "bitbucket:acme/core",
        "gist:11081aaa281",
        "git@github.com:acme/core.git",
        "acme/core#main",
    ] {
        let inspection = inspected_with(
            &manifest_depending(&format!(r#""dependencies":{{"core":"{specifier}"}}"#)),
            &[MANIFEST_CORE],
        );

        assert!(
            dependencies(&inspection.graph).is_empty(),
            "{specifier}: {:?}",
            dependencies(&inspection.graph)
        );
        assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
    }
}

#[test]
fn a_tarball_path_draws_nothing_even_when_its_key_is_a_package_of_the_repository() {
    for specifier in ["file:../core.tgz", "../core.tar.gz", "./vendor/core.tar"] {
        let inspection = inspected_with(
            &manifest_depending(&format!(r#""dependencies":{{"core":"{specifier}"}}"#)),
            &[MANIFEST_CORE],
        );

        assert!(
            dependencies(&inspection.graph).is_empty(),
            "{specifier}: {:?}",
            dependencies(&inspection.graph)
        );
    }
}

#[test]
fn a_bare_relative_path_names_its_directory_whatever_its_key() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"anything":"../core"}"#),
        &[MANIFEST_CORE],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/core")
        )]
    );
}

#[test]
fn a_key_no_package_of_the_repository_carries_draws_nothing() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"left-pad":"1","react":"latest"}"#),
        &[MANIFEST_CORE],
    );

    assert!(dependencies(&inspection.graph).is_empty());
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_path_to_a_directory_holding_no_package_or_leaving_the_repository_draws_nothing() {
    let inspection = inspected_with(
        &manifest_depending(
            r#""dependencies":{"core":"file:../plain","far":"file:../../../elsewhere",
               "abs":"link:/opt/lib"}"#,
        ),
        &[MANIFEST_CORE, ("packages/plain/index.ts", "")],
    );

    assert!(
        dependencies(&inspection.graph).is_empty(),
        "a path names its directory, never the package its key happens to name: {:?}",
        dependencies(&inspection.graph)
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_manifest_naming_its_own_package_draws_nothing() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"app":"*"},"devDependencies":{"me":"file:."}"#),
        &[],
    );

    assert!(dependencies(&inspection.graph).is_empty());
}

#[test]
fn a_dependency_on_the_package_at_the_repository_root_ends_at_the_root() {
    let inspection = inspection(&[
        ("package.json", r#"{"name":"whole"}"#),
        (
            "packages/cli/package.json",
            r#"{"name":"cli","dependencies":{"whole":"*"},"devDependencies":{"up":"file:../.."}}"#,
        ),
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        [(file("packages/cli/package.json"), ElementId::root())]
    );
}

#[test]
fn a_manifest_declaring_no_package_still_declares_its_dependencies() {
    let inspection = inspection(&[
        (
            "package.json",
            r#"{"private":true,"devDependencies":{"core":"*"}}"#,
        ),
        MANIFEST_CORE,
    ]);

    assert_eq!(
        dependencies(&inspection.graph),
        [(file("package.json"), directory("packages/core"))]
    );
}

#[test]
fn a_manifest_entry_naming_a_name_two_packages_share_draws_nothing_and_declares_a_gap_at_each_manifest()
 {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"util":"*"},"devDependencies":{"util":"*"}"#),
        &[
            LEFT_UTIL,
            RIGHT_UTIL,
            ("packages/app/src/index.ts", "import \"util\";\n"),
        ],
    );

    assert!(
        dependencies(&inspection.graph).is_empty(),
        "nothing tells which util the manifest means: {:?}",
        dependencies(&inspection.graph)
    );
    let declared: Vec<_> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.path.as_str(), gap.reason.clone()))
        .collect();
    let shared = |others: &str| GapReason::SharedPackageName {
        name: PackageName::new("util").unwrap(),
        others: OtherManifests::new([path(others)]).unwrap(),
    };
    assert_eq!(
        declared,
        [
            (
                "packages/left/package.json",
                shared("packages/right/package.json")
            ),
            (
                "packages/right/package.json",
                shared("packages/left/package.json")
            ),
        ],
        "one gap at each manifest, however many entries and imports name it"
    );
}

#[test]
fn a_path_entry_reaches_a_package_whose_name_two_packages_share() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"util":"file:../left"}"#),
        &[LEFT_UTIL, RIGHT_UTIL],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/left")
        )]
    );
    assert!(inspection.gaps.is_empty(), "{:?}", inspection.gaps);
}

#[test]
fn a_package_named_in_two_sections_is_one_dependency() {
    let structure = analyze(&[
        (
            "packages/app/package.json",
            r#"{"name":"app","dependencies":{"core":"1"},"peerDependencies":{"core":"1"},
                "devDependencies":{"kernel":"file:../core"}}"#,
        ),
        MANIFEST_CORE,
    ]);

    assert_eq!(
        structure.dependencies,
        [Dependency::Declared {
            manifest: path("packages/app/package.json"),
            to: DeclaredEnd::Package(DirectoryPath::new("packages/core").unwrap()),
        }]
    );
}

#[test]
fn code_importing_a_declared_package_draws_an_import_beside_the_declared_dependency() {
    let inspection = inspected_with(
        &manifest_depending(r#""dependencies":{"core":"*"}"#),
        &[
            MANIFEST_CORE,
            ("packages/app/src/index.ts", "import \"core\";\n"),
            ("packages/core/src/index.ts", "export class Session {}\n"),
        ],
    );

    let graph = &inspection.graph;
    assert_eq!(
        dependencies(graph).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            (
                file("packages/app/package.json"),
                directory("packages/core")
            ),
            (
                file("packages/app/src/index.ts"),
                file("packages/core/src/index.ts")
            ),
        ])
    );
    assert_eq!(
        origins(
            graph,
            &file("packages/app/package.json"),
            &directory("packages/core")
        ),
        declared_by_typescript()
    );
    assert_eq!(
        origins(
            graph,
            &file("packages/app/src/index.ts"),
            &file("packages/core/src/index.ts")
        ),
        imported_by_typescript()
    );
}

#[test]
fn a_malformed_dependency_entry_is_a_gap_at_its_manifest_while_the_rest_is_still_read() {
    let inspection = inspected_with(
        &manifest_depending(
            r#""dependencies":{"core":1,"util":"*"},"devDependencies":["core"],
               "peerDependencies":{"":"*"}"#,
        ),
        &[
            MANIFEST_CORE,
            ("packages/util/package.json", r#"{"name":"util"}"#),
        ],
    );

    assert_eq!(
        dependencies(&inspection.graph),
        [(
            file("packages/app/package.json"),
            directory("packages/util")
        )]
    );
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/app")),
        BTreeSet::from([npm_package("app")])
    );
    let declared: Vec<_> = inspection
        .gaps
        .iter()
        .map(|gap| (gap.path.as_str(), gap.reason.clone()))
        .collect();
    let unreadable = |detail: &str| GapReason::ManifestPartUnreadable {
        detail: detail.to_owned(),
    };
    assert_eq!(
        declared,
        [
            (
                "packages/app/package.json",
                unreadable("the entry \"core\" in its dependencies section is not a string")
            ),
            (
                "packages/app/package.json",
                unreadable("its devDependencies section is not an object")
            ),
            (
                "packages/app/package.json",
                unreadable("an entry in its peerDependencies section names no package")
            ),
        ]
    );
}

#[test]
fn a_manifest_holding_no_json_object_is_a_gap() {
    let declared = gaps(&[("package.json", r#"["core"]"#)]);
    assert_eq!(
        declared,
        [AnalysisGap {
            path: path("package.json"),
            reason: GapReason::ManifestUnreadable {
                detail: "it holds no JSON object".to_owned()
            },
        }]
    );
}

#[test]
fn a_manifest_whose_name_is_no_string_is_a_gap_and_declares_nothing() {
    let structure = analyze(&[
        (
            "packages/app/package.json",
            r#"{"name":7,"dependencies":{"core":"*"}}"#,
        ),
        MANIFEST_CORE,
    ]);
    assert!(structure.dependencies.is_empty());
    assert_eq!(
        structure.gaps,
        [AnalysisGap {
            path: path("packages/app/package.json"),
            reason: GapReason::ManifestUnreadable {
                detail: "its name is not a string".to_owned()
            },
        }]
    );
}

#[test]
fn renaming_a_package_changes_no_element_id() {
    let named = |name: &str| {
        let manifest = format!(r#"{{"name":"{name}","main":"src/index.ts"}}"#);
        let importer = format!(
            "import {{ Session }} from \"{name}\";\nexport const open = () => new Session();\n"
        );
        let graph = inspected(&[
            MANIFEST_APP,
            ("packages/core/package.json", &manifest),
            ("packages/core/src/index.ts", "export class Session {}\n"),
            ("packages/app/src/index.ts", &importer),
        ]);
        let ids: BTreeSet<ElementId> = graph.elements().map(|element| element.id.clone()).collect();
        (ids, dependencies(&graph))
    };

    assert_eq!(named("core"), named("kernel"));
}

#[test]
fn a_relative_import_witnesses_the_dependency_between_files() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import \"./b\";\n"),
        ("packages/app/src/b.ts", "export const x = () => 1;\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/b.ts")
    ));
}

#[test]
fn a_specifier_finds_the_typescript_source_with_and_without_its_extension() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import \"./b\";\nimport \"./c.js\";\n",
        ),
        ("packages/app/src/b.ts", ""),
        ("packages/app/src/c.ts", ""),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/b.ts")
    ));
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/c.ts")
    ));
}

#[test]
fn a_directory_specifier_finds_its_index_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import \"./widgets\";\n"),
        ("packages/app/src/widgets/index.ts", ""),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/widgets/index.ts")
    ));
}

#[test]
fn a_specifier_climbing_out_of_its_directory_finds_the_file_it_names() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/ui/a.ts", "import \"../lib/./b\";\n"),
        ("packages/app/src/lib/b.ts", ""),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/ui/a.ts"),
        &file("packages/app/src/lib/b.ts")
    ));
}

#[test]
fn a_specifier_climbing_past_the_root_names_nothing() {
    let graph = inspected(&[("a.ts", "import \"../../b\";\n"), ("b.ts", "")]);
    assert!(dependencies(&graph).is_empty());
}

#[test]
fn a_named_import_resolves_onto_the_exported_declaration() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import { Widget } from \"./b\";\n"),
        ("packages/app/src/b.ts", "export class Widget {}\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &type_in("packages/app/src/b.ts", "Widget")
    ));
}

#[test]
fn an_import_of_an_unexported_name_ends_at_its_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import { secret } from \"./b\";\n"),
        (
            "packages/app/src/b.ts",
            "function secret() {}\nexport const other = () => 1;\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph),
        [(file("packages/app/src/a.ts"), file("packages/app/src/b.ts"))]
    );
}

#[test]
fn a_named_import_of_a_declaration_draws_no_dependency_onto_the_file_that_declares_it() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Widget, build } from \"./b\";\n",
        ),
        (
            "packages/app/src/b.ts",
            "export class Widget {}\nexport function build() {}\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            (
                file("packages/app/src/a.ts"),
                type_in("packages/app/src/b.ts", "Widget")
            ),
            (
                file("packages/app/src/a.ts"),
                function_in("packages/app/src/b.ts", "build")
            ),
        ])
    );
}

#[test]
fn an_import_taking_a_declaration_and_an_internal_name_ends_at_both_the_declaration_and_the_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Widget, secret } from \"./b\";\n",
        ),
        (
            "packages/app/src/b.ts",
            "function secret() {}\nexport class Widget {}\n",
        ),
    ]);
    assert_eq!(
        dependencies(&graph).into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([
            (file("packages/app/src/a.ts"), file("packages/app/src/b.ts")),
            (
                file("packages/app/src/a.ts"),
                type_in("packages/app/src/b.ts", "Widget")
            ),
        ])
    );
}

#[test]
fn a_side_effect_import_ends_at_the_file_it_names() {
    let graph = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import \"./b\";\n"),
        ("packages/app/src/b.ts", "export class Widget {}\n"),
    ]);
    assert_eq!(
        dependencies(&graph),
        [(file("packages/app/src/a.ts"), file("packages/app/src/b.ts"))]
    );
}

#[test]
fn a_namespace_import_ends_at_the_file_it_names() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import * as widgets from \"./b\";\n",
        ),
        ("packages/app/src/b.ts", "export class Widget {}\n"),
    ]);
    assert_eq!(
        dependencies(&graph),
        [(file("packages/app/src/a.ts"), file("packages/app/src/b.ts"))]
    );
}

#[test]
fn a_barrel_reexport_forwards_the_import_onto_the_declaring_files_declaration() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Widget } from \"./widgets\";\n",
        ),
        (
            "packages/app/src/widgets/index.ts",
            "export { Widget } from \"./widget\";\n",
        ),
        (
            "packages/app/src/widgets/widget.ts",
            "export class Widget {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &type_in("packages/app/src/widgets/widget.ts", "Widget")
    ));
}

#[test]
fn a_renamed_reexport_resolves_onto_the_declaration_it_forwards_to() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Widget } from \"./barrel\";\n",
        ),
        (
            "packages/app/src/barrel.ts",
            "export { Thing as Widget } from \"./inner\";\n",
        ),
        ("packages/app/src/inner.ts", "export class Thing {}\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &type_in("packages/app/src/inner.ts", "Thing")
    ));
}

#[test]
fn a_reexported_default_resolves_onto_the_declaration_behind_it() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Widget } from \"./barrel\";\n",
        ),
        (
            "packages/app/src/barrel.ts",
            "export { default as Widget } from \"./inner\";\n",
        ),
        (
            "packages/app/src/inner.ts",
            "export default class Thing {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &type_in("packages/app/src/inner.ts", "Thing")
    ));
}

#[test]
fn a_type_only_import_witnesses_the_dependency() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import type { Config } from \"./b\";\n",
        ),
        ("packages/app/src/b.ts", "export interface Config {}\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &type_in("packages/app/src/b.ts", "Config")
    ));
}

#[test]
fn an_import_equals_require_witnesses_the_dependency() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import helper = require(\"./b\");\n",
        ),
        ("packages/app/src/b.ts", "export const go = () => 1;\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/b.ts")
    ));
}

#[test]
fn a_wildcard_reexport_forwards_a_name_its_file_does_not_declare() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Thing } from \"./barrel\";\n",
        ),
        ("packages/app/src/barrel.ts", "export * from \"./inner\";\n"),
        ("packages/app/src/inner.ts", "export class Thing {}\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &type_in("packages/app/src/inner.ts", "Thing")
    ));
}

#[test]
fn reexports_pointing_at_each_other_stop_at_the_file_closing_the_cycle() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Thing } from \"./one\";\n",
        ),
        (
            "packages/app/src/one.ts",
            "export { Thing } from \"./two\";\n",
        ),
        (
            "packages/app/src/two.ts",
            "export { Thing } from \"./one\";\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/one.ts")
    ));
}

#[test]
fn a_namespace_imports_qualified_reference_resolves_onto_the_declaration() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import * as widgets from \"./b\";\nexport const go = () => widgets.build();\n",
        ),
        ("packages/app/src/b.ts", "export function build() {}\n"),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/a.ts", "go"),
        &function_in("packages/app/src/b.ts", "build")
    ));
}

#[test]
fn a_call_starts_at_the_declaration_whose_body_writes_it() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { build } from \"./b\";\nexport function go() {\n  build();\n}\n",
        ),
        ("packages/app/src/b.ts", "export function build() {}\n"),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/a.ts", "go"),
        &function_in("packages/app/src/b.ts", "build")
    ));
}

#[test]
fn the_functions_of_one_file_wire_to_each_other() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "export function outer() {\n  inner();\n}\nexport function inner() {}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/api.ts", "outer"),
        &function_in("packages/app/src/api.ts", "inner")
    ));
}

#[test]
fn a_declaration_naming_its_own_files_internals_says_nothing() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "export function run() {\n  helper();\n}\nfunction helper() {}\n",
        ),
    ]);
    assert!(
        dependencies(&graph).is_empty(),
        "an unexported sibling is the file's internals, and a declaration \
         depending on its own file restates where it stands"
    );
}

#[test]
fn top_level_code_naming_its_own_files_declaration_says_nothing() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "export function run() {}\nrun();\n",
        ),
    ]);
    assert!(dependencies(&graph).is_empty());
}

#[test]
fn a_constructed_class_is_the_constructing_declarations_dependency() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Widget } from \"./b\";\nexport const make = () => new Widget();\n",
        ),
        ("packages/app/src/b.ts", "export class Widget {}\n"),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/a.ts", "make"),
        &type_in("packages/app/src/b.ts", "Widget")
    ));
}

#[test]
fn a_class_depends_on_what_it_extends_and_implements() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Base, Contract } from \"./b\";\nexport class Panel extends Base implements Contract {}\n",
        ),
        (
            "packages/app/src/b.ts",
            "export class Base {}\nexport interface Contract {}\n",
        ),
    ]);
    for target in ["Base", "Contract"] {
        assert!(
            depends(
                &graph,
                &type_in("packages/app/src/a.ts", "Panel"),
                &type_in("packages/app/src/b.ts", target)
            ),
            "a heritage clause couples the class to {target}"
        );
    }
}

#[test]
fn a_type_annotation_witnesses_the_type_it_names() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Cfg, Out } from \"./b\";\nexport function convert(input: Cfg): Out {\n  return load(input);\n}\nexport interface Holder {\n  part: Cfg;\n}\n",
        ),
        (
            "packages/app/src/b.ts",
            "export interface Cfg {}\nexport interface Out {}\n",
        ),
    ]);
    for target in ["Cfg", "Out"] {
        assert!(
            depends(
                &graph,
                &function_in("packages/app/src/a.ts", "convert"),
                &type_in("packages/app/src/b.ts", target)
            ),
            "the signature of convert speaks {target}"
        );
    }
    assert!(depends(
        &graph,
        &type_in("packages/app/src/a.ts", "Holder"),
        &type_in("packages/app/src/b.ts", "Cfg")
    ));
}

#[test]
fn an_arrow_function_propertys_dependency_starts_at_the_class_holding_it() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { store } from \"./b\";\nexport class Config {\n  load = () => {\n    store();\n  };\n}\n",
        ),
        ("packages/app/src/b.ts", "export function store() {}\n"),
    ]);
    // An arrow-function property is no method definition, so it declares
    // nothing of its own and its writing stays the class's.
    assert!(depends(
        &graph,
        &type_in("packages/app/src/a.ts", "Config"),
        &function_in("packages/app/src/b.ts", "store")
    ));
}

#[test]
fn a_rendered_component_is_the_rendering_components_dependency() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/panel.tsx",
            "import { BookCover } from \"./cover\";\nexport const Panel = () => <div><BookCover /></div>;\n",
        ),
        (
            "packages/app/src/cover.tsx",
            "export const BookCover = () => <img />;\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/panel.tsx", "Panel"),
        &function_in("packages/app/src/cover.tsx", "BookCover")
    ));
}

#[test]
fn a_lowercase_jsx_name_is_a_markup_tag_and_names_no_declaration() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/panel.tsx",
            "export const div = () => 1;\nexport const Wrapper = () => <div />;\n",
        ),
    ]);
    assert!(
        dependencies(&graph).is_empty(),
        "`<div />` is the host's markup, not the exported `div` of this file"
    );
}

#[test]
fn a_default_import_binds_its_local_name_to_the_targets_default_export() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import Widget from \"./b\";\nexport const make = () => new Widget();\n",
        ),
        ("packages/app/src/b.ts", "export default class Thing {}\n"),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/a.ts", "make"),
        &type_in("packages/app/src/b.ts", "Thing")
    ));
}

#[test]
fn a_renamed_import_binds_the_name_the_file_writes() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { Widget as W } from \"./b\";\nexport const make = () => new W();\n",
        ),
        ("packages/app/src/b.ts", "export class Widget {}\n"),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/a.ts", "make"),
        &type_in("packages/app/src/b.ts", "Widget")
    ));
}

#[test]
fn a_reference_outside_every_declaration_starts_at_the_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import * as widgets from \"./b\";\nconst shared: widgets.Widget = init();\nexport function unrelated() {}\n",
        ),
        ("packages/app/src/b.ts", "export class Widget {}\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &type_in("packages/app/src/b.ts", "Widget")
    ));
    assert!(
        !depends(
            &graph,
            &function_in("packages/app/src/a.ts", "unrelated"),
            &type_in("packages/app/src/b.ts", "Widget")
        ),
        "a top-level reference belongs to no declaration"
    );
}

#[test]
fn an_unexported_declarations_references_start_at_the_file() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import { serve } from \"./b\";\nfunction quietly() {\n  serve();\n}\nexport function shown() {}\n",
        ),
        ("packages/app/src/b.ts", "export function serve() {}\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &function_in("packages/app/src/b.ts", "serve")
    ));
    assert!(
        !depends(
            &graph,
            &function_in("packages/app/src/a.ts", "shown"),
            &function_in("packages/app/src/b.ts", "serve")
        ),
        "an unexported declaration stands nowhere, so what it writes is the file's"
    );
}

#[test]
fn exported_functions_classes_interfaces_aliases_and_enums_are_declarations() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "export function connect() {}\nexport class Session {}\nexport interface Config {}\nexport type Id = string;\nexport enum Mode { On }\n",
        ),
    ]);
    assert_eq!(
        declarations_in(&graph, &file("packages/app/src/api.ts")),
        BTreeSet::from([
            (ElementKind::Function, "connect".to_owned()),
            (ElementKind::Type, "Session".to_owned()),
            (ElementKind::Type, "Config".to_owned()),
            (ElementKind::Type, "Id".to_owned()),
            (ElementKind::Type, "Mode".to_owned()),
        ])
    );
}

#[test]
fn an_exported_const_is_a_declaration_only_when_it_holds_a_function() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "export const render = () => 1;\nexport const build = function () {};\nexport const LIMIT = 10;\n",
        ),
    ]);
    assert_eq!(
        declarations_in(&graph, &file("packages/app/src/api.ts")),
        BTreeSet::from([
            (ElementKind::Function, "render".to_owned()),
            (ElementKind::Function, "build".to_owned()),
        ])
    );
}

#[test]
fn an_export_list_marks_local_declarations_as_exported() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "function connect() {}\nclass Session {}\nfunction hidden() {}\nexport { connect, Session as Handle };\n",
        ),
    ]);
    assert_eq!(
        declarations_in(&graph, &file("packages/app/src/api.ts")),
        BTreeSet::from([
            (ElementKind::Function, "connect".to_owned()),
            (ElementKind::Type, "Session".to_owned()),
        ])
    );
}

#[test]
fn a_default_export_of_a_named_function_is_a_declaration_and_an_anonymous_one_is_none() {
    let named = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import run from \"./b\";\n"),
        (
            "packages/app/src/b.ts",
            "export default function run() {}\n",
        ),
    ]);
    assert!(depends(
        &named,
        &file("packages/app/src/a.ts"),
        &function_in("packages/app/src/b.ts", "run")
    ));

    let anonymous = inspected(&[
        MANIFEST_APP,
        ("packages/app/src/a.ts", "import run from \"./b\";\n"),
        ("packages/app/src/b.ts", "export default () => 1;\n"),
    ]);
    assert!(
        declarations_in(&anonymous, &file("packages/app/src/b.ts")).is_empty(),
        "an anonymous default declares nothing"
    );
    assert!(depends(
        &anonymous,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/b.ts")
    ));
}

#[test]
fn a_require_call_witnesses_the_dependency() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.js",
            "const helper = require(\"./b\");\n",
        ),
        ("packages/app/src/b.js", "exports.go = () => 1;\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.js"),
        &file("packages/app/src/b.js")
    ));
}

#[test]
fn a_dynamic_import_witnesses_the_dependency() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "export const load = async () => import(\"./b\");\n",
        ),
        ("packages/app/src/b.ts", "export const x = () => 1;\n"),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/a.ts"),
        &file("packages/app/src/b.ts")
    ));
}

#[test]
fn commonjs_exports_assignments_declare_the_files_declarations() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/b.js",
            "exports.connect = function () {};\nmodule.exports.Session = class {};\n",
        ),
        (
            "packages/app/src/c.js",
            "function run() {}\nfunction hidden() {}\nmodule.exports = { run };\n",
        ),
    ]);
    assert_eq!(
        declarations_in(&graph, &file("packages/app/src/b.js")),
        BTreeSet::from([
            (ElementKind::Function, "connect".to_owned()),
            (ElementKind::Type, "Session".to_owned()),
        ])
    );
    assert_eq!(
        declarations_in(&graph, &file("packages/app/src/c.js")),
        BTreeSet::from([(ElementKind::Function, "run".to_owned())])
    );
}

#[test]
fn third_party_and_builtin_imports_stay_outside_the_architecture() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/index.ts",
            "import fs from \"node:fs\";\nimport pad from \"left-pad\";\n",
        ),
    ]);
    assert!(dependencies(&graph).is_empty());
}

#[test]
fn node_modules_stays_outside_the_architecture_and_its_files_are_never_parsed() {
    let inspection = inspection(&[
        MANIFEST_APP,
        (
            "packages/app/node_modules/left-pad/package.json",
            r#"{"name":"left-pad","main":"index.js"}"#,
        ),
        (
            "packages/app/node_modules/left-pad/index.js",
            "function ( {\n",
        ),
        (
            "packages/app/src/index.ts",
            "import pad from \"left-pad\";\n",
        ),
    ]);
    assert!(
        marks_of(
            &inspection.graph,
            &directory("packages/app/node_modules/left-pad")
        )
        .is_empty()
    );
    assert!(dependencies(&inspection.graph).is_empty());
    assert!(
        inspection.gaps.is_empty(),
        "the broken vendored file was never read: {:?}",
        inspection.gaps
    );
}

#[test]
fn a_tsx_component_and_a_jsx_file_parse_and_their_imports_witness_dependencies() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/panel.tsx",
            "import { Button } from \"./button\";\nexport const Panel = () => <div><Button /></div>;\n",
        ),
        (
            "packages/app/src/button.jsx",
            "export const Button = () => <button>ok</button>;\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &file("packages/app/src/panel.tsx"),
        &function_in("packages/app/src/button.jsx", "Button")
    ));
}

#[test]
fn a_file_with_a_syntax_error_still_yields_the_declarations_that_parsed() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/widget.ts",
            "export class Kept {}\n\nexport function broken( {\n",
        ),
    ]);
    assert_eq!(
        holder(&graph, &type_in("packages/app/src/widget.ts", "Kept")),
        Some(file("packages/app/src/widget.ts"))
    );
}

#[test]
fn a_file_with_a_syntax_error_is_a_gap_at_the_failing_line() {
    let declared = gaps(&[
        MANIFEST_APP,
        (
            "packages/app/src/widget.ts",
            "export class Kept {}\n\nexport function broken( {\n",
        ),
    ]);
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].path.as_str(), "packages/app/src/widget.ts");
    assert!(
        matches!(declared[0].reason, GapReason::SyntaxErrors { line: 3, .. }),
        "the gap points at the broken construct, not at the file: {:?}",
        declared[0].reason
    );
}

#[test]
fn a_file_of_pure_garbage_stands_as_a_plain_file_and_a_gap() {
    let inspection = inspection(&[
        MANIFEST_APP,
        (
            "packages/app/src/junk.ts",
            "\u{1}\u{2} not typescript at all ][\n",
        ),
    ]);
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(inspection.gaps[0].path.as_str(), "packages/app/src/junk.ts");
    assert_eq!(
        holder(&inspection.graph, &file("packages/app/src/junk.ts")),
        Some(directory("packages/app/src")),
        "the file the language could not read still stands where the tree puts it"
    );
}

#[test]
fn a_malformed_manifest_is_a_gap() {
    let declared = gaps(&[("package.json", "{\"name\": }")]);
    assert_eq!(declared.len(), 1);
    assert_eq!(declared[0].path.as_str(), "package.json");
    assert!(matches!(
        declared[0].reason,
        GapReason::ManifestUnreadable { .. }
    ));
}

#[test]
fn a_manifest_naming_its_package_with_nothing_is_a_gap() {
    let inspection = inspection(&[
        MANIFEST_APP,
        ("packages/core/package.json", r#"{"name":""}"#),
        ("packages/core/src/index.ts", "export class Kept {}\n"),
    ]);
    assert!(
        marks_of(&inspection.graph, &directory("packages/core")).is_empty(),
        "a package nothing can name is no package"
    );
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/app")),
        BTreeSet::from([npm_package("app")])
    );
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(
        inspection.gaps[0].path.as_str(),
        "packages/core/package.json"
    );
    assert!(matches!(
        inspection.gaps[0].reason,
        GapReason::ManifestUnreadable { .. }
    ));
    assert!(
        inspection
            .graph
            .element(&file("packages/core/src/index.ts"))
            .is_some(),
        "the rest of the tree stands whatever one manifest fails to say"
    );
}

#[test]
fn a_broken_manifest_leaves_the_other_packages_standing() {
    let inspection = inspection(&[MANIFEST_APP, ("packages/core/package.json", "{\"name\": }")]);
    assert_eq!(
        marks_of(&inspection.graph, &directory("packages/app")),
        BTreeSet::from([npm_package("app")])
    );
    assert!(marks_of(&inspection.graph, &directory("packages/core")).is_empty());
    assert_eq!(inspection.gaps.len(), 1);
    assert_eq!(
        inspection.gaps[0].path.as_str(),
        "packages/core/package.json"
    );
}

#[test]
fn a_reference_inside_a_broken_region_witnesses_nothing() {
    let graph = inspected(&[
        MANIFEST_APP,
        MANIFEST_CORE,
        ("packages/core/src/index.ts", "export class Widget {}\n"),
        // The namespace import binds the qualifier without naming anything
        // behind it, so only what the file writes can witness the class: once
        // where the grammar reads it, and once past an unclosed brace that
        // swallows the rest of the file into one broken region.
        (
            "packages/app/src/index.ts",
            "import * as core from \"core\";\n\n\
             export function sound() { return new core.Widget(); }\n\n\
             export function broken() { { new core.Widget(\n",
        ),
    ]);
    let widget = type_in("packages/core/src/index.ts", "Widget");
    assert!(
        depends(
            &graph,
            &function_in("packages/app/src/index.ts", "sound"),
            &widget
        ),
        "the reading itself must still work, or the test below proves nothing: {:?}",
        dependencies(&graph)
    );
    assert!(
        !depends(&graph, &file("packages/app/src/index.ts"), &widget),
        "what stands inside a region the grammar could not read means nothing: {:?}",
        dependencies(&graph)
    );
}

#[test]
fn a_file_outside_every_package_stands_in_the_tree_with_its_declarations() {
    let graph = inspected(&[
        ("tools/build.ts", "export const run = () => 1;\n"),
        ("tools/check.ts", "export const check = () => 2;\n"),
    ]);
    assert_eq!(
        holder(&graph, &function_in("tools/build.ts", "run")),
        Some(file("tools/build.ts"))
    );
    assert_eq!(
        holder(&graph, &file("tools/build.ts")),
        Some(directory("tools"))
    );
    assert_eq!(holder(&graph, &directory("tools")), Some(ElementId::root()));
}

#[test]
fn the_same_dependency_witnessed_twice_is_one_dependency() {
    let structure = analyze(&[
        MANIFEST_APP,
        (
            "packages/app/src/a.ts",
            "import \"./b\";\nexport const load = () => import(\"./b\");\n",
        ),
        ("packages/app/src/b.ts", ""),
    ]);
    assert_eq!(
        structure.dependencies,
        [Dependency::Import {
            from: DependencyStart::File(path("packages/app/src/a.ts")),
            to: DependencyEnd::File(path("packages/app/src/b.ts")),
        }]
    );
}

#[test]
fn a_public_method_is_a_declaration_inside_its_class_named_after_it() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/store.ts",
            "export class Store {\n  load(): void {}\n}\n",
        ),
    ]);
    let load = function_in("packages/app/src/store.ts", "Store.load");
    assert_eq!(
        holder(&graph, &load),
        Some(type_in("packages/app/src/store.ts", "Store"))
    );
    assert_eq!(graph.element(&load).unwrap().name().as_str(), "Store.load");
}

#[test]
fn a_public_methods_reference_starts_at_the_method() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "export const fetchBooks = () => [];\n",
        ),
        (
            "packages/app/src/store.ts",
            "import { fetchBooks } from './api';\n\nexport class Store {\n  refresh(): void {\n    fetchBooks();\n  }\n}\n",
        ),
    ]);
    assert!(depends(
        &graph,
        &function_in("packages/app/src/store.ts", "Store.refresh"),
        &function_in("packages/app/src/api.ts", "fetchBooks")
    ));
}

#[test]
fn a_method_naming_its_own_class_says_nothing() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/store.ts",
            "export class Store {\n  copy(): Store {\n    return new Store();\n  }\n}\n",
        ),
    ]);
    assert!(
        dependencies(&graph).is_empty(),
        "a method stands inside its class, so naming the class restates that"
    );
}

#[test]
fn a_private_members_writing_stays_the_classs_own() {
    let graph = inspected(&[
        MANIFEST_APP,
        (
            "packages/app/src/api.ts",
            "export const fetchBooks = () => [];\n",
        ),
        (
            "packages/app/src/store.ts",
            "import { fetchBooks } from './api';\n\nexport class Store {\n  private warm(): void {\n    fetchBooks();\n  }\n  #prime(): void {\n    fetchBooks();\n  }\n}\n",
        ),
    ]);
    assert!(
        graph
            .element(&function_in("packages/app/src/store.ts", "Store.warm"))
            .is_none(),
        "a private-modifier member is the class's internals"
    );
    assert!(
        graph
            .element(&function_in("packages/app/src/store.ts", "Store.#prime"))
            .is_none(),
        "a #name never leaves the class"
    );
    assert!(depends(
        &graph,
        &type_in("packages/app/src/store.ts", "Store"),
        &function_in("packages/app/src/api.ts", "fetchBooks")
    ));
}

#[test]
fn every_file_of_a_typescript_project_stands_in_the_picture() {
    let graph = inspected(&[
        ("package.json", r#"{"workspaces":["packages/*"]}"#),
        MANIFEST_APP,
        ("packages/app/src/index.ts", "export const go = () => 1;\n"),
        ("packages/app/src/util.ts", "export const u = 1;\n"),
        (
            "packages/app/node_modules/dep/index.js",
            "module.exports = 1;\n",
        ),
        ("packages/app/README.md", "docs"),
    ]);

    for path in [
        "package.json",
        "packages/app/package.json",
        "packages/app/src/index.ts",
        "packages/app/src/util.ts",
        "packages/app/node_modules/dep/index.js",
        "packages/app/README.md",
    ] {
        let element = graph
            .element(&file(path))
            .unwrap_or_else(|| panic!("{path} stands in the picture"));
        assert!(
            element.fingerprint().is_some(),
            "{path} must speak through its contents"
        );
    }
    assert_eq!(
        holder(&graph, &file("packages/app/README.md")),
        Some(directory("packages/app")),
        "a file the language never read still lies in the package's directory"
    );
}
