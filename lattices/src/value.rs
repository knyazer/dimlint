use std::collections::HashSet;

use crate::{Atom, BoolLattice, Constraint, ExtInt, FloatLattice, FuncLattice, IntLattice, Lattice, NoneLattice};

#[derive(Debug, Clone, Eq)]
pub struct Value {
    // This is a representation of a single value in the environment, a union of all the Atoms (atomic lattices)
    // we can do whatever operations we want on it, any operation just applies to all the atoms and then joins
    // the output together
    atoms: Vec<Atom>,
}

impl PartialEq for Value {
    fn eq(&self, other: &Self) -> bool {
        let sa: HashSet<_> = self.atoms.iter().cloned().collect();
        let sb: HashSet<_> = other.atoms.iter().cloned().collect();
        sa == sb
    }
}

impl Value {
    fn normalize(self) -> Value {
        let mut floats: Vec<FloatLattice> = Vec::new();
        let mut ints: Vec<IntLattice> = Vec::new();
        let mut bools: Vec<BoolLattice> = Vec::new();
        let mut nones: Vec<NoneLattice> = Vec::new();
        let mut funcs: Vec<FuncLattice> = Vec::new();
        let mut has_exception = false;
        let mut has_unbound = false;

        for atom in self.atoms {
            match atom {
                Atom::Float(f) => floats.push(f),
                Atom::Int(f) => ints.push(f),
                Atom::Bool(f) => bools.push(f),
                Atom::None(f) => nones.push(f),
                Atom::Func(f) => funcs.push(f),
                Atom::Exception => has_exception = true,
                Atom::Unbound => has_unbound = true,
            }
        }

        let new_floats = FloatLattice::partial_join(floats);
        let new_ints = IntLattice::partial_join(ints);
        let new_bools = BoolLattice::partial_join(bools);
        let new_nones = NoneLattice::partial_join(nones);
        let new_funcs = FuncLattice::partial_join(funcs);

        let mut atoms = Vec::new();
        atoms.extend(new_ints.into_iter().map(Atom::Int));
        atoms.extend(new_floats.into_iter().map(Atom::Float));
        atoms.extend(new_bools.into_iter().map(Atom::Bool));
        atoms.extend(new_nones.into_iter().map(Atom::None));
        atoms.extend(new_funcs.into_iter().map(Atom::Func));
        if has_exception {
            atoms.push(Atom::Exception);
        }
        if has_unbound {
            atoms.push(Atom::Unbound);
        }
        Value { atoms }
    }

    pub fn is_top(&self) -> bool {
        *self == Value::top()
    }

    pub fn apply(&self, other: &Value, op: fn(Atom, Atom) -> Vec<Atom>) -> Value {
        if self.is_top() || other.is_top() {
            return Value::top();
        }

        let mut atoms = Vec::<Atom>::new();
        for a in &self.atoms {
            for b in &other.atoms {
                atoms.extend(op(*a, *b));
            }
        }

        (Value { atoms }).normalize()
    }

    pub fn from_atoms(atoms: Vec<Atom>) -> Value {
        Value { atoms }.normalize()
    }

    pub fn int(v: i64) -> Value {
        Value {
            atoms: vec![Atom::Int(IntLattice::exact(v))],
        }
    }

    pub fn float_range(lo: f64, hi: f64) -> Value {
        Value {
            atoms: vec![Atom::Float(FloatLattice {
                lower: lo,
                upper: hi,
                is_nan: lo.is_nan() || hi.is_nan(),
            })],
        }
    }

    pub fn float(v: f64) -> Value {
        Value {
            atoms: vec![Atom::Float(FloatLattice {
                lower: v,
                upper: v,
                is_nan: v.is_nan(),
            })],
        }
    }

    pub fn func(id: u64) -> Value {
        Value {
            atoms: vec![Atom::Func(FuncLattice { id })],
        }
    }

    pub fn unbound() -> Value {
        Value {
            atoms: vec![Atom::Unbound],
        }
    }

    pub fn none() -> Value {
        Value {
            atoms: vec![Atom::None(NoneLattice { is_none: true })],
        }
    }

    pub fn bool_val(b: bool) -> Value {
        Value {
            atoms: vec![Atom::Bool(BoolLattice {
                is_true: b,
                is_false: !b,
            })],
        }
    }

    pub fn top() -> Value {
        Value {
            atoms: vec![
                Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::PosInf,
                }),
                Atom::Float(FloatLattice {
                    lower: f64::NEG_INFINITY,
                    upper: f64::INFINITY,
                    is_nan: true,
                }),
                Atom::None(NoneLattice { is_none: true }),
                Atom::Exception,
            ],
        }
    }

    pub fn join(self, other: Value) -> Value {
        let mut atoms = self.atoms;
        atoms.extend(other.atoms);
        Value { atoms }.normalize()
    }

    pub fn as_exact_int(&self) -> Option<i64> {
        if self.atoms.len() == 1 {
            if let Atom::Int(il) = &self.atoms[0] {
                if let (ExtInt::Finite(lo), ExtInt::Finite(hi)) = (il.lower, il.upper) {
                    if lo == hi {
                        return Some(lo);
                    }
                }
            }
        }
        None
    }

    fn assert_not_pure_error(&self) {
        let all_error = self.atoms.iter().all(|a| matches!(a, Atom::Exception | Atom::Unbound));
        if all_error && !self.atoms.is_empty() {
            panic!("is_truthy/is_falsy called on pure error value: {self}");
        }
    }

    /// Can this value be truthy?
    pub fn is_truthy(&self) -> bool {
        self.assert_not_pure_error();
        if self.is_top() {
            return true;
        }
        for atom in &self.atoms {
            match atom {
                Atom::Int(il) => {
                    if il.lower != il.upper || il.lower != ExtInt::Finite(0) {
                        return true;
                    }
                }
                Atom::Float(fl) => {
                    if fl.lower != fl.upper || fl.lower != 0.0 || fl.is_nan {
                        return true;
                    }
                }
                Atom::Bool(b) => {
                    if b.is_true {
                        return true;
                    }
                }
                Atom::Func(_) => return true, // functions are always truthy
                Atom::None(_) | Atom::Exception | Atom::Unbound => {}
            }
        }
        false
    }

    /// Can this value be falsy?
    pub fn is_falsy(&self) -> bool {
        self.assert_not_pure_error();
        if self.is_top() {
            return true;
        }
        if self.atoms.is_empty() {
            return true;
        }
        for atom in &self.atoms {
            match atom {
                Atom::Int(il) => {
                    if il.lower <= ExtInt::Finite(0) && il.upper >= ExtInt::Finite(0) {
                        return true;
                    }
                }
                Atom::Float(fl) => {
                    if fl.lower <= 0.0 && fl.upper >= 0.0 {
                        return true;
                    }
                }
                Atom::Bool(b) => {
                    if b.is_false {
                        return true;
                    }
                }
                Atom::None(_) => return true,
                Atom::Func(_) => {} // functions are never falsy
                Atom::Exception | Atom::Unbound => {}
            }
        }
        false
    }

    /// Narrow this value to only the subset satisfying `constraint`.
    pub fn restrict(self, constraint: Constraint) -> Value {
        let atoms: Vec<Atom> = self
            .atoms
            .into_iter()
            .flat_map(|a| a.restrict(constraint))
            .collect();
        Value { atoms }.normalize()
    }

    /// Extract function IDs from this value. Returns None if this value
    /// contains a top-func (could be any function).
    pub fn func_ids(&self) -> Option<Vec<u64>> {
        let mut ids = Vec::new();
        for atom in &self.atoms {
            if let Atom::Func(fl) = atom {
                if fl.is_top() {
                    return None; // could be any function
                }
                ids.push(fl.id);
            }
        }
        Some(ids)
    }

    /// Remove Unbound atoms from this value.
    /// Use after a point where we know the name resolved (no NameError).
    pub fn strip_unbound(self) -> Value {
        let atoms = self
            .atoms
            .into_iter()
            .filter(|a| !matches!(a, Atom::Unbound))
            .collect();
        Value { atoms }.normalize()
    }

    pub fn negate(self) -> Value {
        let atoms = self
            .atoms
            .into_iter()
            .flat_map(|a| match a {
                Atom::Int(il) => {
                    let neg_lower = match il.upper {
                        ExtInt::NegInf => ExtInt::PosInf,
                        ExtInt::Finite(x) => ExtInt::Finite(-x),
                        ExtInt::PosInf => ExtInt::NegInf,
                    };
                    let neg_upper = match il.lower {
                        ExtInt::NegInf => ExtInt::PosInf,
                        ExtInt::Finite(x) => ExtInt::Finite(-x),
                        ExtInt::PosInf => ExtInt::NegInf,
                    };
                    vec![Atom::Int(IntLattice {
                        lower: neg_lower,
                        upper: neg_upper,
                    })]
                }
                Atom::Float(fl) => vec![Atom::Float(FloatLattice {
                    lower: -fl.upper,
                    upper: -fl.lower,
                    is_nan: fl.is_nan,
                })],
                _ => vec![Atom::Exception],
            })
            .collect();
        Value { atoms }.normalize()
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.atoms.is_empty() {
            return write!(f, "bot");
        }
        for (i, atom) in self.atoms.iter().enumerate() {
            if i > 0 {
                write!(f, " | ")?;
            }
            match atom {
                Atom::Int(il) => match (il.lower, il.upper) {
                    (ExtInt::Finite(lo), ExtInt::Finite(hi)) if lo == hi => write!(f, "{lo}")?,
                    (lo, hi) => {
                        write!(f, "int[")?;
                        match lo {
                            ExtInt::NegInf => write!(f, "-inf")?,
                            ExtInt::Finite(v) => write!(f, "{v}")?,
                            ExtInt::PosInf => write!(f, "inf")?,
                        }
                        write!(f, ", ")?;
                        match hi {
                            ExtInt::NegInf => write!(f, "-inf")?,
                            ExtInt::Finite(v) => write!(f, "{v}")?,
                            ExtInt::PosInf => write!(f, "inf")?,
                        }
                        write!(f, "]")?;
                    }
                },
                Atom::Float(fl) if fl.lower == fl.upper && !fl.is_nan => {
                    write!(f, "{}", fl.lower)?;
                }
                Atom::Float(fl) => {
                    write!(
                        f,
                        "float[{}, {}{}]",
                        fl.lower,
                        fl.upper,
                        if fl.is_nan { ", nan" } else { "" }
                    )?;
                }
                Atom::Bool(bl) => write!(
                    f,
                    "bool[{}]",
                    if bl.is_true && bl.is_false {
                        "either"
                    } else {
                        if bl.is_true {
                            "true"
                        } else {
                            "false"
                        }
                    }
                )?,
                Atom::None(_) => write!(f, "None")?,
                Atom::Func(fl) => {
                    if fl.is_top() {
                        write!(f, "func[any]")?;
                    } else {
                        write!(f, "func[{}]", fl.id)?;
                    }
                }
                Atom::Exception => write!(f, "Exception")?,
                Atom::Unbound => write!(f, "Unbound")?,
            }
        }
        Ok(())
    }
}
