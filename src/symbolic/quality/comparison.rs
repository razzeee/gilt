use super::{
    Env, Function, Program, Serialize, Solver, Value, domain, encoder, engine, model, range,
    satisfiable, syntax,
};
use crate::Diagnostic;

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
        #[serde(skip_serializing_if = "Option::is_none")]
        revision: Option<&'static str>,
        #[serde(skip_serializing_if = "Option::is_none")]
        diagnostic: Option<Box<Diagnostic>>,
    },
}

impl Comparison {
    pub fn invalid(revision: &'static str, d: Diagnostic) -> Self {
        Self::Incomplete {
            reason: format!("{revision}: {}", d.message),
            revision: Some(revision),
            diagnostic: Some(Box::new(d)),
        }
    }

    pub fn preserves(&self) -> bool {
        matches!(self, Self::Compatible | Self::Equivalent)
    }
}

pub fn compare(old: &str, new: &str, name: &str, solver: &str) -> Comparison {
    let old = match revision(old) {
        Ok(p) => p,
        Err(d) => return Comparison::invalid("old", d),
    };
    let new = match revision(new) {
        Ok(p) => p,
        Err(d) => return Comparison::invalid("new", d),
    };
    check(&old, &new, name, &Solver::new(solver)).unwrap_or_else(|reason| Comparison::Incomplete {
        reason,
        revision: None,
        diagnostic: None,
    })
}

fn revision(source: &str) -> Result<Program, Diagnostic> {
    let mut program = syntax::parse(source)?;
    engine::validate(&mut program)?;
    program.require_builtin_types("contract comparison")?;
    program.reject_uncompiled_integers("contract comparison")?;
    Ok(program)
}

fn function<'a>(program: &'a Program, name: &str) -> Result<&'a Function, String> {
    program
        .functions
        .iter()
        .find(|f| f.name == name)
        .ok_or_else(|| format!("missing function {name}"))
}

fn check(old: &Program, new: &Program, name: &str, solver: &Solver) -> Result<Comparison, String> {
    let old_function = function(old, name)?;
    let new_function = function(new, name)?;
    if old_function.params != new_function.params
        || old_function.returns != new_function.returns
        || old_function.decreases != new_function.decreases
    {
        return Err("changed function signature or decreases clause".into());
    }
    let (base, mut env, sort) = domain(old_function);
    let mut enc = encoder(old);
    let before = enc.contracts(&old_function.requires, &env)?;
    enc.program = new;
    let after = enc.contracts(&new_function.requires, &env)?;
    enc.result_sort = Some(sort);
    env.insert("result".into(), "r".into());
    let revised = enc.contracts(&new_function.ensures, &env)?;
    enc.program = old;
    let original = enc.contracts(&old_function.ensures, &env)?;
    if !enc.callees.is_empty() {
        return Err("contracts that call recursive functions are unsupported".into());
    }
    let n = old_function.params.len();
    let bounds = range("r", old_function.returns);
    let base = format!(
        "{base}{}\n(declare-const p{n} {sort})\n(define-fun r () {sort} p{n})\n(assert {bounds})\n",
        enc.definitions.join("\n")
    );
    let query = |condition: String| format!("{base}(assert {condition})\n(check-sat)\n");
    let mut params = old_function.params.clone();
    params.push(("result".into(), old_function.returns));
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
            let (inputs, _) = model(old, solver, &unsafe_pre, &old_function.params)?;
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
            let (mut inputs, _) = model(old, solver, &unsafe_post, &params)?;
            let result = inputs.remove("result");
            return Ok(invalid("unsafe ensures", Some(inputs), result));
        }
        let missing = query(format!(
            "(and {admitted} (forall ((r {sort})) (=> {bounds} (not {}))))",
            post.value
        ));
        if satisfiable(solver, &missing, &format!("{revision} existence"))? {
            let (inputs, _) = model(old, solver, &missing, &old_function.params)?;
            return Ok(invalid("no result", Some(inputs), None));
        }
    }
    let lost = query(format!("(and {} (not {}))", before.value, after.value));
    if satisfiable(solver, &lost, "admission")? {
        let (inputs, _) = model(old, solver, &lost, &old_function.params)?;
        if !engine::admitted(old_function, &inputs, old).map_err(|e| e.message)?
            || engine::admitted(new_function, &inputs, new).map_err(|e| e.message)?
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
        let (mut inputs, _) = model(old, solver, &added, &params)?;
        let result = inputs.remove("result").unwrap();
        if !engine::admitted(old_function, &inputs, old).map_err(|e| e.message)?
            || !engine::admitted(new_function, &inputs, new).map_err(|e| e.message)?
        {
            return Err("new result needs an input admitted by both revisions".into());
        }
        let mut values = inputs.clone();
        values.insert("result".into(), result.clone());
        if failing_clause(old, old_function, &values)?.is_none()
            || failing_clause(new, new_function, &values)?.is_some()
        {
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

pub(super) fn failing_clause<'a>(
    program: &Program,
    f: &'a Function,
    env: &Env,
) -> Result<Option<&'a super::Expr>, String> {
    for expr in &f.ensures {
        if engine::eval(expr, env, program, true).map_err(|e| e.message)? != Value::Bool(true) {
            return Ok(Some(expr));
        }
    }
    Ok(None)
}
