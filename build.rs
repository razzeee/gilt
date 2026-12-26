fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(feature = "editor")]
    {
        let src = "vendor/tree-sitter-gilt";
        println!("cargo:rerun-if-changed={src}");
        cc::Build::new()
            .include(src)
            .file(format!("{src}/parser.c"))
            .compile("gilt_parser");
    }
}
