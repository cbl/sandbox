//! Packs the Features into the binary: every folder in `features/` that holds
//! a `devcontainer-feature.json` and an `install.sh`, with every file beside
//! them. Adding a Feature is adding its folder; no list elsewhere names it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::{env, fs};

fn main() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("features");
    // A directory is watched whole: a new folder or an edited file rebuilds.
    println!("cargo::rerun-if-changed={}", root.display());

    let mut table = String::from("pub(crate) const BUILT_IN: &[(&str, &[(&str, &str)])] = &[\n");
    for folder in sorted(&root, |path| {
        path.join("devcontainer-feature.json").is_file() && path.join("install.sh").is_file()
    }) {
        let _ = write!(table, "    ({:?}, &[", name_of(&folder));
        for file in sorted(&folder, Path::is_file) {
            let _ = write!(
                table,
                "({:?}, include_str!({:?})), ",
                name_of(&file),
                file.display().to_string()
            );
        }
        table.push_str("]),\n");
    }
    table.push_str("];\n");

    let out = Path::new(&env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("features.rs");
    fs::write(out, table).expect("OUT_DIR is writable");
}

fn sorted(folder: &Path, keep: impl Fn(&Path) -> bool) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder)
        .expect("features/ and its folders are readable")
        .map(|entry| entry.expect("a folder entry is readable").path())
        .filter(|path| keep(path))
        .collect();
    paths.sort();
    paths
}

fn name_of(path: &Path) -> String {
    path.file_name()
        .and_then(|name| name.to_str())
        .expect("a Feature's file and folder names are UTF-8")
        .to_owned()
}
