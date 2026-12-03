//! The lists a plan keeps: entries in the order they were planned, each one
//! found by what it is about without a scan.
//!
//! The order is meaning - a change set applies its changes in it, and the
//! plan file keeps it - so the list is the content and the index beside it
//! only answers where an entry sits. Every mutation goes through the types
//! here, which keep the two in step, so the index is a function of the list
//! and two plans with the same lists compare equal.

use std::collections::BTreeMap;

use cutaway_architecture::{ElementId, Relation};

use crate::annotation::{Annotation, Subject};
use crate::change_set::ProposedChange;
use crate::modification::Modification;
use crate::plan::PlannedChange;

/// An entry a list holds at most one of per key.
pub(crate) trait Keyed {
    type Key: Ord + Clone;

    fn key(&self) -> &Self::Key;
}

impl Keyed for Annotation {
    type Key = Subject;

    fn key(&self) -> &Subject {
        &self.subject
    }
}

impl Keyed for Modification {
    type Key = ElementId;

    fn key(&self) -> &ElementId {
        &self.subject
    }
}

/// Entries in insertion order, at most one per key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Ordered<V: Keyed> {
    entries: Vec<V>,
    positions: BTreeMap<V::Key, usize>,
}

impl<V: Keyed> Default for Ordered<V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
            positions: BTreeMap::new(),
        }
    }
}

impl<V: Keyed> Ordered<V> {
    pub(crate) fn as_slice(&self) -> &[V] {
        &self.entries
    }

    pub(crate) fn get(&self, key: &V::Key) -> Option<&V> {
        self.positions
            .get(key)
            .map(|&position| &self.entries[position])
    }

    /// Puts `entry` last, dropping whatever entry its key held before.
    pub(crate) fn replace(&mut self, entry: V) {
        self.remove(entry.key());
        self.positions
            .insert(entry.key().clone(), self.entries.len());
        self.entries.push(entry);
    }

    pub(crate) fn remove(&mut self, key: &V::Key) -> Option<V> {
        let position = self.positions.remove(key)?;
        close_gap(self.positions.values_mut(), position);
        Some(self.entries.remove(position))
    }
}

/// The planned changes in planning order, each found by the relation or the
/// element it is about.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    entries: Vec<PlannedChange>,
    /// Two additions may share an id while differing in kind or name, so an
    /// id holds the positions of every addition under it, in list order.
    added_elements: BTreeMap<ElementId, Vec<usize>>,
    removed_elements: BTreeMap<ElementId, usize>,
    added_relations: BTreeMap<Relation, usize>,
    removed_relations: BTreeMap<Relation, usize>,
}

impl Changes {
    pub(crate) fn as_slice(&self) -> &[PlannedChange] {
        &self.entries
    }

    pub(crate) fn get(&self, change: &ProposedChange) -> Option<&PlannedChange> {
        self.position(change)
            .map(|position| &self.entries[position])
    }

    pub(crate) fn get_mut(&mut self, change: &ProposedChange) -> Option<&mut PlannedChange> {
        self.position(change)
            .map(|position| &mut self.entries[position])
    }

    pub(crate) fn adds_element(&self, id: &ElementId) -> bool {
        self.added_elements.contains_key(id)
    }

    pub(crate) fn removes_element(&self, id: &ElementId) -> bool {
        self.removed_elements.contains_key(id)
    }

    pub(crate) fn adds_relation(&self, relation: &Relation) -> bool {
        self.added_relations.contains_key(relation)
    }

    pub(crate) fn removes_relation(&self, relation: &Relation) -> bool {
        self.removed_relations.contains_key(relation)
    }

    /// Puts `planned` last. A change the list already holds is handed back
    /// and nothing changes.
    pub(crate) fn push(&mut self, planned: PlannedChange) -> Result<(), PlannedChange> {
        if self.position(&planned.change).is_some() {
            return Err(planned);
        }
        let position = self.entries.len();
        match &planned.change {
            ProposedChange::AddElement(element) => self
                .added_elements
                .entry(element.id.clone())
                .or_default()
                .push(position),
            ProposedChange::RemoveElement(id) => {
                self.removed_elements.insert(id.clone(), position);
            }
            ProposedChange::AddRelation(relation) => {
                self.added_relations.insert(relation.clone(), position);
            }
            ProposedChange::RemoveRelation(relation) => {
                self.removed_relations.insert(relation.clone(), position);
            }
        }
        self.entries.push(planned);
        Ok(())
    }

    /// Takes every change of `changes` out in one pass over the list. A
    /// change the list does not hold, or one named twice, is handed back
    /// and nothing changes.
    pub(crate) fn remove_all<'a>(
        &mut self,
        changes: impl IntoIterator<Item = &'a ProposedChange>,
    ) -> Result<(), &'a ProposedChange> {
        let mut leaving = vec![false; self.entries.len()];
        for change in changes {
            match self.position(change) {
                Some(position) if !leaving[position] => leaving[position] = true,
                _ => return Err(change),
            }
        }
        let entries = std::mem::take(&mut self.entries);
        for (position, planned) in entries.iter().enumerate() {
            if leaving[position] {
                self.unindex(&planned.change, position);
            }
        }
        let destinations: Vec<usize> = leaving
            .iter()
            .scan(0, |stayed, &leaves| {
                let destination = *stayed;
                if !leaves {
                    *stayed += 1;
                }
                Some(destination)
            })
            .collect();
        for position in self
            .added_elements
            .values_mut()
            .flatten()
            .chain(self.removed_elements.values_mut())
            .chain(self.added_relations.values_mut())
            .chain(self.removed_relations.values_mut())
        {
            *position = destinations[*position];
        }
        self.entries = entries
            .into_iter()
            .zip(leaving)
            .filter_map(|(planned, leaves)| (!leaves).then_some(planned))
            .collect();
        Ok(())
    }

    fn unindex(&mut self, change: &ProposedChange, position: usize) {
        match change {
            ProposedChange::AddElement(element) => {
                let positions = self
                    .added_elements
                    .get_mut(&element.id)
                    .expect("a held addition is indexed under its id");
                positions.retain(|&held| held != position);
                if positions.is_empty() {
                    self.added_elements.remove(&element.id);
                }
            }
            ProposedChange::RemoveElement(id) => {
                self.removed_elements.remove(id);
            }
            ProposedChange::AddRelation(relation) => {
                self.added_relations.remove(relation);
            }
            ProposedChange::RemoveRelation(relation) => {
                self.removed_relations.remove(relation);
            }
        }
    }

    fn position(&self, change: &ProposedChange) -> Option<usize> {
        match change {
            ProposedChange::AddElement(element) => self
                .added_elements
                .get(&element.id)?
                .iter()
                .copied()
                .find(|&position| self.entries[position].change == *change),
            ProposedChange::RemoveElement(id) => self.removed_elements.get(id).copied(),
            ProposedChange::AddRelation(relation) => self.added_relations.get(relation).copied(),
            ProposedChange::RemoveRelation(relation) => {
                self.removed_relations.get(relation).copied()
            }
        }
    }
}

/// Moves every position after `removed` one step down, as the list does
/// when the entry at `removed` leaves it.
fn close_gap<'a>(positions: impl Iterator<Item = &'a mut usize>, removed: usize) {
    for position in positions.filter(|position| **position > removed) {
        *position -= 1;
    }
}
