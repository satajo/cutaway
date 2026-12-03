//! The top level of a `.py` file: the module itself, and also whatever stands
//! inside an `if`, `try` or `with` written there. A module picks between
//! definitions and imports that way (`if TYPE_CHECKING:`, an `ImportError`
//! fallback), and what such a block binds is a name of the module.

/// Every statement at the top level of the module `root` is the syntax tree
/// of, in source order. A compound statement whose blocks count as top level
/// is not itself among them.
pub fn statements(root: tree_sitter::Node<'_>) -> Vec<tree_sitter::Node<'_>> {
    let mut found = Vec::new();
    collect_block(root, &mut found);
    found
}

fn collect_block<'tree>(
    block: tree_sitter::Node<'tree>,
    found: &mut Vec<tree_sitter::Node<'tree>>,
) {
    let mut cursor = block.walk();
    for statement in block.named_children(&mut cursor) {
        match statement.kind() {
            "if_statement" | "try_statement" | "with_statement" => {
                collect_branches(statement, found);
            }
            _ => found.push(statement),
        }
    }
}

/// Every block a compound statement holds, its clauses' blocks included:
/// `elif` and `else`, `except` and `finally`.
fn collect_branches<'tree>(
    statement: tree_sitter::Node<'tree>,
    found: &mut Vec<tree_sitter::Node<'tree>>,
) {
    let mut cursor = statement.walk();
    for part in statement.named_children(&mut cursor) {
        match part.kind() {
            "block" => collect_block(part, found),
            "elif_clause"
            | "else_clause"
            | "except_clause"
            | "except_group_clause"
            | "finally_clause" => collect_branches(part, found),
            _ => {}
        }
    }
}
