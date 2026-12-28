use super::{
    BTreeMap, Encoder, Function, Program, ProofMode, Serialize, Solver, Type, Write, and, range,
    solve,
};
use crate::syntax::{Expr, Kind};

#[derive(Serialize)]
pub struct Advice {
    pub influence: BTreeMap<String, &'static str>,
    pub result_domain: &'static str,
}

fn mentions(expr: &Expr, name: &str) -> bool {
    let used = |e: &Expr| mentions(e, name);
    match &expr.kind {
        Kind::Name(n) => n == name,
        Kind::Not(e) | Kind::Construct(_, Some(e)) | Kind::Field(e, _) => used(e),
        Kind::Record(record) => {
            record.base.as_deref().is_some_and(used)
                || record.fields.iter().any(|field| used(&field.value))
        }
        Kind::Binary(_, a, b) => used(a) || used(b),
        Kind::If(c, a, b) => used(c) || used(a) || used(b),
        Kind::Call(_, args) => args.iter().any(used),
        Kind::Match(input, arms) => {
            used(input)
                || arms
                    .iter()
                    .any(|arm| arm.binding.as_deref() != Some(name) && used(&arm.body))
        }
        Kind::Number(_) | Kind::Bool(_) | Kind::Construct(_, None) => false,
    }
}

pub(super) fn analyze(program: &Program, f: &Function, solver: &Solver) -> Result<Advice, String> {
    let mut encoder = Encoder {
        program,
        induction: None,
        result_sort: None,
        definitions: Vec::new(),
        nodes: 0,
        mode: ProofMode::Inline,
        assumptions: Vec::new(),
        callees: Default::default(),
    };
    let mut base = String::from("(set-logic ALL)\n(set-option :timeout 5000)\n");
    let mut env = BTreeMap::new();
    let mut declare = |symbol: &str, ty: Type| {
        let sort = if ty == Type::Bool { "Bool" } else { "Int" };
        writeln!(
            base,
            "(declare-const {symbol} {sort})\n(assert {})",
            range(symbol, ty)
        )
        .unwrap();
    };
    for (i, (name, ty)) in f.params.iter().enumerate() {
        declare(&format!("p{i}"), *ty);
        declare(&format!("q{i}"), *ty);
        env.insert(name.clone(), format!("p{i}"));
    }
    declare("r", f.returns);
    env.insert("result".into(), "r".into());
    let encode = |encoder: &mut Encoder, env: &_| {
        let pre = encoder.contracts(&f.requires, env)?;
        let post = encoder.contracts(&f.ensures, env)?;
        if !encoder.callees.is_empty() {
            return Err("contracts that call recursive functions are unsupported".to_string());
        }
        Ok((and([pre.safe, pre.value]), and([post.safe, post.value])))
    };
    let (pre, post) = encode(&mut encoder, &env)?;
    base.push_str(&encoder.definitions.join("\n"));
    let exists = |definitions: &str, condition: String| {
        let query = format!("{base}\n{definitions}\n(assert {condition})\n(check-sat)\n");
        match solve(solver, &query)?.as_str() {
            "sat" => Ok(true),
            "unsat" => Ok(false),
            _ => Err("influence check returned unknown or timed out".to_string()),
        }
    };
    let result_domain = if exists("", format!("(and {pre} (not {post}))"))? {
        "restricted"
    } else if exists("", pre.clone())? {
        "unrestricted"
    } else {
        return Ok(Advice {
            influence: BTreeMap::new(),
            result_domain: "no-admitted-inputs",
        });
    };
    let shared = encoder.definitions.len();
    let nodes = encoder.nodes;
    let mut influence = BTreeMap::new();
    for (i, (name, _)) in f.params.iter().enumerate() {
        let requires = f.requires.iter().any(|e| mentions(e, name));
        let ensures = f.ensures.iter().any(|e| mentions(e, name));
        if !requires && !ensures {
            influence.insert(name.clone(), "absent");
            continue;
        }
        let mut changed = env.clone();
        changed.insert(name.clone(), format!("q{i}"));
        encoder.definitions.truncate(shared);
        encoder.nodes = nodes;
        let (other_pre, other_post) = encode(&mut encoder, &changed)?;
        let definitions = encoder.definitions[shared..].join("\n");
        let admission = requires && exists(&definitions, format!("(distinct {pre} {other_pre})"))?;
        let results = ensures
            && exists(
                &definitions,
                format!("(and {pre} {other_pre} (distinct {post} {other_post}))"),
            )?;
        let effect = match (admission, results) {
            (true, true) => "both",
            (true, false) => "admission",
            (false, true) => "results",
            (false, false) => "irrelevant",
        };
        influence.insert(name.clone(), effect);
    }
    Ok(Advice {
        influence,
        result_domain,
    })
}
