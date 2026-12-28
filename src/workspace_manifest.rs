use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Module {
    pub file: String,
    #[serde(default)]
    pub imports: Vec<usize>,
}

pub fn parse(bytes: &[u8]) -> Result<Vec<Module>, Box<dyn std::error::Error>> {
    let modules: Vec<Module> = serde_json::from_slice(bytes)?;
    for (i, module) in modules.iter().enumerate() {
        if module.imports.iter().any(|&dep| dep >= i) {
            return Err("imports must refer to earlier modules".into());
        }
    }
    Ok(modules)
}
