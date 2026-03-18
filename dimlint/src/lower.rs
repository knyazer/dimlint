/// Lowering from Ruff's Python AST to our desugared IR.
use std::sync::atomic::{AtomicU64, Ordering};

use ruff_python_ast as ast;
use ruff_text_size::Ranged;

use crate::ir::*;

static WHILE_COUNTER: AtomicU64 = AtomicU64::new(0);

fn fresh_while_var() -> String {
    let id = WHILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("_while_{id}")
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
    stmts.iter().filter_map(lower_stmt).collect()
}

fn lower_stmt(stmt: &ast::Stmt) -> Option<Spanned<Stmt>> {
    let range = stmt.range();
    match stmt {
        ast::Stmt::Assign(s) => {
            // Python allows `a = b = expr`, but we only handle the common single-target case.
            if s.targets.len() > 1 {
                panic!("we don't support triple assignments yet");
            }
            let target = lower_expr_to_lvalue(&s.targets[0]);
            let value = lower_expr(&s.value);
            Some(spanned(Stmt::Assign(target, value), range))
        }
        ast::Stmt::AugAssign(s) => {
            // `x += 1` → `x = x + 1`
            let target = lower_expr_to_lvalue(&s.target);
            let value = match lower_operator(s.op) {
                Some(op) => Expr::BinOp {
                    lhs: Box::new(lower_expr(&s.target)),
                    op,
                    rhs: Box::new(lower_expr(&s.value)),
                },
                None => Expr::Top,
            };
            Some(spanned(Stmt::Assign(target, value), range))
        }
        ast::Stmt::If(s) => Some(spanned(lower_if(s), range)),
        ast::Stmt::For(s) => {
            let target = lower_expr_to_lvalue(&s.target);
            let iter = lower_expr(&s.iter);
            let body = lower_stmts(&s.body);
            Some(spanned(Stmt::For { target, iter, body }, range))
        }
        ast::Stmt::While(s) => {
            // Desugar `while cond: body` into:
            //   for _while in range(1_000_000_000):
            //       if not cond:
            //           pass
            //       else:
            //           body
            let test = lower_expr(&s.test);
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
            Some(spanned(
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
            ))
        }
        ast::Stmt::FunctionDef(s) => {
            let name = s.name.to_string();
            let params = lower_parameters(&s.parameters);
            let body = lower_stmts(&s.body);
            Some(spanned(Stmt::FuncDef { name, params, body }, range))
        }
        ast::Stmt::Return(s) => {
            let value = s.value.as_ref().map(|v| lower_expr(v));
            Some(spanned(Stmt::Return(value), range))
        }
        ast::Stmt::Expr(s) => {
            // Check for ellipsis literal → Pass
            if matches!(&*s.value, ast::Expr::EllipsisLiteral(_)) {
                return Some(spanned(Stmt::Pass, range));
            }
            let expr = lower_expr(&s.value);
            Some(spanned(Stmt::ExprStmt(expr), range))
        }
        ast::Stmt::Assert(s) => {
            let test = lower_expr(&s.test);
            let msg = s.msg.as_ref().map(|m| lower_expr(m));
            Some(spanned(Stmt::Assert { test, msg }, range))
        }
        ast::Stmt::Pass(_) => Some(spanned(Stmt::Pass, range)),
        ast::Stmt::Break(_) => Some(spanned(Stmt::Break, range)),
        ast::Stmt::Continue(_) => Some(spanned(Stmt::Continue, range)),
        ast::Stmt::Global(s) => {
            let names = s.names.iter().map(|n| n.to_string()).collect();
            Some(spanned(Stmt::Global(names), range))
        }
        ast::Stmt::Nonlocal(s) => {
            let names = s.names.iter().map(|n| n.to_string()).collect();
            Some(spanned(Stmt::Nonlocal(names), range))
        }
        other => {
            eprintln!("warning: unsupported statement `{other:?}`, skipping");
            None
        }
    }
}

/// Lower Ruff's `StmtIf` (which uses elif_else_clauses) into our nested If.
fn lower_if(s: &ast::StmtIf) -> Stmt {
    let test = lower_expr(&s.test);
    let body = lower_stmts(&s.body);

    let orelse = if s.elif_else_clauses.is_empty() {
        vec![]
    } else {
        lower_elif_chain(&s.elif_else_clauses)
    };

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
            let test = lower_expr(test_expr);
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

fn lower_expr(expr: &ast::Expr) -> Expr {
    match expr {
        ast::Expr::NumberLiteral(n) => match &n.value {
            ast::Number::Int(i) => {
                let val = i.as_i64().unwrap_or(0);
                Expr::Literal(Literal::Int(val))
            }
            ast::Number::Float(f) => Expr::Literal(Literal::Float(*f)),
            ast::Number::Complex { .. } => {
                eprintln!("warning: complex number literals not supported");
                Expr::Top
            }
        },
        ast::Expr::BooleanLiteral(b) => Expr::Literal(Literal::Bool(b.value)),
        ast::Expr::NoneLiteral(_) => Expr::Literal(Literal::None),
        ast::Expr::EllipsisLiteral(_) => Expr::Literal(Literal::None),
        ast::Expr::StringLiteral(s) => Expr::Literal(Literal::Str(s.value.to_str().to_owned())),
        ast::Expr::Name(n) => Expr::Name(n.id.to_string()),
        ast::Expr::BinOp(b) => match lower_operator(b.op) {
            Some(op) => Expr::BinOp {
                lhs: Box::new(lower_expr(&b.left)),
                op,
                rhs: Box::new(lower_expr(&b.right)),
            },
            None => Expr::Top,
        },
        ast::Expr::UnaryOp(u) => {
            let operand = lower_expr(&u.operand);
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
                    eprintln!("warning: `~x` (bitwise invert) not supported");
                    Expr::Top
                }
            }
        }
        ast::Expr::BoolOp(b) => {
            let op = match b.op {
                ast::BoolOp::And => BinOp::And,
                ast::BoolOp::Or => BinOp::Or,
            };
            // Ruff gives us a flat Vec; fold right-to-left into binary nodes.
            let mut values: Vec<Expr> = b.values.iter().map(lower_expr).collect();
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
            // `a < b < c` → `Compare(a, Lt, b) AND Compare(b, Lt, c)`
            let mut parts = Vec::new();
            let mut left = lower_expr(&c.left);

            for (op, comparator) in c.ops.iter().zip(c.comparators.iter()) {
                let right = lower_expr(comparator);
                let cmp_op = lower_cmpop(*op);
                parts.push(Expr::Compare {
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
            let func = lower_expr(&c.func);
            let mut args = Vec::new();
            for arg in c.arguments.args.iter() {
                args.push(CallArg::Positional(lower_expr(arg)));
            }
            for kw in c.arguments.keywords.iter() {
                if let Some(ref name) = kw.arg {
                    args.push(CallArg::Keyword {
                        name: name.to_string(),
                        value: lower_expr(&kw.value),
                    });
                }
            }
            Expr::Call {
                func: Box::new(func),
                args,
            }
        }
        ast::Expr::If(i) => Expr::CondExpr {
            test: Box::new(lower_expr(&i.test)),
            body: Box::new(lower_expr(&i.body)),
            orelse: Box::new(lower_expr(&i.orelse)),
        },
        ast::Expr::Attribute(a) => Expr::Attribute {
            value: Box::new(lower_expr(&a.value)),
            attr: a.attr.to_string(),
        },
        ast::Expr::Subscript(s) => Expr::Subscript {
            value: Box::new(lower_expr(&s.value)),
            index: Box::new(lower_expr(&s.slice)),
        },
        ast::Expr::List(l) => Expr::List(l.elts.iter().map(lower_expr).collect()),
        ast::Expr::Tuple(t) => Expr::Tuple(t.elts.iter().map(lower_expr).collect()),
        ast::Expr::ListComp(lc) => lower_listcomp(lc),
        ast::Expr::Named(n) => {
            // Walrus operator `x := expr` — treat as the value for now.
            lower_expr(&n.value)
        }
        other => {
            eprintln!("warning: unsupported expression `{other:?}`, widening to top");
            Expr::Top
        }
    }
}

fn lower_listcomp(lc: &ast::ExprListComp) -> Expr {
    // Nest multiple generators: [e for x in xs for y in ys]
    // becomes ListComp { ListComp { e, y, ys }, x, xs }
    // We build inside-out.
    let mut generators = lc.generators.iter().rev();
    let first = generators.next().unwrap();

    let mut result = Expr::ListComp {
        elt: Box::new(lower_expr(&lc.elt)),
        target: lower_expr_to_lvalue(&first.target),
        iter: Box::new(lower_expr(&first.iter)),
    };

    for generator in generators {
        result = Expr::ListComp {
            elt: Box::new(result),
            target: lower_expr_to_lvalue(&generator.target),
            iter: Box::new(lower_expr(&generator.iter)),
        };
    }

    result
}

fn lower_expr_to_lvalue(expr: &ast::Expr) -> LValue {
    match expr {
        ast::Expr::Name(n) => LValue::Name(n.id.to_string()),
        ast::Expr::Tuple(t) => LValue::Tuple(t.elts.iter().map(lower_expr_to_lvalue).collect()),
        ast::Expr::Subscript(s) => LValue::Subscript {
            value: Box::new(lower_expr(&s.value)),
            index: Box::new(lower_expr(&s.slice)),
        },
        other => {
            eprintln!("warning: unsupported lvalue `{other:?}`, substituting `_`");
            LValue::Name("_".to_string())
        }
    }
}

fn lower_parameters(params: &ast::Parameters) -> Params {
    let mut result = Vec::new();

    for p in &params.posonlyargs {
        result.push(Param {
            name: p.parameter.name.to_string(),
            default: p.default.as_ref().map(|d| lower_expr(d)),
            kind: ParamKind::PosOnly,
        });
    }
    for p in &params.args {
        result.push(Param {
            name: p.parameter.name.to_string(),
            default: p.default.as_ref().map(|d| lower_expr(d)),
            kind: ParamKind::Normal,
        });
    }
    for p in &params.kwonlyargs {
        result.push(Param {
            name: p.parameter.name.to_string(),
            default: p.default.as_ref().map(|d| lower_expr(d)),
            kind: ParamKind::KwOnly,
        });
    }

    Params { params: result }
}

fn lower_operator(op: ast::Operator) -> Option<BinOp> {
    match op {
        ast::Operator::Add => Some(BinOp::Add),
        ast::Operator::Sub => Some(BinOp::Sub),
        ast::Operator::Mult => Some(BinOp::Mul),
        ast::Operator::Div => Some(BinOp::Div),
        ast::Operator::FloorDiv => Some(BinOp::FloorDiv),
        ast::Operator::Mod => Some(BinOp::Mod),
        ast::Operator::Pow => Some(BinOp::Pow),
        ast::Operator::MatMult
        | ast::Operator::LShift
        | ast::Operator::RShift
        | ast::Operator::BitOr
        | ast::Operator::BitXor
        | ast::Operator::BitAnd => {
            eprintln!("warning: unsupported binary operator `{op}`");
            None
        }
    }
}

fn lower_cmpop(op: ast::CmpOp) -> CmpOp {
    match op {
        ast::CmpOp::Eq => CmpOp::Eq,
        ast::CmpOp::NotEq => CmpOp::NotEq,
        ast::CmpOp::Lt => CmpOp::Lt,
        ast::CmpOp::LtE => CmpOp::LtE,
        ast::CmpOp::Gt => CmpOp::Gt,
        ast::CmpOp::GtE => CmpOp::GtE,
        ast::CmpOp::Is => CmpOp::Is,
        ast::CmpOp::IsNot => CmpOp::IsNot,
        ast::CmpOp::In => CmpOp::In,
        ast::CmpOp::NotIn => CmpOp::NotIn,
    }
}
