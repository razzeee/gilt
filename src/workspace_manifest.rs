use crate::syntax;
use serde::Deserialize;

pub fn check_module<'a>(
    source: &str,
    imports: impl Iterator<Item = &'a str>,
) -> Result<(syntax::Program, String), String> {
    let mut program = syntax::parse(source).map_err(|d| d.message)?;
    program
        .require_builtin_types("workspace signatures")
        .map_err(|d| d.message)?;
    let public = signatures(&program);
    validate(&mut program, imports).map_err(|d| d.message)?;
    Ok((program, public))
}

pub(crate) fn signatures(program: &syntax::Program) -> String {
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
            syntax::Type::F32 | syntax::Type::F64 => "0.0",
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
    public
}

pub(crate) fn validate<'a>(
    program: &mut syntax::Program,
    imports: impl Iterator<Item = &'a str>,
) -> Result<(), crate::Diagnostic> {
    let local = program.functions.len();
    for header in imports {
        let p = syntax::parse(header)?;
        p.require_builtin_types("workspace imports")?;
        program.functions.extend(p.functions);
    }
    let result = crate::engine::validate(program);
    program.functions.truncate(local);
    result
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
        crate::validate_source_path(module.file.as_ref())?;
        if module.imports.iter().any(|&dep| dep >= i) {
            return Err("imports must refer to earlier modules".into());
        }
    }
    Ok(modules)
}
