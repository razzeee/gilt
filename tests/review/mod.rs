use std::{fs, path::Path};

pub fn write(dir: &Path, declarations: &str) {
    let program = gilt::syntax::parse(declarations).unwrap();
    fs::write(
        dir.join("reviewed.json"),
        serde_json::to_vec(&gilt::baseline::snapshot(&program)).unwrap(),
    )
    .unwrap();
}
