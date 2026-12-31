use crate::Diagnostic;
use num_bigint::BigInt;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{self, Display};
mod generics;
mod records;
mod strings;
pub use records::{Field, Record, RecordExpr};
pub(crate) use strings::decode as decode_string;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Bool,
}

impl From<Scalar> for Type {
    fn from(s: Scalar) -> Self {
        match s {
            Scalar::I8 => Self::I8,
            Scalar::I16 => Self::I16,
            Scalar::I32 => Self::I32,
            Scalar::I64 => Self::I64,
            Scalar::U8 => Self::U8,
            Scalar::U16 => Self::U16,
            Scalar::U32 => Self::U32,
            Scalar::U64 => Self::U64,
            Scalar::Bool => Self::Bool,
        }
    }
}

mod enums;
pub use enums::{EnumDecl, Variant};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Case {
    None,
    Some,
    Ok,
    Err,
    Variant(std::sync::Arc<Variant>),
}

impl Case {
    pub fn tag(&self) -> usize {
        match self {
            Self::Variant(v) => v.tag,
            _ => usize::from(matches!(self, Self::Some | Self::Err)),
        }
    }
    pub fn named(name: &str) -> Option<Self> {
        Some(match name {
            "None" => Self::None,
            "Some" => Self::Some,
            "Ok" => Self::Ok,
            "Err" => Self::Err,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    I8,
    I16,
    I32,
    I64,
    U8,
    U16,
    U32,
    U64,
    Bool,
    String,
    F32,
    F64,
    Decimal,
    Option(Scalar),
    Result(Scalar, Scalar),
    Record(usize),
    Enum(usize),
    /// Internal type for specification integers and unresolved numeric literals.
    Int,
}

impl Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::I8 => "i8",
            Self::I16 => "i16",
            Self::I32 => "i32",
            Self::I64 => "i64",
            Self::U8 => "u8",
            Self::U16 => "u16",
            Self::U32 => "u32",
            Self::U64 => "u64",
            Self::Bool => "bool",
            Self::String => "string",
            Self::F32 => "f32",
            Self::F64 => "f64",
            Self::Decimal => "decimal",
            Self::Record(id) => return write!(f, "record#{id}"),
            Self::Enum(id) => return write!(f, "enum#{id}"),
            Self::Option(t) => return write!(f, "Option<{}>", Type::from(*t)),
            Self::Result(t, e) => {
                return write!(f, "Result<{}, {}>", Type::from(*t), Type::from(*e));
            }
            Self::Int => "int",
        })
    }
}

impl Type {
    pub(crate) const ADDITIONAL_WIDTHS: &[Self] = &[
        Self::U16,
        Self::U32,
        Self::I8,
        Self::I16,
        Self::I32,
        Self::I64,
    ];

    pub fn is_float(self) -> bool {
        matches!(self, Self::F32 | Self::F64)
    }

    pub(crate) fn name_with(
        self,
        records: &[Record],
        enums: &[EnumDecl],
        shadowed: impl Fn(&str) -> bool + Copy,
    ) -> String {
        let name = |t: Scalar| Self::from(t).name_with(records, enums, shadowed);
        match self {
            Self::Record(id) => records[id].name.clone(),
            Self::F32 if shadowed("f32") => "float32".into(),
            Self::F64 if shadowed("f64") => "float64".into(),
            Self::I8 if shadowed("i8") => "int8".into(),
            Self::I16 if shadowed("i16") => "int16".into(),
            Self::I32 if shadowed("i32") => "int32".into(),
            Self::I64 if shadowed("i64") => "int64".into(),
            Self::U16 if shadowed("u16") => "uint16".into(),
            Self::U32 if shadowed("u32") => "uint32".into(),
            Self::Option(t) => format!("Option<{}>", name(t)),
            Self::Result(t, e) => format!("Result<{}, {}>", name(t), name(e)),
            _ => self.display_name(enums),
        }
    }

    pub(crate) fn scalar(self) -> Option<Scalar> {
        match self {
            Self::I8 => Some(Scalar::I8),
            Self::I16 => Some(Scalar::I16),
            Self::I32 => Some(Scalar::I32),
            Self::I64 => Some(Scalar::I64),
            Self::U8 => Some(Scalar::U8),
            Self::U16 => Some(Scalar::U16),
            Self::U32 => Some(Scalar::U32),
            Self::U64 => Some(Scalar::U64),
            Self::Bool => Some(Scalar::Bool),
            _ => None,
        }
    }

    pub fn cases(self) -> Option<[(Case, Option<Type>); 2]> {
        Some(match self {
            Self::Option(t) => [(Case::None, None), (Case::Some, Some(t.into()))],
            Self::Result(t, e) => [(Case::Ok, Some(t.into())), (Case::Err, Some(e.into()))],
            _ => return None,
        })
    }

    pub fn is_unsigned(self) -> bool {
        matches!(self, Self::U8 | Self::U16 | Self::U32 | Self::U64)
    }

    pub fn is_signed(self) -> bool {
        matches!(self, Self::I8 | Self::I16 | Self::I32 | Self::I64)
    }

    pub(crate) fn is_integer(self) -> bool {
        self.is_signed() || self.is_unsigned()
    }

    pub fn minimum(self) -> BigInt {
        match self {
            Self::I8 => i8::MIN.into(),
            Self::I16 => i16::MIN.into(),
            Self::I32 => i32::MIN.into(),
            Self::I64 => i64::MIN.into(),
            _ => 0.into(),
        }
    }

    pub fn maximum(self) -> Option<BigInt> {
        match self {
            Self::I8 => Some(i8::MAX.into()),
            Self::I16 => Some(i16::MAX.into()),
            Self::I32 => Some(i32::MAX.into()),
            Self::I64 => Some(i64::MAX.into()),
            Self::U8 => Some(255.into()),
            Self::U16 => Some(u16::MAX.into()),
            Self::U32 => Some(u32::MAX.into()),
            Self::U64 => Some(u64::MAX.into()),
            _ => None,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Expr {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
    pub ty: Option<Type>,
}

#[derive(Clone, Debug)]
pub enum Kind {
    Number(BigInt),
    Decimal(String, u64),
    Bool(bool),
    String(String),
    Slice(Box<Expr>, Box<Expr>, Box<Expr>),
    Name(String),
    Not(Box<Expr>),
    Neg(Box<Expr>),
    Convert(Type, String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    If(Box<Expr>, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
    Construct(Case, Option<Box<Expr>>),
    Record(RecordExpr),
    Field(Box<Expr>, Field<()>),
    Match(Box<Expr>, Box<[Arm]>),
}

#[derive(Clone, Debug)]
pub struct Arm {
    pub name: String,
    pub payload: Option<Type>,
    pub start: usize,
    pub binding: Option<String>,
    pub body: Expr,
}

#[derive(Clone, Debug)]
pub struct Function {
    pub name: String,
    pub name_start: usize,
    pub header_end: usize,
    pub span: std::ops::Range<usize>,
    pub params: Vec<(String, Type)>,
    pub returns: Type,
    pub requires: Vec<Expr>,
    pub ensures: Vec<Expr>,
    pub decreases_start: usize,
    pub decreases: Option<String>,
    pub body: Expr,
}

impl Function {
    pub fn derived_body(&self) -> bool {
        self.header_end == self.span.end
    }
}

#[derive(Clone, Debug)]
pub struct Test {
    pub name: String,
    pub body: Expr,
}

#[derive(Clone, Debug, Default)]
pub struct Program {
    pub first_f32: Option<std::ops::Range<usize>>,
    pub first_f64: Option<std::ops::Range<usize>>,
    pub first_string: Option<std::ops::Range<usize>>,
    pub integer_sites: Vec<(Type, std::ops::Range<usize>)>,
    pub first_conversion: Option<std::ops::Range<usize>>,
    pub generic_functions: Vec<std::ops::Range<usize>>,
    pub type_arguments: std::collections::BTreeMap<String, Vec<Type>>,
    pub records: Vec<Record>,
    pub enums: Vec<EnumDecl>,
    pub functions: Vec<Function>,
    pub tests: Vec<Test>,
}

impl Program {
    pub fn uses_floats(&self) -> bool {
        self.first_f32.is_some() || self.first_f64.is_some()
    }

    pub fn reject_f64(&self, operation: &str) -> Result<(), Diagnostic> {
        if let Some(span) = &self.first_f64 {
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support `f64`"),
                span.start,
                span.end,
            ));
        }
        Ok(())
    }

    pub fn reject_floats(&self, operation: &str) -> Result<(), Diagnostic> {
        self.reject_f64(operation)?;
        self.reject_f32(operation)
    }

    pub fn reject_f32(&self, operation: &str) -> Result<(), Diagnostic> {
        if let Some(span) = &self.first_f32 {
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support `f32`"),
                span.start,
                span.end,
            ));
        }
        Ok(())
    }

    pub fn reject_strings(&self, operation: &str) -> Result<(), Diagnostic> {
        if let Some(span) = &self.first_string {
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support `string`"),
                span.start,
                span.end,
            ));
        }
        Ok(())
    }

    pub fn reject_uncompiled_integers(&self, operation: &str) -> Result<(), Diagnostic> {
        self.check_integer_support(operation, &[], false)
    }

    pub(crate) fn check_integer_support(
        &self,
        operation: &str,
        supported: &[Type],
        conversions: bool,
    ) -> Result<(), Diagnostic> {
        self.reject_strings(operation)?;
        self.check_integer_sites(operation, supported, conversions)
    }

    pub(crate) fn check_integer_sites(
        &self,
        operation: &str,
        supported: &[Type],
        conversions: bool,
    ) -> Result<(), Diagnostic> {
        self.reject_floats(operation)?;
        self.check_integer_widths(operation, supported, conversions)
    }

    pub(crate) fn check_integer_widths(
        &self,
        operation: &str,
        supported: &[Type],
        conversions: bool,
    ) -> Result<(), Diagnostic> {
        if let Some((ty, span)) = self
            .integer_sites
            .iter()
            .find(|(ty, _)| !supported.contains(ty))
        {
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support `{ty}`"),
                span.start,
                span.end,
            ));
        }
        if !conversions && let Some(span) = &self.first_conversion {
            return Err(Diagnostic::new(
                "unsupported",
                format!("{operation} does not support integer conversions"),
                span.start,
                span.end,
            ));
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Token<'a> {
    pub(crate) text: &'a str,
    pub(crate) start: usize,
}

impl Token<'_> {
    fn end(&self) -> usize {
        self.start + self.text.len()
    }
}

pub fn parse(source: &str) -> Result<Program, Diagnostic> {
    parse_mode(source, false, None)
}

pub(crate) type ScalarSites = BTreeMap<usize, (Type, usize)>;

pub(crate) fn parse_with_scalars(source: &str) -> Result<(Program, ScalarSites), Diagnostic> {
    let mut scalars = ScalarSites::new();
    let mut parser = parser(source, false)?;
    parser.scalars = Some(&mut scalars);
    Ok((parser.program(None)?, scalars))
}

#[test]
fn generated_scanner_matches_tokens_comments_and_diagnostics() {
    let compare = |source: &str| {
        for (web, runtime) in [(false, false), (true, false), (false, true), (true, true)] {
            let mut actual = Vec::new();
            let mut expected = Vec::new();
            let diagnostic = |d: Diagnostic| (d.code, d.message, d.start, d.end);
            let tokens = scan(source, web, runtime, |r| actual.push(r)).map_err(diagnostic);
            let reference =
                reference_scan(source, web, runtime, |r| expected.push(r)).map_err(diagnostic);
            assert_eq!(tokens, reference, "{web} {runtime} {source:?}");
            assert_eq!(actual, expected);
        }
    };
    for a in 0..128u8 {
        for b in 0..128u8 {
            compare(std::str::from_utf8(&[a, b]).unwrap());
        }
    }
    for source in [
        "1n===2n!==3n ? 5n : 6n",
        "/// λ\r\nx//☃\n\"//\"\r\n",
        "a🦀",
        "a\n\"λ",
        r#""λ\"//😀" // text"#,
        "\n\n\"bad\nnext",
        "\"\t\"",
        "123nn",
        "a &&& b",
        "===>",
        include_str!("../bootstrap/compiler.gilt"),
        include_str!("../bootstrap/scan.gilt"),
        include_str!("../examples/unions.gilt"),
        include_str!("../examples/transfer.gilt"),
        include_str!("../examples/browser-search/transitions.vts"),
    ] {
        compare(source);
    }
}

#[test]
#[ignore = "requires GCC"]
fn bootstrap_scanner_matches_source_spans() {
    use std::{fmt::Write, fs, process::Command};
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let c = root.join("scan.c");
    let exe = root.join("scan");
    let input = root.join("source");
    fs::write(
        &c,
        crate::runtime::emit(include_str!("../bootstrap/scan.gilt")).unwrap(),
    )
    .unwrap();
    crate::native::compile_runtime(&c, &exe, &root.join("log")).unwrap();
    let boundary = format!(
        "{}// {}\r\n_0\n{}",
        "a".repeat(65535),
        "λ".repeat(8000),
        "9".repeat(65537)
    );
    for source in [
        "",
        &boundary,
        r#""λ\"//😀" // text"#,
        "a.b",
        include_str!("../examples/broken.gilt"),
        include_str!("../examples/counter.gilt"),
        include_str!("../examples/recovery.gilt"),
        include_str!("../examples/transfer.gilt"),
        include_str!("../examples/unions.gilt"),
        include_str!("../examples/inventory_item.gilt"),
        include_str!("../tests/fixtures/tagged.gilt"),
        include_str!("../bootstrap/identifier.gilt"),
        include_str!("../bootstrap/operator.gilt"),
        include_str!("../bootstrap/precedence.gilt"),
        include_str!("../bootstrap/punctuation.gilt"),
        include_str!("../bootstrap/lexer.gilt"),
        "// λ\r\n\t_01!=12//x\n\n a=>b+-4\x0c",
    ] {
        fs::write(&input, source).unwrap();
        let run = Command::new(&exe)
            .arg(&input)
            .args(["0", "0"])
            .output()
            .unwrap();
        assert!(run.status.success());
        let mut spans = String::new();
        let mut events = Vec::new();
        for token in
            reference_scan(source, false, false, |r| events.push((r.start, r.end, 1))).unwrap()
        {
            if !token.text.is_empty() {
                events.push((token.start, token.end(), 0));
            }
        }
        events.sort_unstable();
        for (a, b, event) in events {
            writeln!(spans, "{a}\n{b}\n{event}").unwrap();
        }
        assert_eq!(run.stdout, spans.as_bytes());
    }
    for bad in [
        "=",
        "x & y",
        "a@b",
        "x\x0b",
        "é",
        "// λ\n\0",
        "===",
        "|| |",
        "->\n[0]",
    ] {
        fs::write(&input, bad).unwrap();
        let error = reference_scan(bad, false, false, |_| {}).unwrap_err();
        let run = Command::new(&exe)
            .arg(&input)
            .args(["0", "0"])
            .output()
            .unwrap();
        assert!(run.status.success());
        assert!(
            run.stdout
                .ends_with(format!("{}\n{}\n4\n", error.start, error.end).as_bytes())
        );
    }
}

/// Small TypeScript-shaped dialect, not a parser for arbitrary TypeScript.
pub fn parse_web(source: &str) -> Result<Program, Diagnostic> {
    parse_mode(source, true, None)
}

pub(crate) const PRECEDENCE: fn(&str) -> u8 = include!("../bootstrap/precedence.in");

#[derive(Default)]
struct FormatInfo {
    declared: BTreeSet<String>,
    parameters: BTreeMap<String, Vec<String>>,
    hidden: BTreeSet<String>,
    integer_alias: Option<std::ops::Range<usize>>,
    float_alias: Option<std::ops::Range<usize>>,
}

fn parse_mode(
    source: &str,
    web: bool,
    format: Option<&mut FormatInfo>,
) -> Result<Program, Diagnostic> {
    let _parse = crate::profile::span("parse");
    parser(source, web)?.program(format)
}

fn parser(source: &str, web: bool) -> Result<Parser<'_>, Diagnostic> {
    Ok(Parser {
        declared: BTreeSet::new(),
        generics: Default::default(),
        integer_alias: None,
        float_alias: None,
        integer_sites: Vec::new(),
        first_string: None,
        first_f32: None,
        first_f64: None,
        first_conversion: None,
        scalars: None,
        records: Vec::new(),
        tokens: tokenize(source, web, false)?,
        index: 0,
        depth: 0,
        enums: Vec::new(),
        web,
    })
}

pub fn parse_examples(source: &str, program: &Program) -> Result<Program, Diagnostic> {
    let mut parser = parser(source, false)?;
    parser.records.clone_from(&program.records);
    parser.enums.clone_from(&program.enums);
    let mut cases = program.clone();
    cases.tests.clear();
    while parser.at("test") {
        cases.tests.push(parser.test()?);
    }
    cases.first_string = cases.first_string.or(parser.first_string.take());
    if cases.tests.is_empty() || !parser.at("") {
        return Err(parser.error("expected one or more named tests and no other declarations"));
    }
    crate::engine::typecheck(&mut cases)?;
    Ok(cases)
}

pub(crate) fn tokenize(
    source: &str,
    web: bool,
    runtime: bool,
) -> Result<Vec<Token<'_>>, Diagnostic> {
    scan(source, web, runtime, |_| {})
}

pub(crate) fn scan(
    source: &str,
    web: bool,
    runtime: bool,
    mut comment: impl FnMut(std::ops::Range<usize>),
) -> Result<Vec<Token<'_>>, Diagnostic> {
    let arg = |index: u64| match index {
        2 => u64::from(web),
        3 => u64::from(runtime),
        _ => unreachable!(),
    };
    let add = |a: u64, b: u64| a.checked_add(b).unwrap();
    let mut tokens = Vec::new();
    let mut emit = |start: u64, end: u64, event: u64| {
        let (start, end) = (start as usize, end as usize);
        match event {
            0 => tokens.push(Token {
                text: &source[start..end],
                start,
            }),
            1 => comment(start..end),
            2..=4 => {
                let message = match event {
                    2 => "integer literals require BigInt suffix `n`",
                    3 if runtime => "expected a quoted string",
                    3 => "unterminated string literal",
                    _ => "unexpected character",
                };
                return Err(Diagnostic::new("syntax", message, start, end));
            }
            _ => unreachable!(),
        }
        Ok(())
    };
    include!("../bootstrap/scan.in");
    tokens.push(Token {
        text: "",
        start: source.len(),
    });
    Ok(tokens)
}

#[cfg(test)]
fn reference_scan(
    source: &str,
    web: bool,
    runtime: bool,
    mut comment: impl FnMut(std::ops::Range<usize>),
) -> Result<Vec<Token<'_>>, Diagnostic> {
    const BYTE_CLASSES: [u8; 256] = include!("../bootstrap/byte_classes.in");
    const WHITESPACE: u8 = 1;
    const DIGIT: u8 = 2;
    const IDENTIFIER_START: u8 = 4;
    const IDENTIFIER_CONTINUE: u8 = 8;
    const PUNCTUATION: u8 = 16;
    const WEB_PUNCTUATION: u8 = 32;
    const RUNTIME_PUNCTUATION: u8 = 64;
    fn class(byte: u8, mask: u8) -> bool {
        BYTE_CLASSES[usize::from(byte)] & mask != 0
    }
    let mut tokens = Vec::new();
    let punctuation = PUNCTUATION
        | if web { WEB_PUNCTUATION } else { 0 }
        | if runtime { RUNTIME_PUNCTUATION } else { 0 };
    let bytes = source.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let start = i;
        if class(bytes[i], WHITESPACE) {
            i += 1;
            continue;
        }
        if source[i..].starts_with("//") {
            while i < bytes.len() && bytes[i] != b'\n' {
                i += 1;
            }
            comment(start..i);
            continue;
        }
        if class(bytes[i], IDENTIFIER_START) {
            i += 1;
            while i < bytes.len() && class(bytes[i], IDENTIFIER_CONTINUE) {
                i += 1;
            }
        } else if class(bytes[i], DIGIT) {
            i += 1;
            while i < bytes.len() && class(bytes[i], DIGIT) {
                i += 1;
            }
            if web {
                if bytes.get(i) != Some(&b'n') {
                    return Err(Diagnostic::new(
                        "syntax",
                        "integer literals require BigInt suffix `n`",
                        start,
                        i,
                    ));
                }
                i += 1;
            }
        } else if web && ["===", "!=="].iter().any(|s| source[i..].starts_with(s)) {
            i += 3;
        } else if bytes.get(i + 1).is_some_and(|&next| {
            let operator: fn((u8, u8)) -> bool = include!("../bootstrap/operator_pairs.in");
            operator((bytes[i], next))
        }) {
            i += 2;
        } else if !runtime && !web && bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() && !matches!(bytes[i], b'"' | b'\n') {
                if bytes[i] == b'\\' && bytes.get(i + 1).is_some_and(|b| *b != b'\n') {
                    i += 1;
                }
                i += 1;
            }
            if bytes.get(i) != Some(&b'"') {
                return Err(Diagnostic::new(
                    "syntax",
                    "unterminated string literal",
                    start,
                    i,
                ));
            }
            i += 1;
        } else if runtime && bytes[i] == b'"' {
            i += 1;
            while i < bytes.len() && bytes[i] != b'"' && bytes[i] >= 32 && bytes[i] != 127 {
                i += 1;
            }
            if bytes.get(i) != Some(&b'"') {
                return Err(Diagnostic::new(
                    "syntax",
                    "expected a quoted string",
                    start,
                    i,
                ));
            }
            i += 1;
        } else if class(bytes[i], punctuation) {
            i += 1;
        } else {
            return Err(Diagnostic::new(
                "syntax",
                "unexpected character",
                start,
                start + source[start..].chars().next().unwrap().len_utf8(),
            ));
        }
        tokens.push(Token {
            text: &source[start..i],
            start,
        });
    }
    tokens.push(Token {
        text: "",
        start: source.len(),
    });
    Ok(tokens)
}

struct Parser<'a> {
    declared: BTreeSet<String>,
    integer_sites: Vec<(Type, std::ops::Range<usize>)>,
    first_string: Option<std::ops::Range<usize>>,
    first_f32: Option<std::ops::Range<usize>>,
    first_f64: Option<std::ops::Range<usize>>,
    first_conversion: Option<std::ops::Range<usize>>,
    integer_alias: Option<std::ops::Range<usize>>,
    float_alias: Option<std::ops::Range<usize>>,
    scalars: Option<&'a mut ScalarSites>,
    generics: generics::Generics,
    records: Vec<Record>,
    enums: Vec<EnumDecl>,
    tokens: Vec<Token<'a>>,
    index: usize,
    depth: usize,
    web: bool,
}

impl<'a> Parser<'a> {
    fn token(&self) -> &Token<'a> {
        &self.tokens[self.index]
    }
    fn at(&self, text: &str) -> bool {
        self.token().text == text
    }
    fn take(&mut self) -> Token<'a> {
        let token = *self.token();
        if self.index + 1 < self.tokens.len() {
            self.index += 1;
        }
        token
    }
    fn error(&self, message: impl Into<String>) -> Diagnostic {
        Diagnostic::new("syntax", message, self.token().start, self.token().end())
    }
    fn expect(&mut self, text: &str) -> Result<(), Diagnostic> {
        if !self.at(text) {
            return Err(self.error(format!("expected `{text}`")));
        }
        self.take();
        Ok(())
    }
    fn name(&mut self) -> Result<String, Diagnostic> {
        let text = self.token().text;
        if text.is_empty()
            || !text.as_bytes()[0].is_ascii_alphabetic() && !text.starts_with('_')
            || [
                "fn", "test", "requires", "ensures", "if", "else", "true", "false", "result", "u8",
                "bool", "u64",
            ]
            .contains(&text)
        {
            return Err(self.error("expected a non-reserved identifier"));
        }
        Ok(self.take().text.into())
    }
    fn signature_type(&mut self) -> Result<Type, Diagnostic> {
        if let Some(ty) = self.float_type() {
            let token = self.take();
            let first = if ty == Type::F32 {
                &mut self.first_f32
            } else {
                &mut self.first_f64
            };
            first.get_or_insert(token.start..token.end());
            if let Some(scalars) = &mut self.scalars {
                scalars.insert(token.start, (ty, token.text.len()));
            }
            if self.source_name(ty) != token.text {
                self.float_alias.get_or_insert(token.start..token.end());
            }
            return Ok(ty);
        }
        if !self.web
            && self.at("string")
            && !self.declared.contains("string")
            && !self.generics.bindings.contains_key("string")
        {
            let token = self.take();
            self.first_string.get_or_insert(token.start..token.end());
            if let Some(scalars) = &mut self.scalars {
                scalars.insert(token.start, (Type::String, token.text.len()));
            }
            return Ok(Type::String);
        }
        self.ty()
    }
    fn float_type(&self) -> Option<Type> {
        let name = self.token().text;
        if self.web || self.declared.contains(name) || self.generics.bindings.contains_key(name) {
            return None;
        }
        match name {
            "f32" | "float32" => Some(Type::F32),
            "f64" | "float64" => Some(Type::F64),
            _ => None,
        }
    }
    fn ty(&mut self) -> Result<Type, Diagnostic> {
        if let Some(ty) = self.float_type() {
            let token = self.token();
            return Err(Diagnostic::new(
                "unsupported",
                format!("`{ty}` is supported only in pure function signatures and conversions"),
                token.start,
                token.end(),
            ));
        }
        if let Some(&ty) = self.generics.bindings.get(self.token().text) {
            self.take();
            return Ok(ty);
        }
        if self.generic_type() {
            let token = self.take();
            let name = self.specialize(token)?;
            if let Some(id) = self.record_id(&name) {
                self.records[id].uses.push(token.start);
                return Ok(Type::Record(id));
            }
            return Ok(Type::Enum(
                self.enums.iter().position(|d| d.name == name).unwrap(),
            ));
        }
        if let Some(id) = self.record_id(self.token().text) {
            let start = self.take().start;
            self.records[id].uses.push(start);
            return Ok(Type::Record(id));
        }
        if let Some(id) = self.enums.iter().position(|d| d.name == self.token().text) {
            self.take();
            return Ok(Type::Enum(id));
        }
        if !self.web && (self.at("Option") || self.at("Result")) {
            if self.depth >= 128 {
                return Err(self.error("type nesting exceeds 128"));
            }
            self.depth += 1;
            let token = self.take();
            self.expect("<")?;
            let first = self.ty()?;
            let second = if token.text == "Result" {
                self.expect(",")?;
                Some(self.ty()?)
            } else {
                None
            };
            self.expect(">")?;
            self.depth -= 1;
            return Ok(match (first.scalar(), second.map(Type::scalar)) {
                (Some(t), None) => Type::Option(t),
                (Some(t), Some(Some(e))) => Type::Result(t, e),
                _ => self.nested_union(token.start, first, second),
            });
        }
        self.scalar().map(Type::from)
    }
    fn source_name(&self, ty: Type) -> String {
        ty.name_with(&self.records, &self.enums, |name| {
            self.declared.contains(name)
                || matches!(self.generics.bindings.get(name), Some(Type::Record(id)) if self.generics.opaque.contains(id))
        })
    }
    fn scalar(&mut self) -> Result<Scalar, Diagnostic> {
        let ty = match self.token().text {
            "boolean" if self.web => Scalar::Bool,
            "byte" | "uint8" | "uint16" | "uint32" | "uint64" | "int8" | "int16" | "int32"
            | "int64"
                if !self.web =>
            {
                let token = *self.token();
                let scalar = match token.text {
                    "int8" => Scalar::I8,
                    "int16" => Scalar::I16,
                    "int32" => Scalar::I32,
                    "int64" => Scalar::I64,
                    "uint16" => Scalar::U16,
                    "uint32" => Scalar::U32,
                    "uint64" => Scalar::U64,
                    _ => Scalar::U8,
                };
                if self.source_name(scalar.into()) != token.text {
                    self.integer_alias.get_or_insert(token.start..token.end());
                }
                scalar
            }
            "u8" => Scalar::U8,
            "i8" if !self.web => Scalar::I8,
            "i16" if !self.web => Scalar::I16,
            "i32" if !self.web => Scalar::I32,
            "i64" if !self.web => Scalar::I64,
            "u16" if !self.web => Scalar::U16,
            "u32" if !self.web => Scalar::U32,
            "u64" => Scalar::U64,
            "bool" if !self.web => Scalar::Bool,
            _ if self.web => return Err(self.error("expected `u8`, `u64`, or `bool`")),
            _ => {
                return Err(self.error(
                    "expected `i8`, `i16`, `i32`, `i64`, `u8`, `u16`, `u32`, `u64`, or `bool`",
                ));
            }
        };
        let token = self.take();
        if !matches!(ty, Scalar::U8 | Scalar::U64 | Scalar::Bool) {
            self.note_integer(ty.into(), token);
        }
        if let Some(scalars) = &mut self.scalars {
            scalars.insert(token.start, (ty.into(), token.text.len()));
        }
        Ok(ty)
    }
    fn note_integer(&mut self, ty: Type, token: Token<'_>) {
        if !self.integer_sites.iter().any(|(seen, _)| *seen == ty) {
            self.integer_sites.push((ty, token.start..token.end()));
        }
    }
    fn starts_conversion(&self, token: Token<'_>) -> bool {
        !self.web
            && !self.generic_expression(token)
            && matches!(self.tokens.get(self.index..self.index + 4),
                Some([lt, _, gt, open]) if (lt.text, gt.text, open.text) == ("<", ">", "("))
    }
    fn starts_match(&self) -> bool {
        if !self.at("(") {
            return self
                .token()
                .text
                .starts_with(|c: char| c.is_ascii_alphabetic() || c == '_');
        }
        let mut depth = 0;
        for (i, t) in self.tokens.iter().enumerate().skip(self.index) {
            match t.text {
                "(" => depth += 1,
                ")" => {
                    depth -= 1;
                    if depth == 0 {
                        let mut following = self.tokens[i + 1..].iter().map(|t| t.text);
                        return following.next() == Some("{")
                            && match following.next() {
                                Some(_) => {
                                    let next = following.next();
                                    next == Some("=>")
                                        || next == Some("(")
                                            && following.nth(1) == Some(")")
                                            && following.next() == Some("=>")
                                }
                                _ => false,
                            };
                    }
                }
                _ => (),
            }
        }
        false
    }
    fn match_expr(&mut self) -> Result<Kind, Diagnostic> {
        let input = self.expr(0)?;
        self.expect("{")?;
        let mut arms = Vec::new();
        while !self.at("}") {
            let start = self.token().start;
            let name = self.name()?;
            let binding = if !self.at("(") {
                None
            } else {
                self.expect("(")?;
                let name = self.name()?;
                self.expect(")")?;
                Some(name)
            };
            self.expect("=>")?;
            arms.push(Arm {
                start,
                name,
                payload: None,
                binding,
                body: self.expr(0)?,
            });
            if !self.at(",") {
                break;
            }
            self.take();
        }
        if self.enums.is_empty() {
            arms.sort_by_key(|arm| Case::named(&arm.name).map(|c| c.tag()));
        }
        self.expect("}")?;
        Ok(Kind::Match(Box::new(input), arms.into_boxed_slice()))
    }
    fn program(mut self, format: Option<&mut FormatInfo>) -> Result<Program, Diagnostic> {
        let mut program = Program::default();
        if !self.web {
            self.declare_types()?;
            self.declare_generic_functions()?;
        }
        self.declarations(&mut program)?;
        let counts = (
            self.records.len(),
            self.enums.len(),
            program.functions.len(),
        );
        if !self.generics.ranges.is_empty() {
            self.collect_instantiations(&mut program);
            self.expand_templates(&mut program)?;
        }
        program.records = self.records;
        program.integer_sites = self.integer_sites;
        program.first_string = self.first_string;
        program.first_f32 = self.first_f32;
        program.first_f64 = self.first_f64;
        program.first_conversion = self.first_conversion;
        program.enums = self.enums;
        program.check_layouts()?;
        if let Some(info) = format {
            info.declared = self.declared;
            info.integer_alias = self.integer_alias;
            info.float_alias = self.float_alias;
            self.generics.hide_instances(&program, &mut info.hidden);
            info.parameters = self.generics.originals;
        } else if !self.generics.ranges.is_empty() {
            crate::engine::typecheck_with_parameters(&mut program.clone(), &self.generics.opaque)?;
            program.records.truncate(counts.0);
            program.enums.truncate(counts.1);
            program.functions.truncate(counts.2);
        }
        crate::profile::count("parse.specializations", program.type_arguments.len());
        Ok(program)
    }
    fn test(&mut self) -> Result<Test, Diagnostic> {
        self.expect("test")?;
        let name = self.name()?;
        self.expect("{")?;
        let body = self.expr(0)?;
        self.expect("}")?;
        Ok(Test { name, body })
    }
    fn declarations(&mut self, program: &mut Program) -> Result<(), Diagnostic> {
        while self.next_declaration()? {
            if self.index < self.generics.types_end && self.at("record") {
                self.record_declaration()?;
                continue;
            }
            if self.index < self.generics.types_end && self.at("enum") {
                self.enum_decl()?;
                continue;
            }
            if !self.web && self.at("test") {
                program.tests.push(self.test()?);
                continue;
            }
            let start = self.token().start;
            if self.web {
                self.expect("export")?;
                self.expect("function")?;
            } else {
                self.expect("fn")?;
            }
            let name_start = self.token().start;
            let name = self.declaration_name()?;
            self.expect("(")?;
            let mut params = Vec::new();
            while !self.at(")") {
                let name = self.name()?;
                self.expect(":")?;
                params.push((name, self.signature_type()?));
                if !self.at(",") {
                    break;
                }
                self.take();
            }
            self.expect(")")?;
            self.expect(if self.web { ":" } else { "->" })?;
            let returns = self.signature_type()?;
            if self.web {
                self.expect("{")?;
            }
            let mut requires = Vec::new();
            let mut ensures = Vec::new();
            while self.at("requires") || self.at("ensures") {
                let is_requires = self.take().text == "requires";
                if self.web {
                    self.expect("(")?;
                }
                let expr = self.expr(0)?;
                if self.web {
                    self.expect(")")?;
                }
                self.expect(";")?;
                if is_requires {
                    requires.push(expr);
                } else {
                    ensures.push(expr);
                }
            }
            let decreases_start = self.token().start;
            let decreases = if !self.web && self.at("decreases") {
                self.take();
                let name = self.name()?;
                self.expect(";")?;
                Some(name)
            } else {
                None
            };
            let header_end = self.tokens[self.index - 1].end();
            let body = if !self.web
                && decreases.is_none()
                && !ensures.is_empty()
                && matches!(self.token().text, "" | "fn" | "test")
            {
                self.derive_body(&ensures[0])?
            } else {
                self.expect(if self.web { "return" } else { "{" })?;
                let body = self.expr(0)?;
                if self.web {
                    self.expect(";")?;
                }
                self.expect("}")?;
                body
            };
            program.functions.push(Function {
                name,
                name_start,
                header_end,
                span: start..self.tokens[self.index - 1].end(),
                params,
                returns,
                requires,
                ensures,
                decreases_start,
                decreases,
                body,
            });
        }
        Ok(())
    }
    fn derive_body(&self, clause: &Expr) -> Result<Expr, Diagnostic> {
        if let Kind::Binary(op, lhs, rhs) = &clause.kind
            && op == "=="
            && matches!(&lhs.kind, Kind::Name(name) if name == "result")
        {
            let start = self.tokens.partition_point(|token| token.start < rhs.start);
            if !self.tokens[start..]
                .iter()
                .take_while(|token| token.start < rhs.end)
                .any(|token| token.text == "result")
            {
                return Ok(*rhs.clone());
            }
        }
        Err(Diagnostic::new(
            "syntax",
            "supply a body or start with `ensures result == expression;` without `result` on the right",
            clause.start,
            clause.end,
        ))
    }
    fn expr(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        self.depth += 1;
        if self.depth > 128 {
            return Err(self.error("expression nesting exceeds 128"));
        }
        let result = self.expr_inner(min);
        self.depth -= 1;
        result
    }
    fn number(&mut self, token: Token<'_>) -> Result<Kind, Diagnostic> {
        let digits = |part: &Token<'_>| part.text.starts_with(|c: char| c.is_ascii_digit());
        let fraction = self.at(".")
            && self
                .tokens
                .get(self.index + 1)
                .is_some_and(|part| part.start == self.token().end() && digits(part));
        if self.web
            || self.token().start != token.end()
            || !(fraction || self.token().text.starts_with(['e', 'E']))
        {
            return token
                .text
                .strip_suffix('n')
                .unwrap_or(token.text)
                .parse()
                .map(Kind::Number)
                .map_err(|_| {
                    Diagnostic::new(
                        "syntax",
                        "invalid integer literal",
                        token.start,
                        token.end(),
                    )
                });
        }
        let mut text = token.text.to_owned();
        let adjacent = |part: &Token<'_>, len| token.start + len == part.start;
        if fraction {
            text.push_str(self.take().text);
            text.push_str(self.take().text);
        }
        if adjacent(self.token(), text.len()) && self.token().text.starts_with(['e', 'E']) {
            let exponent = self.take();
            text.push_str(exponent.text);
            if exponent.text.len() == 1 {
                if adjacent(self.token(), text.len()) && matches!(self.token().text, "+" | "-") {
                    text.push_str(self.take().text);
                }
                if adjacent(self.token(), text.len()) && digits(self.token()) {
                    text.push_str(self.take().text);
                }
            }
        }
        let value = text.parse::<f64>().map_err(|_| {
            Diagnostic::new(
                "syntax",
                "invalid decimal literal",
                token.start,
                token.start + text.len(),
            )
        })?;
        Ok(Kind::Decimal(text, value.to_bits()))
    }
    fn expr_inner(&mut self, min: u8) -> Result<Expr, Diagnostic> {
        let token = self.take();
        let kind = match token.text {
            "true" => Kind::Bool(true),
            "false" => Kind::Bool(false),
            text if !self.web && text.starts_with('"') => {
                self.first_string.get_or_insert(token.start..token.end());
                Kind::String(strings::decode(token)?)
            }
            "!" => Kind::Not(Box::new(self.expr(7)?)),
            "-" if !self.web => {
                let decimal = self.token().text.starts_with(|c: char| c.is_ascii_digit());
                let inner = self.expr(7)?;
                if !matches!(inner.kind, Kind::Decimal(..)) || !decimal {
                    self.note_integer(Type::I8, token);
                }
                match inner.kind {
                    Kind::Decimal(text, bits) if decimal => {
                        Kind::Decimal(format!("-{text}"), bits ^ (1 << 63))
                    }
                    Kind::Number(n) if decimal && n != BigInt::ZERO => Kind::Number(-n),
                    _ => Kind::Neg(Box::new(inner)),
                }
            }
            "match" if !self.web && self.starts_match() => self.match_expr()?,
            "convert" if self.starts_conversion(token) => {
                self.take();
                let destination = self.signature_type()?;
                self.expect(">")?;
                self.expect("(")?;
                let operand = self.expr(0)?;
                self.expect(")")?;
                self.first_conversion
                    .get_or_insert(token.start..self.tokens[self.index - 1].end());
                Kind::Convert(
                    destination,
                    self.source_name(destination),
                    Box::new(operand),
                )
            }
            "(" => {
                let expr = self.expr(0)?;
                self.expect(")")?;
                expr.kind
            }
            "if" if !self.web => {
                let condition = self.expr(0)?;
                self.expect("{")?;
                let yes = self.expr(0)?;
                self.expect("}")?;
                self.expect("else")?;
                self.expect("{")?;
                let no = self.expr(0)?;
                self.expect("}")?;
                Kind::If(Box::new(condition), Box::new(yes), Box::new(no))
            }
            text if text.bytes().next().is_some_and(|b| b.is_ascii_digit()) => {
                self.number(token)?
            }
            text if text
                .bytes()
                .next()
                .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_') =>
            {
                let name = if self.generic_expression(token) {
                    self.specialize(token)?
                } else {
                    text.into()
                };
                if self.at("{")
                    && let Some(id) = self.record_id(&name)
                    && (matches!(self.tokens[self.index + 1].text, "}" | ".")
                        || self
                            .tokens
                            .get(self.index + 2)
                            .is_some_and(|t| t.text == ":"))
                {
                    self.records[id].uses.push(token.start);
                    Kind::Record(self.record_expr(id)?)
                } else if self.at("(") {
                    self.take();
                    let mut args = Vec::new();
                    while !self.at(")") {
                        args.push(self.expr(0)?);
                        if !self.at(",") {
                            break;
                        }
                        self.take();
                    }
                    self.expect(")")?;
                    Kind::Call(name, args)
                } else {
                    Kind::Name(name)
                }
            }
            _ => {
                return Err(Diagnostic::new(
                    "syntax",
                    "expected expression",
                    token.start,
                    token.end(),
                ));
            }
        };
        let mut lhs = Expr {
            kind,
            start: token.start,
            end: self.tokens[self.index.saturating_sub(1)].end(),
            ty: None,
        };
        let mut chain = 0;
        while !self.web && self.at(".") {
            chain += 1;
            if chain > 128 {
                return Err(self.error("expression chain exceeds 128"));
            }
            self.take();
            let field = self.field_name()?;
            if field.name == "slice" && self.at("(") {
                self.take();
                let start = self.expr(0)?;
                self.expect(",")?;
                let count = self.expr(0)?;
                self.expect(")")?;
                lhs = Expr {
                    start: lhs.start,
                    end: self.tokens[self.index - 1].end(),
                    kind: Kind::Slice(Box::new(lhs), Box::new(start), Box::new(count)),
                    ty: None,
                };
                continue;
            }
            if self.at("(")
                && matches!(&lhs.kind, Kind::Name(name) if name == "output")
                && matches!(field.name.as_str(), "print" | "write")
            {
                return Err(Diagnostic::new(
                    "syntax",
                    "output calls are not allowed in a pure expression",
                    lhs.start,
                    field.start + field.name.len(),
                ));
            }
            lhs = Expr {
                start: lhs.start,
                end: field.start + field.name.len(),
                kind: Kind::Field(Box::new(lhs), field),
                ty: None,
            };
        }
        loop {
            let precedence = PRECEDENCE(match self.token().text {
                "==" | "!=" if self.web => break,
                "===" if self.web => "==",
                "!==" if self.web => "!=",
                op => op,
            });
            if precedence == 0 || precedence < min {
                break;
            }
            chain += 1;
            if chain > 128 {
                return Err(self.error("expression chain exceeds 128"));
            }
            let op = self.take().text;
            let op = match op {
                "===" => "==".into(),
                "!==" => "!=".into(),
                _ => op.into(),
            };
            let rhs = self.expr(precedence + 1)?;
            lhs = Expr {
                start: lhs.start,
                end: rhs.end,
                kind: Kind::Binary(op, Box::new(lhs), Box::new(rhs)),
                ty: None,
            };
        }
        if self.web && min == 0 && self.at("?") {
            self.take();
            let yes = self.expr(0)?;
            self.expect(":")?;
            let no = self.expr(0)?;
            lhs = Expr {
                start: lhs.start,
                end: no.end,
                kind: Kind::If(Box::new(lhs), Box::new(yes), Box::new(no)),
                ty: None,
            };
        }
        Ok(lhs)
    }
}

impl Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        ExpressionText(self, false).fmt(f)
    }
}

impl Expr {
    pub(crate) fn reviewed(&self, prior: Option<&String>) -> String {
        let canonical = ExpressionText(self, true).to_string();
        if prior.is_some_and(|text| *text != canonical) {
            return self.to_string();
        }
        canonical
    }
}

struct ExpressionText<'a>(&'a Expr, bool);

impl<'a> Display for ExpressionText<'a> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |expr: &'a Expr| ExpressionText(expr, self.1);
        match &self.0.kind {
            Kind::Record(record) => record.format_fields(f, show),
            Kind::Slice(value, start, count) => {
                let grouped = matches!(value.kind, Kind::If(..) | Kind::Not(_) | Kind::Neg(_));
                let (value, start, count) = (show(value), show(start), show(count));
                if grouped {
                    write!(f, "({value}).slice({start}, {count})")
                } else {
                    write!(f, "{value}.slice({start}, {count})")
                }
            }
            Kind::Field(value, field) => {
                if matches!(value.kind, Kind::If(..) | Kind::Not(_) | Kind::Neg(_)) {
                    write!(f, "({}).{}", show(value), field.name)
                } else {
                    write!(f, "{}.{}", show(value), field.name)
                }
            }
            Kind::Number(n) => write!(f, "{n}"),
            Kind::Decimal(text, _) => f.write_str(text),
            Kind::Bool(b) => write!(f, "{b}"),
            Kind::String(s) => write!(f, "{s:?}"),
            Kind::Name(n) => f.write_str(n),
            Kind::Construct(case, Some(value)) => write!(f, "{case}({})", show(value)),
            Kind::Construct(case, None) => write!(f, "{case}"),
            Kind::Match(input, arms) => {
                if matches!(&input.kind, Kind::Call(name, _) if name == "match") {
                    write!(f, "match ({}) {{ ", show(input))?;
                } else {
                    write!(f, "match {} {{ ", show(input))?;
                }
                for (i, arm) in arms.iter().enumerate() {
                    if i != 0 {
                        f.write_str(", ")?;
                    }
                    f.write_str(&arm.name)?;
                    if let Some(name) = &arm.binding {
                        write!(f, "({name})")?;
                    }
                    write!(f, " => {}", show(&arm.body))?;
                }
                f.write_str(" }")
            }
            Kind::Not(e) => write!(f, "!({})", show(e)),
            Kind::Neg(e) => write!(f, "-({})", show(e)),
            Kind::Convert(ty, _, e) if self.1 && (ty.is_integer() || ty.is_float()) => {
                write!(f, "convert<{ty}>({})", show(e))
            }
            Kind::Convert(_, name, e) => write!(f, "convert<{name}>({})", show(e)),
            Kind::Binary(op, a, b) => write!(f, "({} {op} {})", show(a), show(b)),
            Kind::If(c, a, b) => {
                write!(f, "if {} {{ {} }} else {{ {} }}", show(c), show(a), show(b))
            }
            Kind::Call(n, args) => write!(
                f,
                "{}({})",
                generics::source_identifier(n),
                args.iter()
                    .map(|arg| show(arg).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

pub fn format(source: &str) -> Result<String, Diagnostic> {
    format_with_hint(source).map(|(text, _)| text)
}

pub fn format_with_hint(source: &str) -> Result<(String, Option<Diagnostic>), Diagnostic> {
    let comments = if source.contains("//") {
        crate::comments::collect(source)?
    } else {
        Default::default()
    };
    // Until comments are represented in the syntax tree, refuse to discard them.
    if let Some(note) = comments.notes.first().or(comments.misplaced.first()) {
        return Err(Diagnostic::new(
            "format-unsupported",
            "cannot safely format implementation notes or unattached documentation",
            note.start,
            note.end,
        ));
    }
    let mut info = FormatInfo::default();
    let program = parse_mode(source, false, Some(&mut info))?;
    let hidden = info.hidden;
    let type_name = |declaration: &str, ty: Type| {
        let name = ty.name_with(&program.records, &program.enums, |name| {
            info.declared.contains(name)
                || info
                    .parameters
                    .get(declaration)
                    .is_some_and(|params| params.iter().any(|p| p == name))
        });
        generics::source_identifier(&name).into_owned()
    };
    let mut output = String::new();
    if !comments.module.is_empty() {
        output.push_str(&comments.module.join("\n"));
        output.push_str("\n\n");
    }
    for record in &program.records {
        if hidden.contains(&record.name) {
            continue;
        }
        output.push_str(&format!(
            "record {} {{\n",
            generics::source_identifier(&record.name)
        ));
        for field in &record.fields {
            output.push_str(&format!(
                "    {}: {},\n",
                field.name,
                type_name(&record.name, field.value)
            ));
        }
        output.push_str("}\n\n");
    }
    for decl in program
        .enums
        .iter()
        .filter(|d| !d.builtin && !hidden.contains(&d.name))
    {
        let variants = decl
            .variants
            .iter()
            .map(|v| match v.payload {
                Some(t) => format!("{}({})", v.name, type_name(&decl.name, t)),
                None => v.name.clone(),
            })
            .collect::<Vec<_>>()
            .join(", ");
        output.push_str(&format!(
            "enum {} {{ {variants} }}\n\n",
            generics::source_identifier(&decl.name)
        ));
    }
    for function in &program.functions {
        if function.name.contains('<') && hidden.contains(&function.name) {
            continue;
        }
        if let Some(lines) = comments.declarations.get(&function.span.start) {
            output.push_str(&lines.join("\n"));
            output.push('\n');
        }
        let params = function
            .params
            .iter()
            .map(|(n, t)| format!("{n}: {}", type_name(&function.name, *t)))
            .collect::<Vec<_>>()
            .join(", ");
        output.push_str(&format!(
            "fn {}({params}) -> {}\n",
            generics::source_identifier(&function.name),
            type_name(&function.name, function.returns)
        ));
        for expr in &function.requires {
            output.push_str(&format!("    requires {expr};\n"));
        }
        for expr in &function.ensures {
            output.push_str(&format!("    ensures {expr};\n"));
        }
        if let Some(name) = &function.decreases {
            output.push_str(&format!("    decreases {name};\n"));
        }
        if function.derived_body() {
            output.push('\n');
        } else {
            output.push_str(&format!("{{\n    {}\n}}\n\n", function.body));
        }
    }
    for test in program.tests {
        output.push_str(&format!("test {} {{\n    {}\n}}\n\n", test.name, test.body));
    }
    let integers = "formatted types use `u8` for `byte` and `uint8`, `u16` for `uint16`, \
                    `u32` for `uint32`, `u64` for `uint64`, `i8` for `int8`, \
                    `i16` for `int16`, `i32` for `int32`, and `i64` for `int64`";
    let float = "`f32` for `float32` and `f64` for `float64`";
    let hint = match (info.integer_alias, info.float_alias) {
        (Some(a), Some(b)) => {
            let first = if a.start < b.start { a } else { b };
            Some((first, format!("{integers}; use {float}")))
        }
        (Some(span), None) => Some((span, integers.to_owned())),
        (None, Some(span)) => Some((span, format!("formatted types use {float}"))),
        (None, None) => None,
    }
    .map(|(span, message)| Diagnostic::new("format-type", message, span.start, span.end));
    Ok((format!("{}\n", output.trim_end()), hint))
}
