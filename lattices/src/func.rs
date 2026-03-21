use crate::{Atom, Constraint};

/// A function lattice element. Represents a single function identity.
/// ID 0 is reserved for "top" (any function).
/// Multiple Func atoms in a Value form the set of possible functions.
#[derive(Clone, Debug, PartialEq, Eq, Copy, Hash)]
pub struct FuncLattice {
    pub id: u64,
}

impl FuncLattice {
    pub const TOP_ID: u64 = 0;

    pub fn is_top(&self) -> bool {
        self.id == Self::TOP_ID
    }

    pub fn restrict(self, constraint: Constraint) -> Vec<Atom> {
        match constraint {
            Constraint::Truthy => vec![Atom::Func(self)],
            Constraint::Falsy => vec![],
            _ => vec![Atom::Func(self)],
        }
    }

    /// Deduplicate function atoms. If any is top, collapse to just top.
    pub fn partial_join(arr: Vec<Self>) -> Vec<Self> {
        if arr.is_empty() {
            return vec![];
        }
        if arr.iter().any(|f| f.is_top()) {
            return vec![FuncLattice { id: Self::TOP_ID }];
        }
        let mut seen = std::collections::HashSet::new();
        arr.into_iter().filter(|f| seen.insert(f.id)).collect()
    }
}
