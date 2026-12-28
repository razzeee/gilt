use crate::syntax;
use serde::Deserialize;

pub fn check_module<'a>(
    source: &str,
    imports: impl Iterator<Item = &'a str>,
) -> Result<(syntax::Program, String), String> {
    let mut program = syntax::parse(source).map_err(|d| d.message)?;
    let mut public = String::new();
    for f in &program.functions {
        let args = f
            .params
            .iter()
            .enumerate()
            .map(|(i, (_, ty))| format!("a{i}:{ty}"))
            .collect::<Vec<_>>()
            .join(",");
        let value = match f.returns {
            syntax::Type::Bool => "false",
            syntax::Type::Option(_) => "None",
            syntax::Type::Result(syntax::Scalar::Bool, _) => "Ok(false)",
            syntax::Type::Result(..) => "Ok(0)",
            _ => "0",
        };
        public.push_str(&format!(
            "fn {}({args})->{} {{ {value} }}\n",
            f.name, f.returns
        ));
    }
    let local = program.functions.len();
    for header in imports {
        let p = syntax::parse(header).map_err(|d| d.message)?;
        program.functions.extend(p.functions);
    }
    crate::engine::validate(&mut program).map_err(|d| d.message)?;
    program.functions.truncate(local);
    Ok((program, public))
}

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
