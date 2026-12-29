use super::{
    BTreeMap, Diagnostic, Encoder, Kind, MAX_NODES, Program, Term, Type, and, engine, range,
};

pub(super) const CONTENT: &str =
    "symbolic verification supports string lengths and bounds, but not string content comparisons";

pub(super) fn check_content(program: &Program) -> Result<(), Diagnostic> {
    for f in &program.functions {
        for expr in f.requires.iter().chain([&f.body]).chain(&f.ensures) {
            let mut unsupported = None;
            engine::visit_expr(expr, &mut |e| {
                if let Kind::Binary(op, a, _) = &e.kind
                    && a.ty == Some(Type::String)
                    && op != "+"
                {
                    unsupported = Some(Diagnostic::new("unsupported", CONTENT, e.start, e.end));
                }
            });
            if let Some(error) = unsupported {
                return Err(error);
            }
        }
    }
    Ok(())
}

#[derive(Clone, Default)]
pub(super) struct Labels {
    values: BTreeMap<String, (String, Prefix)>,
    points: BTreeMap<String, Vec<(String, String)>>,
}

impl Labels {
    pub(super) fn point_count(&self, i: usize) -> usize {
        self.points.get(&format!("p{i}")).map_or(0, Vec::len)
    }
}

pub(super) fn witness<'a>(
    i: usize,
    raw: &str,
    tokens: &mut std::iter::Peekable<impl Iterator<Item = &'a str>>,
    replay_bytes: &mut usize,
) -> Result<String, String> {
    let number = |s: &str| {
        s.parse::<usize>()
            .map_err(|_| "invalid string model length")
    };
    let n = number(raw)?;
    if tokens.next().ok_or("missing string byte length")? != format!("p{i}_bytes") {
        return Err("unexpected string model variable".into());
    }
    let bytes = number(tokens.next().ok_or("missing string byte length")?)?;
    *replay_bytes = replay_bytes
        .checked_sub(bytes)
        .ok_or("string counterexample exceeds the 1 MiB replay limit")?;
    let mut points = vec![(n, bytes)];
    for j in 0.. {
        if tokens.peek().copied() != Some(format!("p{i}_x{j}").as_str()) {
            break;
        }
        tokens.next();
        let x = number(tokens.next().ok_or("missing scalar offset")?)?;
        if tokens.next().ok_or("missing byte offset")? != format!("p{i}_y{j}") {
            return Err("unexpected string model variable".into());
        }
        let y = number(tokens.next().ok_or("missing byte offset")?)?;
        if x > n || y > bytes {
            return Err("string model offset out of bounds".into());
        }
        points.push((x, y));
    }
    points.sort_unstable();
    let mut text = String::new();
    text.try_reserve_exact(bytes)
        .map_err(|_| "cannot allocate string counterexample")?;
    let mut start = 0;
    for (x, y) in points {
        let count = x - start;
        let size = y.checked_sub(text.len()).ok_or("decreasing byte offset")?;
        if count > size || size > 4 * count {
            return Err("invalid UTF-8 length in string model".into());
        }
        let mut extra = size - count;
        for _ in 0..count {
            let width = extra.min(3);
            text.push(['a', 'é', '温', '😀'][width]);
            extra -= width;
        }
        start = x;
    }
    Ok(text)
}

#[derive(Clone)]
enum Prefix {
    Input,
    Literal(String),
    Slice(String, String, String),
    Join(String, String),
    Choice(String, String, String),
}

fn charge_expansion(nodes: &mut usize, count: usize) -> Result<(), String> {
    if nodes.saturating_add(count) > MAX_NODES {
        return Err("symbolic string expansion limit exceeded".into());
    }
    *nodes += count;
    Ok(())
}

impl Encoder<'_> {
    pub(super) fn label_input(&mut self, n: &str) {
        let b = format!("{n}_bytes");
        self.definitions.push(format!(
            "(declare-const {b} Int)\n(assert (and (<= 0 {n}) (<= {n} {b}) (<= {b} (* 4 {n})) (<= {b} {})))",
            u64::MAX
        ));
        self.strings.values.insert(n.into(), (b, Prefix::Input));
    }

    pub(super) fn abstract_result(&mut self, ty: Type) -> String {
        let name = format!("v{}", self.definitions.len());
        let sort = super::sort(ty);
        self.definitions
            .push(format!("(declare-const {name} {sort})"));
        if ty == Type::String {
            self.label_input(&name);
        }
        name
    }

    pub(super) fn bytes(&self, n: &str) -> Result<String, String> {
        self.strings
            .values
            .get(n)
            .map(|(b, _)| b.clone())
            .ok_or_else(|| "unsupported symbolic string expression".into())
    }

    fn label(&mut self, n: String, b: String, prefix: Prefix, safe: String) -> Term {
        let value = self.bind(n, Type::Int);
        let bytes = self.bind(b, Type::Int);
        self.strings.values.insert(value.clone(), (bytes, prefix));
        Term {
            value,
            safe: self.bind(safe, Type::Bool),
        }
    }

    pub(super) fn literal(&mut self, text: &str) -> Result<Term, String> {
        if self.result_sort.is_some() {
            return Err("unsupported quantified string expression".into());
        }
        Ok(self.label(
            text.chars().count().to_string(),
            text.len().to_string(),
            Prefix::Literal(text.into()),
            "true".into(),
        ))
    }

    pub(super) fn choice(&mut self, c: Term, a: Term, b: Term) -> Result<Term, String> {
        Ok(self.label(
            format!("(ite {} {} {})", c.value, a.value, b.value),
            format!(
                "(ite {} {} {})",
                c.value,
                self.bytes(&a.value)?,
                self.bytes(&b.value)?
            ),
            Prefix::Choice(c.value.clone(), a.value, b.value),
            and([c.safe, format!("(ite {} {} {})", c.value, a.safe, b.safe)]),
        ))
    }

    pub(super) fn join(&mut self, a: Term, b: Term) -> Result<Term, String> {
        let bytes = format!("(+ {} {})", self.bytes(&a.value)?, self.bytes(&b.value)?);
        let safe = and([a.safe, b.safe, range(&bytes, Type::U64)]);
        Ok(self.label(
            format!("(+ {} {})", a.value, b.value),
            bytes,
            Prefix::Join(a.value, b.value),
            safe,
        ))
    }

    pub(super) fn slice(&mut self, input: Term, start: Term, count: Term) -> Result<Term, String> {
        let end = self.bind(format!("(+ {} {})", start.value, count.value), Type::Int);
        let safe = and([
            input.safe,
            start.safe,
            count.safe,
            range(&start.value, Type::U64),
            range(&count.value, Type::U64),
            range(&end, Type::U64),
            format!("(<= {end} {})", input.value),
        ]);
        let left = self.prefix(&input.value, &start.value)?;
        let right = self.prefix(&input.value, &end)?;
        Ok(self.label(
            count.value,
            format!("(- {right} {left})"),
            Prefix::Slice(input.value, start.value, left),
            safe,
        ))
    }

    fn prefix(&mut self, n: &str, index: &str) -> Result<String, String> {
        charge_expansion(&mut self.nodes, 1)?;
        let (bytes, prefix) = self.strings.values[n].clone();
        let value = match prefix {
            Prefix::Input => {
                let points = self.strings.points.entry(n.into()).or_default();
                charge_expansion(&mut self.nodes, points.len())?;
                let i = points.len();
                let x = format!("{n}_x{i}");
                let y = format!("{n}_y{i}");
                self.definitions.push(format!(
                    "(define-fun {x} () Int (ite (< {index} 0) 0 (ite (> {index} {n}) {n} {index})))\n(declare-const {y} Int)\n(assert (and (<= {x} {y}) (<= {y} (* 4 {x})) (<= (- {n} {x}) (- {bytes} {y})) (<= (- {bytes} {y}) (* 4 (- {n} {x})))))"
                ));
                for (u, v) in points.iter() {
                    let dx = format!("(- {x} {u})");
                    let dy = format!("(- {y} {v})");
                    self.definitions.push(format!(
                        "(assert (ite (<= {u} {x}) (and (<= {dx} {dy}) (<= {dy} (* 4 {dx}))) (and (>= {dx} {dy}) (>= {dy} (* 4 {dx})))))"
                    ));
                }
                points.push((x, y.clone()));
                return Ok(y);
            }
            Prefix::Literal(text) => {
                let mut sum = String::from("(+ 0");
                for (i, c) in text.chars().enumerate() {
                    charge_expansion(&mut self.nodes, 1)?;
                    sum.push_str(&format!(" (ite (< {i} {index}) {} 0)", c.len_utf8()));
                }
                sum.push(')');
                sum
            }
            Prefix::Slice(input, start, left) => {
                let end = self.bind(format!("(+ {start} {index})"), Type::Int);
                format!("(- {} {left})", self.prefix(&input, &end)?)
            }
            Prefix::Join(a, b) => {
                let offset = self.bind(format!("(- {index} {a})"), Type::Int);
                let left = self.prefix(&a, index)?;
                let right = self.prefix(&b, &offset)?;
                format!(
                    "(ite (<= {index} {a}) {left} (+ {} {right}))",
                    self.bytes(&a)?
                )
            }
            Prefix::Choice(c, a, b) => {
                let left = self.prefix(&a, index)?;
                let right = self.prefix(&b, index)?;
                format!("(ite {c} {left} {right})")
            }
        };
        Ok(self.bind(value, Type::Int))
    }
}
