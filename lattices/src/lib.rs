mod r#bool;
mod float;
mod int;
mod other;
mod value;

pub use r#bool::BoolLattice;
pub use float::FloatLattice;
pub use int::{ExtInt, IntLattice};
pub use other::NoneLattice;
pub use value::Value;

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
    // Wrapper around all the lattices available
    Float(FloatLattice),
    Int(IntLattice),
    Bool(BoolLattice),
    None(NoneLattice),
    Exception,
}

impl Atom {
    pub fn add(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_add(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_add(b)],
            (a @ Atom::Int(_), b @ Atom::Float(_)) => Atom::add(Atom::into_float(a), b),
            (a @ Atom::Float(_), b @ Atom::Int(_)) => Atom::add(a, Atom::into_float(b)),
            _ => vec![Atom::Exception],
        }
    }

    pub fn and(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Bool(a), Atom::Bool(b)) => vec![a.logical_and(b)],
            (Atom::Bool(_), Atom::Exception) | (Atom::Exception, Atom::Bool(_)) => {
                vec![Atom::Exception]
            }

            // nones propagate in conditions
            (Atom::None(_), _) | (_, Atom::None(_)) => {
                vec![Atom::None(NoneLattice { is_none: true })]
            }
            (Atom::Bool(a), b) => Atom::and(Atom::Bool(a), Atom::into_bool(b)),
            (a, Atom::Bool(b)) => Atom::and(Atom::into_bool(a), Atom::Bool(b)),
            (a, b) => Atom::and(Atom::into_bool(a), Atom::into_bool(b)),
        }
    }

    pub fn or_op(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Bool(a), Atom::Bool(b)) => vec![a.logical_or(b)],
            (Atom::Bool(_), Atom::Exception) | (Atom::Exception, Atom::Bool(_)) => {
                vec![Atom::Exception]
            }

            // nones propagate in conditions
            (Atom::None(_), _) | (_, Atom::None(_)) => {
                vec![Atom::None(NoneLattice { is_none: true })]
            }
            (Atom::Bool(a), b) => Atom::or_op(Atom::Bool(a), Atom::into_bool(b)),
            (a, Atom::Bool(b)) => Atom::or_op(Atom::into_bool(a), Atom::Bool(b)),
            (a, b) => Atom::or_op(Atom::into_bool(a), Atom::into_bool(b)),
        }
    }

    pub fn sub(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_sub(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_sub(b)],
            (a @ Atom::Int(_), b @ Atom::Float(_)) => Atom::sub(Atom::into_float(a), b),
            (a @ Atom::Float(_), b @ Atom::Int(_)) => Atom::sub(a, Atom::into_float(b)),
            _ => vec![Atom::Exception],
        }
    }

    pub fn mul(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => vec![a.py_mul(b)],
            (Atom::Float(a), Atom::Float(b)) => vec![a.py_mul(b)],
            (a @ Atom::Int(_), b @ Atom::Float(_)) => Atom::mul(Atom::into_float(a), b),
            (a @ Atom::Float(_), b @ Atom::Int(_)) => Atom::mul(a, Atom::into_float(b)),
            _ => vec![Atom::Exception],
        }
    }

    pub fn div(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Float(a), Atom::Float(b)) => a.py_div(b),
            (Atom::Int(a), Atom::Int(b)) => a.py_div(b),
            (a @ Atom::Int(_), b @ Atom::Float(_)) => Atom::div(Atom::into_float(a), b),
            (a @ Atom::Float(_), b @ Atom::Int(_)) => Atom::div(a, Atom::into_float(b)),
            _ => vec![Atom::Exception],
        }
    }

    pub fn floor_div(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => {
                // Python's // on ints returns an int (floor division)
                let results = a.py_div(b);
                // Keep only int results from the division
                results
                    .into_iter()
                    .filter(|a| matches!(a, Atom::Int(_) | Atom::Exception))
                    .collect()
            }
            (a @ Atom::Int(_), b @ Atom::Float(_)) => Atom::floor_div(Atom::into_float(a), b),
            (a @ Atom::Float(_), b @ Atom::Int(_)) => Atom::floor_div(a, Atom::into_float(b)),
            (Atom::Float(a), Atom::Float(b)) => {
                // float // float returns float (floor of the result)
                let results = a.py_div(b);
                results
                    .into_iter()
                    .map(|atom| match atom {
                        Atom::Float(fl) => Atom::Float(FloatLattice {
                            lower: fl.lower.floor(),
                            upper: fl.upper.floor(),
                            is_nan: fl.is_nan,
                        }),
                        other => other,
                    })
                    .collect()
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn modulo(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => {
                // For concrete values, compute directly
                if let (ExtInt::Finite(av), ExtInt::Finite(bv)) = (a.lower, b.lower) {
                    if a.lower == a.upper && b.lower == b.upper && bv != 0 {
                        return vec![Atom::Int(IntLattice::exact(av.rem_euclid(bv)))];
                    }
                }
                // Otherwise widen
                if let ExtInt::Finite(bv) = b.upper {
                    if b.lower == b.upper && bv > 0 {
                        return vec![Atom::Int(IntLattice {
                            lower: ExtInt::Finite(0),
                            upper: ExtInt::Finite(bv - 1),
                        })];
                    }
                }
                vec![Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::PosInf,
                })]
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn pow(a: Atom, b: Atom) -> Vec<Atom> {
        match (a, b) {
            (Atom::Int(a), Atom::Int(b)) => {
                if let (ExtInt::Finite(av), ExtInt::Finite(bv)) = (a.lower, b.lower) {
                    if a.lower == a.upper && b.lower == b.upper && bv >= 0 && bv < 64 {
                        if let Some(result) = av.checked_pow(bv as u32) {
                            return vec![Atom::Int(IntLattice::exact(result))];
                        }
                    }
                }
                vec![Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::PosInf,
                })]
            }
            _ => vec![Atom::Exception],
        }
    }

    pub fn into_float(a: Atom) -> Atom {
        match a {
            Atom::Float(_) => a,
            Atom::Int(v) => Atom::Float(FloatLattice {
                lower: v.lower.into_float(),
                upper: v.upper.into_float(),
                is_nan: false,
            }),
            _ => Atom::Exception,
        }
    }

    pub fn into_bool(a: Atom) -> Atom {
        match a {
            Atom::Bool(_) => a,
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
