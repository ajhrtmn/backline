//! Builds every explainer in `content/explainers` into the crate, so adding
//! one is adding a Markdown file: no Rust to touch, nothing to install next
//! to the app, and the web page has them too.

use std::{env, fmt::Write, fs, path::Path};

fn main() {
    let here = env::var("CARGO_MANIFEST_DIR").expect("cargo sets it");
    let dir = Path::new(&here).join("../../content/explainers");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = fs::read_dir(&dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .filter_map(|f| Some(f.ok()?.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "md"))
        .filter(|p| p.file_stem().is_some_and(|s| s != "README"))
        .collect();
    files.sort();
    let mut out = String::from("pub(crate) static FILES: &[(&str, &str)] = &[\n");
    for f in &files {
        println!("cargo:rerun-if-changed={}", f.display());
        let key = f.file_stem().unwrap_or_default().to_string_lossy();
        let path = f.canonicalize().unwrap_or_else(|_| f.clone());
        let _ = writeln!(out, "    ({key:?}, include_str!({path:?})),");
    }
    out.push_str("];\n");
    let to = Path::new(&env::var("OUT_DIR").expect("cargo sets it")).join("files.rs");
    fs::write(to, out).expect("OUT_DIR is writable");
}
