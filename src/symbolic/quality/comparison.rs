use super::{
    Env, Function, Program, Serialize, Solver, Value, domain, encoder, engine, model, range,
    satisfiable, syntax,
};

#[derive(Serialize)]
#[serde(tag = "status", rename_all = "kebab-case")]
pub enum Comparison {
    LostInput {
        inputs: Env,
    },
    NewResult {
        inputs: Env,
        result: Value,
    },
    Compatible,
    Equivalent,
    InvalidContract {
        revision: &'static str,
        reason: &'static str,
        #[serde(skip_serializing_if = "Option::is_none")]
        inputs: Option<Env>,
        #[serde(skip_serializing_if = "Option::is_none")]
        result: Option<Value>,
    },
    Incomplete {
        reason: String,
    },
}

impl Comparison {
    pub fn preserves(&self) -> bool {
        matches!(self, Self::Compatible | Self::Equivalent)
    }
}

pub fn compare(old: &str, new: &str, name: &str, solver: &str) -> Comparison {
    check(old, new, name, &Solver::new(solver))
        .unwrap_or_else(|reason| Comparison::Incomplete { reason })
}

fn revision(source: &str) -> Result<Program, String> {
    let mut program = syntax::parse(source).map_err(|e| e.message)?;
    engine::validate(&mut program).map_err(|e| e.message)?;
    program
        .require_builtin_types("contract comparison")
        .map_err(|e| e.message)?;
    Ok(program)
}

fn function<'a>(program: &'a Program, name: &str) -> Result<&'a Function, String> {
    program
        .functions
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| format!("missing function {name}"))
}

fn check(old: &str, new: &str, name: &str, solver: &Solver) -> Result<Comparison, String> {
    let old = revision(old).map_err(|e| format!("old: {e}"))?;
    let new = revision(new).map_err(|e| format!("new: {e}"))?;
    let a = function(&old, name)?;
    let b = function(&new, name)?;
    if a.params != b.params || a.returns != b.returns || a.decreases != b.decreases {
        return Err("changed function signature or decreases clause".into());
    }
    let (base, mut env, sort) = domain(a);
    let mut enc = encoder(&old);
    let before = enc.contracts(&a.requires, &env)?;
    enc.program = &new;
    let after = enc.contracts(&b.requires, &env)?;
    enc.result_sort = Some(sort);
    env.insert("result".into(), "r".into());
    let revised = enc.contracts(&b.ensures, &env)?;
    enc.program = &old;
    let original = enc.contracts(&a.ensures, &env)?;
    if !enc.callees.is_empty() {
        return Err("contracts that call recursive functions are unsupported".into());
    }
    let n = a.params.len();
    let bounds = range("r", a.returns);
    let base = format!(
        "{base}{}\n(declare-const p{n} {sort})\n(define-fun r () {sort} p{n})\n(assert {bounds})\n",
        enc.definitions.join("\n")
    );
    let query = |condition: String| format!("{base}(assert {condition})\n(check-sat)\n");
    let mut params = a.params.clone();
    params.push(("result".into(), a.returns));
    for (revision, pre, post) in [("old", &before, &original), ("new", &after, &revised)] {
        let invalid = |reason, inputs, result| Comparison::InvalidContract {
            revision,
            reason,
            inputs,
            result,
        };
        let admitted = &pre.value;
        let unsafe_pre = query(format!("(not {})", pre.safe));
        if satisfiable(solver, &unsafe_pre, &format!("{revision} requires safety"))? {
            let (inputs, _) = model(&old, solver, &unsafe_pre, &a.params)?;
            return Ok(invalid("unsafe requires", Some(inputs), None));
        }
        if !satisfiable(
            solver,
            &query(admitted.clone()),
            &format!("{revision} admission"),
        )? {
            return Ok(invalid("empty domain", None, None));
        }
        let unsafe_post = query(format!("(and {admitted} (not {}))", post.safe));
        if satisfiable(solver, &unsafe_post, &format!("{revision} ensures safety"))? {
            let (mut inputs, _) = model(&old, solver, &unsafe_post, &params)?;
            let result = inputs.remove("result");
            return Ok(invalid("unsafe ensures", Some(inputs), result));
        }
        let missing = query(format!(
            "(and {admitted} (forall ((r {sort})) (=> {bounds} (not {}))))",
            post.value
        ));
        if satisfiable(solver, &missing, &format!("{revision} existence"))? {
            let (inputs, _) = model(&old, solver, &missing, &a.params)?;
            return Ok(invalid("no result", Some(inputs), None));
        }
    }
    let lost = query(format!("(and {} (not {}))", before.value, after.value));
    if satisfiable(solver, &lost, "admission")? {
        let (inputs, _) = model(&old, solver, &lost, &a.params)?;
        if !engine::admitted(a, &inputs, &old).map_err(|e| e.message)?
            || engine::admitted(b, &inputs, &new).map_err(|e| e.message)?
        {
            return Err("lost input failed replay".into());
        }
        return Ok(Comparison::LostInput { inputs });
    }
    let added = query(format!(
        "(and {} {} (not {}))",
        before.value, revised.value, original.value
    ));
    if satisfiable(solver, &added, "results")? {
        let (mut inputs, _) = model(&old, solver, &added, &params)?;
        let result = inputs.remove("result").unwrap();
        if !engine::admitted(a, &inputs, &old).map_err(|e| e.message)?
            || !engine::admitted(b, &inputs, &new).map_err(|e| e.message)?
        {
            return Err("new result needs an input admitted by both revisions".into());
        }
        let mut values = inputs.clone();
        values.insert("result".into(), result.clone());
        if permits(&old, a, &values)? || !permits(&new, b, &values)? {
            return Err("new result failed replay".into());
        }
        return Ok(Comparison::NewResult { inputs, result });
    }
    let reverse = query(format!(
        "(and {} (or (not {}) (and {} (not {}))))",
        after.value, before.value, original.value, revised.value
    ));
    if satisfiable(solver, &reverse, "reverse implication")? {
        Ok(Comparison::Compatible)
    } else {
        Ok(Comparison::Equivalent)
    }
}

fn permits(program: &Program, f: &Function, env: &Env) -> Result<bool, String> {
    for expr in &f.ensures {
        if engine::eval(expr, env, program, true).map_err(|e| e.message)? != Value::Bool(true) {
            return Ok(false);
        }
    }
    Ok(true)
}
