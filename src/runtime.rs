use crate::{
    Diagnostic,
    syntax::{Token, tokenize},
};
use std::collections::BTreeMap;
use std::fmt::{self, Display};

mod proof;

enum Expr {
    Number(u64),
    Var(String),
    Index(String, Box<Expr>, usize),
    Call(String, Box<Expr>, String),
    Binary(String, Box<Expr>, Box<Expr>),
    Length,
}

impl Display for Expr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}ULL"),
            Self::Var(n) => write!(f, "v_{n}"),
            Self::Index(n, i, len) => write!(f, "v_{n}[checked({i},{len})]"),
            Self::Call(op, a, extra) => write!(f, "{op}({a}{extra})"),
            Self::Length => f.write_str("length"),
            Self::Binary(op, lhs, rhs) => match op.as_str() {
                "+" => write!(f, "add({lhs},{rhs})"),
                "-" => write!(f, "sub({lhs},{rhs})"),
                "*" => write!(f, "mul({lhs},{rhs})"),
                "/" | "%" => write!(f, "({lhs}{op}nonzero({rhs}))"),
                _ => write!(f, "((U)({lhs}{op}{rhs}))"),
            },
        }
    }
}

struct Block {
    code: String,
    steps: Vec<(usize, Step)>,
}

struct Invariant {
    at: usize,
    range: Option<(String, Expr)>,
    condition: Expr,
}

enum Step {
    Init(String, Expr),
    Array(String, usize),
    Assign(Expr, Expr),
    Assert(Expr),
    Output(Option<Expr>),
    File,
    If(Expr, Block, Option<Block>),
    Loop(Expr, Vec<Invariant>, Option<Expr>, Block),
}

struct Parser {
    tokens: Vec<Token>,
    i: usize,
    vars: BTreeMap<String, usize>,
    lines: bool,
    uses_files: bool,
    depth: usize,
}

type Parsed<T> = Result<T, Diagnostic>;

pub fn emit(source: &str) -> Parsed<String> {
    Ok(parse(source)?.code)
}

pub fn verify(source: &str) -> Parsed<(String, serde_json::Value)> {
    let program = parse(source)?;
    let report = proof::verify(&program)?;
    Ok((program.code, report))
}

fn parse(source: &str) -> Parsed<Block> {
    let mut p = Parser {
        tokens: tokenize(source, false, true)?,
        i: 0,
        vars: BTreeMap::new(),
        lines: false,
        uses_files: false,
        depth: 0,
    };
    p.expect("program")?;
    let mut body = p.block()?;
    p.expect("")?;
    body.code = format!(
        "{}{}\n{}\nreturn fflush(stdout)!=0;\n}}\n",
        if p.uses_files {
            "#define GILT_FILES\n"
        } else {
            ""
        },
        include_str!("runtime.c"),
        body.code
    );
    Ok(body)
}

impl Parser {
    fn error(&self, msg: &str) -> Diagnostic {
        let t = &self.tokens[self.i];
        Diagnostic::new("runtime", msg, t.start, t.start + t.text.len())
    }
    fn peek(&self) -> &str {
        &self.tokens[self.i].text
    }
    fn eat(&mut self, s: &str) -> bool {
        if self.peek() != s {
            return false;
        }
        self.i += 1;
        true
    }
    fn expect(&mut self, s: &str) -> Parsed<()> {
        if self.eat(s) {
            Ok(())
        } else {
            Err(self.error(&format!("expected `{s}`")))
        }
    }
    fn number(&mut self) -> Parsed<u64> {
        let n = self
            .peek()
            .parse()
            .map_err(|_| self.error("expected a u64 literal"))?;
        self.i += 1;
        Ok(n)
    }
    fn string(&mut self) -> Parsed<String> {
        if !self.peek().starts_with('"') {
            return Err(self.error("expected a string"));
        }
        let s = self
            .peek()
            .trim_matches('"')
            .bytes()
            .map(|b| format!("\\x{b:02x}"))
            .collect::<String>();
        self.i += 1;
        Ok(format!("\"{s}\""))
    }
    fn enter(&mut self) -> Parsed<()> {
        if self.depth >= 64 {
            return Err(self.error("nesting limit exceeded"));
        }
        self.depth += 1;
        Ok(())
    }
    fn block(&mut self) -> Parsed<Block> {
        self.enter()?;
        self.expect("{")?;
        let outer = self.vars.clone();
        let mut code = String::from("{\n");
        let mut steps = Vec::new();
        while !self.eat("}") {
            let start = self.tokens[self.i].start;
            let (statement, step) = self.statement()?;
            steps.push((start, step));
            code.push_str(&statement);
            code.push('\n');
        }
        self.vars = outer;
        self.depth -= 1;
        Ok(Block {
            code: code + "}",
            steps,
        })
    }
    fn statement(&mut self) -> Parsed<(String, Step)> {
        let op = self.peek().to_owned();
        if self.eat("while") || self.eat("if") {
            let cond = self.expr(1)?;
            if op == "while" {
                let mut invariants = Vec::new();
                while self.eat("invariant") {
                    let at = self.tokens[self.i].start;
                    let range = if self.eat("forall") {
                        let name = self.peek().to_owned();
                        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                            || self.vars.contains_key(&name)
                            || matches!(
                                name.as_str(),
                                "length" | "arg" | "arg_is" | "byte" | "find"
                            )
                        {
                            return Err(self.error("expected a fresh index name"));
                        }
                        self.i += 1;
                        self.expect("<")?;
                        let limit = self.expr(1)?;
                        self.expect(":")?;
                        self.vars.insert(name.clone(), 0);
                        Some((name, limit))
                    } else {
                        None
                    };
                    let condition = self.expr(1)?;
                    if let Some((name, _)) = &range {
                        self.vars.remove(name);
                    }
                    invariants.push(Invariant {
                        at,
                        range,
                        condition,
                    });
                    self.expect(";")?;
                }
                let decreases = if self.eat("decreases") {
                    let e = self.expr(1)?;
                    self.expect(";")?;
                    Some(e)
                } else {
                    None
                };
                let body = self.block()?;
                return Ok((
                    format!("while ({cond}) {}", body.code),
                    Step::Loop(cond, invariants, decreases, body),
                ));
            }
            let yes = self.block()?;
            let mut s = format!("if ({cond}) {}", yes.code);
            let no = if self.eat("else") {
                let no = self.block()?;
                s += &format!(" else {}", no.code);
                Some(no)
            } else {
                None
            };
            return Ok((s, Step::If(cond, yes, no)));
        }
        if self.eat("lines") {
            if self.lines {
                return Err(self.error("cannot nest file readers"));
            }
            self.expect("(")?;
            let index = self.number()?;
            self.expect(")")?;
            self.lines = true;
            self.uses_files = true;
            let body = self.block()?;
            self.lines = false;
            return Ok((
                format!(
                    "{{int fd=open_input({index}ULL); while(next_line(fd)) {} if(close(fd)) fail(\"close failed\");}}",
                    body.code
                ),
                Step::File,
            ));
        }
        let code = if self.eat("let") {
            let name = self.peek().to_owned();
            if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
                || self.vars.contains_key(&name)
                || matches!(
                    name.as_str(),
                    "let"
                        | "if"
                        | "else"
                        | "while"
                        | "lines"
                        | "write"
                        | "print"
                        | "emit"
                        | "assert"
                        | "length"
                        | "arg"
                        | "arg_is"
                        | "byte"
                        | "find"
                        | "program"
                )
            {
                return Err(self.error("expected a fresh variable name"));
            }
            self.i += 1;
            let (len, init, step) = if self.eat("[") {
                let n = self.number()?;
                if !(1..=65536).contains(&n) {
                    return Err(self.error("expected an array length of 1 through 65536"));
                }
                self.expect("]")?;
                (
                    n as usize,
                    format!("static U v_{name}[{n}]; memset(v_{name},0,sizeof v_{name});"),
                    Step::Array(name.clone(), n as usize),
                )
            } else {
                self.expect("=")?;
                let e = self.expr(1)?;
                (0, format!("U v_{name}={e};"), Step::Init(name.clone(), e))
            };
            self.vars.insert(name, len);
            (init, step)
        } else if self.eat("emit") {
            if !self.lines {
                return Err(self.error("emit requires a line reader"));
            }
            (
                "if(fwrite(line,1,width,stdout)!=width) fail(\"write failed\");".into(),
                Step::File,
            )
        } else if self.eat("print") || self.eat("write") || self.eat("assert") {
            self.expect("(")?;
            let (mut s, step) = if op == "assert" {
                let e = self.expr(1)?;
                (
                    format!("if(!({e})) fail(\"assertion failed\");"),
                    Step::Assert(e),
                )
            } else if self.peek().starts_with('"') {
                (
                    format!(
                        "if(fputs({},stdout)<0) fail(\"write failed\");",
                        self.string()?
                    ),
                    Step::Output(None),
                )
            } else {
                let e = self.expr(1)?;
                (
                    format!(
                        "if(printf(\"%llu\",(unsigned long long)({e}))<0) fail(\"write failed\");"
                    ),
                    Step::Output(Some(e)),
                )
            };
            self.expect(")")?;
            if op == "print" {
                s += "if(putchar('\\n')==EOF) fail(\"write failed\");"
            }
            (s, step)
        } else {
            let dst = self.variable()?;
            self.expect("=")?;
            let e = self.expr(1)?;
            (format!("{dst}={e};"), Step::Assign(dst, e))
        };
        self.expect(";")?;
        Ok(code)
    }
    fn variable(&mut self) -> Parsed<Expr> {
        let name = self.peek().to_owned();
        let len = *self
            .vars
            .get(&name)
            .ok_or_else(|| self.error("expected a declared variable"))?;
        self.i += 1;
        if len == 0 {
            return Ok(Expr::Var(name));
        }
        self.expect("[")?;
        let index = self.expr(1)?;
        self.expect("]")?;
        Ok(Expr::Index(name, Box::new(index), len))
    }
    fn atom(&mut self) -> Parsed<Expr> {
        if self.eat("(") {
            let e = self.expr(1)?;
            self.expect(")")?;
            return Ok(e);
        }
        if self.peek().starts_with(|c: char| c.is_ascii_digit()) {
            return Ok(Expr::Number(self.number()?));
        }
        let op = self.peek().to_owned();
        if matches!(op.as_str(), "byte" | "length" | "find") && !self.lines {
            return Err(self.error("line operation outside lines"));
        }
        if self.eat("length") {
            return Ok(Expr::Length);
        }
        if self.eat("arg") || self.eat("byte") || self.eat("arg_is") || self.eat("find") {
            self.expect("(")?;
            let a = self.expr(1)?;
            let extra = if matches!(op.as_str(), "arg_is" | "find") {
                self.expect(",")?;
                format!(",{}", self.string()?)
            } else {
                String::new()
            };
            self.expect(")")?;
            return Ok(Expr::Call(op, Box::new(a), extra));
        }
        self.variable()
    }
    fn expr(&mut self, min: u8) -> Parsed<Expr> {
        self.enter()?;
        let start = self.i;
        let mut lhs = self.atom()?;
        let mut count = 0;
        loop {
            let op = self.peek();
            let prec = match op {
                "||" => 1,
                "&&" => 2,
                "==" | "!=" => 3,
                "<" | ">" | "<=" | ">=" => 4,
                "+" | "-" => 5,
                "*" | "/" | "%" => 6,
                _ => break,
            };
            if prec < min {
                break;
            }
            count += 1;
            if count > 128 || self.i - start > 512 {
                return Err(self.error("split this expression into smaller statements"));
            }
            let op = op.to_owned();
            self.i += 1;
            let rhs = self.expr(prec + 1)?;
            lhs = Expr::Binary(op, Box::new(lhs), Box::new(rhs));
        }
        self.depth -= 1;
        Ok(lhs)
    }
}
