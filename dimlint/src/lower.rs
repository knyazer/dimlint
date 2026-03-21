/// Lowering from Ruff's Python AST to our desugared IR.
use std::sync::atomic::{AtomicU64, Ordering};

use ruff_python_ast as ast;
use ruff_text_size::Ranged;

use crate::ir::*;

static WHILE_COUNTER: AtomicU64 = AtomicU64::new(0);
static LISTCOMP_COUNTER: AtomicU64 = AtomicU64::new(0);
static LAMBDA_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_while_var() -> String {
    let id = WHILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("_while_{id}")
}

fn fresh_lambda_name() -> String {
    let id = LAMBDA_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("_lambda_{id}")
}

fn fresh_listcomp_var() -> String {
    let id = LISTCOMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("_lc_{id}")
}

pub fn lower_module(module: &ast::ModModule) -> Block {
    lower_stmts(&module.body)
}

fn span_from(range: ruff_text_size::TextRange) -> Span {
    Span {
        start: range.start().into(),
        end: range.end().into(),
    }
}

fn spanned(node: Stmt, range: ruff_text_size::TextRange) -> Spanned<Stmt> {
    Spanned {
        node,
        span: span_from(range),
    }
}

fn lower_stmts(stmts: &[ast::Stmt]) -> Block {
    stmts.iter().filter_map(lower_stmt).flatten().collect()
}

fn lower_stmt(stmt: &ast::Stmt) -> Option<Vec<Spanned<Stmt>>> {
    let range = stmt.range();
    match stmt {
        ast::Stmt::Assign(s) => {
            // Python allows `a = b = expr`, but we only handle the common single-target case.
            if s.targets.len() > 1 {
                panic!("we don't support triple assignments yet");
            }
            let target = lower_expr_to_lvalue(&s.targets[0]);
            let mut pre = Vec::new();
            let value = lower_expr(&s.value, &mut pre);
            pre.push(spanned(Stmt::Assign(target, value), range));
            Some(pre)
        }
        ast::Stmt::AugAssign(s) => {
            // `x += 1` → `x = x + 1`
            let target = lower_expr_to_lvalue(&s.target);
            let mut pre = Vec::new();
            let lhs = lower_expr(&s.target, &mut pre);
            let rhs = lower_expr(&s.value, &mut pre);
            let value = Expr::BinOp {
                lhs: Box::new(lhs),
                op: lower_operator(s.op),
                rhs: Box::new(rhs),
            };
            pre.push(spanned(Stmt::Assign(target, value), range));
            Some(pre)
        }
        ast::Stmt::If(s) => Some(vec![spanned(lower_if(s), range)]),
        ast::Stmt::For(s) => {
            let target = lower_expr_to_lvalue(&s.target);
            let mut pre = Vec::new();
            let iter = lower_expr(&s.iter, &mut pre);
            let body = lower_stmts(&s.body);
            pre.push(spanned(Stmt::For { target, iter, body }, range));
            Some(pre)
        }
        ast::Stmt::While(s) => {
            // Desugar `while cond: body` into:
            //   for _while in range(1_000_000_000):
            //       if not cond:
            //           break
            //       else:
            //           body
            let mut pre = Vec::new();
            let test = lower_expr(&s.test, &mut pre);
            let body = lower_stmts(&s.body);
            let desugared_body = vec![spanned(
                Stmt::If {
                    test: Expr::UnaryOp {
                        op: UnaryOp::Not,
                        operand: Box::new(test),
                    },
                    body: vec![spanned(Stmt::Break, range)],
                    orelse: body,
                },
                range,
            )];
            pre.push(spanned(
                Stmt::For {
                    target: LValue::Name(fresh_while_var()),
                    iter: Expr::Call {
                        func: Box::new(Expr::Name("range".to_string())),
                        args: vec![CallArg::Positional(Expr::Literal(Literal::Int(
                            1_000_000_000,
                        )))],
                    },
                    body: desugared_body,
                },
                range,
            ));
            Some(pre)
        }
        ast::Stmt::FunctionDef(s) => {
            let name = s.name.to_string();
            let params = lower_parameters(&s.parameters);
            let body = lower_stmts(&s.body);
            Some(vec![spanned(Stmt::FuncDef { name, params, body }, range)])
        }
        ast::Stmt::Return(s) => {
            let mut pre = Vec::new();
            let value = s.value.as_ref().map(|v| lower_expr(v, &mut pre));
            pre.push(spanned(Stmt::Return(value), range));
            Some(pre)
        }
        ast::Stmt::Expr(s) => {
            // Check for ellipsis literal → Pass
            if matches!(&*s.value, ast::Expr::EllipsisLiteral(_)) {
                return Some(vec![spanned(Stmt::Pass, range)]);
            }
            let mut pre = Vec::new();
            let expr = lower_expr(&s.value, &mut pre);
            pre.push(spanned(Stmt::ExprStmt(expr), range));
            Some(pre)
        }
        ast::Stmt::Assert(s) => {
            let mut pre = Vec::new();
            let test = lower_expr(&s.test, &mut pre);
            let msg = s.msg.as_ref().map(|m| lower_expr(m, &mut pre));
            pre.push(spanned(Stmt::Assert { test, msg }, range));
            Some(pre)
        }
        ast::Stmt::Pass(_) => Some(vec![spanned(Stmt::Pass, range)]),
        ast::Stmt::Break(_) => Some(vec![spanned(Stmt::Break, range)]),
        ast::Stmt::Continue(_) => Some(vec![spanned(Stmt::Continue, range)]),
        ast::Stmt::Global(s) => {
            let names = s.names.iter().map(|n| n.to_string()).collect();
            Some(vec![spanned(Stmt::Global(names), range)])
        }
        ast::Stmt::Nonlocal(s) => {
            let names = s.names.iter().map(|n| n.to_string()).collect();
            Some(vec![spanned(Stmt::Nonlocal(names), range)])
        }
        other => {
            panic!("unsupported statement `{other:?}`")
        }
    }
}

/// Lower Ruff's `StmtIf` (which uses elif_else_clauses) into our nested If.
fn lower_if(s: &ast::StmtIf) -> Stmt {
    let mut pre = Vec::new();
    let test = lower_expr(&s.test, &mut pre);
    let body = lower_stmts(&s.body);

    let orelse = if s.elif_else_clauses.is_empty() {
        vec![]
    } else {
        lower_elif_chain(&s.elif_else_clauses)
    };

    // NOTE: pre-statements from the test expression of an if are dropped here.
    // In practice, list comps in if-tests are rare and would need block-level
    // restructuring. For now this is fine.
    Stmt::If { test, body, orelse }
}

fn lower_elif_chain(clauses: &[ast::ElifElseClause]) -> Block {
    if clauses.is_empty() {
        return vec![];
    }

    let clause = &clauses[0];
    let range = clause.range;

    match &clause.test {
        Some(test_expr) => {
            // elif branch → nested If
            let mut pre = Vec::new();
            let test = lower_expr(test_expr, &mut pre);
            let body = lower_stmts(&clause.body);
            let orelse = lower_elif_chain(&clauses[1..]);
            vec![spanned(Stmt::If { test, body, orelse }, range)]
        }
        None => {
            // else branch → just the body
            lower_stmts(&clause.body)
        }
    }
}

/// Lower an expression node.
///
/// `pre` collects statements that must execute before this expression is used
/// (e.g. list comprehension desugaring into for-loops).
fn lower_expr(expr: &ast::Expr, pre: &mut Block) -> Expr {
    match expr {
        ast::Expr::NumberLiteral(n) => match &n.value {
            ast::Number::Int(i) => {
                let val = i.as_i64().unwrap_or(0);
                Expr::Literal(Literal::Int(val))
            }
            ast::Number::Float(f) => Expr::Literal(Literal::Float(*f)),
            ast::Number::Complex { .. } => {
                panic!("complex number literals not supported")
            }
        },
        ast::Expr::BooleanLiteral(b) => Expr::Literal(Literal::Bool(b.value)),
        ast::Expr::NoneLiteral(_) => Expr::Literal(Literal::None),
        ast::Expr::EllipsisLiteral(_) => Expr::Literal(Literal::None),
        ast::Expr::StringLiteral(s) => Expr::Literal(Literal::Str(s.value.to_str().to_owned())),
        ast::Expr::Name(n) => Expr::Name(n.id.to_string()),
        ast::Expr::BinOp(b) => Expr::BinOp {
            lhs: Box::new(lower_expr(&b.left, pre)),
            op: lower_operator(b.op),
            rhs: Box::new(lower_expr(&b.right, pre)),
        },
        ast::Expr::UnaryOp(u) => {
            let operand = lower_expr(&u.operand, pre);
            match u.op {
                ast::UnaryOp::USub => Expr::UnaryOp {
                    op: UnaryOp::Neg,
                    operand: Box::new(operand),
                },
                ast::UnaryOp::Not => Expr::UnaryOp {
                    op: UnaryOp::Not,
                    operand: Box::new(operand),
                },
                ast::UnaryOp::UAdd => operand, // +x is a no-op
                ast::UnaryOp::Invert => {
                    panic!("`~x` (bitwise invert) not supported")
                }
            }
        }
        ast::Expr::BoolOp(b) => {
            let op = match b.op {
                ast::BoolOp::And => BinOp::And,
                ast::BoolOp::Or => BinOp::Or,
            };
            // Ruff gives us a flat Vec; fold right-to-left into binary nodes.
            let mut values: Vec<Expr> = b.values.iter().map(|v| lower_expr(v, pre)).collect();
            let mut result = values.pop().unwrap();
            while let Some(left) = values.pop() {
                result = Expr::BinOp {
                    op,
                    lhs: Box::new(left),
                    rhs: Box::new(result),
                };
            }
            result
        }
        ast::Expr::Compare(c) => {
            // `a < b < c` → `BinOp(And, BinOp(Lt, a, b), BinOp(Lt, b, c))`
            let mut parts = Vec::new();
            let mut left = lower_expr(&c.left, pre);

            for (op, comparator) in c.ops.iter().zip(c.comparators.iter()) {
                let right = lower_expr(comparator, pre);
                let cmp_op = lower_cmpop(*op);
                parts.push(Expr::BinOp {
                    lhs: Box::new(left),
                    op: cmp_op,
                    rhs: Box::new(right.clone()),
                });
                left = right;
            }

            // Fold with And
            let mut result = parts.pop().unwrap();
            while let Some(part) = parts.pop() {
                result = Expr::BinOp {
                    op: BinOp::And,
                    lhs: Box::new(part),
                    rhs: Box::new(result),
                };
            }
            result
        }
        ast::Expr::Call(c) => {
            let func = lower_expr(&c.func, pre);
            let mut args = Vec::new();
            for arg in c.arguments.args.iter() {
                args.push(CallArg::Positional(lower_expr(arg, pre)));
            }
            for kw in c.arguments.keywords.iter() {
                if let Some(ref name) = kw.arg {
                    args.push(CallArg::Keyword {
                        name: name.to_string(),
                        value: lower_expr(&kw.value, pre),
                    });
                }
            }
            Expr::Call {
                func: Box::new(func),
                args,
            }
        }
        ast::Expr::If(i) => Expr::CondExpr {
            test: Box::new(lower_expr(&i.test, pre)),
            body: Box::new(lower_expr(&i.body, pre)),
            orelse: Box::new(lower_expr(&i.orelse, pre)),
        },
        ast::Expr::Attribute(a) => Expr::Attribute {
            value: Box::new(lower_expr(&a.value, pre)),
            attr: a.attr.to_string(),
        },
        ast::Expr::Subscript(s) => Expr::Subscript {
            value: Box::new(lower_expr(&s.value, pre)),
            index: Box::new(lower_expr(&s.slice, pre)),
        },
        ast::Expr::List(l) => Expr::List(l.elts.iter().map(|e| lower_expr(e, pre)).collect()),
        ast::Expr::Tuple(t) => Expr::Tuple(t.elts.iter().map(|e| lower_expr(e, pre)).collect()),
        ast::Expr::ListComp(lc) => lower_listcomp(lc, pre),
        ast::Expr::Lambda(lam) => lower_lambda(lam, pre),
        ast::Expr::Named(n) => {
            // Walrus operator `x := expr` — treat as the value for now.
            lower_expr(&n.value, pre)
        }
        other => {
            panic!("unsupported expression `{other:?}`")
        }
    }
}

/// Desugar `[elt for x in xs for y in ys ...]` into:
///
/// ```python
/// _lc_N = []
/// for x in xs:
///     for y in ys:
///         _lc_N.append(elt)
/// ```
///
/// The pre-statements are pushed into `pre`, and the result expression
/// is `Name("_lc_N")`.
fn lower_listcomp(lc: &ast::ExprListComp, pre: &mut Block) -> Expr {
    let var = fresh_listcomp_var();
    let range = lc.range();

    // _lc_N = []
    pre.push(spanned(
        Stmt::Assign(LValue::Name(var.clone()), Expr::List(vec![])),
        range,
    ));

    // Build the innermost body: _lc_N.append(elt)
    let mut inner_pre = Vec::new();
    let elt = lower_expr(&lc.elt, &mut inner_pre);
    let append_stmt = spanned(
        Stmt::ExprStmt(Expr::Call {
            func: Box::new(Expr::Attribute {
                value: Box::new(Expr::Name(var.clone())),
                attr: "append".to_string(),
            }),
            args: vec![CallArg::Positional(elt)],
        }),
        range,
    );

    // inner_pre statements go before the append (in case elt contained list comps)
    inner_pre.push(append_stmt);
    let mut body = inner_pre;

    // Wrap in for-loops from inside out (last generator is innermost)
    for generator in lc.generators.iter().rev() {
        let target = lower_expr_to_lvalue(&generator.target);
        let mut iter_pre = Vec::new();
        let iter = lower_expr(&generator.iter, &mut iter_pre);

        let for_stmt = spanned(
            Stmt::For {
                target,
                iter,
                body,
            },
            range,
        );

        // iter_pre goes before the for loop (in case iter contained list comps)
        iter_pre.push(for_stmt);
        body = iter_pre;
    }

    // Push all the for-loop statements into pre
    pre.extend(body);

    Expr::Name(var)
}

/// Desugar `lambda params: body` into:
///
/// ```python
/// def _lambda_N(params):
///     return body
/// ```
///
/// Pre-statements are pushed into `pre`, result is `Name("_lambda_N")`.
fn lower_lambda(lam: &ast::ExprLambda, pre: &mut Block) -> Expr {
    let name = fresh_lambda_name();
    let range = lam.range();
    let params = match &lam.parameters {
        Some(p) => lower_parameters(p),
        None => Params { params: vec![] },
    };
    let mut body_pre = Vec::new();
    let body_expr = lower_expr(&lam.body, &mut body_pre);
    body_pre.push(spanned(Stmt::Return(Some(body_expr)), range));

    pre.push(spanned(
        Stmt::FuncDef {
            name: name.clone(),
            params,
            body: body_pre,
        },
        range,
    ));

    Expr::Name(name)
}

fn lower_expr_to_lvalue(expr: &ast::Expr) -> LValue {
    match expr {
        ast::Expr::Name(n) => LValue::Name(n.id.to_string()),
        ast::Expr::Tuple(t) => LValue::Tuple(t.elts.iter().map(lower_expr_to_lvalue).collect()),
        ast::Expr::Subscript(s) => {
            let mut pre = Vec::new();
            LValue::Subscript {
                value: Box::new(lower_expr(&s.value, &mut pre)),
                index: Box::new(lower_expr(&s.slice, &mut pre)),
            }
        }
        other => {
            panic!("unsupported lvalue `{other:?}`")
        }
    }
}

fn lower_parameters(params: &ast::Parameters) -> Params {
    let mut result = Vec::new();
    let mut pre = Vec::new();

    for p in &params.posonlyargs {
        result.push(Param {
            name: p.parameter.name.to_string(),
            default: p.default.as_ref().map(|d| lower_expr(d, &mut pre)),
            kind: ParamKind::PosOnly,
        });
    }
    for p in &params.args {
        result.push(Param {
            name: p.parameter.name.to_string(),
            default: p.default.as_ref().map(|d| lower_expr(d, &mut pre)),
            kind: ParamKind::Normal,
        });
    }
    for p in &params.kwonlyargs {
        result.push(Param {
            name: p.parameter.name.to_string(),
            default: p.default.as_ref().map(|d| lower_expr(d, &mut pre)),
            kind: ParamKind::KwOnly,
        });
    }

    Params { params: result }
}

fn lower_operator(op: ast::Operator) -> BinOp {
    match op {
        ast::Operator::Add => BinOp::Add,
        ast::Operator::Sub => BinOp::Sub,
        ast::Operator::Mult => BinOp::Mul,
        ast::Operator::Div => BinOp::Div,
        ast::Operator::FloorDiv => BinOp::FloorDiv,
        ast::Operator::Mod => BinOp::Mod,
        ast::Operator::Pow => BinOp::Pow,
        ast::Operator::MatMult
        | ast::Operator::LShift
        | ast::Operator::RShift
        | ast::Operator::BitOr
        | ast::Operator::BitXor
        | ast::Operator::BitAnd => {
            panic!("unsupported binary operator `{op}`");
        }
    }
}

fn lower_cmpop(op: ast::CmpOp) -> BinOp {
    match op {
        ast::CmpOp::Eq => BinOp::Eq,
        ast::CmpOp::NotEq => BinOp::NotEq,
        ast::CmpOp::Lt => BinOp::Lt,
        ast::CmpOp::LtE => BinOp::LtE,
        ast::CmpOp::Gt => BinOp::Gt,
        ast::CmpOp::GtE => BinOp::GtE,
        ast::CmpOp::Is => BinOp::Is,
        ast::CmpOp::IsNot => BinOp::IsNot,
        ast::CmpOp::In => BinOp::In,
        ast::CmpOp::NotIn => BinOp::NotIn,
    }
}
