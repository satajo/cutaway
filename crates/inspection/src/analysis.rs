use std::io;
use std::num::NonZeroUsize;
use std::panic;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

use crate::ports::progress::{InspectionStep, ProgressObserver, Unobserved};
use crate::ports::source_analyzer::{FileReading, SourceAnalyzer, SourceStructure, Surveyed};
use crate::ports::source_tree::SourceFile;

/// Runs one analyzer over a set of files: the survey, then the reading of
/// each file the survey says the analyzer reads, then the index of every
/// reading, then the witness of each reading, then the resolution of all of
/// it, which sees the readings and the witnesses in file order.
///
/// The gaps come out in that order too: the survey's, each read file's in
/// file order, and the resolution's. The files are read and witnessed on
/// every core of the machine, and what comes out is what reading and
/// witnessing them one after another yields.
///
/// Analysis fails only where the machine will not start a thread to read on.
pub fn analyze<A: SourceAnalyzer>(
    analyzer: &A,
    files: &[SourceFile],
) -> Result<SourceStructure, WorkerUnavailable> {
    run(analyzer, files, available_workers(), &Unobserved)
}

/// The stack of every thread that reads a version, in bytes. The analyzers
/// walk syntax trees one stack frame per level of nesting, so the deepest
/// nesting a file holds sets the stack its reading needs. This is eight
/// times the 8 MiB a main thread is given, so a reading never has less room
/// than it has on the main thread; a stack is reserved address space, and
/// only the part a reading reaches is backed by memory.
pub const READING_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The machine would not start a thread to read the files on.
#[derive(Debug, thiserror::Error)]
#[error("cannot start a thread to read the files on")]
pub struct WorkerUnavailable {
    #[from]
    source: io::Error,
}

/// Runs one analyzer as [`analyze`] does, reading and witnessing files on
/// `workers` threads and telling the observer each step and each file read.
pub(crate) fn run<A: SourceAnalyzer>(
    analyzer: &A,
    files: &[SourceFile],
    workers: NonZeroUsize,
    observer: &dyn ProgressObserver,
) -> Result<SourceStructure, WorkerUnavailable> {
    let name = analyzer.name();
    observer.step(InspectionStep::Surveying {
        analyzer: name.clone(),
    });
    let Surveyed { survey, mut gaps } = analyzer.survey(files);
    let read: Vec<&SourceFile> = files
        .iter()
        .filter(|file| analyzer.reads(&survey, &file.path))
        .collect();
    observer.step(InspectionStep::Analyzing {
        analyzer: name,
        files: read.len(),
    });

    let file_readings = each(&read, workers, |file| {
        let reading = analyzer.read(&survey, file);
        observer.file_read();
        reading
    })?;
    let mut readings = Vec::with_capacity(file_readings.len());
    for FileReading {
        reading,
        gaps: file_gaps,
    } in file_readings
    {
        gaps.extend(file_gaps);
        readings.push(reading);
    }

    let index = analyzer.index(&survey, &readings);
    let witnesses = each(&readings, workers, |reading| {
        analyzer.witness(&survey, &index, reading)
    })?;
    let resolved = analyzer.resolve(survey, index, readings, witnesses);
    gaps.extend(resolved.gaps);
    Ok(SourceStructure { gaps, ..resolved })
}

/// Every core the machine offers, or one where the machine does not say how
/// many it offers: the count only sets how fast files are read, never what
/// reading them yields.
pub(crate) fn available_workers() -> NonZeroUsize {
    thread::available_parallelism().unwrap_or(NonZeroUsize::MIN)
}

/// Does the work of every item on at most `workers` threads, the results in
/// the order of the items. Each thread has [`READING_STACK_SIZE`] of stack.
///
/// Each worker takes the next item no worker has taken yet until none is
/// left, so a few slow items keep a worker each busy while the others work
/// on. Each result is put back at the position of its item.
///
/// Where a worker cannot be started, the workers already started take no
/// further item, and once they have stopped the failure is the answer.
fn each<T: Sync, R: Send>(
    items: &[T],
    workers: NonZeroUsize,
    work: impl Fn(&T) -> R + Sync,
) -> Result<Vec<R>, WorkerUnavailable> {
    let workers = workers.get().min(items.len());
    if workers <= 1 {
        return Ok(items.iter().map(work).collect());
    }

    let next = AtomicUsize::new(0);
    let take = || {
        let mut taken = Vec::new();
        loop {
            let index = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(index) else {
                break taken;
            };
            taken.push((index, work(item)));
        }
    };
    let taken: Vec<Vec<(usize, R)>> = thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        let mut refused = None;
        for _ in 0..workers {
            match thread::Builder::new()
                .stack_size(READING_STACK_SIZE)
                .spawn_scoped(scope, take)
            {
                Ok(handle) => handles.push(handle),
                Err(error) => {
                    next.store(items.len(), Ordering::Relaxed);
                    refused = Some(error);
                    break;
                }
            }
        }
        let taken = handles
            .into_iter()
            .map(|handle| {
                handle
                    .join()
                    .unwrap_or_else(|panic| panic::resume_unwind(panic))
            })
            .collect();
        match refused {
            Some(error) => Err(WorkerUnavailable::from(error)),
            None => Ok(taken),
        }
    })?;

    let mut placed: Vec<Option<R>> = items.iter().map(|_| None).collect();
    for (index, result) in taken.into_iter().flatten() {
        placed[index] = Some(result);
    }
    Ok(placed
        .into_iter()
        .map(|result| result.expect("every item is taken by exactly one worker"))
        .collect())
}

#[cfg(test)]
mod tests {
    use cutaway_architecture::AnalyzerName;

    use super::*;
    use crate::ports::source_analyzer::{AnalysisGap, GapReason};
    use crate::ports::source_tree::SourcePath;

    /// Reads the files ending in `.read`. Each stage leaves a gap at the
    /// place it read, the survey at the first file, so the order of the
    /// gaps tells which stage spoke when.
    struct Recorder;

    fn gap_at(path: &SourcePath, detail: &str) -> AnalysisGap {
        AnalysisGap {
            path: path.clone(),
            reason: GapReason::ManifestPartUnreadable {
                detail: detail.to_owned(),
            },
        }
    }

    impl SourceAnalyzer for Recorder {
        type Survey = SourcePath;
        type Reading = SourcePath;
        type Index = ();
        type Witness = SourcePath;

        fn name(&self) -> AnalyzerName {
            AnalyzerName::new("Recorder").unwrap()
        }

        fn survey(&self, files: &[SourceFile]) -> Surveyed<SourcePath> {
            let first = files[0].path.clone();
            Surveyed {
                gaps: vec![gap_at(&first, "survey")],
                survey: first,
            }
        }

        fn reads(&self, _survey: &SourcePath, path: &SourcePath) -> bool {
            path.extension() == Some("read")
        }

        fn read(&self, _survey: &SourcePath, file: &SourceFile) -> FileReading<SourcePath> {
            FileReading {
                reading: file.path.clone(),
                gaps: vec![gap_at(&file.path, "read")],
            }
        }

        fn index(&self, _survey: &SourcePath, _readings: &[SourcePath]) {}

        fn witness(&self, _survey: &SourcePath, (): &(), reading: &SourcePath) -> SourcePath {
            reading.clone()
        }

        fn resolve(
            &self,
            survey: SourcePath,
            (): (),
            _readings: Vec<SourcePath>,
            witnesses: Vec<SourcePath>,
        ) -> SourceStructure {
            SourceStructure {
                gaps: witnesses
                    .iter()
                    .map(|witness| gap_at(witness, "resolve"))
                    .chain([gap_at(&survey, "resolve")])
                    .collect(),
                ..SourceStructure::default()
            }
        }
    }

    fn file(path: &str) -> SourceFile {
        SourceFile {
            path: SourcePath::new(path).unwrap(),
            contents: Vec::new(),
        }
    }

    #[test]
    fn gaps_come_from_the_survey_then_each_read_file_in_file_order_then_the_resolution() {
        let files = [file("b.read"), file("skipped"), file("a.read")];

        let gaps: Vec<String> = analyze(&Recorder, &files)
            .expect("the machine starts threads")
            .gaps
            .iter()
            .map(|gap| {
                let GapReason::ManifestPartUnreadable { detail } = &gap.reason else {
                    unreachable!("the recorder leaves no other gap")
                };
                format!("{} {detail}", gap.path)
            })
            .collect();

        assert_eq!(
            gaps,
            [
                "b.read survey",
                "b.read read",
                "a.read read",
                "b.read resolve",
                "a.read resolve",
                "b.read resolve",
            ]
        );
    }

    /// Reads every file by recursing a fixed number of levels, each level
    /// holding a kibibyte of its own on the stack, as an analyzer walking a
    /// deeply nested syntax tree does.
    struct Descender {
        levels: usize,
    }

    fn descend(levels: usize) -> u8 {
        let frame = std::hint::black_box([1u8; 1024]);
        if levels == 0 {
            return frame[0];
        }
        descend(levels - 1).wrapping_add(frame[levels % frame.len()])
    }

    impl SourceAnalyzer for Descender {
        type Survey = ();
        type Reading = u8;
        type Index = ();
        type Witness = ();

        fn name(&self) -> AnalyzerName {
            AnalyzerName::new("Descender").unwrap()
        }

        fn survey(&self, _files: &[SourceFile]) -> Surveyed<()> {
            Surveyed {
                survey: (),
                gaps: Vec::new(),
            }
        }

        fn reads(&self, (): &(), _path: &SourcePath) -> bool {
            true
        }

        fn read(&self, (): &(), _file: &SourceFile) -> FileReading<u8> {
            FileReading {
                reading: descend(self.levels),
                gaps: Vec::new(),
            }
        }

        fn index(&self, (): &(), _readings: &[u8]) {}

        fn witness(&self, (): &(), (): &(), _reading: &u8) {}

        fn resolve(
            &self,
            (): (),
            (): (),
            _readings: Vec<u8>,
            _witnesses: Vec<()>,
        ) -> SourceStructure {
            SourceStructure::default()
        }
    }

    #[test]
    fn a_file_nesting_deeper_than_a_main_thread_stack_holds_reads_on_many_workers() {
        // Twelve thousand levels of a kibibyte each pass the 8 MiB of a main
        // thread and the 2 MiB of a thread started without a stack size.
        let deep = Descender { levels: 12 * 1024 };
        let files: Vec<SourceFile> = (0..8).map(|n| file(&format!("{n}.deep"))).collect();

        let structure = run(&deep, &files, NonZeroUsize::new(4).unwrap(), &Unobserved);

        assert!(structure.is_ok(), "every file is read");
    }
}
