//! `check`: everything a change to the Rust app has to pass.

use crate::{layering, workspace};

/// Every crate of the workspace: all of them are held to the same formatting
/// and lints.
const CRATES: [&str; 5] = [
    "comicrd_app",
    "comicrd_core",
    "comicrd_reader",
    "comicrd_ui",
    "xtask",
];

const STEPS: [&str; 4] = ["layering", "fmt", "clippy", "test"];

pub fn run(args: &[String]) -> Result<(), String> {
    let only = match args {
        [] => None,
        [flag, step] if flag == "--only" && STEPS.contains(&step.as_str()) => Some(step.as_str()),
        _ => return Err(format!("check takes `--only {}`", STEPS.join("|"))),
    };
    for step in STEPS {
        if only.is_some_and(|only| only != step) {
            continue;
        }
        println!("== {step}");
        match step {
            "layering" => layering()?,
            "fmt" => cargo_for_crates(&["fmt", "--check"], &[])?,
            "clippy" => cargo_for_crates(
                &["clippy"],
                &["--all-targets", "--all-features", "--", "-D", "warnings"],
            )?,
            _ => {
                // Everything runs even when something fails: a system that is
                // only reached through CI should show all of it in one run.
                // First the default members, core and reader.
                let first = workspace::cargo(&["test", "--no-fail-fast"]);
                let rest: Vec<&str> = CRATES
                    .iter()
                    .copied()
                    .filter(|name| !["comicrd_core", "comicrd_reader"].contains(name))
                    .collect();
                let mut args = vec!["test"];
                for name in &rest {
                    args.extend(["-p", name]);
                }
                args.extend(["--all-features", "--no-fail-fast"]);
                workspace::cargo(&args).and(first)?;
            }
        }
    }
    Ok(())
}

fn layering() -> Result<(), String> {
    let found = layering::check_workspace(workspace::root())?;
    for violation in &found {
        eprintln!("{}:{}: {}", violation.file, violation.line, violation.rule);
    }
    if found.is_empty() {
        Ok(())
    } else {
        Err(format!("{} layering violation(s)", found.len()))
    }
}

fn cargo_for_crates(before: &[&str], after: &[&str]) -> Result<(), String> {
    let mut args = before.to_vec();
    for name in CRATES {
        args.extend(["-p", name]);
    }
    args.extend(after);
    workspace::cargo(&args)
}
