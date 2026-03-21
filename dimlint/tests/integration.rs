use std::fs;
use std::path::Path;

use dimlint::interp::{interpret, parse_assertions};
use dimlint::lower::lower_module;

fn run_test_file(path: &str) -> Vec<String> {
    let source = fs::read_to_string(path).unwrap_or_else(|e| panic!("cannot read {path}: {e}"));

    let parsed = ruff_python_parser::parse_module(&source)
        .unwrap_or_else(|e| panic!("parse error in {path}: {e}"));

    let ir = lower_module(parsed.syntax());
    let assertions = parse_assertions(&source);

    if assertions.is_empty() {
        return vec![format!("{path}: no assertions found")];
    }

    let (_env, failures) = interpret(&ir, &source, &assertions);
    failures
}

fn test_file(name: &str) {
    let path = format!("tests/py/{name}");
    assert!(
        Path::new(&path).exists(),
        "test file does not exist: {path}"
    );
    let failures = run_test_file(&path);
    if !failures.is_empty() {
        let msg = failures.join("\n  ");
        panic!("{path}: {} assertion(s) failed:\n  {msg}", failures.len());
    }
}

#[test]
fn test_integer_inference() {
    test_file("integer_inference.py");
}

#[test]
fn test_functions_simple() {
    test_file("functions_simple.py");
}

#[test]
fn test_functions_loops() {
    test_file("functions_loops.py");
}

#[test]
fn test_functions_recursion() {
    test_file("functions_recursion.py");
}

#[test]
fn test_functions_globals() {
    test_file("functions_globals.py");
}

#[test]
fn test_functions_nested() {
    test_file("functions_nested.py");
}

#[test]
fn test_conditionals() {
    test_file("conditionals.py");
}

#[test]
fn test_containers() {
    test_file("containers.py");
}

#[test]
fn test_functions_higher_order() {
    test_file("functions_higher_order.py");
}

/// Run all test files and report which ones pass/fail.
#[test]
fn summary() {
    let files = [
        "integer_inference.py",
        "functions_simple.py",
        "functions_loops.py",
        "functions_recursion.py",
        "functions_globals.py",
        "functions_nested.py",
        "conditionals.py",
        "containers.py",
        "functions_higher_order.py",
    ];

    let mut passed = 0;
    let mut failed = 0;

    for file in &files {
        let path = format!("tests/py/{file}");
        let failures = run_test_file(&path);
        if failures.is_empty() {
            eprintln!("  PASS: {file}");
            passed += 1;
        } else {
            eprintln!("  FAIL: {file} ({} failures)", failures.len());
            for f in &failures {
                eprintln!("    {f}");
            }
            failed += 1;
        }
    }

    eprintln!("\n  {passed} passed, {failed} failed out of {} files", files.len());
    // Don't assert — this is informational
}
