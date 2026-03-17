use std::env;
use std::fs;
use std::path::Path;
use std::process::ExitCode;

use dimlint::interp::{interpret, parse_assertions};
use dimlint::lower::lower_module;

fn main() -> ExitCode {
    let mut args = env::args();
    let program = args.next().unwrap_or_else(|| "dimlint".to_string());
    let program_name = Path::new(&program)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("dimlint");

    let Some(filename) = args.next() else {
        eprintln!("Usage: {program_name} <python-file>");
        return ExitCode::FAILURE;
    };

    if args.next().is_some() {
        eprintln!("Usage: {program_name} <python-file>");
        return ExitCode::FAILURE;
    }

    let source = match fs::read_to_string(&filename) {
        Ok(source) => source,
        Err(err) => {
            eprintln!("Failed to read '{filename}': {err}");
            return ExitCode::FAILURE;
        }
    };

    let parsed = match ruff_python_parser::parse_module(&source) {
        Ok(parsed) => parsed,
        Err(err) => {
            eprintln!("Failed to parse '{filename}': {err}");
            return ExitCode::FAILURE;
        }
    };

    let ir = lower_module(parsed.syntax());
    let assertions = parse_assertions(&source);

    if assertions.is_empty() {
        eprintln!("{filename}: no assertions found (use #! comments)");
        return ExitCode::SUCCESS;
    }

    let (_env, failures) = interpret(&ir, &source, &assertions);

    if failures.is_empty() {
        eprintln!("{filename}: all checks passed");
        ExitCode::SUCCESS
    } else {
        for f in &failures {
            eprintln!("  FAIL: {f}");
        }
        eprintln!(
            "\n{filename}: {} check(s) failed",
            failures.len()
        );
        ExitCode::FAILURE
    }
}
