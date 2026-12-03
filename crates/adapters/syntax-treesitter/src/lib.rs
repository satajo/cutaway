//! Support shared by the analyzer adapters for reading sources with
//! tree-sitter: the parse, the search for unreadable regions, and the syntax
//! gap built from them. The grammar is always the caller's; this crate names
//! no language and implements no port itself.

use cutaway_inspection::ports::source_analyzer::{AnalysisGap, GapReason};
use cutaway_inspection::ports::source_tree::SourcePath;

/// The syntax tree of one file read with the given grammar, and the gap
/// where the grammar lost the thread.
///
/// A syntax error is no reason to drop a file: tree-sitter answers with a
/// whole tree whatever it meets, marking what it could not read and parsing
/// everything around it, so the file still contributes what it holds and the
/// gap declares the rest.
pub fn parse(
    text: &str,
    path: &SourcePath,
    grammar: &tree_sitter::Language,
) -> (tree_sitter::Tree, Option<AnalysisGap>) {
    let mut parser = tree_sitter::Parser::new();
    parser
        .set_language(grammar)
        .expect("the grammar given matches the linked tree-sitter version");
    // tree-sitter answers with nothing only when no language is set - ruled
    // out by the line above - or when a cancellation flag or a timeout it was
    // never given fires. Any of those is this adapter miswiring the parser,
    // never something a source file can do.
    let tree = parser
        .parse(text, None)
        .expect("a parser with a language set and no deadline always answers");
    let gap = unreadable_regions(tree.root_node()).map(|(first, regions)| AnalysisGap {
        path: path.clone(),
        reason: GapReason::SyntaxErrors {
            // tree-sitter counts rows and columns from zero; a reader hunting
            // the construct counts from one.
            line: first.row + 1,
            column: first.column + 1,
            regions,
        },
    });
    (tree, gap)
}

/// The text a node of a tree parsed from `text` spans.
pub fn text_of<'t>(node: tree_sitter::Node<'_>, text: &'t str) -> &'t str {
    node.utf8_text(text.as_bytes())
        .expect("node ranges lie within the parsed text")
}

/// Where the grammar first lost the thread, and how many such regions the
/// file holds.
///
/// tree-sitter marks what it could not read as an error node and what it had
/// to invent to keep going as a missing one. A region is the outermost of
/// either: what stands inside a broken region was recovered by guesswork
/// rather than read, so it is part of the same wound and not another one.
fn unreadable_regions(root: tree_sitter::Node<'_>) -> Option<(tree_sitter::Point, usize)> {
    let mut found = Vec::new();
    collect_unreadable(root, &mut found);
    Some((*found.first()?, found.len()))
}

fn collect_unreadable(node: tree_sitter::Node<'_>, out: &mut Vec<tree_sitter::Point>) {
    if node.is_error() || node.is_missing() {
        out.push(node.start_position());
        return;
    }
    // A subtree holding nothing broken cannot hide a broken region.
    if !node.has_error() {
        return;
    }
    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        collect_unreadable(child, out);
    }
}

#[cfg(test)]
mod tests;
