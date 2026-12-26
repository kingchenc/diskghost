//! `diskghost ignore`: the user's own list of what searches for duplicates and
//! clean-up plans leave out.

use std::path::Path;
use std::process::ExitCode;

use clap::{Args, Subcommand};
use diskghost_core::{data_dir, IgnoreList, Ignored, IgnoredKind, LeftOut, Shown};
use serde::Serialize;

use crate::cleanup::{data, print_json};

#[derive(Args)]
pub struct IgnoreArgs {
    #[command(subcommand)]
    what: Option<IgnoreCommand>,
}

#[derive(Subcommand)]
enum IgnoreCommand {
    /// Show the list (also without `list`).
    List,
    /// Put files, folders or patterns on the list.
    ///
    /// With a separator in it (`D:\Photos`, `./notes.txt`) it is that one file, or
    /// that folder with everything below it; with wildcards too (`D:\Photos\*.raw`)
    /// a pattern for whole paths. Without one (`node_modules`, `*.iso`) it is a
    /// pattern for names, wherever they are. The rules are those of --exclude. Put
    /// a pattern in quotes, or the shell may fill it in.
    Add {
        #[arg(required = true, value_name = "FILE|FOLDER|PATTERN")]
        what: Vec<String>,
    },
    /// Take entries off the list again, named as they were put on it or as the list
    /// shows them.
    Remove {
        #[arg(required = true, value_name = "FILE|FOLDER|PATTERN")]
        what: Vec<String>,
    },
}

/// The list for a command that goes by it: an empty one with `--no-ignore`.
/// Nothing, and that is said, where it cannot be read.
pub fn list(no_ignore: bool) -> Option<IgnoreList> {
    let data = data_dir().filter(|_| !no_ignore);
    let list = data.map_or_else(|| Ok(IgnoreList::default()), |d| IgnoreList::load(&d));
    list.inspect_err(|e| {
        eprintln!("error: {e}");
        eprintln!("  mend or delete that file, or pass --no-ignore to go without it once");
    })
    .ok()
}

/// Say what the list left out, where that is anything.
pub fn print_left_out(all: Option<&LeftOut>) {
    if let Some(l) = all {
        println!(
            "  left out by your ignore list: {} folder(s), {} file(s), like {} (--no-ignore takes them in)",
            l.folders,
            l.files,
            l.like.display()
        );
    }
}

/// `ignore --json`: the list, and what was done to it.
#[derive(Serialize)]
struct Listed<'a> {
    file: Shown<'a>,
    entries: &'a [Ignored],
    #[serde(skip_serializing_if = "Option::is_none")]
    added: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    removed: Option<usize>,
}

fn words(e: &Ignored) -> String {
    match e.kind {
        IgnoredKind::Pattern => format!("{}  (pattern)", e.what),
        IgnoredKind::Path if e.is_there() => e.what.clone(),
        IgnoredKind::Path => format!("{}  (nothing is there now)", e.what),
    }
}

pub fn run(args: IgnoreArgs, json: bool) -> ExitCode {
    let done = data()
        .map_err(|e| e.to_string())
        .and_then(|data| change(&data, args, json).map_err(|e| e.to_string()));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn change(data: &Path, args: IgnoreArgs, json: bool) -> std::io::Result<()> {
    let (mut added, mut removed) = (None, None);
    let mut said = Vec::new();
    match args.what {
        None | Some(IgnoreCommand::List) => {}
        // All of them or, where one is wrong, none.
        Some(IgnoreCommand::Add { what }) => {
            let new = what.iter().map(|w| Ignored::of(w));
            let new = new.collect::<std::io::Result<Vec<_>>>()?;
            added = Some(IgnoreList::change(data, |list| {
                let mut n = 0;
                for e in new {
                    let text = words(&e);
                    if list.add(e) {
                        n += 1;
                        said.push(format!("Ignored from now on: {text}"));
                    } else {
                        said.push(format!("On the list already: {text}"));
                    }
                }
                Ok(n)
            })?);
        }
        Some(IgnoreCommand::Remove { what }) => {
            removed = Some(IgnoreList::change(data, |list| {
                for w in &what {
                    let Some(e) = list.remove(w) else {
                        let text = format!("not on the ignore list: {w}");
                        return Err(std::io::Error::other(text));
                    };
                    said.push(format!("Not ignored any more: {}", words(&e)));
                }
                Ok(what.len())
            })?);
        }
    }
    let list = IgnoreList::load(data)?;
    if json {
        print_json(&Listed {
            file: Shown(&IgnoreList::file(data)),
            entries: list.entries(),
            added,
            removed,
        });
    } else if said.is_empty() {
        print_list(&list);
    } else {
        said.iter().for_each(|line| println!("{line}"));
    }
    Ok(())
}

fn print_list(list: &IgnoreList) {
    if list.is_empty() {
        println!(
            "Nothing is ignored. `diskghost ignore add` puts files, folders or patterns here."
        );
        return;
    }
    println!("Left out by `dupes` and `plan`, and left alone by `apply`:");
    for e in list.entries() {
        println!("  {}", words(e));
    }
}
