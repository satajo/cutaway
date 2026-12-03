use cutaway_inspection::ports::source_analyzer::{AnalysisGap, GapReason};
use cutaway_inspection::ports::source_tree::SourcePath;

use crate::{parse, text_of};

fn path() -> SourcePath {
    SourcePath::new("src/lib.rs").expect("a valid source path")
}

fn grammar() -> tree_sitter::Language {
    tree_sitter_rust::LANGUAGE.into()
}

fn syntax_errors(gap: Option<AnalysisGap>) -> (usize, usize, usize) {
    match gap.expect("a syntax gap").reason {
        GapReason::SyntaxErrors {
            line,
            column,
            regions,
        } => (line, column, regions),
        other => panic!("expected a syntax gap, got {other:?}"),
    }
}

#[test]
fn well_formed_text_yields_no_gap() {
    let (_, gap) = parse("fn main() {}\n", &path(), &grammar());

    assert_eq!(gap, None);
}

#[test]
fn a_lone_break_is_one_region_at_its_one_based_line_and_column() {
    let (_, gap) = parse("fn main() {}\n  @\n", &path(), &grammar());

    assert_eq!(syntax_errors(gap), (2, 3, 1));
}

#[test]
fn the_gap_names_the_file_it_was_found_in() {
    let (_, gap) = parse("@\n", &path(), &grammar());

    assert_eq!(gap.expect("a syntax gap").path, path());
}

#[test]
fn two_separate_breaks_count_as_two_regions_reported_at_the_first() {
    let (_, gap) = parse(
        "fn a() {}\n@\nfn b() {}\n@\nfn c() {}\n",
        &path(),
        &grammar(),
    );

    assert_eq!(syntax_errors(gap), (2, 1, 2));
}

#[test]
fn a_broken_region_counts_once_whatever_it_holds() {
    let (_, gap) = parse("fn a() { let x = ; @ @ @ }\n", &path(), &grammar());

    assert_eq!(syntax_errors(gap).2, 1);
}

#[test]
fn a_node_reads_as_the_text_it_spans() {
    let text = "fn main() {}\n";
    let (tree, _) = parse(text, &path(), &grammar());
    let function = tree.root_node().child(0).expect("one item");
    let name = function
        .child_by_field_name("name")
        .expect("a named function");

    assert_eq!(text_of(name, text), "main");
}
