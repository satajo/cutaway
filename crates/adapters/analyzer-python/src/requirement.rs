//! Package names as `pyproject.toml` writes them: the name a project
//! declares, the name at the start of a requirement string, and the form in
//! which two spellings of one name compare equal.

use std::fmt;

/// A package name as written: ASCII letters, digits, `.`, `-` and `_`,
/// starting and ending with a letter or a digit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DistributionName(String);

impl DistributionName {
    /// The name `text` is, whole; None when it is not a package name.
    pub fn parse(text: &str) -> Option<Self> {
        (name_length(text) == Some(text.len())).then(|| Self(text.to_owned()))
    }

    /// The package a requirement string names. The name stands at the start,
    /// after any spaces and tabs, and ends at the end of the string, at a
    /// space or tab, or at the character that opens what follows it: `[`
    /// for extras, `(`, `<`, `>`, `=`, `!` or `~` for a version, `;` for a
    /// marker, `@` for a URL. What follows the name selects a version of the
    /// package, never another package, so it is not read. None when the
    /// string starts with no name.
    pub fn of_requirement(requirement: &str) -> Option<Self> {
        let text = requirement.trim_start_matches(WHITE_SPACE);
        let length = name_length(text)?;
        let (name, rest) = text.split_at(length);
        rest.chars()
            .next()
            .is_none_or(|next| WHITE_SPACE.contains(&next) || AFTER_NAME.contains(&next))
            .then(|| Self(name.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The name every spelling of this one shares.
    pub fn normalized(&self) -> NormalizedName {
        let mut normalized = String::with_capacity(self.0.len());
        let mut in_separators = false;
        for character in self.0.chars() {
            if SEPARATORS.contains(&character) {
                in_separators = true;
            } else {
                if in_separators {
                    normalized.push('-');
                    in_separators = false;
                }
                normalized.push(character.to_ascii_lowercase());
            }
        }
        NormalizedName(normalized)
    }
}

impl fmt::Display for DistributionName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A package name in the form two spellings of one package share: lower
/// case, with every run of `.`, `-` and `_` written as one `-`. `Foo_Bar`,
/// `foo-bar` and `FOO..bar` are one package.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NormalizedName(String);

impl NormalizedName {
    #[cfg(test)]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

const SEPARATORS: [char; 3] = ['.', '-', '_'];

const WHITE_SPACE: [char; 2] = [' ', '\t'];

/// The characters that may end a requirement's name, besides white space.
const AFTER_NAME: [char; 9] = ['[', '(', '<', '>', '=', '!', '~', ';', '@'];

/// The length of the name standing at the start of `text`: its leading run of
/// name characters, when that run starts and ends with a letter or a digit.
fn name_length(text: &str) -> Option<usize> {
    let run = text
        .find(|character: char| {
            !(character.is_ascii_alphanumeric() || SEPARATORS.contains(&character))
        })
        .unwrap_or(text.len());
    let name = &text[..run];
    let alphanumeric =
        |character: Option<char>| character.is_some_and(|c| c.is_ascii_alphanumeric());
    (alphanumeric(name.chars().next()) && alphanumeric(name.chars().last())).then_some(run)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(requirement: &str) -> Option<String> {
        DistributionName::of_requirement(requirement).map(|name| name.as_str().to_owned())
    }

    fn normalized(name: &str) -> String {
        DistributionName::parse(name)
            .expect("the name is a package name")
            .normalized()
            .as_str()
            .to_owned()
    }

    #[test]
    fn a_requirement_names_the_package_written_at_its_start() {
        assert_eq!(named("requests").as_deref(), Some("requests"));
        assert_eq!(named("Foo_Bar.baz-2").as_deref(), Some("Foo_Bar.baz-2"));
        assert_eq!(named("a").as_deref(), Some("a"));
        assert_eq!(named("1password").as_deref(), Some("1password"));
    }

    #[test]
    fn a_requirement_name_ends_at_white_space_or_at_what_opens_extras_versions_markers_and_urls() {
        for requirement in [
            "core",
            "core extra text",
            "core\t>=1",
            "core[cli]",
            "core(>=1)",
            "core<2",
            "core>1",
            "core==1",
            "core!=1",
            "core~=1.4",
            "core;python_version<'3.11'",
            "core@https://example.com/core.whl",
        ] {
            assert_eq!(named(requirement).as_deref(), Some("core"), "{requirement}");
        }
    }

    #[test]
    fn white_space_before_a_requirement_name_is_no_part_of_it() {
        assert_eq!(named(" \tcore >=1").as_deref(), Some("core"));
    }

    #[test]
    fn a_requirement_starting_with_no_name_names_no_package() {
        for requirement in [
            "",
            "   ",
            "-e ../core",
            "./core",
            "../core",
            "/srv/core",
            ".core",
            "_core",
            "core-",
            "core_ >=1",
            "core.[cli]",
            "git+https://example.com/core.git",
            "core/sub",
            "core,other",
            "kérnel",
            "[cli]",
        ] {
            assert_eq!(named(requirement), None, "{requirement:?}");
        }
    }

    #[test]
    fn a_package_name_is_its_whole_text_of_name_characters() {
        assert!(DistributionName::parse("Foo_Bar.baz-2").is_some());
        for text in ["", "foo bar", "foo>=1", "-foo", "foo.", "foo[cli]", " foo"] {
            assert!(DistributionName::parse(text).is_none(), "{text:?}");
        }
    }

    #[test]
    fn names_normalize_to_lower_case_with_every_run_of_separators_as_one_dash() {
        assert_eq!(normalized("Foo_Bar"), "foo-bar");
        assert_eq!(normalized("foo-bar"), "foo-bar");
        assert_eq!(normalized("FOO..bar"), "foo-bar");
        assert_eq!(normalized("zope._-interface"), "zope-interface");
        assert_eq!(normalized("Ruamel.YAML.clib"), "ruamel-yaml-clib");
    }
}
