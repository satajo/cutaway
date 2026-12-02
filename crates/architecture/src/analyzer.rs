non_empty_text!(
    /// The name of the analyzer that read something out of the sources:
    /// "Rust", "Go", "TypeScript". Every mark, every declaration an
    /// analyzer read and every dependency origin carries one, so a reader
    /// can tell the results of one ecosystem from those of another. The
    /// model treats the name as opaque: which analyzers exist is known only
    /// to the analyzers themselves.
    AnalyzerName,
    InvalidAnalyzerName,
    "an analyzer name"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_analyzer_name_must_not_be_empty() {
        assert_eq!(AnalyzerName::new(""), Err(InvalidAnalyzerName::Empty));
    }

    #[test]
    fn an_analyzer_name_is_the_text_it_was_given() {
        assert_eq!(AnalyzerName::new("Rust").unwrap().as_str(), "Rust");
    }
}
