use gilt::{ir::ByteFunction, profile, runtime, syntax::Program};
use std::{fs, path::Path};

pub(in crate::build) fn emit(
    program: &Program,
    path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let [function] = program.functions.as_slice() else {
        return Err("macos-x86_64 requires one byte function".into());
    };
    if !function.requires.is_empty() || ByteFunction::lower(function).is_none() {
        return Err(
            "macos-x86_64 requires a unary u8 function with only arithmetic and no preconditions"
                .into(),
        );
    }
    let code = runtime::darwin_x86_64(function).map_err(|e| format!("macos-x86_64: {e}"))?;
    let bytes = super::image(&code, 0x01000007, 3);
    profile::count("native.binary_bytes", bytes.len());
    fs::write(path, bytes)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o755))?;
    }
    Ok(())
}
