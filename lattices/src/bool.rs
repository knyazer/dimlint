use std::cmp::Ordering;

use crate::{Atom, Constraint, Lattice};

#[derive(Clone, Debug, PartialEq, Eq, Copy, Hash)]
pub struct BoolLattice {
    pub is_true: bool,
    pub is_false: bool,
}

impl Lattice for BoolLattice {
    fn meet(self, other: BoolLattice) -> BoolLattice {
        BoolLattice {
            is_true: self.is_true && other.is_true,
            is_false: self.is_false && other.is_false,
        }
    }

    fn join(self, other: BoolLattice) -> BoolLattice {
        BoolLattice {
            is_true: self.is_true || other.is_true,
            is_false: self.is_false || other.is_false,
        }
    }

    fn partial_join(arr: Vec<Self>) -> Vec<Self> {
        if arr.is_empty() {
            return vec![];
        }

        let mut tt = false;
        let mut tf = false;
        let mut ft = false;

        for lat in arr {
            if lat.is_true && lat.is_false {
                tt = true;
            } else if lat.is_true && !lat.is_false {
                tf = true;
            } else if !lat.is_true && lat.is_false {
                ft = true;
            }
        }

        if tt {
            return vec![BoolLattice {
                is_true: true,
                is_false: true,
            }];
        }

        if tf || ft {
            let mut out = Vec::<Self>::new();

            if tf {
                out.push(BoolLattice {
                    is_true: true,
                    is_false: false,
                });
            }

            if ft {
                out.push(BoolLattice {
                    is_true: false,
                    is_false: true,
                })
            }

            out
        } else {
            vec![BoolLattice {
                is_true: false,
                is_false: false,
            }]
        }
    }

    fn is_bot(&self) -> bool {
        !self.is_false && !self.is_true
    }

    fn is_top(&self) -> bool {
        self.is_false && self.is_true
    }

    fn bot() -> BoolLattice {
        BoolLattice {
            is_false: false,
            is_true: false,
        }
    }

    fn top() -> BoolLattice {
        BoolLattice {
            is_false: true,
            is_true: true,
        }
    }
}

impl BoolLattice {
    pub fn logical_and(self, other: BoolLattice) -> Atom {
        Atom::Bool(BoolLattice {
            is_true: self.is_true && other.is_true,
            is_false: self.is_false || other.is_false,
        })
    }

    pub fn logical_or(self, other: BoolLattice) -> Atom {
        Atom::Bool(BoolLattice {
            is_true: self.is_true || other.is_true,
            is_false: self.is_false && other.is_false,
        })
    }

    pub fn restrict(self, constraint: Constraint) -> Vec<Atom> {
        let result = match constraint {
            Constraint::Truthy => BoolLattice { is_true: self.is_true, is_false: false },
            Constraint::Falsy => BoolLattice { is_true: false, is_false: self.is_false },
            _ => unreachable!("comparison constraints should be normalized away from Bool"),
        };
        if result.is_bot() { vec![] } else { vec![Atom::Bool(result)] }
    }

}

impl PartialOrd for BoolLattice {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        if self == other {
            Some(Ordering::Equal)
        } else if self.is_top() || other.is_bot() {
            Some(Ordering::Greater)
        } else if self.is_bot() || other.is_top() {
            Some(Ordering::Less)
        } else {
            None
        }
    }
}
