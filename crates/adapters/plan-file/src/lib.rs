//! JSON plan store adapter: persists a [`cutaway_planning::Plan`] as
//! `cutaway.json` in the root of the planned repository.
//!
//! The file lives in the repository on purpose: it is the hand-off artifact
//! for an agent working in that repository, and it versions together with
//! the code it talks about. The format is versioned and stable; treat any
//! change to it as a breaking change of the agent contract.
//!
//! Every entry names elements by their ids, and an id is a path. A
//! directory or a file is its path from the root of the repository, its
//! segments joined by `/` and without a leading `./`: `crates/engine`,
//! `crates/engine/src/lib.rs`. The root itself is `.`, and is a subject like
//! any other element. A declaration written in a file is its file, its kind
//! and its name: `crates/engine/src/lib.rs#type:Config`,
//! `crates/engine/src/lib.rs#function:Config::new`, and
//! `crates/engine/src/lib.rs#module:tests` for a module written inline.
//!
//! Every relation the file stores - in changes and in relation-subject
//! annotations alike - is a concrete source-level relation: real element
//! ids on both ends, never a rolled-up boundary pair and never a synthetic
//! `#self` own-content id. Files written before this contract held may
//! carry both; loading a plan against a known base graph expands and strips
//! them through `cutaway_planning`'s normalization (`Plan::normalized`).
//! This store stays a dumb serializer and applies none of that itself.
//!
//! A `remove-element` entry takes the containment subtree of the element
//! with it: the entry for the root of a subtree is the whole intent, and
//! the parts inside it carry no entry of their own. The `remove-relation`
//! entries beside it spell out the external couplings that must go first -
//! every dependency crossing the border of that subtree, in both
//! directions. The couplings interior to the subtree need no entry: they
//! leave with the code that holds them.
//!
//! An `add-element` entry names an element that exists only in the plan.
//! Its `kind` is one of four: `directory` or `file`, which go inside a
//! directory and whose `name` is one path segment, or `type` or `function`,
//! which go inside a file. Its id is where the element is to be created:
//! `crates/engine/src/wiring.rs` for a file `wiring.rs` inside
//! `crates/engine/src`, `notes.md` for a file `notes.md` inside the root,
//! `crates/engine/src/lib.rs#type:Port` for a type `Port` inside
//! `crates/engine/src/lib.rs`, and `crates/engine/src/lib.rs#function:run`
//! for a function `run` there. Create the element exactly there: the next
//! inspection finds it under the same id, so every entry about it keeps its
//! subject. Exactly one `add-relation` entry of kind `contains` has the id
//! of the element as its `to`, and its `from` is the element it goes
//! inside. The id is the one the scheme above gives an element of its
//! `kind` and `name` inside that `from`: a directory or a file is `from`
//! and its name joined by `/` (its name alone inside the root), a type or a
//! function is `from`, `#`, its kind, `:` and its name. A file holding an
//! addition with no such containment or with more than one, or one whose
//! id is not the one its containment and its name give, is corrupt. A plan
//! adds nothing else: no inline module, no
//! mark on a directory, and nothing inside a type or a function. A planned
//! manifest file, or a note, says that a planned directory is meant to be a
//! package.
//!
//! A `modifications` entry states how one element that stays is to change:
//! `rename` with the name it takes, `split` with the names it becomes,
//! `merge` with the id of the element it folds into, or `rework`, whose
//! `note` is the description of the work. At most one entry per subject, and
//! every subject is an element the inspected architecture holds. These are
//! structured intents for an agent to interpret, not changes to the graph:
//! no entry beside them redraws a dependency, because which couplings
//! survive a rename, a split or a merge is the work being ordered. A file
//! written before modifications existed carries no such array, and loads as
//! a plan with none.

mod format;

use std::path::{Path, PathBuf};

use cutaway_planning::Plan;
use cutaway_planning::ports::plan_store::{PlanStore, PlanStoreError};

pub struct JsonPlanStore {
    file: PathBuf,
}

impl JsonPlanStore {
    /// The store for the repository rooted at `repository`.
    #[must_use]
    pub fn for_repository(repository: &Path) -> Self {
        Self {
            file: repository.join("cutaway.json"),
        }
    }
}

impl PlanStore for JsonPlanStore {
    fn load(&self) -> Result<Option<Plan>, PlanStoreError> {
        let text = match std::fs::read_to_string(&self.file) {
            Ok(text) => text,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => {
                return Err(PlanStoreError::Unreadable {
                    reason: error.to_string(),
                });
            }
        };
        let stored: format::StoredPlan =
            serde_json::from_str(&text).map_err(|error| PlanStoreError::Corrupt {
                reason: error.to_string(),
            })?;
        stored.into_plan().map(Some)
    }

    fn save(&self, plan: &Plan) -> Result<(), PlanStoreError> {
        let stored = format::StoredPlan::from_plan(plan);
        let text = serde_json::to_string_pretty(&stored).expect("the format is serializable");
        std::fs::write(&self.file, text + "\n").map_err(|error| PlanStoreError::Unwritable {
            reason: error.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use cutaway_architecture::{
        ArchitectureGraph, Element, ElementId, ElementName, Relation, RelationKind,
    };
    use cutaway_planning::{
        Modification, ModificationKind, Note, PlannedKind, ProposedChange, SplitParts, Subject,
        addition_of_element,
    };

    use super::*;

    fn relation(from: &str, to: &str) -> Relation {
        Relation {
            from: ElementId::new(from).unwrap(),
            to: ElementId::new(to).unwrap(),
            kind: RelationKind::DependsOn,
        }
    }

    fn marked_up_plan() -> Plan {
        let mut plan = Plan::new();
        plan.propose(ProposedChange::RemoveRelation(relation("a", "b")))
            .unwrap();
        plan.explain(
            &ProposedChange::RemoveRelation(relation("a", "b")),
            Some(Note::new("cut the cycle").unwrap()),
        )
        .unwrap();
        plan.propose(ProposedChange::AddRelation(relation("a", "c")))
            .unwrap();
        plan.annotate(
            Subject::Element(ElementId::new("a").unwrap()),
            Note::new("deprecated, shrink it").unwrap(),
        );
        plan.plan_modification(Modification {
            subject: ElementId::new("b").unwrap(),
            kind: ModificationKind::Split {
                into: SplitParts::new(vec![
                    ElementName::new("engine").unwrap(),
                    ElementName::new("transport").unwrap(),
                ])
                .unwrap(),
            },
            note: Some(Note::new("the transport belongs on its own").unwrap()),
        });
        plan
    }

    /// A repository holding nothing but its root.
    fn empty_repository() -> ArchitectureGraph {
        let mut graph = ArchitectureGraph::new();
        graph
            .add_element(Element::directory(
                ElementId::root(),
                ElementName::new("repo").unwrap(),
                BTreeSet::new(),
            ))
            .unwrap();
        graph
    }

    /// Plans `kind` named `name` inside `parent`, on `base` with what the
    /// plan already adds drawn in.
    fn add(plan: &mut Plan, base: &ArchitectureGraph, parent: &str, kind: PlannedKind, name: &str) {
        let changes = addition_of_element(
            &plan.viewed_architecture(base),
            &ElementId::new(parent).unwrap(),
            kind,
            &ElementName::new(name).unwrap(),
        )
        .unwrap();
        for change in changes {
            plan.propose(change).unwrap();
        }
    }

    /// A plan file whose changes are the entries given.
    fn plan_file(changes: &str) -> String {
        format!(r#"{{"version": 1, "changes": [{changes}], "annotations": []}}"#)
    }

    fn added(id: &str, name: &str, kind: &str) -> String {
        format!(
            r#"{{"action": "add-element", "element": {{"id": "{id}", "name": "{name}", "kind": "{kind}"}}}}"#
        )
    }

    fn contained(from: &str, to: &str) -> String {
        format!(
            r#"{{"action": "add-relation", "relation": {{"from": "{from}", "to": "{to}", "kind": "contains"}}}}"#
        )
    }

    /// The reason a store gives for refusing its file as corrupt.
    fn corruption(store: &JsonPlanStore) -> String {
        match store.load() {
            Err(PlanStoreError::Corrupt { reason }) => reason,
            other => panic!("expected the file to be corrupt, it loads as {other:?}"),
        }
    }

    fn write(dir: &tempfile::TempDir, text: &str) -> JsonPlanStore {
        std::fs::write(dir.path().join("cutaway.json"), text).unwrap();
        JsonPlanStore::for_repository(dir.path())
    }

    #[test]
    fn a_saved_plan_loads_back_identically() {
        let dir = tempfile::tempdir().unwrap();
        let store = JsonPlanStore::for_repository(dir.path());
        let plan = marked_up_plan();

        store.save(&plan).unwrap();
        assert_eq!(store.load().unwrap(), Some(plan));
    }

    #[test]
    fn a_plan_adding_each_kind_of_element_loads_back_identically() {
        let base = empty_repository();
        let mut plan = Plan::new();
        add(&mut plan, &base, ".", PlannedKind::Directory, "engine");
        add(&mut plan, &base, "engine", PlannedKind::File, "lib.rs");
        add(&mut plan, &base, "engine/lib.rs", PlannedKind::Type, "Port");
        add(
            &mut plan,
            &base,
            "engine/lib.rs",
            PlannedKind::Function,
            "run",
        );
        let dir = tempfile::tempdir().unwrap();
        let store = JsonPlanStore::for_repository(dir.path());

        store.save(&plan).unwrap();
        assert_eq!(store.load().unwrap(), Some(plan));

        let text = std::fs::read_to_string(dir.path().join("cutaway.json")).unwrap();
        for stored in [
            r#""id": "engine""#,
            r#""id": "engine/lib.rs""#,
            r#""id": "engine/lib.rs#type:Port""#,
            r#""id": "engine/lib.rs#function:run""#,
            r#""kind": "directory""#,
            r#""kind": "file""#,
            r#""kind": "type""#,
            r#""kind": "function""#,
            r#""from": ".""#,
        ] {
            assert!(text.contains(stored), "{stored} is missing from {text}");
        }
    }

    #[test]
    fn the_root_is_a_subject_like_any_other_element() {
        let root = ElementId::root();
        let mut plan = Plan::new();
        plan.annotate(
            Subject::Element(root.clone()),
            Note::new("the whole repository").unwrap(),
        );
        plan.plan_modification(Modification {
            subject: root,
            kind: ModificationKind::Rework,
            note: Some(Note::new("flatten the layout").unwrap()),
        });
        let dir = tempfile::tempdir().unwrap();
        let store = JsonPlanStore::for_repository(dir.path());

        store.save(&plan).unwrap();
        assert_eq!(store.load().unwrap(), Some(plan));
    }

    #[test]
    fn a_project_without_a_stored_plan_has_none() {
        let dir = tempfile::tempdir().unwrap();
        let store = JsonPlanStore::for_repository(dir.path());
        assert_eq!(store.load().unwrap(), None);
    }

    #[test]
    fn a_corrupt_file_is_reported_not_ignored() {
        let dir = tempfile::tempdir().unwrap();
        let store = write(&dir, "not json");
        assert!(matches!(store.load(), Err(PlanStoreError::Corrupt { .. })));
    }

    #[test]
    fn the_stored_form_is_readable_json_for_agents() {
        let dir = tempfile::tempdir().unwrap();
        let store = JsonPlanStore::for_repository(dir.path());
        store.save(&marked_up_plan()).unwrap();

        let text = std::fs::read_to_string(dir.path().join("cutaway.json")).unwrap();
        assert!(text.contains("\"version\": 1"));
        assert!(text.contains("remove-relation"));
        assert!(text.contains("cut the cycle"));
        assert!(text.contains("\"modify\": \"split\""));
    }

    #[test]
    fn a_plan_file_written_before_modifications_existed_still_loads() {
        let dir = tempfile::tempdir().unwrap();
        let store = write(&dir, r#"{"version": 1, "changes": [], "annotations": []}"#);
        assert_eq!(store.load().unwrap(), Some(Plan::new()));
    }

    #[test]
    fn a_split_naming_a_single_element_is_reported_as_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let store = write(
            &dir,
            r#"{"version": 1, "changes": [], "annotations": [], "modifications":
               [{"subject": "a", "modify": "split", "into": ["engine"]}]}"#,
        );
        assert!(matches!(store.load(), Err(PlanStoreError::Corrupt { .. })));
    }

    #[test]
    fn an_added_element_of_a_kind_a_plan_cannot_add_is_reported_as_corrupt() {
        for kind in ["project", "package", "module"] {
            let dir = tempfile::tempdir().unwrap();
            let store = write(
                &dir,
                &format!(
                    r#"{{"version": 1, "changes": [{{"action": "add-element", "element":
                       {{"id": "engine", "name": "engine", "kind": "{kind}"}}}}],
                       "annotations": []}}"#
                ),
            );
            assert!(
                matches!(store.load(), Err(PlanStoreError::Corrupt { .. })),
                "a plan adds no {kind}"
            );
        }
    }

    #[test]
    fn an_added_directory_or_file_named_by_more_than_one_path_segment_is_reported_as_corrupt() {
        for kind in ["directory", "file"] {
            let dir = tempfile::tempdir().unwrap();
            let store = write(
                &dir,
                &plan_file(
                    &[
                        added("app/src/lib.rs", "src/lib.rs", kind),
                        contained("app", "app/src/lib.rs"),
                    ]
                    .join(", "),
                ),
            );
            assert!(
                corruption(&store).contains("one path segment"),
                "a {kind} is named by one path segment"
            );
        }
    }

    #[test]
    fn a_hand_written_addition_inside_an_inspected_element_loads() {
        let dir = tempfile::tempdir().unwrap();
        let store = write(
            &dir,
            &plan_file(
                &[
                    added("crates/engine/wiring.rs", "wiring.rs", "file"),
                    contained("crates/engine", "crates/engine/wiring.rs"),
                    added("build#type:Port", "Port", "type"),
                    contained("build", "build#type:Port"),
                ]
                .join(", "),
            ),
        );
        let plan = store.load().unwrap().expect("the file holds a plan");
        for id in ["crates/engine/wiring.rs", "build#type:Port"] {
            assert!(
                plan.plans_addition_of_element(&ElementId::new(id).unwrap()),
                "{id} is planned"
            );
        }
    }

    #[test]
    fn an_added_element_no_containment_puts_anywhere_is_reported_as_corrupt() {
        for (id, name, kind) in [
            ("engine", "engine", "directory"),
            ("notes.md", "notes.md", "file"),
            ("lib.rs#type:Port", "Port", "type"),
            ("lib.rs#function:run", "run", "function"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let store = write(&dir, &plan_file(&added(id, name, kind)));
            let reason = corruption(&store);
            assert!(
                reason.contains(id) && reason.contains("contains"),
                "the {kind} {id} has no containment: {reason}"
            );
        }
    }

    #[test]
    fn an_added_element_put_inside_two_elements_is_reported_as_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let store = write(
            &dir,
            &plan_file(
                &[
                    added("engine", "engine", "directory"),
                    contained(".", "engine"),
                    contained("crates", "engine"),
                ]
                .join(", "),
            ),
        );
        let reason = corruption(&store);
        assert!(
            reason.contains("engine") && reason.contains("crates"),
            "{reason}"
        );
    }

    #[test]
    fn an_added_directory_or_file_whose_id_is_not_its_path_inside_its_parent_is_reported_as_corrupt()
     {
        for (id, name, kind, parent, expected) in [
            ("crates/engine", "engine", "directory", ".", "engine"),
            ("engine", "motor", "file", ".", "motor"),
            ("crates/engine", "engine", "file", "app", "app/engine"),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let store = write(
                &dir,
                &plan_file(&[added(id, name, kind), contained(parent, id)].join(", ")),
            );
            let reason = corruption(&store);
            assert!(
                reason.contains(id) && reason.contains(&format!("is {expected}")),
                "a {kind} named {name} inside {parent} is {expected}, not {id}: {reason}"
            );
        }
    }

    #[test]
    fn an_added_type_or_function_whose_id_is_not_its_place_in_its_file_is_reported_as_corrupt() {
        for (id, name, kind, parent, expected) in [
            (
                "lib.rs#function:Port",
                "Port",
                "type",
                "lib.rs",
                "lib.rs#type:Port",
            ),
            (
                "lib.rs#function:run",
                "start",
                "function",
                "lib.rs",
                "lib.rs#function:start",
            ),
            (
                "lib.rs#type:Port",
                "Port",
                "type",
                "main.rs",
                "main.rs#type:Port",
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let store = write(
                &dir,
                &plan_file(&[added(id, name, kind), contained(parent, id)].join(", ")),
            );
            let reason = corruption(&store);
            assert!(
                reason.contains(id) && reason.contains(&format!("is {expected}")),
                "a {kind} named {name} inside {parent} is {expected}, not {id}: {reason}"
            );
        }
    }

    #[test]
    fn two_modifications_of_one_element_are_reported_as_corrupt() {
        let dir = tempfile::tempdir().unwrap();
        let store = write(
            &dir,
            r#"{"version": 1, "changes": [], "annotations": [], "modifications":
               [{"subject": "a", "modify": "rework"},
                {"subject": "a", "modify": "rename", "to": "engine"}]}"#,
        );
        assert!(matches!(store.load(), Err(PlanStoreError::Corrupt { .. })));
    }
}
