//! The rules of the structure of the code, as tests.
//!
//! The code is in layers (see main.rs). A file uses its own layer and the layers below it: the
//! model does not know the JSON answers, and a view does not know HTTP. The files of the serving
//! code are short: a long file is a sign that it does more than one job.

use std::path::{Path, PathBuf};

/// The layers from the top to the bottom. The folders of one line can use each other.
const LAYERS: [&[&str]; 5] = [&["commands", "controllers"], &["app"], &["views"], &["models", "services"], &["support"]];
/// The folders of the serving code, and the largest number of lines of a file there. The tests
/// in a file count.
const SHORT_FOLDERS: [&str; 4] = ["models", "views", "controllers", "app"];
const MAX_LINES: usize = 300;

/// Each Rust file of a folder and of the folders in it
fn rust_files(folder: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for entry in std::fs::read_dir(folder).unwrap().map(|e| e.unwrap().path()) {
        if entry.is_dir() {
            out.extend(rust_files(&entry));
        } else if entry.extension().is_some_and(|e| e == "rs") {
            out.push(entry);
        }
    }
    out.sort();
    out
}

fn source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
}

/// The path of a file from the source folder, with "/" between its parts
fn name_of(file: &Path) -> String {
    file.strip_prefix(source()).unwrap().to_string_lossy().replace('\\', "/")
}

#[test]
fn a_file_uses_only_its_own_layer_and_the_layers_below_it() {
    let level = |name: &str| LAYERS.iter().position(|folders| folders.contains(&name));
    let mut wrong = Vec::new();
    for (own, folders) in LAYERS.iter().enumerate() {
        for file in folders.iter().flat_map(|folder| rust_files(&source().join(folder))) {
            let text = std::fs::read_to_string(&file).unwrap();
            for (n, line) in text.lines().enumerate().filter(|(_, line)| !line.trim_start().starts_with("//")) {
                // The name after each `crate::` of the line
                for part in line.split("crate::").skip(1) {
                    let used: String = part.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                    if level(&used).is_some_and(|l| l < own) {
                        wrong.push(format!("{}:{}: uses `{used}`, a layer above it", name_of(&file), n + 1));
                    }
                }
            }
        }
    }
    assert!(wrong.is_empty(), "the layers from the top: {LAYERS:?}\n{}", wrong.join("\n"));
}

#[test]
fn the_files_of_the_serving_code_are_short() {
    let mut long = Vec::new();
    for file in SHORT_FOLDERS.iter().flat_map(|folder| rust_files(&source().join(folder))) {
        let lines = std::fs::read_to_string(&file).unwrap().lines().count();
        if lines > MAX_LINES {
            long.push(format!("{}: {lines} lines", name_of(&file)));
        }
    }
    assert!(long.is_empty(), "these files have more than {MAX_LINES} lines: divide them by their jobs\n{}", long.join("\n"));
}
