//! What the window has open: nothing yet, a project on its way in, one
//! project and everything read of it, or the reason the last project picked
//! could not be opened.
//!
//! Everything read of a project lives inside the project it was read from,
//! so opening another one replaces all of it at once and nothing of the
//! previous project outlives it. A reading still running for the project
//! replaced runs to its end, and what it hands back is dropped with it; a
//! panic of it still ends the program.

use std::path::PathBuf;
use std::sync::Arc;

use cutaway_inspection::Inspection;
use eframe::egui;

use crate::compare::{CompareSession, Comparing, History};
use crate::loader::{Progress, Reading};
use crate::{OpenProjectError, OpenedProject, ProjectOpener, Session};

/// What the window has open.
pub(crate) enum Project {
    /// No project has been picked yet.
    Empty,
    /// A project is being opened on a thread of its own, its first picture
    /// included. Whatever was open before is gone already: the reader picked
    /// another folder, and the window speaks only of that one.
    Opening(Reading<Result<OpenProject, OpenProjectError>>),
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
    /// The versions of the project, the way to read one, and every reading
    /// taken. It answers for the whole project, so it stands beside the
    /// comparison rather than inside it and outlives every pair the reader
    /// puts against each other.
    history: History,
    /// None until a frame shows Compare. A comparison reads two versions of
    /// the sources, so it starts only once a frame shows it.
    comparison: Option<Comparing>,
}

/// Another project was asked to open while one was still opening. Opening
/// cannot be cancelled, so the one in flight stands and the new one is not
/// started.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct StillOpening;

impl Project {
    /// Starts opening the project at the path in place of whatever the
    /// window held, which is dropped at once. The opener reads the project
    /// and its first picture is arranged on a thread of their own, and the
    /// window is asked to paint once they have ended. Where the machine will
    /// not start that thread, the opening fails at once.
    pub(crate) fn open(
        &mut self,
        path: PathBuf,
        opener: &Arc<ProjectOpener>,
        context: egui::Context,
    ) -> Result<(), StillOpening> {
        if matches!(self, Self::Opening(_)) {
            return Err(StillOpening);
        }
        let opener = Arc::clone(opener);
        let started = Reading::start(context, move |progress: &Progress| {
            let read = opener(&path, progress)?;
            progress.arranging();
            Ok(OpenProject::new(read))
        });
        *self = match started {
            Ok(reading) => Self::Opening(reading),
            Err(source) => Self::Failed(OpenProjectError::Thread { source }),
        };
        Ok(())
    }

    /// Takes up the answer of an opening that has ended: the project it
    /// opened, or the reason it could not. An opening still running stands.
    /// A panic of the opening is raised here.
    pub(crate) fn take_opened(&mut self) {
        *self = match std::mem::replace(self, Self::Empty) {
            Self::Opening(reading) => match reading.end() {
                Ok(Ok(open)) => Self::Open(Box::new(open)),
                Ok(Err(error)) => Self::Failed(error),
                Err(running) => Self::Opening(running),
            },
            other => other,
        };
    }

    /// What the opening in flight has got to; None while nothing opens.
    pub(crate) fn opening(&self) -> Option<&Progress> {
        match self {
            Self::Opening(reading) => Some(reading.progress()),
            Self::Empty | Self::Open(_) | Self::Failed(_) => None,
        }
    }

    /// The explored picture of the open project; None while none is open.
    pub(crate) fn session(&self) -> Option<&Session> {
        match self {
            Self::Open(open) => Some(&open.session),
            Self::Empty | Self::Opening(_) | Self::Failed(_) => None,
        }
    }

    /// The explored picture of the open project; None while none is open.
    pub(crate) fn session_mut(&mut self) -> Option<&mut Session> {
        match self {
            Self::Open(open) => Some(open.session_mut()),
            Self::Empty | Self::Opening(_) | Self::Failed(_) => None,
        }
    }

    /// The comparison standing in front of the reader, without asking for
    /// one where none was asked for yet.
    pub(crate) fn comparison(&self) -> Option<&CompareSession> {
        match self {
            Self::Open(open) => open.comparison.as_ref()?.standing(),
            Self::Empty | Self::Opening(_) | Self::Failed(_) => None,
        }
    }

    /// What the reading of a pair has got to; None while no pair is read.
    pub(crate) fn reading_versions(&self) -> Option<&Progress> {
        match self {
            Self::Open(open) => open.comparison.as_ref()?.progress(),
            Self::Empty | Self::Opening(_) | Self::Failed(_) => None,
        }
    }

    /// The comparison of the open project, together with the history it
    /// reads. The first call starts reading the default pair on a thread of
    /// its own, and the window is asked to paint once it has ended. None
    /// while no project is open.
    pub(crate) fn comparing(
        &mut self,
        context: &egui::Context,
    ) -> Option<(&History, &mut Comparing)> {
        match self {
            Self::Open(open) => {
                let OpenProject {
                    history,
                    comparison,
                    ..
                } = &mut **open;
                let comparing =
                    comparison.get_or_insert_with(|| Comparing::asked(history, context.clone()));
                Some((history, comparing))
            }
            Self::Empty | Self::Opening(_) | Self::Failed(_) => None,
        }
    }

    /// Takes up the reading of a pair once it has ended: the versions it
    /// read enter the history, and the comparison stands or says why it
    /// cannot. A reading still running stands. A panic of the reading is
    /// raised here.
    pub(crate) fn take_compared(&mut self) {
        if let Self::Open(open) = self
            && let Some(comparing) = &mut open.comparison
        {
            comparing.take_read(&mut open.history);
        }
    }
}

impl OpenProject {
    /// The project as it stands once opened: its first picture arranged,
    /// and no comparison asked for yet. The history keeps the reading the
    /// project opened on, so a comparison that names that version does not
    /// read it again; the session owns the graph it explores, so the history
    /// holds a copy of its own, made here on the thread that opens the
    /// project.
    pub(crate) fn new(project: OpenedProject) -> Self {
        let mut history = History::new(project.versions, project.inspect_version);
        history.keep(
            project.version,
            Arc::new(Inspection {
                graph: project.graph.clone(),
                gaps: project.gaps.clone(),
            }),
        );
        Self {
            session: Session::open(project.graph, project.gaps, &project.plan, project.store),
            history,
            comparison: None,
        }
    }

    pub(crate) fn session_mut(&mut self) -> &mut Session {
        &mut self.session
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::sync::{Mutex, mpsc};
    use std::time::Duration;

    use cutaway_architecture::AnalyzerName;
    use cutaway_inspection::ports::progress::{InspectionStep, ProgressObserver};
    use cutaway_planning::Plan;

    use super::*;
    use crate::InspectVersionError;
    use cutaway_inspection::ports::project_history::VersionId;

    use crate::fixture::{
        Nowhere, counted_versions, graph_of, held_versions, listed, version_reading,
    };

    /// A project that opens, with one directory and no version to compare.
    fn readable() -> OpenedProject {
        OpenedProject {
            version: VersionId::new("unlisted").unwrap(),
            graph: graph_of(&["a"], &[], &[]),
            gaps: Vec::new(),
            plan: Plan::new(),
            store: Box::new(Nowhere),
            versions: Vec::new(),
            inspect_version: Box::new(|_, _| {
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

    fn opener(
        open: impl Fn(&Path, &dyn ProgressObserver) -> Result<OpenedProject, OpenProjectError>
        + Send
        + Sync
        + 'static,
    ) -> Arc<ProjectOpener> {
        Arc::new(Box::new(open))
    }

    /// An opener that tells its observer it reads with an analyzer, says so
    /// to the test, and opens a readable project once the test lets it go.
    struct Held {
        opener: Arc<ProjectOpener>,
        told: mpsc::Receiver<()>,
        release: mpsc::Sender<()>,
    }

    fn held() -> Held {
        let (release, gate) = mpsc::channel();
        let gate = Mutex::new(gate);
        let (tell, told) = mpsc::channel();
        let opener = opener(move |_, observer| {
            observer.step(InspectionStep::Analyzing {
                analyzer: AnalyzerName::new("Alpha").unwrap(),
                files: 2,
            });
            observer.file_read();
            tell.send(()).unwrap();
            gate.lock().unwrap().recv().unwrap();
            Ok(readable())
        });
        Held {
            opener,
            told,
            release,
        }
    }

    fn start(project: &mut Project, path: &str, opener: &Arc<ProjectOpener>) {
        project
            .open(PathBuf::from(path), opener, egui::Context::default())
            .expect("nothing else is opening");
    }

    /// Takes up the opening in flight once it has ended.
    fn settle(project: &mut Project) {
        while project.opening().is_some() {
            std::thread::sleep(Duration::from_millis(1));
            project.take_opened();
        }
    }

    fn opened() -> Project {
        let mut project = Project::Empty;
        start(&mut project, "readable", &opener(|_, _| Ok(readable())));
        settle(&mut project);
        project
    }

    #[test]
    fn a_finished_open_replaces_the_opening_with_the_open_project() {
        let mut project = Project::Empty;
        start(&mut project, "readable", &opener(|_, _| Ok(readable())));
        assert!(project.opening().is_some(), "the project opens in flight");

        settle(&mut project);

        assert!(project.session().is_some(), "the project stands open");
    }

    #[test]
    fn the_project_open_before_is_gone_as_soon_as_another_is_chosen() {
        let held = held();
        let mut project = opened();

        start(&mut project, "held", &held.opener);

        assert!(project.session().is_none(), "no project stands open");
        assert!(
            project.comparing(&egui::Context::default()).is_none(),
            "no comparison stands"
        );
        held.release.send(()).unwrap();
        settle(&mut project);
    }

    #[test]
    fn an_open_in_flight_refuses_another_open() {
        let held = held();
        let mut project = Project::Empty;
        start(&mut project, "held", &held.opener);

        let refused = project.open(
            PathBuf::from("unreadable"),
            &opener(|_, _| Err(unreadable())),
            egui::Context::default(),
        );

        assert_eq!(refused, Err(StillOpening));
        held.release.send(()).unwrap();
        settle(&mut project);
        assert!(
            project.session().is_some(),
            "the open in flight is the one that stands"
        );
    }

    #[test]
    fn the_loader_says_what_the_opening_told_it() {
        let held = held();
        let mut project = Project::Empty;
        start(&mut project, "held", &held.opener);
        held.told.recv().unwrap();

        let said = project.opening().map(Progress::said);

        assert_eq!(said.as_deref(), Some("Reading Alpha: 1 of 2 files"));
        held.release.send(()).unwrap();
        settle(&mut project);
    }

    #[test]
    fn a_failed_open_leaves_no_project() {
        let mut project = opened();

        start(
            &mut project,
            "unreadable",
            &opener(|_, _| Err(unreadable())),
        );
        settle(&mut project);

        assert!(matches!(project, Project::Failed(_)));
        assert!(project.session().is_none(), "no project stands open");
        assert!(
            project.comparing(&egui::Context::default()).is_none(),
            "no comparison outlives its project"
        );
    }

    #[test]
    #[should_panic(expected = "the opener broke")]
    fn a_panic_while_opening_is_raised_on_the_thread_that_takes_up_the_answer() {
        let mut project = Project::Empty;
        start(
            &mut project,
            "broken",
            &opener(|_, _| panic!("the opener broke")),
        );

        settle(&mut project);
    }

    #[test]
    fn opening_a_project_starts_it_with_no_comparison_asked_for() {
        let mut project = opened();
        let _ = project.comparing(&egui::Context::default());

        start(&mut project, "readable", &opener(|_, _| Ok(readable())));
        settle(&mut project);

        assert!(
            unasked(&project),
            "the comparison of the previous project is not carried into the next"
        );
    }

    #[test]
    fn a_project_without_versions_answers_the_comparison_with_why_it_cannot_stand() {
        let mut project = opened();

        let Some((_, comparing)) = project.comparing(&egui::Context::default()) else {
            panic!("an open project answers the comparison");
        };

        assert_eq!(
            comparing.failure(),
            Some("this project lists no version to compare")
        );
    }

    /// Whether the open project has been asked for no comparison yet.
    fn unasked(project: &Project) -> bool {
        let Project::Open(open) = project else {
            panic!("the project stands open");
        };
        open.comparison.is_none()
    }

    /// The project opened on v3 of the versions [`version_reading`] reads, its
    /// versions read through `inspect`.
    fn opened_on_v3(inspect: crate::VersionInspector) -> Project {
        let version = VersionId::new("v3").unwrap();
        let reading = version_reading(&version).unwrap();
        Project::Open(Box::new(OpenProject::new(OpenedProject {
            version,
            graph: reading.graph,
            gaps: reading.gaps,
            plan: Plan::new(),
            store: Box::new(Nowhere),
            versions: listed(&["v3", "v2", "v1"]),
            inspect_version: inspect,
        })))
    }

    /// Takes up the comparison read in flight once it has ended.
    fn settle_comparison(project: &mut Project) {
        while project.reading_versions().is_some() {
            std::thread::sleep(Duration::from_millis(1));
            project.take_compared();
        }
    }

    #[test]
    fn the_first_comparison_does_not_read_again_the_version_the_project_opened_on() {
        let (inspect, calls) = counted_versions(version_reading);
        let mut project = opened_on_v3(inspect);

        let _ = project.comparing(&egui::Context::default());
        settle_comparison(&mut project);

        assert!(project.comparison().is_some(), "the comparison stands");
        assert_eq!(calls.of("v3"), 0, "the opening read the version");
        assert_eq!(calls.of("v2"), 1);
    }

    #[test]
    fn a_comparison_read_that_ends_after_another_project_opened_is_dropped() {
        let (inspect, gate) = held_versions(version_reading);
        let mut project = opened_on_v3(inspect);
        let _ = project.comparing(&egui::Context::default());
        gate.asked();

        start(&mut project, "readable", &opener(|_, _| Ok(readable())));
        settle(&mut project);
        gate.release();
        gate.outlive();
        project.take_compared();

        assert!(
            unasked(&project),
            "the comparison read for the project before stays out of this one"
        );
    }
}
