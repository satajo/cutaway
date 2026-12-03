//! The pieces of Starlark syntax every file this analyzer reads is read
//! through: calls by the name they call, and string literals by the text
//! they hold.

use cutaway_syntax_treesitter::text_of;

/// The quotes that open a string literal with no prefix changing its value.
const PLAIN_QUOTES: [&str; 4] = ["\"", "'", "\"\"\"", "'''"];

/// The name a call calls, where it is a bare name.
pub fn called<'t>(call: tree_sitter::Node<'_>, text: &'t str) -> Option<&'t str> {
    call.child_by_field_name("function")
        .filter(|function| function.kind() == "identifier")
        .map(|function| text_of(function, text))
}

/// The value of a plain string literal: one written with no prefix, no
/// escape sequence and no interpolation, so its value is exactly the text
/// between its quotes. None for any other string.
pub fn plain_literal<'t>(string: tree_sitter::Node<'_>, text: &'t str) -> Option<&'t str> {
    let mut content = "";
    let mut cursor = string.walk();
    for part in string.children(&mut cursor) {
        match part.kind() {
            "string_start" if PLAIN_QUOTES.contains(&text_of(part, text)) => {}
            "string_content" if part.named_child_count() == 0 => content = text_of(part, text),
            "string_end" => {}
            _ => return None,
        }
    }
    Some(content)
}
