//! Planned changes to an architecture: change sets, annotations, and plans.
//!
//! This crate is the planning core of Cutaway. A [`ChangeSet`] is an ordered
//! list of proposed changes drawn on top of an existing architecture graph,
//! the way a reviewer marks up a paper drawing. A [`Plan`] wraps the change
//! set with rationale: a note per change, plus [`Modification`]s on elements
//! that stay in place while their insides or their name change, and
//! [`Annotation`]s on parts of the architecture that change not at all.
//! Plans persist through the [`ports::plan_store::PlanStore`] port and
//! become the work order handed to an agent.

mod annotation;
mod change_set;
mod containment;
mod element;
mod modification;
mod normalize;
mod ordered;
mod plan;
pub mod ports;

pub use annotation::{Annotation, InvalidNote, Note, Subject};
pub use change_set::{ChangeSet, ChangeSetError, ProposedChange};
pub use element::{
    AdditionError, InvalidPlannedName, PlannedElement, PlannedKind, addition_of_element,
};
pub use modification::{InvalidSplit, Modification, ModificationKind, SplitParts};
pub use plan::{GroupStanding, Plan, PlanError, PlannedChange};
