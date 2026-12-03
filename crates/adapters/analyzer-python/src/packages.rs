//! The packages the `pyproject.toml` files of a tree declare, and which of
//! them a requirement names.

use std::collections::{BTreeMap, BTreeSet};

use cutaway_architecture::{Colour, MarkLabel, PackageName};
use cutaway_inspection::ports::source_analyzer::{
    AnalysisGap, DirectoryMark, GapReason, OtherManifests,
};
use cutaway_inspection::ports::source_tree::{DirectoryPath, SourcePath};

use crate::requirement::{DistributionName, NormalizedName};

/// The colour a Python package mark is painted in.
const MARK_COLOUR: Colour = Colour {
    red: 255,
    green: 212,
    blue: 59,
};

/// One package a `pyproject.toml` declares.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveredPackage {
    pub name: DistributionName,
    pub manifest: SourcePath,
}

impl DiscoveredPackage {
    /// The directory the manifest stands in: the root for a manifest at the
    /// top of the tree.
    pub fn directory(&self) -> DirectoryPath {
        self.manifest.directory()
    }

    /// The name as the manifest writes it, as the picture shows it.
    fn package_name(&self) -> PackageName {
        PackageName::new(self.name.as_str()).expect("a package name is not empty")
    }

    /// The mark the package puts on its directory.
    pub fn mark(&self) -> DirectoryMark {
        DirectoryMark {
            directory: self.directory(),
            label: MarkLabel::new("python package").expect("the label is not empty"),
            package: self.package_name(),
            colour: MARK_COLOUR,
        }
    }
}

/// What a requirement's name names among the packages of the repository.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequiredPackage {
    /// The directory of the one package carrying the name.
    Within(DirectoryPath),
    /// A name two or more packages of the repository carry, so nothing tells
    /// which of them the requirement means.
    Shared(SharedName),
    /// No package of the repository carries the name.
    Outside,
}

/// A name two or more packages of the repository carry.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct SharedName(NormalizedName);

/// Every package of the tree, by the name all spellings of it share.
#[derive(Debug, Default)]
pub struct Packages(BTreeMap<NormalizedName, Vec<DiscoveredPackage>>);

impl Packages {
    pub fn new(packages: impl IntoIterator<Item = DiscoveredPackage>) -> Self {
        let mut by_name: BTreeMap<NormalizedName, Vec<DiscoveredPackage>> = BTreeMap::new();
        for package in packages {
            by_name
                .entry(package.name.normalized())
                .or_default()
                .push(package);
        }
        for carrying in by_name.values_mut() {
            carrying.sort_by(|a, b| a.manifest.cmp(&b.manifest));
        }
        Self(by_name)
    }

    /// Every package, ordered by name, then by manifest.
    pub fn iter(&self) -> impl Iterator<Item = &DiscoveredPackage> {
        self.0.values().flatten()
    }

    pub fn resolve(&self, name: &NormalizedName) -> RequiredPackage {
        match self.0.get(name).map(Vec::as_slice) {
            None | Some([]) => RequiredPackage::Outside,
            Some([package]) => RequiredPackage::Within(package.directory()),
            Some(_) => RequiredPackage::Shared(SharedName(name.clone())),
        }
    }

    /// One gap at every manifest declaring a shared name that something
    /// names, each under the name as that manifest writes it and naming the
    /// other manifests carrying it.
    pub fn shared_name_gaps(&self, named: &BTreeSet<SharedName>) -> Vec<AnalysisGap> {
        named
            .iter()
            .map(|SharedName(name)| &self.0[name])
            .flat_map(|carrying| {
                carrying.iter().map(|package| AnalysisGap {
                    path: package.manifest.clone(),
                    reason: GapReason::SharedPackageName {
                        name: package.package_name(),
                        others: OtherManifests::new(
                            carrying
                                .iter()
                                .filter(|other| other.manifest != package.manifest)
                                .map(|other| other.manifest.clone()),
                        )
                        .expect("a shared name is declared by two manifests or more"),
                    },
                })
            })
            .collect()
    }
}
