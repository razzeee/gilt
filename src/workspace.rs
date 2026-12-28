use gilt::workspace_manifest::check_module;
use serde_json::json;
use std::{
    collections::BTreeSet,
    fs,
    io::{self, BufRead, Write},
    path::Path,
};

pub fn serve(path: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    let modules = gilt::workspace_manifest::parse(&fs::read(path)?)?;
    let root = path.parent().unwrap();
    let mut callers = vec![Vec::new(); modules.len()];
    let mut files = BTreeSet::new();
    for (i, m) in modules.iter().enumerate() {
        if !files.insert(root.join(&m.file).canonicalize()?) {
            return Err("duplicate module".into());
        }
        for &dep in &m.imports {
            callers[dep].push(i);
        }
    }
    let mut headers: Vec<Option<String>> = vec![None; modules.len()];
    let mut dirty: BTreeSet<_> = (0..modules.len()).collect();
    let mut errors = std::collections::BTreeMap::new();
    let mut input = io::stdin().lock().lines();
    loop {
        let mut checked = 0;
        while let Some(i) = dirty.pop_first() {
            let m = &modules[i];
            let result = if m.imports.iter().any(|&j| headers[j].is_none()) {
                Err("dependency failed".to_string())
            } else {
                fs::read_to_string(root.join(&m.file))
                    .map_err(|e| e.to_string())
                    .and_then(|src| {
                        check_module(
                            &src,
                            m.imports.iter().map(|&j| headers[j].as_deref().unwrap()),
                        )
                        .map(|(_, public)| public)
                    })
            };
            checked += 1;
            errors.remove(&i);
            if let Err(message) = &result {
                errors.insert(i, message.clone());
            }
            let new = result.ok();
            if new != headers[i] {
                dirty.extend(&callers[i]);
                headers[i] = new;
            }
        }
        println!(
            "{}",
            json!({"checked":checked,"errors":errors,"typechecked":errors.is_empty(),"proved":false})
        );
        io::stdout().flush()?;
        let Some(line) = input.next() else {
            return Ok(errors.is_empty());
        };
        dirty = serde_json::from_str(&line?)?;
        if dirty.last().is_some_and(|&i| i >= modules.len()) {
            return Err("unknown module index".into());
        }
    }
}
