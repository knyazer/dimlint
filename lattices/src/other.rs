use std::cmp::Ordering;

use crate::{Atom, Constraint, Lattice};

#[derive(PartialEq, Eq, Debug, Clone, Copy, Hash)]
pub struct NoneLattice {
    pub is_none: bool,
}

impl Lattice for NoneLattice {
    fn join(self, other: NoneLattice) -> NoneLattice {
        NoneLattice {
            is_none: other.is_none || self.is_none,
        }
    }

    fn meet(self, other: NoneLattice) -> NoneLattice {
        NoneLattice {
            is_none: other.is_none && self.is_none,
        }
    }

    fn partial_join(arr: Vec<Self>) -> Vec<Self> {
        if arr.is_empty() {
            return vec![];
        }

        let exists = arr.iter().find(|&v| v.is_none);

        if exists.is_some() {
            vec![NoneLattice { is_none: true }]
        } else {
            vec![NoneLattice { is_none: false }]
        }
    }

    fn is_bot(&self) -> bool {
        !self.is_none
    }

    fn is_top(&self) -> bool {
        self.is_none
    }

    fn bot() -> Self {
        NoneLattice { is_none: false }
    }

    fn top() -> Self {
        NoneLattice { is_none: true }
    }
}

impl NoneLattice {
    /// Only called for Truthy/Falsy. Comparison constraints don't narrow None.
    pub fn restrict(self, constraint: Constraint) -> Vec<Atom> {
        match constraint {
            Constraint::Truthy => vec![], // None is never truthy
            Constraint::Falsy => vec![Atom::None(self)], // None is always falsy
            _ => vec![Atom::None(self)],
        }
    }
}

impl PartialOrd for NoneLattice {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        if self == other {
            Some(Ordering::Equal)
        } else if self.is_bot() {
            Some(Ordering::Less)
        } else {
            Some(Ordering::Greater)
        }
    }
}
