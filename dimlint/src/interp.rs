/// Abstract interpreter: walks the IR and produces an environment mapping names to Values.
use std::collections::HashMap;

use crate::ir::*;
use lattices::{Atom, ExtInt, IntLattice, NoneLattice, Value};

const MAX_UNROLL: i64 = 10_000;

pub type Env = HashMap<String, Value>;
type FuncTable = HashMap<String, FuncDef>;

#[derive(Clone)]
struct FuncDef {
    params: Params,
    body: Block,
    /// Captured environment at definition time (for closures).
    closure_env: Env,
}

/// Interpret a full module (top-level block).
/// `assertions` maps line numbers (1-based) to assertion strings.
/// Returns the final environment and a list of assertion failures.
pub fn interpret(
    block: &Block,
    source: &str,
    assertions: &HashMap<usize, Vec<String>>,
) -> (Env, Vec<String>) {
    let line_starts = compute_line_starts(source);
    let mut env = Env::new();
    let mut funcs = FuncTable::new();
    let mut failures = Vec::new();

    exec_block_with_checks(
        block,
        &mut env,
        &mut funcs,
        &line_starts,
        assertions,
        &mut failures,
    );

    // Check any assertions past the last statement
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
    funcs: &mut FuncTable,
    line_starts: &[usize],
    assertions: &HashMap<usize, Vec<String>>,
    failures: &mut Vec<String>,
) {
    let mut prev_end_line = 0usize;
    for stmt in block {
        let stmt_start_line = offset_to_line(line_starts, stmt.span.start as usize);
        let stmt_end_line = offset_to_line(line_starts, stmt.span.end as usize);

        // Check assertions between previous statement and this one
        for line in prev_end_line + 1..stmt_start_line {
            if let Some(asserts) = assertions.get(&line) {
                check_assertions(env, asserts, line, failures);
            }
        }

        exec_stmt(&stmt.node, env, funcs);

        // Check assertions on lines covered by this statement
        for line in stmt_start_line..=stmt_end_line {
            if let Some(asserts) = assertions.get(&line) {
                check_assertions(env, asserts, line, failures);
            }
        }

        prev_end_line = stmt_end_line;
    }
}

fn exec_stmt(stmt: &Stmt, env: &mut Env, funcs: &mut FuncTable) {
    match stmt {
        Stmt::Assign(target, expr) => {
            let val = eval_expr(expr, env, funcs);
            assign_lvalue(target, val, env);
        }
        Stmt::If { test, body, orelse } => {
            let cond = eval_expr(test, env, funcs);
            match is_truthy(&cond) {
                Some(true) => exec_block(body, env, funcs),
                Some(false) => exec_block(orelse, env, funcs),
                None => {
                    let mut env_true = env.clone();
                    let mut env_false = env.clone();
                    exec_block(body, &mut env_true, funcs);
                    exec_block(orelse, &mut env_false, funcs);
                    *env = join_envs(env_true, env_false);
                }
            }
        }
        Stmt::For { target, iter, body } => {
            exec_for(target, iter, body, env, funcs);
        }
        Stmt::While { test, body } => {
            for _ in 0..MAX_UNROLL {
                let cond = eval_expr(test, env, funcs);
                match is_truthy(&cond) {
                    Some(false) => break,
                    Some(true) => exec_block(body, env, funcs),
                    None => {
                        let mut env_body = env.clone();
                        exec_block(body, &mut env_body, funcs);
                        *env = join_envs(env.clone(), env_body);
                        break;
                    }
                }
            }
        }
        Stmt::FuncDef { name, params, body } => {
            funcs.insert(
                name.clone(),
                FuncDef {
                    params: params.clone(),
                    body: body.clone(),
                    closure_env: env.clone(),
                },
            );
            // Also put a sentinel in env so the name is bound
            // (not strictly needed but avoids "undefined variable" warnings)
            env.insert(name.clone(), Value::none());
        }
        Stmt::Return(_) => {
            // Handled by exec_func_body
        }
        Stmt::ExprStmt(expr) => {
            eval_expr(expr, env, funcs);
        }
        Stmt::Assert { test, msg: _ } => {
            let val = eval_expr(test, env, funcs);
            if is_truthy(&val) == Some(false) {
                eprintln!("assertion failed");
            }
        }
        Stmt::Pass => {}
    }
}

fn exec_block(block: &Block, env: &mut Env, funcs: &mut FuncTable) {
    for stmt in block {
        exec_stmt(&stmt.node, env, funcs);
    }
}

// ── For loop execution ──────────────────────────────────────────────

fn exec_for(target: &LValue, iter_expr: &Expr, body: &Block, env: &mut Env, funcs: &mut FuncTable) {
    // Try to extract concrete iteration values from the expression
    if let Some(values) = try_extract_iter(iter_expr, env, funcs) {
        for val in values {
            assign_lvalue(target, val, env);
            exec_block(body, env, funcs);
        }
    } else {
        // Unknown iteration: assign top to target, execute body once
        assign_lvalue(target, Value::top(), env);
        exec_block(body, env, funcs);
    }
}

fn try_extract_iter(expr: &Expr, env: &Env, funcs: &FuncTable) -> Option<Vec<Value>> {
    match expr {
        Expr::Call { func, args } => {
            if let Expr::Name(name) = func.as_ref() {
                if name == "range" {
                    return try_range_iter(args, env, funcs);
                }
            }
            None
        }
        Expr::Name(name) => {
            // If the variable holds a value that was previously a range result,
            // we can't iterate over it since Value doesn't store lists.
            // For `for y in i:` where `i = range(5)`, we'd need to re-evaluate.
            // For now, return None (will assign top).
            None
        }
        _ => None,
    }
}

fn try_range_iter(args: &[CallArg], env: &Env, funcs: &FuncTable) -> Option<Vec<Value>> {
    let positionals: Vec<Value> = args
        .iter()
        .filter_map(|a| match a {
            CallArg::Positional(e) => Some(eval_expr(e, env, funcs)),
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

fn eval_call(func_expr: &Expr, args: &[CallArg], env: &Env, funcs: &FuncTable) -> Value {
    // Handle builtins by name
    if let Expr::Name(name) = func_expr {
        match name.as_str() {
            "range" => {
                // range() as a value (not in a for loop) — return top
                return Value::top();
            }
            "int" => {
                return Value::from_atoms(vec![Atom::Int(IntLattice {
                    lower: ExtInt::NegInf,
                    upper: ExtInt::PosInf,
                })]);
            }
            "float" | "str" | "len" => return Value::top(),
            "print" => return Value::none(),
            "abs" => {
                if let Some(CallArg::Positional(e)) = args.first() {
                    let val = eval_expr(e, env, funcs);
                    if let Some(v) = val.as_exact_int() {
                        return Value::int(v.abs());
                    }
                }
                return Value::top();
            }
            _ => {
                // Try user-defined function
                if let Some(fdef) = funcs.get(name.as_str()) {
                    return call_user_func(fdef, args, env, funcs);
                }
            }
        }
    }
    eprintln!("warning: unknown call target `{func_expr:?}`");
    Value::top()
}

fn call_user_func(fdef: &FuncDef, args: &[CallArg], caller_env: &Env, funcs: &FuncTable) -> Value {
    // Build the local environment from closure + parameter binding
    let mut local_env = fdef.closure_env.clone();

    // Bind parameters
    let params = &fdef.params.params;

    // Collect positional and keyword args
    let mut positional_values = Vec::new();
    let mut keyword_values: HashMap<String, Value> = HashMap::new();

    for arg in args {
        match arg {
            CallArg::Positional(e) => positional_values.push(eval_expr(e, caller_env, funcs)),
            CallArg::Keyword { name, value } => {
                keyword_values.insert(name.clone(), eval_expr(value, caller_env, funcs));
            }
        }
    }

    for (i, param) in params.iter().enumerate() {
        let val = if let Some(kw_val) = keyword_values.remove(&param.name) {
            kw_val
        } else if i < positional_values.len() {
            positional_values[i].clone()
        } else if let Some(ref default) = param.default {
            eval_expr(default, caller_env, funcs)
        } else {
            eprintln!("warning: missing argument `{}`", param.name);
            Value::top()
        };
        local_env.insert(param.name.clone(), val);
    }

    // Execute function body
    let mut local_funcs = funcs.clone();
    exec_func_body(&fdef.body, &mut local_env, &mut local_funcs)
}

/// Execute a function body, returning the return value.
fn exec_func_body(block: &Block, env: &mut Env, funcs: &mut FuncTable) -> Value {
    for stmt in block {
        match &stmt.node {
            Stmt::Return(expr) => {
                return match expr {
                    Some(e) => eval_expr(e, env, funcs),
                    None => Value::none(),
                };
            }
            Stmt::If { test, body, orelse } => {
                let cond = eval_expr(test, env, funcs);
                match is_truthy(&cond) {
                    Some(true) => {
                        if block_may_return(body) {
                            let result = exec_func_body(body, env, funcs);
                            if block_has_definite_return(body) {
                                return result;
                            }
                        } else {
                            exec_block(body, env, funcs);
                        }
                    }
                    Some(false) => {
                        if block_may_return(orelse) {
                            let result = exec_func_body(orelse, env, funcs);
                            if block_has_definite_return(orelse) {
                                return result;
                            }
                        } else {
                            exec_block(orelse, env, funcs);
                        }
                    }
                    None => {
                        let mut env_true = env.clone();
                        let mut env_false = env.clone();
                        let r1 = exec_func_body(body, &mut env_true, funcs);
                        let r2 = exec_func_body(orelse, &mut env_false, funcs);
                        *env = join_envs(env_true, env_false);
                        let true_returns = block_has_definite_return(body);
                        let false_returns = block_has_definite_return(orelse);
                        if true_returns && false_returns {
                            return r1.join(r2);
                        } else if true_returns || false_returns {
                            // One branch returns, one doesn't — join return with continuation
                            // For now, return the join; not perfectly sound but practical
                            return r1.join(r2);
                        }
                    }
                }
            }
            Stmt::For { target, iter, body } => {
                exec_for(target, iter, body, env, funcs);
            }
            _ => {
                exec_stmt(&stmt.node, env, funcs);
            }
        }
    }
    Value::none()
}

fn block_may_return(block: &Block) -> bool {
    block.iter().any(|s| match &s.node {
        Stmt::Return(_) => true,
        Stmt::If { body, orelse, .. } => block_may_return(body) || block_may_return(orelse),
        Stmt::For { body, .. } => block_may_return(body),
        _ => false,
    })
}

fn block_has_definite_return(block: &Block) -> bool {
    block.iter().any(|s| match &s.node {
        Stmt::Return(_) => true,
        Stmt::If { body, orelse, .. } => {
            block_has_definite_return(body) && block_has_definite_return(orelse)
        }
        _ => false,
    })
}

// ── Expression evaluation ───────────────────────────────────────────

fn eval_expr(expr: &Expr, env: &Env, funcs: &FuncTable) -> Value {
    match expr {
        Expr::Top => Value::top(),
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
        }),
        Expr::BinOp { lhs, op, rhs } => {
            let l = eval_expr(lhs, env, funcs);
            let r = eval_expr(rhs, env, funcs);
            let op_fn: fn(_, _) -> _ = match op {
                BinOp::Add => Atom::add,
                BinOp::Sub => Atom::sub,
                BinOp::Mul => Atom::mul,
                BinOp::Div => Atom::div,
                BinOp::FloorDiv => Atom::floor_div,
                BinOp::Mod => Atom::modulo,
                BinOp::Pow => Atom::pow,
                BinOp::And => Atom::and,
                BinOp::Or => Atom::or_op,
            };
            l.apply(&r, op_fn)
        }
        Expr::UnaryOp { op, operand } => {
            let val = eval_expr(operand, env, funcs);
            match op {
                UnaryOp::Neg => val.negate(),
                UnaryOp::Not => match is_truthy(&val) {
                    Some(true) => Value::bool_val(false),
                    Some(false) => Value::bool_val(true),
                    None => Value::top(),
                },
            }
        }
        Expr::Compare { lhs, op, rhs } => {
            let l = eval_expr(lhs, env, funcs);
            let r = eval_expr(rhs, env, funcs);
            eval_compare(&l, *op, &r)
        }
        Expr::Call { func, args } => eval_call(func, args, env, funcs),
        Expr::CondExpr { test, body, orelse } => {
            let cond = eval_expr(test, env, funcs);
            match is_truthy(&cond) {
                Some(true) => eval_expr(body, env, funcs),
                Some(false) => eval_expr(orelse, env, funcs),
                None => eval_expr(body, env, funcs).join(eval_expr(orelse, env, funcs)),
            }
        }
        Expr::Attribute { .. } => Value::top(),
        Expr::Subscript { .. } => Value::top(),
        Expr::List(_) => Value::top(),
        Expr::Tuple(_) => Value::top(),
        Expr::ListComp { .. } => Value::top(),
    }
}

fn eval_compare(lhs: &Value, op: CmpOp, rhs: &Value) -> Value {
    if let (Some(l), Some(r)) = (lhs.as_exact_int(), rhs.as_exact_int()) {
        let result = match op {
            CmpOp::Eq => l == r,
            CmpOp::NotEq => l != r,
            CmpOp::Lt => l < r,
            CmpOp::LtE => l <= r,
            CmpOp::Gt => l > r,
            CmpOp::GtE => l >= r,
            _ => return Value::top(),
        };
        return Value::bool_val(result);
    }
    Value::top()
}

fn is_truthy(val: &Value) -> Option<bool> {
    if let Some(v) = val.as_exact_int() {
        return Some(v != 0);
    }
    if *val == Value::none() {
        return Some(false);
    }
    None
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
    let mut result = a;
    for (key, val_b) in b {
        result
            .entry(key)
            .and_modify(|val_a| *val_a = val_a.clone().join(val_b.clone()))
            .or_insert(val_b);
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
        if env.contains_key(var_name) {
            failures.push(format!(
                "line {line}: expected `{var_name}` to be UNBOUND, but got `{}`",
                env[var_name]
            ));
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
///
/// Supported syntax:
///   5, -3          → exact int
///   3.14           → exact float
///   True / False   → bool (int 1/0)
///   None           → None
///   top            → Value::top()
///   UNBOUND        → (handled separately)
///   int[lo, hi]    → int range (-inf/inf allowed)
///   float[lo, hi]  → float range
///   atom | atom    → union
fn parse_value_expr(s: &str) -> Option<Value> {
    let s = s.trim();

    // Union: split on `|` at top level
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

    // Single value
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

    // int[lo, hi] or int[v]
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

    // float[lo, hi] or float[v]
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
            return Some(Atom::Int(IntLattice { lower: lo, upper: hi }));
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

    // Try exact int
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

/// Extract `#!` assertions from source comments.
/// Returns a map from line number (1-based) to list of individual assertions.
/// Assertions are separated by `;`.
pub fn parse_assertions(source: &str) -> HashMap<usize, Vec<String>> {
    let mut result: HashMap<usize, Vec<String>> = HashMap::new();
    for (i, line) in source.lines().enumerate() {
        let line_num = i + 1;
        if let Some(idx) = line.find("#!") {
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
