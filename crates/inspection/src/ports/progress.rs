use cutaway_architecture::AnalyzerName;

/// Driven port: who watches an inspection while it runs.
///
/// An inspection tells its observer each step as it begins, and each file an
/// analyzer has read as it completes:
///
/// ```text
///   ReadingTree
///   for each analyzer, in the order of the list:
///     Surveying { analyzer }
///     Analyzing { analyzer, files }    then one file_read per file
///   Assembling
/// ```
///
/// Files are read on several threads at once, so the observer is told from
/// any of them, and a file read is told while other files are still being
/// read. Telling is on the path of the reading itself: an observer records
/// what it is told and returns at once, and does whatever it shows with it
/// on its own time.
pub trait ProgressObserver: Sync {
    /// A step of the inspection begins; the one before it has ended.
    fn step(&self, step: InspectionStep);

    /// The analyzer of the step in progress has read one more of its files.
    fn file_read(&self);
}

/// One step of an inspection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InspectionStep {
    /// The files of the source tree are being listed with their contents.
    ReadingTree,
    /// The analyzer reads the project as a whole, and learns which of its
    /// files it reads.
    Surveying { analyzer: AnalyzerName },
    /// The analyzer reads each of `files` files and then resolves what they
    /// say. An analyzer that reads no file still takes this step, with none
    /// to read.
    Analyzing {
        analyzer: AnalyzerName,
        files: usize,
    },
    /// The model is built out of the tree and everything the analyzers read.
    Assembling,
}

/// An observer that ignores everything it is told, for an inspection no one
/// watches.
#[derive(Debug, Clone, Copy, Default)]
pub struct Unobserved;

impl ProgressObserver for Unobserved {
    fn step(&self, _step: InspectionStep) {}

    fn file_read(&self) {}
}
