mod r#bool;
mod float;
mod func;
mod int;
mod other;
mod value;

pub use r#bool::BoolLattice;
pub use float::FloatLattice;
pub use func::FuncLattice;
pub use int::{ExtInt, IntLattice};
pub use other::NoneLattice;
pub use value::Value;

/// A constraint used to narrow values in conditional branches.
#[derive(Debug, Clone, Copy)]
pub enum Constraint {
    /// Value is used in a truthy context (e.g. `if x:`, true branch)
    Truthy,
    /// Value is used in a falsy context (e.g. `if x:`, false branch)
    Falsy,
    /// Value < rhs
    Lt(Atom),
    /// Value <= rhs
    LtE(Atom),
    /// Value > rhs
    Gt(Atom),
    /// Value >= rhs
    GtE(Atom),
    /// Value == rhs
    Eq(Atom),
    /// Value != rhs
    NotEq(Atom),
}

pub trait Lattice: PartialOrd + PartialEq + Eq + Sized + std::fmt::Debug {
    fn join(self, other: Self) -> Self;
    fn meet(self, other: Self) -> Self;

    fn partial_join(arr: Vec<Self>) -> Vec<Self>;

    // we separate top/bot checks since there could be multiple different bot settings
    // e.g. there is a very large number of invalid intervals
    // top/bot functions construct a possible invalid lattices
    // maybe it's better to handle this implicitly with Eq trait, but i'll think about it later

    fn top() -> Self;
    fn is_top(&self) -> bool;

    fn bot() -> Self;
    fn is_bot(&self) -> bool;
}

#[derive(Copy, Clone, Debug, Hash, PartialEq, Eq)]
pub enum Atom {
    Float(FloatLattice),
    Int(IntLattice),
    Bool(BoolLattice),
    None(NoneLattice),
    Func(FuncLattice),
    Exception,
    Unbound,
}

impl Atom {
    pub fn add(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_add(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_add(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::add(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn and(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Bool(a), Atom::Bool(b)) => vec![a.logical_and(b)],
            (Atom::Bool(_), Atom::Exception) | (Atom::Exception, Atom::Bool(_)) => {
                vec![Atom::Exception]
            }
            (Atom::None(_), _) | (_, Atom::None(_)) => {
                vec![Atom::None(NoneLattice { is_none: true })]
            }
            (a, b) => Atom::and(a.into_bool(), b.into_bool()),
        }
    }

    pub fn or(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Bool(a), Atom::Bool(b)) => vec![a.logical_or(b)],
            (Atom::Bool(_), Atom::Exception) | (Atom::Exception, Atom::Bool(_)) => {
                vec![Atom::Exception]
            }
            (Atom::None(_), _) | (_, Atom::None(_)) => {
                vec![Atom::None(NoneLattice { is_none: true })]
            }
            (a, b) => Atom::or(a.into_bool(), b.into_bool()),
        }
    }

    pub fn sub(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_sub(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_sub(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::sub(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn mul(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_mul(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_mul(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::mul(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn div(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Float(a), Atom::Float(b)) => a.py_div(b),
            (Atom::Int(a), Atom::Int(b)) => a.py_div(b),
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::div(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn floor_div(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_floor_div(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_floor_div(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::floor_div(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn modulo(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_mod(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_mod(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::modulo(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn pow(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => a.py_pow(b),
            (Atom::Float(a), Atom::Float(b)) => a.py_pow(b),
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::pow(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn eq_cmp(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_eq(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_eq(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::eq_cmp(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn lt(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_lt(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_lt(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::lt(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn leq(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => {
                // a <= b ≡ a < b + 1 for integers
                let b_plus_1 = IntLattice {
                    lower: b.lower + ExtInt::Finite(1),
                    upper: b.upper + ExtInt::Finite(1),
                };
                vec![a.py_lt(b_plus_1)]
            }
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_leq(b)],
            (Atom::Int(_), Atom::Float(_)) | (Atom::Float(_), Atom::Int(_)) => {
                Atom::leq(a.into_float(), b.into_float())
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn into_float(self) -> Atom {
        match self {
            Atom::Float(_) => self,
            Atom::Int(v) => Atom::Float(FloatLattice {
                lower: v.lower.into_float(),
                upper: v.upper.into_float(),
                is_nan: false,
            }),
            _ => Atom::Exception,
        }
    }

    pub fn into_bool(self) -> Atom {
        match self {
            Atom::Bool(_) => self,
            Atom::Float(v) => v.py_eq(FloatLattice {
                lower: 0.0,
                upper: 0.0,
                is_nan: false,
            }),
            Atom::Int(v) => v.py_eq(IntLattice {
                lower: ExtInt::Finite(0),
                upper: ExtInt::Finite(0),
            }),
            _ => Atom::Exception,
        }
    }

    /// Restrict this atom to only the values satisfying `constraint`.
    /// Returns empty vec if no values survive.
    pub fn restrict(self, constraint: Constraint) -> Vec<Atom> {
        // Truthy/Falsy are type-independent — dispatch directly
        if matches!(constraint, Constraint::Truthy | Constraint::Falsy) {
            return match self {
                Atom::Int(il) => il.restrict(constraint),
                Atom::Float(fl) => fl.restrict(constraint),
                Atom::Bool(bl) => bl.restrict(constraint),
                Atom::None(nl) => nl.restrict(constraint),
                Atom::Func(fl) => fl.restrict(constraint),
                Atom::Exception | Atom::Unbound => vec![self],
            };
        }

        // For comparison constraints, normalize types first:
        // Bool → Int, then Int+Float → Float
        let (norm_self, norm_constraint) = Self::normalize_for_constraint(self, constraint);
        match norm_self {
            Atom::Int(il) => il.restrict(norm_constraint),
            Atom::Float(fl) => fl.restrict(norm_constraint),
            Atom::Bool(_) => unreachable!("Bool should have been normalized to Int"),
            other => vec![other],
        }
    }

    /// Normalize self and the constraint's rhs atom to a common numeric type.
    /// Bool → Int. If one side is Float and the other Int, promote to Float.
    fn normalize_for_constraint(self_atom: Atom, constraint: Constraint) -> (Atom, Constraint) {
        let rhs = match constraint {
            Constraint::Lt(a) | Constraint::LtE(a) | Constraint::Gt(a) |
            Constraint::GtE(a) | Constraint::Eq(a) | Constraint::NotEq(a) => a,
            Constraint::Truthy | Constraint::Falsy => unreachable!(),
        };

        // Bool → Int
        let lhs = match self_atom {
            Atom::Bool(b) => Atom::Int(IntLattice {
                lower: ExtInt::Finite(if b.is_false { 0 } else { 1 }),
                upper: ExtInt::Finite(if b.is_true { 1 } else { 0 }),
            }),
            other => other,
        };
        let rhs = match rhs {
            Atom::Bool(b) => Atom::Int(IntLattice {
                lower: ExtInt::Finite(if b.is_false { 0 } else { 1 }),
                upper: ExtInt::Finite(if b.is_true { 1 } else { 0 }),
            }),
            other => other,
        };

        // Int + Float → both Float
        let (lhs, rhs) = match (&lhs, &rhs) {
            (Atom::Int(_), Atom::Float(_)) => (lhs.into_float(), rhs),
            (Atom::Float(_), Atom::Int(_)) => (lhs, rhs.into_float()),
            _ => (lhs, rhs),
        };

        let new_constraint = match constraint {
            Constraint::Lt(_) => Constraint::Lt(rhs),
            Constraint::LtE(_) => Constraint::LtE(rhs),
            Constraint::Gt(_) => Constraint::Gt(rhs),
            Constraint::GtE(_) => Constraint::GtE(rhs),
            Constraint::Eq(_) => Constraint::Eq(rhs),
            Constraint::NotEq(_) => Constraint::NotEq(rhs),
            _ => unreachable!(),
        };

        (lhs, new_constraint)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ord_for_extint() {
        let neginf = ExtInt::NegInf;
        let fin1 = ExtInt::Finite(5);
        let fin2 = ExtInt::Finite(10);
        let posinf = ExtInt::PosInf;

        assert!(neginf < fin1);
        assert!(fin1 < fin2);
        assert!(fin2 < posinf);
        assert!(neginf < posinf);
    }

    #[test]
    fn test_values_float() {
        let v1 = Value::from_atoms(vec![
            Atom::Float(FloatLattice {
                lower: 0.5,
                upper: 5.0,
                is_nan: false,
            }),
            Atom::Float(FloatLattice {
                lower: 10.0,
                upper: 20.0,
                is_nan: false,
            }),
        ]);

        let v2 = Value::from_atoms(vec![
            Atom::Float(FloatLattice {
                lower: 0.0,
                upper: 0.1,
                is_nan: true,
            }),
            Atom::Float(FloatLattice {
                lower: -2.0,
                upper: -1.0,
                is_nan: false,
            }),
        ]);

        assert_eq!(
            v1.apply(&v2, Atom::add),
            Value::from_atoms(vec![
                Atom::Float(FloatLattice {
                    lower: 8.0,
                    upper: 20.1,
                    is_nan: true
                }),
                Atom::Float(FloatLattice {
                    lower: -1.5,
                    upper: 5.1,
                    is_nan: true,
                }),
            ])
        )
    }

    #[test]
    fn test_int_div() {
        let v1 = Value::from_atoms(vec![Atom::Int(IntLattice {
            lower: ExtInt::Finite(10),
            upper: ExtInt::Finite(20),
        })]);

        let v2 = Value::from_atoms(vec![Atom::Int(IntLattice {
            lower: ExtInt::Finite(-1),
            upper: ExtInt::Finite(2),
        })]);

        let v3 = Value::from_atoms(vec![Atom::Int(IntLattice {
            lower: ExtInt::NegInf,
            upper: ExtInt::PosInf,
        })]);

        assert_eq!(
            v1.apply(&v3, Atom::div),
            Value::from_atoms(vec![
                Atom::Int(IntLattice {
                    lower: ExtInt::Finite(-20),
                    upper: ExtInt::Finite(-1)
                }),
                Atom::Int(IntLattice {
                    lower: ExtInt::Finite(1),
                    upper: ExtInt::Finite(20)
                }),
                Atom::Float(FloatLattice {
                    lower: -20.0,
                    upper: 20.0,
                    is_nan: false
                }),
                Atom::Exception,
            ])
        );

        assert_eq!(
            v1.apply(&v2, Atom::div),
            Value::from_atoms(vec![
                Atom::Int(IntLattice {
                    lower: ExtInt::Finite(-20),
                    upper: ExtInt::Finite(-10)
                }),
                Atom::Int(IntLattice {
                    lower: ExtInt::Finite(5),
                    upper: ExtInt::Finite(20)
                }),
                Atom::Float(FloatLattice {
                    lower: -20.0,
                    upper: -10.0,
                    is_nan: false
                }),
                Atom::Float(FloatLattice {
                    lower: 5.0,
                    upper: 20.0,
                    is_nan: false
                }),
                Atom::Exception,
            ])
        );
    }

    #[test]
    fn test_values_int() {
        let v1 = Value::from_atoms(vec![
            Atom::Int(IntLattice {
                lower: ExtInt::Finite(10),
                upper: ExtInt::Finite(20),
            }),
            Atom::Int(IntLattice {
                lower: ExtInt::NegInf,
                upper: ExtInt::Finite(0),
            }),
        ]);

        let v2 = Value::from_atoms(vec![Atom::Int(IntLattice {
            lower: ExtInt::Finite(1),
            upper: ExtInt::Finite(2),
        })]);

        let sum = v1.apply(&v2, Atom::add);
        let prod = v1.apply(&v2, Atom::mul);
        let sub = v1.apply(&v2, Atom::sub);

        // the sum should give you [11, 22] U [-inf, 2]
        assert_eq!(
            sum,
            Value::from_atoms(vec![
                Atom::Int(IntLattice {
                    lower: ExtInt::Finite(11),
                    upper: ExtInt::Finite(22)
                }),
                Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::Finite(2)
                })
            ])
        );

        assert_eq!(
            sub,
            Value::from_atoms(vec![
                Atom::Int(IntLattice {
                    lower: ExtInt::Finite(8),
                    upper: ExtInt::Finite(19)
                }),
                Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::Finite(-1)
                })
            ])
        );

        assert_eq!(
            prod,
            Value::from_atoms(vec![
                Atom::Int(IntLattice {
                    lower: ExtInt::Finite(10),
                    upper: ExtInt::Finite(40)
                }),
                Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::Finite(0)
                })
            ])
        );
    }

    #[test]
    fn test_add_ints() {
        let var1 = IntLattice {
            lower: ExtInt::Finite(20),
            upper: ExtInt::Finite(30),
        };
        let var2 = IntLattice {
            lower: ExtInt::Finite(1),
            upper: ExtInt::Finite(5),
        };

        assert_eq!(
            var1.py_add(var2),
            Atom::Int(IntLattice {
                lower: ExtInt::Finite(21),
                upper: ExtInt::Finite(35)
            })
        )
    }

    #[test]
    fn test_sub_ints() {
        let var1 = IntLattice {
            lower: ExtInt::Finite(5),
            upper: ExtInt::Finite(10),
        };
        let var2 = IntLattice {
            lower: ExtInt::Finite(10),
            upper: ExtInt::Finite(20),
        };

        assert_eq!(
            var1.py_sub(var2),
            Atom::Int(IntLattice {
                lower: ExtInt::Finite(-15),
                upper: ExtInt::Finite(0),
            })
        );
    }

    #[test]
    fn test_int_infs() {
        let var1 = IntLattice {
            lower: ExtInt::NegInf,
            upper: ExtInt::PosInf,
        };

        let var2 = IntLattice {
            lower: ExtInt::NegInf,
            upper: ExtInt::Finite(10),
        };

        assert_eq!(
            var1.py_add(var2),
            Atom::Int(IntLattice {
                lower: ExtInt::NegInf,
                upper: ExtInt::PosInf
            })
        );

        assert_eq!(
            var1.py_sub(var2),
            Atom::Int(IntLattice {
                lower: ExtInt::NegInf,
                upper: ExtInt::PosInf
            })
        );
    }

    #[test]
    fn test_int_muls() {
        let var1 = IntLattice {
            lower: ExtInt::Finite(0),
            upper: ExtInt::Finite(5),
        };

        let var2 = IntLattice {
            lower: ExtInt::Finite(-2),
            upper: ExtInt::Finite(2),
        };

        let var3 = IntLattice {
            lower: ExtInt::NegInf,
            upper: ExtInt::Finite(10),
        };

        let var4 = IntLattice {
            lower: ExtInt::Finite(1),
            upper: ExtInt::Finite(1),
        };

        let var5 = IntLattice {
            lower: ExtInt::Finite(0),
            upper: ExtInt::Finite(0),
        };

        assert_eq!(
            var1.py_mul(var2),
            Atom::Int(IntLattice {
                lower: ExtInt::Finite(-10),
                upper: ExtInt::Finite(10)
            })
        );

        assert_eq!(
            var1.py_mul(var3),
            Atom::Int(IntLattice {
                lower: ExtInt::NegInf,
                upper: ExtInt::Finite(50)
            })
        );

        assert_eq!(var4.py_mul(var1), Atom::Int(var1));
        assert_eq!(var1.py_mul(var5), Atom::Int(var5));
        assert_eq!(var5.py_mul(var3), Atom::Int(var5));
    }
}
