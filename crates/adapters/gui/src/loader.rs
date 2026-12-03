//! The loader: work that reads on a thread of its own, what it has got to,
//! and the painting that stands where the picture will stand once it ends.
//!
//! The reading tells its [`Progress`] each step and each file as it goes;
//! the window reads the progress at its own pace, a few times a second, and
//! is never asked to paint once per file.

use std::io;
use std::num::NonZeroUsize;
use std::panic::{self, AssertUnwindSafe};
use std::process;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use cutaway_architecture::AnalyzerName;
use cutaway_inspection::READING_STACK_SIZE;
use cutaway_inspection::ports::progress::{InspectionStep, ProgressObserver};
use eframe::egui;

/// Work running on a thread of its own, together with what it has got to.
///
/// A panic of the work is a bug, and it ends the program as loudly as it
/// would have on the thread that paints. Nothing is cancelled: work whose
/// reading is dropped runs to its end, and what it returns is dropped.
pub(crate) struct Reading<T> {
    progress: Arc<Progress>,
    ending: Arc<Mutex<Ending<T>>>,
}

/// How far the work has come, as the thread that runs it and the reading
/// that waits for it both see it.
enum Ending<T> {
    /// The work runs, and its reading waits for it.
    Running,
    /// The work runs, and its reading was dropped.
    Abandoned,
    /// The work ended, and its reading has not taken up the end yet.
    Ended(thread::Result<T>),
    /// The reading has taken up the end.
    Taken,
}

/// A panic of work whose reading was dropped: nobody is left to raise it.
struct Unclaimed;

impl<T> Ending<T> {
    fn of(shared: &Mutex<Self>) -> MutexGuard<'_, Self> {
        shared.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Hands the end of the work to its reading. Where the reading was
    /// dropped, the end is dropped here, and a panic comes back unclaimed:
    /// ending the program is up to the thread that ran the work.
    fn settle(shared: &Mutex<Self>, end: thread::Result<T>) -> Result<(), Unclaimed> {
        let mut ending = Self::of(shared);
        match *ending {
            Self::Running => {
                *ending = Self::Ended(end);
                Ok(())
            }
            Self::Abandoned => end.map(drop).map_err(|_| Unclaimed),
            Self::Ended(_) | Self::Taken => unreachable!("only the work ends itself, once"),
        }
    }
}

impl<T: Send + 'static> Reading<T> {
    /// Starts the work on a thread of its own, with the stack a reading
    /// needs. However the work ends, returning or panicking, the window is
    /// then asked to paint, so the end is taken up without waiting for the
    /// next frame the loader asks for, or for any input at all where no
    /// loader stands.
    ///
    /// A panic of the work is raised on the thread that takes up its end,
    /// or that drops the reading after the work has ended. Where the reading
    /// was dropped while the work still ran, the thread that runs it ends
    /// the program.
    pub(crate) fn start(
        context: egui::Context,
        work: impl FnOnce(&Progress) -> T + Send + 'static,
    ) -> io::Result<Self> {
        Self::waking(move || context.request_repaint(), work)
    }

    /// Starts the work as [`Reading::start`] does, calling `wake` where it
    /// asks the window to paint.
    fn waking(
        wake: impl FnOnce() + Send + 'static,
        work: impl FnOnce(&Progress) -> T + Send + 'static,
    ) -> io::Result<Self> {
        let progress = Arc::new(Progress::new());
        let ending = Arc::new(Mutex::new(Ending::Running));
        let told = Arc::clone(&progress);
        let settled = Arc::clone(&ending);
        thread::Builder::new()
            .stack_size(READING_STACK_SIZE)
            .spawn(move || {
                let end = panic::catch_unwind(AssertUnwindSafe(|| work(&told)));
                if Ending::settle(&settled, end).is_err() {
                    // The panic hook has printed the panic as it happened.
                    eprintln!("a reading nobody waits for any more panicked; ending the program");
                    process::abort();
                }
                wake();
            })?;
        Ok(Self { progress, ending })
    }

    pub(crate) fn progress(&self) -> &Progress {
        &self.progress
    }

    /// What the work returned once it has ended, or the reading itself
    /// while it still runs. Work that panicked raises its panic here, on
    /// the thread that asks.
    pub(crate) fn end(self) -> Result<T, Self> {
        let end = {
            let mut ending = Ending::of(&self.ending);
            match std::mem::replace(&mut *ending, Ending::Taken) {
                Ending::Running => {
                    *ending = Ending::Running;
                    None
                }
                Ending::Ended(end) => Some(end),
                Ending::Abandoned | Ending::Taken => {
                    unreachable!("a reading is dropped and taken up only once")
                }
            }
        };
        match end {
            None => Err(self),
            Some(end) => Ok(end.unwrap_or_else(|panic| panic::resume_unwind(panic))),
        }
    }
}

impl<T> Drop for Reading<T> {
    /// Tells work still running that nobody waits for it, drops what ended
    /// work returned, and raises what ended work panicked with. A thread
    /// that is already unwinding ends the program on its own panic, and the
    /// panic hook has printed this one as it happened.
    fn drop(&mut self) {
        let mut ending = Ending::of(&self.ending);
        let end = std::mem::replace(&mut *ending, Ending::Abandoned);
        drop(ending);
        if let Ending::Ended(Err(panic)) = end
            && !thread::panicking()
        {
            panic::resume_unwind(panic);
        }
    }
}

/// What a reading has got to. Told from the threads that read, read on the
/// thread that paints.
pub(crate) struct Progress {
    /// What is being read, where the work reads more than one thing and
    /// says which; None while it names nothing.
    subject: Mutex<Option<String>>,
    stage: Mutex<Stage>,
    /// The files read in the stage that counts them.
    read: AtomicUsize,
}

/// The step a reading shows.
#[derive(Debug, Clone)]
enum Stage {
    ReadingTree,
    /// The analyzer surveys the project and does not yet know how many
    /// files it reads.
    Surveying(AnalyzerName),
    Analyzing {
        analyzer: AnalyzerName,
        files: NonZeroUsize,
    },
    Assembling,
    /// The window arranges the first picture of what was read.
    Arranging,
}

impl Progress {
    pub(crate) fn new() -> Self {
        Self {
            subject: Mutex::new(None),
            stage: Mutex::new(Stage::ReadingTree),
            read: AtomicUsize::new(0),
        }
    }

    /// Names what the reading reads from here on, in the reader's words.
    pub(crate) fn names(&self, subject: String) {
        *self.subject.lock().unwrap_or_else(PoisonError::into_inner) = Some(subject);
    }

    /// What the reading reads, as it last named it; None where it names
    /// nothing.
    pub(crate) fn subject(&self) -> Option<String> {
        self.subject
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// The window arranges the first picture of what was read.
    pub(crate) fn arranging(&self) {
        self.enter(Stage::Arranging);
    }

    fn enter(&self, stage: Stage) {
        let mut current = self.stage.lock().unwrap_or_else(PoisonError::into_inner);
        *current = stage;
        self.read.store(0, Ordering::Relaxed);
    }

    /// The step in progress, in the reader's words, with the files read of
    /// those to read while an analyzer reads them.
    pub(crate) fn said(&self) -> String {
        let stage = self
            .stage
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        match stage {
            Stage::ReadingTree => "Reading the files".to_owned(),
            Stage::Surveying(analyzer) => format!("Reading {analyzer}"),
            Stage::Analyzing { analyzer, files } => format!(
                "Reading {analyzer}: {} of {files} files",
                self.read.load(Ordering::Relaxed)
            ),
            Stage::Assembling => "Building the model".to_owned(),
            Stage::Arranging => "Arranging the picture".to_owned(),
        }
    }
}

impl ProgressObserver for Progress {
    fn step(&self, step: InspectionStep) {
        match step {
            InspectionStep::ReadingTree => self.enter(Stage::ReadingTree),
            InspectionStep::Surveying { analyzer } => self.enter(Stage::Surveying(analyzer)),
            // An analyzer with nothing to read passes in an instant, and a
            // count of none would only flash by: its survey stands until
            // the next step.
            InspectionStep::Analyzing { analyzer, files } => {
                if let Some(files) = NonZeroUsize::new(files) {
                    self.enter(Stage::Analyzing { analyzer, files });
                }
            }
            InspectionStep::Assembling => self.enter(Stage::Assembling),
        }
    }

    fn file_read(&self) {
        self.read.fetch_add(1, Ordering::Relaxed);
    }
}

/// The loader, standing where the picture will stand: what is being read,
/// where the reading names it, and the step in progress under a spinner that
/// says the window is at work.
pub(crate) fn show(ui: &mut egui::Ui, progress: &Progress) {
    ui.vertical_centered(|ui| {
        // The loader sits where the invitation sat, above the middle, so the
        // eye finds the answer where it asked the question.
        ui.add_space(ui.available_height() * 0.3);
        if let Some(subject) = progress.subject() {
            ui.heading(subject);
            ui.add_space(ui.spacing().item_spacing.y);
        }
        ui.spinner();
        ui.add_space(ui.spacing().item_spacing.y);
        ui.label(progress.said());
    });
}

#[cfg(test)]
mod tests {
    use std::any::Any;
    use std::sync::mpsc;
    use std::time::Duration;

    use super::*;

    const BUG: &str = "a bug in the reading";

    /// A reading of work that panics, and what tells when it woke the
    /// window.
    fn panicking() -> (Reading<()>, mpsc::Receiver<()>) {
        let (woken, wakes) = mpsc::channel();
        let reading = Reading::waking(
            move || woken.send(()).expect("the test waits for the wake"),
            |_| panic!("{BUG}"),
        )
        .expect("the machine starts threads");
        (reading, wakes)
    }

    fn woken(wakes: &mpsc::Receiver<()>) {
        wakes
            .recv_timeout(Duration::from_secs(10))
            .expect("the window is woken");
    }

    fn said(panic: &(dyn Any + Send)) -> Option<&str> {
        panic.downcast_ref::<String>().map(String::as_str)
    }

    #[test]
    fn a_reading_that_panics_wakes_the_window_and_raises_the_panic_where_its_end_is_taken_up() {
        let (reading, wakes) = panicking();

        woken(&wakes);
        let raised = panic::catch_unwind(AssertUnwindSafe(|| reading.end().is_ok()))
            .expect_err("the panic is raised");

        assert_eq!(said(raised.as_ref()), Some(BUG));
    }

    #[test]
    fn a_reading_dropped_after_its_work_panicked_raises_the_panic() {
        let (reading, wakes) = panicking();

        woken(&wakes);
        let raised = panic::catch_unwind(AssertUnwindSafe(|| drop(reading)))
            .expect_err("the panic is raised");

        assert_eq!(said(raised.as_ref()), Some(BUG));
    }

    #[test]
    fn a_panic_of_work_whose_reading_was_dropped_is_handed_back_to_end_the_program() {
        let (release, gate) = mpsc::channel::<()>();
        let reading = Reading::waking(
            || {},
            move |_| {
                let _ = gate.recv();
            },
        )
        .expect("the machine starts threads");
        let ending = Arc::clone(&reading.ending);

        drop(reading);
        let settled = Ending::settle(&ending, Err(Box::new(BUG)));
        release.send(()).expect("the work waits for the release");

        assert!(settled.is_err(), "nobody is left to raise the panic");
    }

    fn named(text: &str) -> AnalyzerName {
        AnalyzerName::new(text).unwrap()
    }

    fn surveying(analyzer: &str) -> InspectionStep {
        InspectionStep::Surveying {
            analyzer: named(analyzer),
        }
    }

    fn analyzing(analyzer: &str, files: usize) -> InspectionStep {
        InspectionStep::Analyzing {
            analyzer: named(analyzer),
            files,
        }
    }

    #[test]
    fn the_loader_names_each_step_as_the_reading_reaches_it() {
        let progress = Progress::new();
        assert_eq!(progress.said(), "Reading the files");

        progress.step(InspectionStep::ReadingTree);
        assert_eq!(progress.said(), "Reading the files");

        progress.step(surveying("Alpha"));
        assert_eq!(progress.said(), "Reading Alpha");

        progress.step(analyzing("Alpha", 3));
        assert_eq!(progress.said(), "Reading Alpha: 0 of 3 files");

        progress.file_read();
        progress.file_read();
        assert_eq!(progress.said(), "Reading Alpha: 2 of 3 files");

        progress.step(InspectionStep::Assembling);
        assert_eq!(progress.said(), "Building the model");

        progress.arranging();
        assert_eq!(progress.said(), "Arranging the picture");
    }

    #[test]
    fn the_loader_names_what_the_reading_says_it_reads() {
        let progress = Progress::new();
        assert_eq!(progress.subject(), None, "a reading names nothing at first");

        progress.names("Reading 1a2b3c4".to_owned());
        progress.step(InspectionStep::ReadingTree);

        assert_eq!(progress.subject().as_deref(), Some("Reading 1a2b3c4"));
        assert_eq!(progress.said(), "Reading the files");
    }

    #[test]
    fn an_analyzer_with_no_files_to_read_shows_no_count() {
        let progress = Progress::new();

        progress.step(surveying("Alpha"));
        progress.step(analyzing("Alpha", 0));

        assert_eq!(progress.said(), "Reading Alpha");
    }

    #[test]
    fn the_count_of_one_analyzer_does_not_carry_into_the_next() {
        let progress = Progress::new();
        progress.step(surveying("Alpha"));
        progress.step(analyzing("Alpha", 2));
        progress.file_read();
        progress.file_read();

        progress.step(surveying("Beta"));
        progress.step(analyzing("Beta", 5));

        assert_eq!(progress.said(), "Reading Beta: 0 of 5 files");
    }

    #[test]
    fn files_read_on_several_threads_at_once_are_all_counted() {
        let progress = Progress::new();
        progress.step(surveying("Alpha"));
        progress.step(analyzing("Alpha", 400));

        thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| {
                    for _ in 0..100 {
                        progress.file_read();
                    }
                });
            }
        });

        assert_eq!(progress.said(), "Reading Alpha: 400 of 400 files");
    }
}
