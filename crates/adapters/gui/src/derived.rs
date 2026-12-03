//! Answers worked out once per cause.
//!
//! The window paints every frame, and what a frame shows changes only when
//! the reader changes something: the scene, the selection, or a query. An
//! answer that spans the project is therefore worked out when its cause
//! changes and read by every frame in between.
//!
//! The answer is kept together with the cause it was worked out for, and
//! every read names the cause of the moment. A read under another cause
//! works the answer out anew, so no answer is ever read for a cause other
//! than its own.

/// One answer and the cause it answers.
pub(crate) struct Derived<C, V> {
    held: Option<(C, V)>,
}

impl<C, V> Default for Derived<C, V> {
    fn default() -> Self {
        Self { held: None }
    }
}

impl<C: PartialEq, V> Derived<C, V> {
    /// The answer to `cause`: the one held where it was worked out for this
    /// very cause, and otherwise the one `derive` works out now, which is
    /// held from here on.
    pub(crate) fn of(&mut self, cause: C, derive: impl FnOnce() -> V) -> &V {
        let held = match self.held.take() {
            Some((held, value)) if held == cause => (held, value),
            _ => (cause, derive()),
        };
        &self.held.insert(held).1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_worked_out_once_while_its_cause_stands() {
        let mut derived = Derived::default();
        let mut worked = 0;
        for _ in 0..3 {
            derived.of(1, || {
                worked += 1;
                "one"
            });
        }
        assert_eq!(worked, 1);
    }

    #[test]
    fn another_cause_works_its_answer_out_anew() {
        let mut derived = Derived::default();
        assert_eq!(*derived.of(1, || "one"), "one");
        assert_eq!(*derived.of(2, || "two"), "two");
        assert_eq!(
            *derived.of(1, || "one again"),
            "one again",
            "only the answer to the latest cause is held"
        );
    }
}
