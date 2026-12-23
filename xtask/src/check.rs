//! `check`: everything a change to the Rust app has to pass.

use crate::{layering, workspace};

/// The crates held to formatting and lints. `comicrd_core` keeps its
/// long-standing style until it is tidied up and is covered by its tests.
const CRATES: [&str; 4] = ["comicrd_app", "comicrd_reader", "comicrd_ui", "xtask"];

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
            // `--no-deps`: the app depends on comicrd_core, which is not held
            // to these lints.
            "clippy" => cargo_for_crates(
                &["clippy", "--no-deps"],
                &["--all-targets", "--all-features", "--", "-D", "warnings"],
            )?,
            _ => {
                // The default members: core and reader.
                workspace::cargo(&["test"])?;
                let rest: Vec<&str> = CRATES
                    .iter()
                    .copied()
                    .filter(|name| *name != "comicrd_reader")
                    .collect();
                let mut args = vec!["test"];
                for name in &rest {
                    args.extend(["-p", name]);
                }
                args.push("--all-features");
                workspace::cargo(&args)?;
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
