//! What the window has open: nothing yet, one project and everything read
//! of it, or the reason the last project picked could not be opened.
//!
//! Everything read of a project lives inside the project it was read from,
//! so opening another one replaces all of it at once and nothing of the
//! previous project outlives it.

use crate::compare::{CompareSession, History};
use crate::{OpenProjectError, OpenedProject, Session};

/// What the window has open.
pub(crate) enum Project {
    /// No project has been picked yet.
    Empty,
    Open(Box<OpenProject>),
    /// The last project picked could not be opened. Whatever was open
    /// before it is gone: the reader picked another folder, and the window
    /// speaks only of that one.
    Failed(OpenProjectError),
}

/// One open project: its explored picture, its history, and the comparison
/// of two of its versions.
pub(crate) struct OpenProject {
    session: Session,
    /// The versions of the project and the way to read one. It answers for
    /// the whole project, so it stands beside the comparison rather than
    /// inside it and outlives every pair the reader puts against each other.
    history: History,
    comparison: CompareState,
}

/// The comparison of an open project.
enum CompareState {
    /// No frame has shown Compare yet. A comparison inspects two versions
    /// of the sources, so it is built only once a frame shows it.
    Unasked,
    Standing(Box<CompareSession>),
    /// The comparison could not be built, for the reason given.
    Failed(String),
}

impl Project {
    /// Takes the answer of an opening in place of whatever the window held:
    /// the project it opened, with no comparison asked for yet, or the
    /// reason it could not.
    pub(crate) fn receive(&mut self, opening: Result<OpenedProject, OpenProjectError>) {
        *self = match opening {
            Ok(project) => Self::Open(Box::new(OpenProject {
                session: Session::open(project.graph, project.gaps, &project.plan, project.store),
                history: History::new(project.versions, project.inspect_version),
                comparison: CompareState::Unasked,
            })),
            Err(error) => Self::Failed(error),
        };
    }

    /// The explored picture of the open project; None while none is open.
    pub(crate) fn session(&self) -> Option<&Session> {
        match self {
            Self::Open(open) => Some(&open.session),
            Self::Empty | Self::Failed(_) => None,
        }
    }

    /// The explored picture of the open project; None while none is open.
    pub(crate) fn session_mut(&mut self) -> Option<&mut Session> {
        match self {
            Self::Open(open) => Some(open.session_mut()),
            Self::Empty | Self::Failed(_) => None,
        }
    }

    /// The comparison standing in front of the reader, without building
    /// one where none was asked for yet.
    pub(crate) fn comparison(&self) -> Option<&CompareSession> {
        match self {
            Self::Open(open) => match &open.comparison {
                CompareState::Standing(comparison) => Some(&**comparison),
                CompareState::Unasked | CompareState::Failed(_) => None,
            },
            Self::Empty | Self::Failed(_) => None,
        }
    }

    /// The comparison of the open project, together with the history it
    /// reads, or the reason it could not be built. The first call builds
    /// it, which inspects two versions of the sources and blocks the UI
    /// thread while it does - exactly as opening the project already does.
    /// None while no project is open.
    pub(crate) fn comparing(&mut self) -> Option<(&History, Result<&mut CompareSession, &str>)> {
        match self {
            Self::Open(open) => Some((&open.history, open.comparison.asked(&open.history))),
            Self::Empty | Self::Failed(_) => None,
        }
    }
}

impl OpenProject {
    pub(crate) fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }
}

impl CompareState {
    /// The comparison as it stands once asked for, built on the first ask.
    fn asked(&mut self, history: &History) -> Result<&mut CompareSession, &str> {
        match self {
            Self::Unasked => {
                *self = match CompareSession::build(history) {
                    Ok(comparison) => Self::Standing(Box::new(comparison)),
                    Err(reason) => Self::Failed(reason),
                };
                self.asked(history)
            }
            Self::Standing(comparison) => Ok(&mut **comparison),
            Self::Failed(reason) => Err(reason),
        }
    }
}

#[cfg(test)]
mod tests {
    use cutaway_planning::Plan;

    use super::*;
    use crate::InspectVersionError;
    use crate::fixture::{Nowhere, graph_of};

    /// A project that opens, with one directory and no version to compare.
    fn readable() -> OpenedProject {
        OpenedProject {
            graph: graph_of(&["a"], &[], &[]),
            gaps: Vec::new(),
            plan: Plan::new(),
            store: Box::new(Nowhere),
            versions: Vec::new(),
            inspect_version: Box::new(|_| {
                Err(InspectVersionError::Repository {
                    source: "this project lists no version".into(),
                })
            }),
        }
    }

    fn unreadable() -> OpenProjectError {
        OpenProjectError::Repository {
            source: "not a git repository".into(),
        }
    }

    #[test]
    fn opening_a_project_starts_it_with_no_comparison_asked_for() {
        let mut project = Project::Empty;
        project.receive(Ok(readable()));
        let _ = project.comparing();

        project.receive(Ok(readable()));

        let Project::Open(open) = &project else {
            panic!("the project stands open");
        };
        assert!(
            matches!(open.comparison, CompareState::Unasked),
            "the comparison of the previous project is not carried into the next"
        );
    }

    #[test]
    fn a_failed_open_drops_the_project_that_was_open_before() {
        let mut project = Project::Empty;
        project.receive(Ok(readable()));

        project.receive(Err(unreadable()));

        assert!(matches!(project, Project::Failed(_)));
        assert!(project.session().is_none(), "no project stands open");
        assert!(
            project.comparing().is_none(),
            "no comparison outlives its project"
        );
    }

    #[test]
    fn a_project_without_versions_answers_the_comparison_with_why_it_cannot_stand() {
        let mut project = Project::Empty;
        project.receive(Ok(readable()));

        let Some((_, Err(reason))) = project.comparing() else {
            panic!("an open project answers the comparison with a reason");
        };

        assert_eq!(reason, "this project lists no version to compare");
    }
}
