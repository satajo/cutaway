/// Declares a text type that is never empty, together with its parse error.
/// The type's `new` is the only way in, so every value of it holds text.
/// The text is shared: cloning a value does not copy it. Values order,
/// compare and hash as their text.
macro_rules! non_empty_text {
    ($(#[$doc:meta])* $name:ident, $error:ident, $what:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(::std::sync::Arc<str>);

        impl $name {
            pub fn new(text: impl Into<String>) -> Result<Self, $error> {
                let text = text.into();
                if text.is_empty() {
                    return Err($error::Empty);
                }
                Ok(Self(text.into()))
            }

            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&self.0)
            }
        }

        #[derive(Debug, PartialEq, Eq, thiserror::Error)]
        pub enum $error {
            #[error("{} must not be empty", $what)]
            Empty,
        }
    };
}
