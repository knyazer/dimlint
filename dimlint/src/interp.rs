/// Abstract interpreter: walks the IR and produces an environment mapping names to Values.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::ir::*;
use lattices::{Atom, ExtInt, IntLattice, NoneLattice, Value};

const MAX_UNROLL: i64 = 10_000;
const MAX_STEPS: usize = 10_000;

pub type Env = HashMap<String, Value>;

static FUNC_ID_COUNTER: AtomicU64 = AtomicU64::new(1);

fn fresh_func_id() -> u64 {
    FUNC_ID_COUNTER.fetch_add(1, Ordering::Relaxed)
}

/// Control flow signal returned by statement/block execution.
#[derive(Debug, Clone)]
enum Flow {
    Normal,
    Break,
    Continue,
    Return(Value),
    /// Budget exhausted — widen and bail.
    Exhausted,
}

#[derive(Clone)]
struct FuncDef {
    params: Params,
    body: Block,
    closure_env: Env,
}

/// Interpreter context: function registry + step budget.
struct Ctx {
    funcs: HashMap<u64, FuncDef>,
    budget: usize,
}

impl Ctx {
    fn new() -> Ctx {
        Ctx {
            funcs: HashMap::new(),
            budget: MAX_STEPS,
        }
    }

    /// Consume one step. Returns false if budget exhausted.
    fn step(&mut self) -> bool {
        if self.budget == 0 {
            return false;
        }
        self.budget -= 1;
        true
    }
}

// ── Collecting assigned names ───────────────────────────────────────

fn collect_assigned_names(block: &[Spanned<Stmt>]) -> Vec<String> {
    let mut names = Vec::new();
    for stmt in block {
        collect_assigned_names_stmt(&stmt.node, &mut names);
    }
    names
}

fn collect_assigned_names_stmt(stmt: &Stmt, names: &mut Vec<String>) {
    match stmt {
        Stmt::Assign(target, _) => collect_lvalue_names(target, names),
        Stmt::If { body, orelse, .. } => {
            names.extend(collect_assigned_names(body));
            names.extend(collect_assigned_names(orelse));
        }
        Stmt::For { target, body, .. } => {
            collect_lvalue_names(target, names);
            names.extend(collect_assigned_names(body));
        }
        Stmt::FuncDef { name, .. } => names.push(name.clone()),
        _ => {}
    }
}

fn collect_lvalue_names(lv: &LValue, names: &mut Vec<String>) {
    match lv {
        LValue::Name(n) => names.push(n.clone()),
        LValue::Tuple(parts) => {
            for p in parts {
                collect_lvalue_names(p, names);
            }
        }
        LValue::Subscript { .. } => {}
    }
}

/// Widen all names that could be assigned in the remaining block to top.
fn widen_block(block: &[Spanned<Stmt>], env: &mut Env) {
    for name in collect_assigned_names(block) {
        env.insert(name, Value::top());
    }
}

// ── Public entry point ──────────────────────────────────────────────

pub fn interpret(
    block: &Block,
    source: &str,
    assertions: &HashMap<usize, Vec<String>>,
) -> (Env, Vec<String>) {
    let line_starts = compute_line_starts(source);
    let mut env = Env::new();
    let mut ctx = Ctx::new();
    let mut failures = Vec::new();

    exec_block_with_checks(block, &mut env, &mut ctx, &line_starts, assertions, &mut failures);

    if let Some(last_stmt) = block.last() {
        let end_line = offset_to_line(&line_starts, last_stmt.span.end as usize);
        for line in end_line + 1..=line_starts.len() {
            if let Some(asserts) = assertions.get(&line) {
                check_assertions(&env, asserts, line, &mut failures);
            }
        }
    }

    (env, failures)
}

fn exec_block_with_checks(
    block: &Block,
    env: &mut Env,
    ctx: &mut Ctx,
    line_starts: &[usize],
    assertions: &HashMap<usize, Vec<String>>,
    failures: &mut Vec<String>,
) {
    let mut prev_end_line = 0usize;
    for (i, stmt) in block.iter().enumerate() {
        let stmt_start_line = offset_to_line(line_starts, stmt.span.start as usize);
        let stmt_end_line = offset_to_line(line_starts, stmt.span.end as usize);

        for line in prev_end_line + 1..stmt_start_line {
            if let Some(asserts) = assertions.get(&line) {
                check_assertions(env, asserts, line, failures);
            }
        }

        let flow = exec_stmt(&stmt.node, env, ctx);

        for line in stmt_start_line..=stmt_end_line {
            if let Some(asserts) = assertions.get(&line) {
                check_assertions(env, asserts, line, failures);
            }
        }

        prev_end_line = stmt_end_line;

        match flow {
            Flow::Normal => {}
            _ => break,
        }
    }
}

// ── Statement execution ─────────────────────────────────────────────

fn exec_stmt(stmt: &Stmt, env: &mut Env, ctx: &mut Ctx) -> Flow {
    if !ctx.step() {
        return Flow::Exhausted;
    }

    match stmt {
        Stmt::Assign(target, expr) => {
            let val = eval_expr(expr, env, ctx);
            assign_lvalue(target, val, env);
        }
        Stmt::If { test, body, orelse } => {
            let cond = eval_expr(test, env, ctx);
            let take_true = cond.is_truthy();
            let take_false = cond.is_falsy();
            match (take_true, take_false) {
                (true, false) => return exec_block(body, env, ctx),
                (false, true) => return exec_block(orelse, env, ctx),
                (true, true) => {
                    let mut env_true = env.clone();
                    let mut env_false = env.clone();
                    let flow_true = exec_block(body, &mut env_true, ctx);
                    let flow_false = exec_block(orelse, &mut env_false, ctx);
                    *env = join_envs(env_true, env_false);
                    match (&flow_true, &flow_false) {
                        (Flow::Break, Flow::Break) => return Flow::Break,
                        (Flow::Continue, Flow::Continue) => return Flow::Continue,
                        (Flow::Return(a), Flow::Return(b)) => {
                            return Flow::Return(a.clone().join(b.clone()))
                        }
                        (Flow::Exhausted, _) | (_, Flow::Exhausted) => return Flow::Exhausted,
                        _ => {}
                    }
                }
                (false, false) => {}
            }
        }
        Stmt::For { target, iter, body } => {
            return exec_for(target, iter, body, env, ctx);
        }
        Stmt::FuncDef { name, params, body } => {
            let id = fresh_func_id();
            let func_val = Value::func(id);
            // Insert into env first so the closure captures itself (for recursion)
            env.insert(name.clone(), func_val);
            ctx.funcs.insert(
                id,
                FuncDef {
                    params: params.clone(),
                    body: body.clone(),
                    closure_env: env.clone(),
                },
            );
        }
        Stmt::Return(expr) => {
            let val = match expr {
                Some(e) => eval_expr(e, env, ctx),
                None => Value::none(),
            };
            return Flow::Return(val);
        }
        Stmt::ExprStmt(expr) => {
            eval_expr(expr, env, ctx);
        }
        Stmt::Assert { test, msg: _ } => {
            let val = eval_expr(test, env, ctx);
            if !val.is_truthy() {
                eprintln!("assertion failed");
            }
        }
        Stmt::Global(_) | Stmt::Nonlocal(_) => {
            panic!("global/nonlocal not yet supported");
        }
        Stmt::Break => return Flow::Break,
        Stmt::Continue => return Flow::Continue,
        Stmt::Pass => {}
    }
    Flow::Normal
}

fn exec_block(block: &Block, env: &mut Env, ctx: &mut Ctx) -> Flow {
    for (i, stmt) in block.iter().enumerate() {
        let flow = exec_stmt(&stmt.node, env, ctx);
        match flow {
            Flow::Normal => {}
            Flow::Exhausted => {
                widen_block(&block[i + 1..], env);
                return Flow::Exhausted;
            }
            other => return other,
        }
    }
    Flow::Normal
}

// ── For loop execution ──────────────────────────────────────────────

fn exec_for(
    target: &LValue,
    iter_expr: &Expr,
    body: &Block,
    env: &mut Env,
    ctx: &mut Ctx,
) -> Flow {
    let saved_budget = ctx.budget;
    ctx.budget = MAX_STEPS;

    let result = if let Some(values) = try_extract_iter(iter_expr, env, ctx) {
        let mut flow = Flow::Normal;
        for val in values {
            assign_lvalue(target, val, env);
            match exec_block(body, env, ctx) {
                Flow::Break => break,
                Flow::Continue => continue,
                Flow::Return(v) => { flow = Flow::Return(v); break; }
                Flow::Normal => {}
                Flow::Exhausted => {
                    // Budget ran out mid-loop — widen everything the body could touch
                    assign_lvalue(target, Value::top(), env);
                    widen_block(body, env);
                    break;
                }
            }
        }
        flow
    } else {
        assign_lvalue(target, Value::top(), env);
        match exec_block(body, env, ctx) {
            Flow::Return(v) => Flow::Return(v),
            Flow::Exhausted => {
                widen_block(body, env);
                Flow::Normal
            }
            _ => Flow::Normal,
        }
    };

    ctx.budget = saved_budget;
    result
}

fn try_extract_iter(expr: &Expr, env: &Env, ctx: &mut Ctx) -> Option<Vec<Value>> {
    match expr {
        Expr::Call { func, args } => {
            if let Expr::Name(name) = func.as_ref() {
                if name == "range" {
                    return try_range_iter(args, env, ctx);
                }
            }
            None
        }
        _ => None,
    }
}

fn try_range_iter(args: &[CallArg], env: &Env, ctx: &mut Ctx) -> Option<Vec<Value>> {
    let positionals: Vec<Value> = args
        .iter()
        .filter_map(|a| match a {
            CallArg::Positional(e) => Some(eval_expr(e, env, ctx)),
            _ => None,
        })
        .collect();

    let (start, stop, step) = match positionals.len() {
        1 => (0i64, positionals[0].as_exact_int()?, 1i64),
        2 => (
            positionals[0].as_exact_int()?,
            positionals[1].as_exact_int()?,
            1i64,
        ),
        3 => (
            positionals[0].as_exact_int()?,
            positionals[1].as_exact_int()?,
            positionals[2].as_exact_int()?,
        ),
        _ => return None,
    };

    if step == 0 || (stop - start).abs() > MAX_UNROLL {
        return None;
    }

    let mut values = Vec::new();
    let mut i = start;
    if step > 0 {
        while i < stop {
            values.push(Value::int(i));
            i += step;
        }
    } else {
        while i > stop {
            values.push(Value::int(i));
            i += step;
        }
    }
    Some(values)
}

// ── Function call execution ─────────────────────────────────────────

fn eval_call(func_expr: &Expr, args: &[CallArg], env: &Env, ctx: &mut Ctx) -> Value {
    if let Expr::Name(name) = func_expr {
        match name.as_str() {
            "range" => return Value::top(),
            "int" => {
                return Value::from_atoms(vec![Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::PosInf,
                })]);
            }
            "float" | "str" | "len" | "globals" | "locals" => return Value::top(),
            "print" => return Value::none(),
            "abs" => {
                if let Some(CallArg::Positional(e)) = args.first() {
                    let val = eval_expr(e, env, ctx);
                    if let Some(v) = val.as_exact_int() {
                        return Value::int(v.abs());
                    }
                }
                return Value::top();
            }
            _ => {}
        }
    }

    let func_val = eval_expr(func_expr, env, ctx);
    match func_val.func_ids() {
        None => Value::top(),
        Some(ids) if ids.is_empty() => {
            eprintln!("warning: calling a non-function value `{func_expr:?}`");
            Value::top()
        }
        Some(ids) => {
            let mut result: Option<Value> = None;
            for id in ids {
                let fdef = ctx.funcs.get(&id).unwrap_or_else(|| {
                    panic!("function id {id} not found in registry")
                }).clone();
                let val = call_user_func(&fdef, args, env, ctx);
                result = Some(match result {
                    Some(prev) => prev.join(val),
                    None => val,
                });
            }
            result.unwrap_or_else(Value::top)
        }
    }
}

fn call_user_func(fdef: &FuncDef, args: &[CallArg], caller_env: &Env, ctx: &mut Ctx) -> Value {
    // Start from closure env, then add any names from caller that the closure doesn't have
    // (approximates Python's late binding for globals/nonlocals)
    let mut local_env = fdef.closure_env.clone();
    for (k, v) in caller_env {
        local_env.entry(k.clone()).or_insert_with(|| v.clone());
    }
    let params = &fdef.params.params;

    let mut positional_values = Vec::new();
    let mut keyword_values: HashMap<String, Value> = HashMap::new();

    for arg in args {
        match arg {
            CallArg::Positional(e) => positional_values.push(eval_expr(e, caller_env, ctx)),
            CallArg::Keyword { name, value } => {
                keyword_values.insert(name.clone(), eval_expr(value, caller_env, ctx));
            }
        }
    }

    for (i, param) in params.iter().enumerate() {
        let val = if let Some(kw_val) = keyword_values.remove(&param.name) {
            kw_val
        } else if i < positional_values.len() {
            positional_values[i].clone()
        } else if let Some(ref default) = param.default {
            eval_expr(default, caller_env, ctx)
        } else {
            eprintln!("warning: missing argument `{}`", param.name);
            Value::top()
        };
        local_env.insert(param.name.clone(), val);
    }

    // Budget is inherited from caller — recursive calls share the budget
    match exec_block(&fdef.body, &mut local_env, ctx) {
        Flow::Return(v) => v,
        Flow::Exhausted => Value::top(),
        _ => Value::none(),
    }
}

// ── Expression evaluation ───────────────────────────────────────────

fn eval_expr(expr: &Expr, env: &Env, ctx: &mut Ctx) -> Value {
    match expr {
        Expr::Literal(lit) => match lit {
            Literal::Int(v) => Value::int(*v),
            Literal::Float(v) => Value::float(*v),
            Literal::Bool(b) => Value::bool_val(*b),
            Literal::Str(_) => Value::top(),
            Literal::None => Value::none(),
        },
        Expr::Name(name) => env.get(name).cloned().unwrap_or_else(|| {
            eprintln!("warning: undefined variable `{name}`");
            Value::top()
        }).strip_unbound(),
        Expr::BinOp { lhs, op, rhs } => {
            let l = eval_expr(lhs, env, ctx);
            let r = eval_expr(rhs, env, ctx);
            let op_fn: fn(_, _) -> _ = match op {
                BinOp::Add => Atom::add,
                BinOp::Sub => Atom::sub,
                BinOp::Mul => Atom::mul,
                BinOp::Div => Atom::div,
                BinOp::FloorDiv => Atom::floor_div,
                BinOp::Mod => Atom::modulo,
                BinOp::Pow => Atom::pow,
                BinOp::And => Atom::and,
                BinOp::Or => Atom::or,
                BinOp::Eq => Atom::eq_cmp,
                BinOp::NotEq => panic!("NotEq not yet implemented"),
                BinOp::Lt => Atom::lt,
                BinOp::LtE => Atom::leq,
                BinOp::Gt => return r.apply(&l, Atom::lt),
                BinOp::GtE => return r.apply(&l, Atom::leq),
                BinOp::Is | BinOp::IsNot => panic!("is/is not not yet implemented"),
                BinOp::In | BinOp::NotIn => panic!("in/not in not yet implemented"),
            };
            l.apply(&r, op_fn)
        }
        Expr::UnaryOp { op, operand } => {
            let val = eval_expr(operand, env, ctx);
            match op {
                UnaryOp::Neg => val.negate(),
                UnaryOp::Not => Value::from_atoms(vec![
                    Atom::Bool(lattices::BoolLattice {
                        is_true: val.is_falsy(),
                        is_false: val.is_truthy(),
                    }),
                ]),
            }
        }
        Expr::Call { func, args } => eval_call(func, args, env, ctx),
        Expr::CondExpr { test, body, orelse } => {
            let cond = eval_expr(test, env, ctx);
            let t = cond.is_truthy();
            let f = cond.is_falsy();
            match (t, f) {
                (true, false) => eval_expr(body, env, ctx),
                (false, true) => eval_expr(orelse, env, ctx),
                (true, true) => eval_expr(body, env, ctx).join(eval_expr(orelse, env, ctx)),
                (false, false) => Value::from_atoms(vec![]),
            }
        }
        Expr::Attribute { .. } => Value::top(),
        Expr::Subscript { .. } => Value::top(),
        Expr::List(_) => Value::top(),
        Expr::Tuple(_) => Value::top(),
    }
}

fn assign_lvalue(target: &LValue, val: Value, env: &mut Env) {
    match target {
        LValue::Name(name) => {
            env.insert(name.clone(), val);
        }
        LValue::Tuple(targets) => {
            for t in targets {
                assign_lvalue(t, Value::top(), env);
            }
        }
        LValue::Subscript { .. } => {}
    }
}

fn join_envs(a: Env, b: Env) -> Env {
    let mut result = Env::new();
    for (key, val_a) in &a {
        let val_b = b.get(key).cloned().unwrap_or_else(Value::unbound);
        result.insert(key.clone(), val_a.clone().join(val_b));
    }
    for (key, val_b) in &b {
        if !a.contains_key(key) {
            result.insert(key.clone(), val_b.clone().join(Value::unbound()));
        }
    }
    result
}

// ── Assertion checking ──────────────────────────────────────────────

fn check_assertions(env: &Env, assertions: &[String], line: usize, failures: &mut Vec<String>) {
    for assertion in assertions {
        check_single_assertion(env, assertion, line, failures);
    }
}

fn check_single_assertion(env: &Env, assertion: &str, line: usize, failures: &mut Vec<String>) {
    let parts: Vec<&str> = assertion.splitn(2, "==").collect();
    if parts.len() != 2 {
        failures.push(format!("line {line}: cannot parse assertion `{assertion}`"));
        return;
    }

    let var_name = parts[0].trim();
    let expected_str = parts[1].trim();

    if expected_str == "UNBOUND" {
        match env.get(var_name) {
            None => {}
            Some(v) if *v == Value::unbound() => {}
            Some(v) => {
                failures.push(format!(
                    "line {line}: expected `{var_name}` to be UNBOUND, but got `{v}`",
                ));
            }
        }
        return;
    }

    let actual = match env.get(var_name) {
        Some(v) => v,
        None => {
            failures.push(format!(
                "line {line}: expected `{var_name} == {expected_str}`, but variable is unbound"
            ));
            return;
        }
    };

    match parse_value_expr(expected_str) {
        Some(expected) => {
            if *actual != expected {
                failures.push(format!(
                    "line {line}: expected `{var_name} == {expected}`, got `{actual}`"
                ));
            }
        }
        None => {
            failures.push(format!(
                "line {line}: cannot parse value expression `{expected_str}`"
            ));
        }
    }
}

/// Parse a value expression from assertion RHS into a Value.
fn parse_value_expr(s: &str) -> Option<Value> {
    let s = s.trim();

    if s.contains('|') {
        let mut atoms = Vec::new();
        let mut depth = 0;
        let mut current = String::new();
        for ch in s.chars() {
            match ch {
                '[' => {
                    depth += 1;
                    current.push(ch);
                }
                ']' => {
                    depth -= 1;
                    current.push(ch);
                }
                '|' if depth == 0 => {
                    if let Some(atom) = parse_single_atom(current.trim()) {
                        atoms.push(atom);
                    } else {
                        return None;
                    }
                    current.clear();
                }
                _ => current.push(ch),
            }
        }
        if let Some(atom) = parse_single_atom(current.trim()) {
            atoms.push(atom);
        } else {
            return None;
        }
        return Some(Value::from_atoms(atoms));
    }

    parse_single_value(s)
}

fn parse_single_value(s: &str) -> Option<Value> {
    match s {
        "top" => return Some(Value::top()),
        "True" => return Some(Value::bool_val(true)),
        "False" => return Some(Value::bool_val(false)),
        "None" => return Some(Value::none()),
        _ => {}
    }

    if let Some(inner) = s.strip_prefix("int[").and_then(|s| s.strip_suffix(']')) {
        let parts: Vec<&str> = inner.splitn(2, ',').collect();
        if parts.len() == 2 {
            let lo = parse_ext_int(parts[0].trim())?;
            let hi = parse_ext_int(parts[1].trim())?;
            return Some(Value::from_atoms(vec![Atom::Int(IntLattice {
                lower: lo,
                upper: hi,
            })]));
        }
        if parts.len() == 1 {
            let v = parse_ext_int(parts[0].trim())?;
            return Some(Value::from_atoms(vec![Atom::Int(IntLattice {
                lower: v,
                upper: v,
            })]));
        }
    }

    if let Some(inner) = s.strip_prefix("float[").and_then(|s| s.strip_suffix(']')) {
        let parts: Vec<&str> = inner.splitn(2, ',').collect();
        if parts.len() == 2 {
            let lo = parse_f64_ext(parts[0].trim())?;
            let hi = parse_f64_ext(parts[1].trim())?;
            return Some(Value::float_range(lo, hi));
        }
        if parts.len() == 1 {
            let v = parse_f64_ext(parts[0].trim())?;
            return Some(Value::float_range(v, v));
        }
    }

    None
}

fn parse_single_atom(s: &str) -> Option<Atom> {
    let s = s.trim();

    if let Some(inner) = s.strip_prefix("int[").and_then(|s| s.strip_suffix(']')) {
        let parts: Vec<&str> = inner.splitn(2, ',').collect();
        if parts.len() == 2 {
            let lo = parse_ext_int(parts[0].trim())?;
            let hi = parse_ext_int(parts[1].trim())?;
            return Some(Atom::Int(IntLattice {
                lower: lo,
                upper: hi,
            }));
        }
        if parts.len() == 1 {
            let v = parse_ext_int(parts[0].trim())?;
            return Some(Atom::Int(IntLattice { lower: v, upper: v }));
        }
    }

    if s == "None" {
        return Some(Atom::None(NoneLattice { is_none: true }));
    }
    if s == "Exception" {
        return Some(Atom::Exception);
    }

    if let Ok(v) = s.parse::<i64>() {
        return Some(Atom::Int(IntLattice::exact(v)));
    }

    None
}

fn parse_ext_int(s: &str) -> Option<ExtInt> {
    match s {
        "-inf" => Some(ExtInt::NegInf),
        "inf" => Some(ExtInt::PosInf),
        _ => s.parse::<i64>().ok().map(ExtInt::Finite),
    }
}

fn parse_f64_ext(s: &str) -> Option<f64> {
    match s {
        "-inf" => Some(f64::NEG_INFINITY),
        "inf" => Some(f64::INFINITY),
        _ => s.parse::<f64>().ok(),
    }
}

// ── Utilities ───────────────────────────────────────────────────────

fn compute_line_starts(source: &str) -> Vec<usize> {
    let mut starts = vec![0];
    for (i, ch) in source.char_indices() {
        if ch == '\n' {
            starts.push(i + 1);
        }
    }
    starts
}

fn offset_to_line(line_starts: &[usize], offset: usize) -> usize {
    match line_starts.binary_search(&offset) {
        Ok(line) => line + 1,
        Err(line) => line,
    }
}

// ── Public: parse assertions from source ────────────────────────────

pub fn parse_assertions(source: &str) -> HashMap<usize, Vec<String>> {
    let mut result: HashMap<usize, Vec<String>> = HashMap::new();
    for (i, line) in source.lines().enumerate() {
        let line_num = i + 1;
        if let Some(idx) = line.find("#!") {
            let before = line[..idx].trim();
            if !before.is_empty() {
                panic!(
                    "line {line_num}: `#!` assertion must be on its own line, not after code"
                );
            }
            let assertion_text = line[idx + 2..].trim();
            let parts: Vec<String> = assertion_text
                .split(';')
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .collect();
            if !parts.is_empty() {
                result.insert(line_num, parts);
            }
        }
    }
    result
}
