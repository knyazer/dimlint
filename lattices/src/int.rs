use std::cmp::{self, Ordering};
use std::ops::{Add, Mul, Sub};

use crate::{Atom, BoolLattice, Constraint, FloatLattice, Lattice};

#[derive(Clone, PartialEq, Eq, Debug, Copy, Hash)]
pub enum ExtInt {
    NegInf,
    Finite(i64),
    PosInf,
}

impl ExtInt {
    pub fn into_float(self) -> f64 {
        match self {
            ExtInt::NegInf => f64::NEG_INFINITY,
            ExtInt::Finite(x) => x as f64,
            ExtInt::PosInf => f64::INFINITY,
        }
    }

    pub fn div_int(self, other: ExtInt) -> Option<ExtInt> {
        // notice how here dividing by infinity is actually 1 and not zero
        // the point is that div_int/div_float is about output domain; and you cannot get
        // exact integer 0 in python by dividing a small number by a big number
        match (self, other) {
            (ExtInt::Finite(a), ExtInt::Finite(b)) => Some(ExtInt::Finite(a / b)),
            (ExtInt::Finite(a), ExtInt::PosInf) => Some(ExtInt::Finite(if a > 0 { 1 } else { -1 })),
            (ExtInt::Finite(a), ExtInt::NegInf) => Some(ExtInt::Finite(if a < 0 { 1 } else { -1 })),
            _ => None,
        }
    }

    pub fn floor_div(self, other: ExtInt) -> Option<ExtInt> {
        match (self, other) {
            (ExtInt::Finite(a), ExtInt::Finite(b)) if b != 0 => {
                let d = a / b;
                let r = a % b;
                Some(ExtInt::Finite(if r != 0 && ((r ^ b) < 0) {
                    d - 1
                } else {
                    d
                }))
            }
            (ExtInt::Finite(a), ExtInt::PosInf) => {
                Some(ExtInt::Finite(if a >= 0 { 0 } else { -1 }))
            }
            (ExtInt::Finite(a), ExtInt::NegInf) => {
                Some(ExtInt::Finite(if a <= 0 { 0 } else { -1 }))
            }
            (ExtInt::PosInf, ExtInt::Finite(b)) if b > 0 => Some(ExtInt::PosInf),
            (ExtInt::PosInf, ExtInt::Finite(b)) if b < 0 => Some(ExtInt::NegInf),
            (ExtInt::NegInf, ExtInt::Finite(b)) if b > 0 => Some(ExtInt::NegInf),
            (ExtInt::NegInf, ExtInt::Finite(b)) if b < 0 => Some(ExtInt::PosInf),
            _ => None,
        }
    }

    pub fn div_float(self, other: ExtInt) -> Option<f64> {
        match (self, other) {
            (_, ExtInt::Finite(0)) => None,
            (ExtInt::Finite(a), ExtInt::Finite(b)) => Some((a as f64) / (b as f64)),
            (ExtInt::Finite(_), _) => Some(0.0),
            _ => None,
        }
    }
}

impl PartialOrd for ExtInt {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for ExtInt {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (ExtInt::Finite(a), ExtInt::Finite(b)) => a.cmp(b),
            (ExtInt::PosInf, ExtInt::PosInf) | (ExtInt::NegInf, ExtInt::NegInf) => Ordering::Equal,
            (ExtInt::PosInf, _) | (_, ExtInt::NegInf) => Ordering::Greater,
            (ExtInt::NegInf, _) | (_, ExtInt::PosInf) => Ordering::Less,
        }
    }
}

impl Add for ExtInt {
    type Output = ExtInt;

    fn add(self, rhs: ExtInt) -> ExtInt {
        match (self, rhs) {
            (ExtInt::Finite(a), ExtInt::Finite(b)) => ExtInt::Finite(a + b),
            (ExtInt::PosInf, ExtInt::NegInf) | (ExtInt::NegInf, ExtInt::PosInf) => {
                panic!("bad addition: adding pos inf and neg inf")
            }
            (ExtInt::NegInf, _) | (_, ExtInt::NegInf) => ExtInt::NegInf,
            (ExtInt::PosInf, _) | (_, ExtInt::PosInf) => ExtInt::PosInf,
        }
    }
}

impl Sub for ExtInt {
    type Output = ExtInt;

    fn sub(self, rhs: ExtInt) -> ExtInt {
        match (self, rhs) {
            (ExtInt::Finite(a), ExtInt::Finite(b)) => ExtInt::Finite(a - b),
            (ExtInt::PosInf, ExtInt::PosInf) | (ExtInt::NegInf, ExtInt::NegInf) => {
                panic!("subtracting infs of same kind")
            }
            (ExtInt::NegInf, _) | (_, ExtInt::PosInf) => ExtInt::NegInf,
            (ExtInt::PosInf, _) | (_, ExtInt::NegInf) => ExtInt::PosInf,
        }
    }
}
impl Mul for ExtInt {
    type Output = ExtInt;

    fn mul(self, rhs: ExtInt) -> ExtInt {
        match (self, rhs) {
            (ExtInt::Finite(a), ExtInt::Finite(b)) => ExtInt::Finite(a * b),
            (ExtInt::NegInf, ExtInt::PosInf) | (ExtInt::PosInf, ExtInt::NegInf) => ExtInt::NegInf,
            (ExtInt::PosInf, ExtInt::PosInf) | (ExtInt::NegInf, ExtInt::NegInf) => ExtInt::PosInf,
            (ExtInt::PosInf, ExtInt::Finite(x)) | (ExtInt::Finite(x), ExtInt::PosInf) => {
                if x == 0 {
                    ExtInt::Finite(0)
                } else if x > 0 {
                    ExtInt::PosInf
                } else {
                    ExtInt::NegInf
                }
            }
            (ExtInt::NegInf, ExtInt::Finite(x)) | (ExtInt::Finite(x), ExtInt::NegInf) => {
                if x == 0 {
                    ExtInt::Finite(0)
                } else if x > 0 {
                    ExtInt::NegInf
                } else {
                    ExtInt::PosInf
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Copy, Hash)]
pub struct IntLattice {
    pub lower: ExtInt,
    pub upper: ExtInt,
}

impl IntLattice {
    pub fn exact(v: i64) -> IntLattice {
        IntLattice {
            lower: ExtInt::Finite(v),
            upper: ExtInt::Finite(v),
        }
    }
}

impl IntLattice {
    pub fn py_eq(self, other: IntLattice) -> Atom {
        let def_true =
            other.lower == other.upper && self.lower == self.upper && self.lower == other.lower;
        let def_false = (other.lower > self.upper) || (self.lower > other.upper);

        Atom::Bool(BoolLattice {
            is_true: def_true || (!def_false),
            is_false: def_false || (!def_true),
        })
    }

    pub fn py_lt(self, other: IntLattice) -> Atom {
        // definitely true if self.upper < other.lower
        // definitely false if self.lower >= other.upper
        let definitely_true = self.upper < other.lower;
        let definitely_false = self.lower >= other.upper;
        Atom::Bool(BoolLattice {
            is_true: definitely_true || (!definitely_false),
            is_false: definitely_false || (!definitely_true),
        })
    }
}

impl Lattice for IntLattice {
    fn meet(self, other: IntLattice) -> IntLattice {
        let lower = cmp::max(self.lower, other.lower);
        let upper = cmp::min(self.upper, other.upper);

        IntLattice { lower, upper }
    }

    fn join(self, other: IntLattice) -> IntLattice {
        let lower = cmp::min(self.lower, other.lower);
        let upper = cmp::max(self.upper, other.upper);

        IntLattice { lower, upper }
    }

    fn partial_join(arr: Vec<Self>) -> Vec<Self> {
        let mut arr = arr.clone();
        // Keep merging overlapping or adjacent intervals until stable.
        // For integers, [2,2] and [3,3] are adjacent and should merge to [2,3].
        let mut changed = true;
        while changed {
            changed = false;
            let mut merged = Vec::new();
            while let Some(a) = arr.pop() {
                if let Some(i) = arr
                    .iter()
                    .position(|b| int_intervals_adjacent_or_overlap(a, *b))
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

    fn top() -> IntLattice {
        IntLattice {
            lower: ExtInt::NegInf,
            upper: ExtInt::PosInf,
        }
    }

    fn is_top(&self) -> bool {
        self.lower == ExtInt::NegInf && self.upper == ExtInt::PosInf
    }

    fn bot() -> IntLattice {
        IntLattice {
            lower: ExtInt::Finite(1),
            upper: ExtInt::Finite(-1),
        }
    }

    fn is_bot(&self) -> bool {
        self.upper < self.lower
    }
}

/// Check if two integer intervals overlap or are adjacent (gap of exactly 1).
/// E.g. [2,5] and [6,9] are adjacent and should merge to [2,9].
fn int_intervals_adjacent_or_overlap(a: IntLattice, b: IntLattice) -> bool {
    // Overlap check
    if a.lower <= b.upper && b.lower <= a.upper {
        return true;
    }
    // Adjacency: a.upper + 1 == b.lower or b.upper + 1 == a.lower
    match (a.upper, b.lower) {
        (ExtInt::Finite(at), ExtInt::Finite(bb)) if at + 1 == bb => return true,
        _ => {}
    }
    match (b.upper, a.lower) {
        (ExtInt::Finite(bt), ExtInt::Finite(ab)) if bt + 1 == ab => return true,
        _ => {}
    }
    false
}

impl PartialOrd for IntLattice {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        if self == other {
            Some(Ordering::Equal)
        } else if self.lower >= other.lower && self.upper <= other.upper {
            Some(Ordering::Less)
        } else if self.lower <= other.lower && self.upper >= other.upper {
            Some(Ordering::Greater)
        } else {
            None
        }
    }
}

impl IntLattice {
    pub fn py_add(self, rhs: IntLattice) -> Atom {
        Atom::Int(IntLattice {
            lower: self.lower + rhs.lower,
            upper: self.upper + rhs.upper,
        })
    }

    pub fn py_sub(self, rhs: IntLattice) -> Atom {
        Atom::Int(IntLattice {
            lower: self.lower - rhs.upper,
            upper: self.upper - rhs.lower,
        })
    }

    pub fn py_mul(self, rhs: IntLattice) -> Atom {
        let results = [
            self.lower * rhs.lower,
            self.lower * rhs.upper,
            self.upper * rhs.lower,
            self.upper * rhs.upper,
        ];
        let lower = results.iter().min().unwrap();
        let upper = results.iter().max().unwrap();

        Atom::Int(IntLattice {
            lower: *lower,
            upper: *upper,
        })
    }

    pub fn py_floor_div(self, rhs: Self) -> Atom {
        // Python's // on ints: floor(a / b), result is always int
        // Same zero-handling as py_div but simpler output
        if rhs.lower <= ExtInt::Finite(-1) && rhs.upper >= ExtInt::Finite(1) {
            // zero is inside — give up, return top
            return Atom::Int(IntLattice::top());
        }

        let good_divisor = if rhs.lower == ExtInt::Finite(0) {
            IntLattice {
                lower: ExtInt::Finite(1),
                upper: rhs.upper,
            }
        } else if rhs.upper == ExtInt::Finite(0) {
            IntLattice {
                lower: rhs.lower,
                upper: ExtInt::Finite(-1),
            }
        } else {
            rhs
        };

        if good_divisor.is_bot() {
            return Atom::Exception;
        }

        let results = [
            self.lower.floor_div(good_divisor.lower),
            self.lower.floor_div(good_divisor.upper),
            self.upper.floor_div(good_divisor.lower),
            self.upper.floor_div(good_divisor.upper),
        ];

        if results.iter().all(Option::is_none) {
            Atom::Int(IntLattice::top())
        } else {
            let lower = *results.iter().flatten().min().unwrap();
            let upper = *results.iter().flatten().max().unwrap();
            Atom::Int(IntLattice { lower, upper })
        }
    }

    pub fn py_div(self, rhs: Self) -> Vec<Atom> {
        // it is important to remember here that the other interval is _also_ an integer,

        if rhs.lower <= ExtInt::Finite(-1) && rhs.upper >= ExtInt::Finite(1) {
            // zero is inside, split into two, consume zero
            let div_neg = IntLattice {
                lower: rhs.lower,
                upper: ExtInt::Finite(-1),
            };
            let div_pos = IntLattice {
                lower: ExtInt::Finite(1),
                upper: rhs.upper,
            };

            let neg_result = self.py_div(div_neg);
            let pos_result = self.py_div(div_pos);

            return [neg_result, pos_result, vec![Atom::Exception]].concat();
        }
        let mut atoms = Vec::<Atom>::new();

        // zero is outside or on the boundary, fun
        let good_divisor = if rhs.lower == ExtInt::Finite(0) {
            atoms.push(Atom::Exception);

            IntLattice {
                lower: ExtInt::Finite(1),
                upper: rhs.upper,
            }
        } else if rhs.upper == ExtInt::Finite(0) {
            atoms.push(Atom::Exception);

            IntLattice {
                lower: rhs.lower,
                upper: ExtInt::Finite(-1),
            }
        } else {
            // good already, no zero on the boundary
            rhs
        };
        assert!(
            (good_divisor.lower > ExtInt::Finite(0)) == (good_divisor.upper > ExtInt::Finite(0))
        );

        if good_divisor.is_bot() {
            // don't try to divide by unrepresentable divider
            return vec![Atom::Exception];
        }

        // the hardest part, actually dividing
        let results_int = [
            self.lower.div_int(good_divisor.lower),
            self.lower.div_int(good_divisor.upper),
            self.upper.div_int(good_divisor.lower),
            self.upper.div_int(good_divisor.upper),
        ];

        let atom_int = if results_int.iter().all(Option::is_none) {
            Atom::Int(IntLattice {
                lower: ExtInt::NegInf,
                upper: ExtInt::PosInf,
            })
        } else {
            let lower_int = results_int.iter().flatten().min().unwrap();
            let upper_int = results_int.iter().flatten().max().unwrap();

            Atom::Int(IntLattice {
                lower: *lower_int,
                upper: *upper_int,
            })
        };
        atoms.push(atom_int);

        // notably, the floating division is generally more complex that this and requires quite some iteration
        // - e.g. when we divide by 1, we won't actually get a value, cuz X / 1 is still X, which is still an integer,
        // so it shouldn't be included in the output float lattice. We ignore this for now, because the complexity is not
        // worth the code, yet. Same about ints, ig
        let results_float = [
            self.lower.div_float(rhs.lower),
            self.lower.div_float(rhs.upper),
            self.upper.div_float(rhs.lower),
            self.upper.div_float(rhs.upper),
        ];

        let atom_float = if results_float.iter().all(Option::is_none) {
            // if all are none probably means there is some funny interaction with infinities
            // which generally means we want to be as vague as we can
            Atom::Float(FloatLattice {
                lower: f64::NEG_INFINITY,
                upper: f64::INFINITY,
                is_nan: false,
            })
        } else {
            // otherwise get lower/upper bounds and move on
            let lower_float = results_float
                .iter()
                .flatten()
                .cloned()
                .fold(f64::INFINITY, f64::min);
            let upper_float = results_float
                .iter()
                .flatten()
                .cloned()
                .fold(f64::NEG_INFINITY, f64::max);

            Atom::Float(FloatLattice {
                lower: lower_float,
                upper: upper_float,
                is_nan: false,
            })
        };
        atoms.push(atom_float);

        atoms
    }

    pub fn py_mod(self, rhs: IntLattice) -> Atom {
        // For concrete values, compute directly
        if let (ExtInt::Finite(av), ExtInt::Finite(bv)) = (self.lower, rhs.lower) {
            if self.lower == self.upper && rhs.lower == rhs.upper && bv != 0 {
                return Atom::Int(IntLattice::exact(av.rem_euclid(bv)));
            }
        }
        // If divisor is a known positive constant, result is in [0, bv-1]
        if let ExtInt::Finite(bv) = rhs.upper {
            if rhs.lower == rhs.upper && bv > 0 {
                return Atom::Int(IntLattice {
                    lower: ExtInt::Finite(0),
                    upper: ExtInt::Finite(bv - 1),
                });
            }
        }
        Atom::Int(IntLattice {
            lower: ExtInt::NegInf,
            upper: ExtInt::PosInf,
        })
    }

    pub fn restrict(self, constraint: Constraint) -> Vec<Atom> {
        let result: Vec<IntLattice> = match constraint {
            Constraint::Truthy => {
                let mut parts = Vec::new();
                if self.lower < ExtInt::Finite(0) {
                    parts.push(IntLattice {
                        lower: self.lower,
                        upper: cmp::min(self.upper, ExtInt::Finite(-1)),
                    });
                }
                if self.upper > ExtInt::Finite(0) {
                    parts.push(IntLattice {
                        lower: cmp::max(self.lower, ExtInt::Finite(1)),
                        upper: self.upper,
                    });
                }
                parts
            }
            Constraint::Falsy => {
                if self.lower <= ExtInt::Finite(0) && self.upper >= ExtInt::Finite(0) {
                    vec![IntLattice::exact(0)]
                } else {
                    vec![]
                }
            }
            Constraint::Lt(Atom::Int(rhs)) => {
                let upper = cmp::min(self.upper, rhs.upper - ExtInt::Finite(1));
                vec![IntLattice { lower: self.lower, upper }]
            }
            Constraint::LtE(Atom::Int(rhs)) => {
                let upper = cmp::min(self.upper, rhs.upper);
                vec![IntLattice { lower: self.lower, upper }]
            }
            Constraint::Gt(Atom::Int(rhs)) => {
                let lower = cmp::max(self.lower, rhs.lower + ExtInt::Finite(1));
                vec![IntLattice { lower, upper: self.upper }]
            }
            Constraint::GtE(Atom::Int(rhs)) => {
                let lower = cmp::max(self.lower, rhs.lower);
                vec![IntLattice { lower, upper: self.upper }]
            }
            Constraint::Eq(Atom::Int(rhs)) => {
                let lower = cmp::max(self.lower, rhs.lower);
                let upper = cmp::min(self.upper, rhs.upper);
                vec![IntLattice { lower, upper }]
            }
            Constraint::NotEq(Atom::Int(rhs)) => {
                if rhs.lower == rhs.upper {
                    let v = rhs.lower;
                    if self.lower == v && self.upper == v {
                        vec![]
                    } else if self.lower == v {
                        vec![IntLattice { lower: v + ExtInt::Finite(1), upper: self.upper }]
                    } else if self.upper == v {
                        vec![IntLattice { lower: self.lower, upper: v - ExtInt::Finite(1) }]
                    } else {
                        vec![self]
                    }
                } else {
                    vec![self]
                }
            }
            _ => vec![self],
        };
        result.into_iter().filter(|il| !il.is_bot()).map(Atom::Int).collect()
    }

    pub fn py_pow(self, rhs: IntLattice) -> Vec<Atom> {
        if let (ExtInt::Finite(av), ExtInt::Finite(bv)) = (self.lower, rhs.lower) {
            if self.lower == self.upper && rhs.lower == rhs.upper && bv >= 0 {
                if let Some(result) = av.checked_pow(bv as u32) {
                    return vec![Atom::Int(IntLattice::exact(result))];
                }
            }
        }

        vec![
            Atom::Int(IntLattice {
                lower: ExtInt::NegInf,
                upper: ExtInt::PosInf,
            }),
            Atom::Float(FloatLattice {
                lower: 0.0,
                upper: self.upper.max(rhs.upper).into_float(),
                is_nan: false,
            }),
        ]
    }
}
