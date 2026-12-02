use crate::analyzer::AnalyzerName;

/// A fact an analyzer states about a directory: a manifest in it declares a
/// package, under this name. A Cargo package, a Go module and an npm package
/// are marks.
///
/// A mark carries everything needed to show it - the label and its colour -
/// so a reader paints it without knowing which ecosystem stated it. A mark
/// changes nothing about its directory: neither its name, nor its identity,
/// nor what it contains.
///
/// Marks are ordered by analyzer, label, package and colour, so the marks of
/// one directory list alike in every run.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Mark {
    pub analyzer: AnalyzerName,
    pub label: MarkLabel,
    pub package: PackageName,
    pub colour: Colour,
}

non_empty_text!(
    /// What a mark reads as where it is shown: "rust crate", "go module".
    MarkLabel,
    InvalidMarkLabel,
    "a mark label"
);

non_empty_text!(
    /// The name a manifest gives its package: "acme-engine". Packages of one
    /// name may stand in several directories; the name identifies nothing.
    PackageName,
    InvalidPackageName,
    "a package name"
);

/// A colour as red, green and blue intensities of 0 to 255.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Colour {
    pub red: u8,
    pub green: u8,
    pub blue: u8,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_label_must_not_be_empty() {
        assert_eq!(MarkLabel::new(""), Err(InvalidMarkLabel::Empty));
    }

    #[test]
    fn a_package_name_must_not_be_empty() {
        assert_eq!(PackageName::new(""), Err(InvalidPackageName::Empty));
    }

    #[test]
    fn marks_differing_in_any_one_part_are_different_marks() {
        let crate_mark = rust_crate();

        assert_eq!(crate_mark, rust_crate());
        assert_ne!(
            crate_mark,
            Mark {
                analyzer: AnalyzerName::new("Bazel").unwrap(),
                ..rust_crate()
            }
        );
        assert_ne!(
            crate_mark,
            Mark {
                label: MarkLabel::new("cargo package").unwrap(),
                ..rust_crate()
            }
        );
        assert_ne!(
            crate_mark,
            Mark {
                package: PackageName::new("acme-physics").unwrap(),
                ..rust_crate()
            }
        );
        assert_ne!(
            crate_mark,
            Mark {
                colour: Colour {
                    red: 0,
                    green: 0,
                    blue: 0
                },
                ..rust_crate()
            }
        );
    }

    fn rust_crate() -> Mark {
        Mark {
            analyzer: AnalyzerName::new("Rust").unwrap(),
            label: MarkLabel::new("rust crate").unwrap(),
            package: PackageName::new("acme-engine").unwrap(),
            colour: Colour {
                red: 0xde,
                green: 0xa5,
                blue: 0x84,
            },
        }
    }
}
