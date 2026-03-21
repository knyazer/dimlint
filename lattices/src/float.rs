use std::cmp::Ordering;
use std::hash::Hash;

use crate::{Atom, BoolLattice, Constraint, Lattice};

#[derive(Clone, Debug, PartialEq, Copy)]
pub struct FloatLattice {
    pub lower: f64,
    pub upper: f64,
    pub is_nan: bool,
}

impl Hash for FloatLattice {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.lower.to_bits().hash(state);
        self.upper.to_bits().hash(state);
        self.is_nan.hash(state);
    }
}

impl Eq for FloatLattice {}

impl Lattice for FloatLattice {
    fn meet(self, other: FloatLattice) -> FloatLattice {
        let lower = self.lower.max(other.lower);
        let upper = self.upper.max(other.upper);
        let is_nan = self.is_nan && other.is_nan;

        FloatLattice {
            lower,
            upper,
            is_nan,
        }
    }

    fn join(self, other: FloatLattice) -> FloatLattice {
        let lower = self.lower.min(other.lower);
        let upper = self.upper.max(other.upper);
        let is_nan = self.is_nan || other.is_nan;

        FloatLattice {
            lower,
            upper,
            is_nan,
        }
    }

    fn partial_join(arr: Vec<FloatLattice>) -> Vec<FloatLattice> {
        let mut arr = arr.clone();
        // Fixed-point merge: keep merging overlapping intervals until stable
        // for float lattices we ignore nan-ness, since it's not actually important
        let mut changed = true;
        while changed {
            changed = false;
            let mut merged = Vec::new();
            while let Some(a) = arr.pop() {
                if let Some(i) = arr
                    .iter()
                    .position(|b| a.lower <= b.upper && b.lower <= a.upper)
                {
                    arr[i] = a.join(arr[i]);
                    changed = true;
                } else {
                    merged.push(a);
                }
            }
            arr = merged;
        }

        arr
    }

    fn top() -> FloatLattice {
        FloatLattice {
            lower: f64::NEG_INFINITY,
            upper: f64::INFINITY,
            is_nan: true,
        }
    }

    fn is_top(&self) -> bool {
        self.lower == f64::NEG_INFINITY && self.upper == f64::INFINITY && self.is_nan
    }

    fn bot() -> FloatLattice {
        FloatLattice {
            lower: 1.0,
            upper: -1.0,
            is_nan: false,
        }
    }

    fn is_bot(&self) -> bool {
        // note that nan + invalid interval corresponds to the correct domain, domain of 'only nans'
        self.upper < self.lower && !self.is_nan
    }
}

impl PartialOrd for FloatLattice {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        if self == other {
            Some(Ordering::Equal)
        } else if self.lower >= other.lower
            && self.upper <= other.upper
            && (!self.is_nan || other.is_nan)
        {
            Some(Ordering::Less)
        } else if other.lower >= self.lower
            && other.upper <= self.upper
            && (!other.is_nan || self.is_nan)
        {
            Some(Ordering::Greater)
        } else {
            None
        }
    }
}

impl FloatLattice {
    pub fn py_add(self, rhs: Self) -> Atom {
        Atom::Float(FloatLattice {
            lower: self.lower + rhs.lower,
            upper: self.upper + rhs.upper,
            is_nan: self.is_nan || rhs.is_nan,
        })
    }

    pub fn py_sub(self, rhs: Self) -> Atom {
        Atom::Float(FloatLattice {
            lower: self.lower - rhs.upper,
            upper: self.upper - rhs.lower,
            is_nan: self.is_nan || rhs.is_nan,
        })
    }

    pub fn py_mul(self, rhs: Self) -> Atom {
        let results = [
            self.lower * rhs.lower,
            self.lower * rhs.upper,
            self.upper * rhs.lower,
            self.upper * rhs.upper,
        ];
        let lower = results.iter().cloned().fold(f64::INFINITY, f64::min);
        let upper = results.iter().cloned().fold(f64::NEG_INFINITY, f64::max);

        Atom::Float(FloatLattice {
            lower,
            upper,
            is_nan: self.is_nan || rhs.is_nan,
        })
    }

    pub fn py_div(self, rhs: Self) -> Vec<Atom> {
        if rhs.lower < 0.0 && rhs.upper > 0.0 {
            // zero is inside, split into two, consume zero
            let div_neg = FloatLattice {
                lower: rhs.lower,
                upper: 0.0,
                is_nan: self.is_nan || rhs.is_nan,
            };
            let div_pos = FloatLattice {
                lower: 0.0,
                upper: rhs.upper,
                is_nan: self.is_nan || rhs.is_nan,
            };

            let neg_result = self.py_div(div_neg);
            let pos_result = self.py_div(div_pos);

            return [neg_result, pos_result].concat();
        }

        let mut results = Vec::<f64>::new();
        let mut atoms = Vec::<Atom>::new();

        if rhs.lower == 0.0 && rhs.upper == 0.0 {
            return vec![Atom::Exception];
        }

        if rhs.lower == 0.0 || rhs.upper == 0.0 {
            atoms.push(Atom::Exception);

            if self.upper > 0.0 {
                results.push(f64::INFINITY);
            }
            if self.lower < 0.0 {
                results.push(f64::NEG_INFINITY);
            }
        }

        if rhs.lower != 0.0 {
            results.push(self.lower / rhs.lower);
            results.push(self.upper / rhs.lower);
        }

        if rhs.upper != 0.0 {
            results.push(self.lower / rhs.upper);
            results.push(self.upper / rhs.upper);
        }

        assert!(!results.is_empty());

        // otherwise get lower/upper bounds and move on
        let lower_float = results.iter().cloned().fold(f64::INFINITY, f64::min);
        let upper_float = results.iter().cloned().fold(f64::NEG_INFINITY, f64::max);

        atoms.push(Atom::Float(FloatLattice {
            lower: lower_float,
            upper: upper_float,
            is_nan: self.is_nan || rhs.is_nan,
        }));

        atoms
    }

    pub fn py_floor_div(self, rhs: Self) -> Atom {
        let div_results = self.py_div(rhs);
        // Take the join of all float results after flooring
        let mut lower = f64::INFINITY;
        let mut upper = f64::NEG_INFINITY;
        let mut is_nan = self.is_nan || rhs.is_nan;
        for atom in &div_results {
            if let Atom::Float(fl) = atom {
                lower = lower.min(fl.lower.floor());
                upper = upper.max(fl.upper.ceil().floor()); // ceil then floor to be safe on upper
                is_nan = is_nan || fl.is_nan;
            }
        }
        if lower > upper {
            // no float results from div, just return top
            return Atom::Float(FloatLattice::top());
        }
        Atom::Float(FloatLattice {
            lower,
            upper,
            is_nan,
        })
    }

    pub fn py_mod(self, rhs: Self) -> Atom {
        // Conservative: if we know the divisor bounds, bound the result
        if rhs.lower > 0.0 {
            return Atom::Float(FloatLattice {
                lower: 0.0,
                upper: rhs.upper,
                is_nan: self.is_nan || rhs.is_nan,
            });
        }
        if rhs.upper < 0.0 {
            return Atom::Float(FloatLattice {
                lower: rhs.lower,
                upper: 0.0,
                is_nan: self.is_nan || rhs.is_nan,
            });
        }
        Atom::Float(FloatLattice::top())
    }

    pub fn py_pow(self, rhs: Self) -> Vec<Atom> {
        // give up for now
        vec![Atom::Float(FloatLattice::top())]
    }

    pub fn py_lt(self, other: FloatLattice) -> Atom {
        let definitely_true = self.upper < other.lower && !self.is_nan && !other.is_nan;
        let definitely_false = self.lower >= other.upper || self.is_nan || other.is_nan;
        Atom::Bool(BoolLattice {
            is_true: definitely_true || (!definitely_false),
            is_false: definitely_false || (!definitely_true),
        })
    }

    pub fn py_leq(self, other: FloatLattice) -> Atom {
        let definitely_true = self.upper <= other.lower && !self.is_nan && !other.is_nan;
        let definitely_false = self.lower > other.upper || self.is_nan || other.is_nan;
        Atom::Bool(BoolLattice {
            is_true: definitely_true || (!definitely_false),
            is_false: definitely_false || (!definitely_true),
        })
    }

    pub fn restrict(self, constraint: Constraint) -> Vec<Atom> {
        let result: Vec<FloatLattice> = match constraint {
            Constraint::Truthy => vec![self],
            Constraint::Falsy => {
                if self.lower <= 0.0 && self.upper >= 0.0 {
                    vec![FloatLattice { lower: 0.0, upper: 0.0, is_nan: false }]
                } else {
                    vec![]
                }
            }
            Constraint::Lt(Atom::Float(rhs)) => {
                vec![FloatLattice { lower: self.lower, upper: self.upper.min(rhs.upper), is_nan: false }]
            }
            Constraint::LtE(Atom::Float(rhs)) => {
                vec![FloatLattice { lower: self.lower, upper: self.upper.min(rhs.upper), is_nan: false }]
            }
            Constraint::Gt(Atom::Float(rhs)) => {
                vec![FloatLattice { lower: self.lower.max(rhs.lower), upper: self.upper, is_nan: false }]
            }
            Constraint::GtE(Atom::Float(rhs)) => {
                vec![FloatLattice { lower: self.lower.max(rhs.lower), upper: self.upper, is_nan: false }]
            }
            _ => vec![self],
        };
        result.into_iter().filter(|fl| !fl.is_bot()).map(Atom::Float).collect()
    }

    pub fn py_eq(self, other: FloatLattice) -> Atom {
        Atom::Bool(BoolLattice {
            is_false: true,
            is_true: true,
        })
    }
}
