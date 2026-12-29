//! Embeds every .ttf/.otf under `fonts/` in the program, so adding a typeface
//! only means dropping its file there and rebuilding. The license is every .txt
//! file in the same folder.
use std::{env, fs, path::Path};

fn find(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            find(&path, out);
        } else if path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "ttf" | "otf"))
        {
            out.push(path);
        }
    }
}

fn main() {
    println!("cargo:rerun-if-changed=fonts");
    let root = env::var("CARGO_MANIFEST_DIR").unwrap();
    let mut files = Vec::new();
    find(&Path::new(&root).join("fonts"), &mut files);
    files.sort();
    assert!(!files.is_empty(), "put at least one .ttf or .otf file in fonts/");

    let mut code = String::from("pub static FONT_FILES: &[(&str, &[u8], &str)] = &[\n");
    for file in &files {
        let name = file.file_stem().unwrap().to_string_lossy();
        let mut texts: Vec<_> = fs::read_dir(file.parent().unwrap())
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|e| e == "txt"))
            .collect();
        texts.sort();
        let license: Vec<String> =
            texts.iter().map(|path| String::from_utf8_lossy(&fs::read(path).unwrap()).into()).collect();
        let license = license.join("\n\n").replace('\r', "");
        code += &format!("    ({name:?}, include_bytes!({:?}), {license:?}),\n", file.to_string_lossy());
    }
    code += "];\n";
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("fonts.rs"), code).unwrap();
}
