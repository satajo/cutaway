use crate::ports::source_analyzer::{FileReading, SourceAnalyzer, SourceStructure, Surveyed};
use crate::ports::source_tree::SourceFile;

/// Runs one analyzer over a set of files: the survey, then the reading of
/// each file the survey says the analyzer reads, in file order, then the
/// resolution of all of it.
///
/// The gaps come out in that order too: the survey's, each read file's, and
/// the resolution's.
pub fn analyze<A: SourceAnalyzer>(analyzer: &A, files: &[SourceFile]) -> SourceStructure {
    let Surveyed { survey, mut gaps } = analyzer.survey(files);
    let read: Vec<&SourceFile> = files
        .iter()
        .filter(|file| analyzer.reads(&survey, &file.path))
        .collect();

    let mut readings = Vec::with_capacity(read.len());
    for file in read {
        let FileReading {
            reading,
            gaps: file_gaps,
        } = analyzer.read(&survey, file);
        gaps.extend(file_gaps);
        readings.push(reading);
    }

    let resolved = analyzer.resolve(survey, readings);
    gaps.extend(resolved.gaps);
    SourceStructure { gaps, ..resolved }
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

        fn resolve(&self, survey: SourcePath, readings: Vec<SourcePath>) -> SourceStructure {
            SourceStructure {
                gaps: readings
                    .iter()
                    .map(|reading| gap_at(reading, "resolve"))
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
}
