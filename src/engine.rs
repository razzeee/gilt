use crate::{
    Diagnostic, Report,
    syntax::{Expr, Function, Kind, Program, Type},
};
use num_bigint::BigInt;
use num_traits::{ToPrimitive, Zero};
use serde::{Serialize, Serializer};
use std::collections::{BTreeMap, BTreeSet};

pub const MAX_CASES: usize = 65_536;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    Number(BigInt),
    Bool(bool),
}

impl Serialize for Value {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Self::Bool(b) => serializer.serialize_bool(*b),
            Self::Number(n) => match n.to_u64() {
                Some(n) => serializer.serialize_u64(n),
                None => serializer.serialize_str(&n.to_string()),
            },
        }
    }
}

pub type Env = BTreeMap<String, Value>;

#[derive(Debug, Serialize)]
pub struct FunctionResult {
    pub name: String,
    pub status: &'static str,
    pub total_inputs: usize,
    pub admitted_inputs: usize,
}

fn error(expr: &Expr, code: &str, message: impl Into<String>) -> Diagnostic {
    Diagnostic::new(code, message, expr.start, expr.end)
}

fn merge(a: Type, b: Type) -> Option<Type> {
    if a == b {
        Some(a)
    } else if a == Type::Int && b != Type::Bool {
        Some(b)
    } else if b == Type::Int && a != Type::Bool {
        Some(a)
    } else {
        None
    }
}

fn infer(
    expr: &mut Expr,
    env: &BTreeMap<String, Type>,
    program: &Program,
    spec: bool,
) -> Result<Type, Diagnostic> {
    let start = expr.start;
    let end = expr.end;
    let mismatch = || {
        Diagnostic::new(
            "type",
            "incompatible expression types (no implicit integer-width conversions)",
            start,
            end,
        )
    };
    let ty = match &mut expr.kind {
        Kind::Number(_) => Type::Int,
        Kind::Bool(_) => Type::Bool,
        Kind::Name(name) => {
            let ty = env.get(name).copied().ok_or_else(|| {
                Diagnostic::new("name", format!("unknown variable `{name}`"), start, end)
            })?;
            if spec && ty != Type::Bool {
                Type::Int
            } else {
                ty
            }
        }
        Kind::Not(inner) => {
            if infer(inner, env, program, spec)? != Type::Bool {
                return Err(mismatch());
            }
            Type::Bool
        }
        Kind::Binary(op, a, b) => {
            let ty = merge(infer(a, env, program, spec)?, infer(b, env, program, spec)?)
                .ok_or_else(mismatch)?;
            match op.as_str() {
                "==" | "!=" => Type::Bool,
                "&&" | "||" if ty == Type::Bool => Type::Bool,
                "<" | "<=" | ">" | ">=" if ty != Type::Bool => Type::Bool,
                "+" | "-" | "*" | "/" | "%" if ty != Type::Bool => ty,
                _ => return Err(mismatch()),
            }
        }
        Kind::If(c, a, b) => {
            if infer(c, env, program, spec)? != Type::Bool {
                return Err(mismatch());
            }
            merge(infer(a, env, program, spec)?, infer(b, env, program, spec)?)
                .ok_or_else(mismatch)?
        }
        Kind::Call(name, args) => {
            let function = program
                .functions
                .iter()
                .find(|f| f.name == *name)
                .ok_or_else(|| {
                    Diagnostic::new("name", format!("unknown function `{name}`"), start, end)
                })?;
            if args.len() != function.params.len() {
                return Err(mismatch());
            }
            for (arg, (_, expected)) in args.iter_mut().zip(&function.params) {
                if merge(infer(arg, env, program, spec)?, *expected).is_none() {
                    return Err(mismatch());
                }
            }
            if spec && function.returns != Type::Bool {
                Type::Int
            } else {
                function.returns
            }
        }
    };
    expr.ty = Some(ty);
    Ok(ty)
}

fn resolve(
    expr: &mut Expr,
    expected: Type,
    program: &Program,
    spec: bool,
) -> Result<(), Diagnostic> {
    let inferred = expr.ty.unwrap();
    let ty = if inferred == Type::Int && !spec {
        if expected == Type::Int {
            Type::U8
        } else {
            expected
        }
    } else {
        inferred
    };
    expr.ty = Some(ty);
    match &mut expr.kind {
        Kind::Number(n) => {
            if !spec && ty.maximum().is_some_and(|max| *n > max) {
                return Err(error(
                    expr,
                    "type",
                    format!("integer literal does not fit {ty}"),
                ));
            }
        }
        Kind::Not(inner) => resolve(inner, Type::Bool, program, spec)?,
        Kind::Binary(op, a, b) => {
            let operand = if ["+", "-", "*", "/", "%"].contains(&op.as_str()) {
                ty
            } else {
                merge(a.ty.unwrap(), b.ty.unwrap()).unwrap()
            };
            resolve(a, operand, program, spec)?;
            resolve(b, operand, program, spec)?;
        }
        Kind::If(c, a, b) => {
            resolve(c, Type::Bool, program, spec)?;
            resolve(a, ty, program, spec)?;
            resolve(b, ty, program, spec)?;
        }
        Kind::Call(name, args) => {
            let function = program.functions.iter().find(|f| f.name == *name).unwrap();
            for (arg, (_, expected)) in args.iter_mut().zip(&function.params) {
                resolve(arg, *expected, program, spec)?;
            }
        }
        _ => (),
    }
    Ok(())
}

fn typed(
    expr: &mut Expr,
    env: &BTreeMap<String, Type>,
    program: &Program,
    spec: bool,
    expected: Type,
) -> Result<(), Diagnostic> {
    if merge(infer(expr, env, program, spec)?, expected) != Some(expected) {
        return Err(error(
            expr,
            "type",
            "expression does not match its required type",
        ));
    }
    resolve(expr, expected, program, spec)
}

fn calls(expr: &Expr, result: &mut BTreeSet<String>) {
    match &expr.kind {
        Kind::Call(name, args) => {
            result.insert(name.clone());
            for arg in args {
                calls(arg, result);
            }
        }
        Kind::Binary(_, a, b) => {
            calls(a, result);
            calls(b, result);
        }
        Kind::If(c, a, b) => {
            calls(c, result);
            calls(a, result);
            calls(b, result);
        }
        Kind::Not(e) => calls(e, result),
        _ => (),
    }
}

pub fn dependencies(function: &Function) -> BTreeSet<String> {
    let mut result = BTreeSet::new();
    calls(&function.body, &mut result);
    for expr in function.requires.iter().chain(&function.ensures) {
        calls(expr, &mut result);
    }
    result
}

fn acyclic(program: &Program) -> Result<(), Diagnostic> {
    fn visit(
        index: usize,
        program: &Program,
        states: &mut [u8],
        heights: &mut [usize],
        depth: usize,
    ) -> Result<usize, Diagnostic> {
        let function = &program.functions[index];
        if states[index] == 1 || depth + heights[index] > 64 {
            return Err(error(
                &function.body,
                "unsupported",
                "recursive calls or call depth above 64 are not supported",
            ));
        }
        if states[index] == 2 {
            return Ok(heights[index]);
        }
        states[index] = 1;
        let mut dependencies = BTreeSet::new();
        calls(&function.body, &mut dependencies);
        for expr in function.requires.iter().chain(&function.ensures) {
            calls(expr, &mut dependencies);
        }
        for name in dependencies {
            let next = program
                .functions
                .iter()
                .position(|f| f.name == name)
                .unwrap();
            heights[index] =
                heights[index].max(1 + visit(next, program, states, heights, depth + 1)?);
        }
        if depth + heights[index] > 64 {
            return Err(error(
                &function.body,
                "unsupported",
                "call depth above 64 is not supported",
            ));
        }
        states[index] = 2;
        Ok(heights[index])
    }
    let mut states = vec![0; program.functions.len()];
    let mut heights = vec![0; program.functions.len()];
    for index in 0..program.functions.len() {
        visit(index, program, &mut states, &mut heights, 0)?;
    }
    Ok(())
}

pub fn validate(program: &mut Program) -> Result<(), Diagnostic> {
    let _validate = crate::profile::span("typecheck");
    let signatures = program.clone();
    let mut names = BTreeSet::new();
    for function in &mut program.functions {
        if !names.insert(function.name.clone()) {
            return Err(error(&function.body, "name", "duplicate function name"));
        }
        let mut env = BTreeMap::new();
        for (name, ty) in &function.params {
            if env.insert(name.clone(), *ty).is_some() {
                return Err(error(&function.body, "name", "duplicate parameter name"));
            }
        }
        for expr in &mut function.requires {
            typed(expr, &env, &signatures, true, Type::Bool)?;
        }
        typed(
            &mut function.body,
            &env,
            &signatures,
            false,
            function.returns,
        )?;
        env.insert("result".into(), function.returns);
        for expr in &mut function.ensures {
            typed(expr, &env, &signatures, true, Type::Bool)?;
        }
    }
    let mut names = BTreeSet::new();
    for test in &mut program.tests {
        if !names.insert(test.name.clone()) {
            return Err(error(&test.body, "name", "duplicate test name"));
        }
        typed(
            &mut test.body,
            &BTreeMap::new(),
            &signatures,
            false,
            Type::Bool,
        )?;
    }
    acyclic(program)
}

pub fn eval(expr: &Expr, env: &Env, program: &Program, spec: bool) -> Result<Value, Diagnostic> {
    Budget::new().eval(expr, env, program, spec)
}

pub fn admitted(function: &Function, env: &Env, program: &Program) -> Result<bool, Diagnostic> {
    Budget::new().admitted(function, env, program)
}

pub fn execute(function: &Function, env: &mut Env, program: &Program) -> Result<Value, Diagnostic> {
    Budget::new().execute(function, env, program)
}

pub(crate) fn replay(function: &Function, inputs: &Env, program: &Program) -> Option<Diagnostic> {
    let mut budget = Budget::new();
    match budget.admitted(function, inputs, program) {
        Err(e) => Some(e),
        Ok(true) => budget.execute(function, &mut inputs.clone(), program).err(),
        Ok(false) => None,
    }
}

fn boolean(value: Value, expr: &Expr) -> Result<bool, Diagnostic> {
    match value {
        Value::Bool(b) => Ok(b),
        _ => Err(error(expr, "type", "expected boolean")),
    }
}

struct Budget(usize);

impl Budget {
    fn new() -> Self {
        Self(100_000)
    }

    fn eval(
        &mut self,
        expr: &Expr,
        env: &Env,
        program: &Program,
        spec: bool,
    ) -> Result<Value, Diagnostic> {
        if self.0 == 0 {
            return Err(error(
                expr,
                "execution-limit",
                "interpreter exceeded 100000 expression evaluations",
            ));
        }
        self.0 -= 1;
        match &expr.kind {
            Kind::Number(n) => Ok(Value::Number(n.clone())),
            Kind::Bool(b) => Ok(Value::Bool(*b)),
            Kind::Name(name) => env
                .get(name)
                .cloned()
                .ok_or_else(|| error(expr, "name", "unknown variable")),
            Kind::Not(inner) => Ok(Value::Bool(!boolean(
                self.eval(inner, env, program, spec)?,
                inner,
            )?)),
            Kind::If(c, a, b) => {
                let selected = if boolean(self.eval(c, env, program, spec)?, c)? {
                    a
                } else {
                    b
                };
                self.eval(selected, env, program, spec)
            }
            Kind::Binary(op, a, b) => {
                let lhs = self.eval(a, env, program, spec)?;
                if op == "&&" && lhs == Value::Bool(false) {
                    return Ok(Value::Bool(false));
                }
                if op == "||" && lhs == Value::Bool(true) {
                    return Ok(Value::Bool(true));
                }
                let rhs = self.eval(b, env, program, spec)?;
                if op == "==" {
                    return Ok(Value::Bool(lhs == rhs));
                }
                if op == "!=" {
                    return Ok(Value::Bool(lhs != rhs));
                }
                match (lhs, rhs) {
                    (Value::Bool(a), Value::Bool(b)) => match op.as_str() {
                        "&&" => Ok(Value::Bool(a && b)),
                        "||" => Ok(Value::Bool(a || b)),
                        _ => Err(error(expr, "type", "invalid boolean operator")),
                    },
                    (Value::Number(a), Value::Number(b)) => {
                        match op.as_str() {
                            "<" => return Ok(Value::Bool(a < b)),
                            "<=" => return Ok(Value::Bool(a <= b)),
                            ">" => return Ok(Value::Bool(a > b)),
                            ">=" => return Ok(Value::Bool(a >= b)),
                            _ => (),
                        }
                        let value = match op.as_str() {
                            "+" => a + b,
                            "-" => a - b,
                            "*" => a * b,
                            "/" if !b.is_zero() => a / b,
                            "%" if !b.is_zero() => a % b,
                            "/" | "%" => {
                                let code = if spec {
                                    "spec-arithmetic"
                                } else {
                                    "arithmetic"
                                };
                                return Err(error(
                                    expr,
                                    code,
                                    format!("the divisor in `{a} {op} {b}` is zero"),
                                ));
                            }
                            _ => return Err(error(expr, "type", "invalid numeric operator")),
                        };
                        if !spec
                            && let Some(ty) = expr.ty
                            && let Some(max) = ty.maximum()
                            && (value < BigInt::zero() || value > max)
                        {
                            return Err(error(
                                expr,
                                "arithmetic",
                                format!(
                                    "this expression evaluates to {value}, but `{ty}` can only hold values from 0 to {max}"
                                ),
                            ));
                        }
                        Ok(Value::Number(value))
                    }
                    _ => Err(error(expr, "type", "invalid operand types")),
                }
            }
            Kind::Call(name, args) => {
                let function = program.functions.iter().find(|f| f.name == *name).unwrap();
                let mut arguments = Env::new();
                for (arg, (name, ty)) in args.iter().zip(&function.params) {
                    let value = self.eval(arg, env, program, spec)?;
                    if let Value::Number(n) = &value
                        && ty
                            .maximum()
                            .is_some_and(|max| *n < BigInt::zero() || *n > max)
                    {
                        return Err(error(
                            expr,
                            "argument-range",
                            "function argument is outside its declared type",
                        ));
                    }
                    arguments.insert(name.clone(), value);
                }
                if !self.admitted(function, &arguments, program)? {
                    return Err(error(
                        expr,
                        "precondition",
                        format!("call to `{name}` violates its precondition"),
                    ));
                }
                self.execute(function, &mut arguments, program)
            }
        }
    }

    fn admitted(
        &mut self,
        function: &Function,
        env: &Env,
        program: &Program,
    ) -> Result<bool, Diagnostic> {
        for expr in &function.requires {
            if !boolean(self.eval(expr, env, program, true)?, expr)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn execute(
        &mut self,
        function: &Function,
        env: &mut Env,
        program: &Program,
    ) -> Result<Value, Diagnostic> {
        let (body, branch) = match &function.body.kind {
            Kind::If(guard, yes, no) => {
                let condition = boolean(self.eval(guard, env, program, false)?, guard)?;
                let selected = if condition { yes } else { no };
                (selected.as_ref(), Some((guard, condition)))
            }
            _ => (&function.body, None),
        };
        let value = self.eval(body, env, program, false)?;
        env.insert("result".into(), value.clone());
        for expr in &function.ensures {
            if !boolean(self.eval(expr, env, program, true)?, expr)? {
                let mut failure = error(
                    expr,
                    "postcondition",
                    format!("postcondition of `{}` does not hold", function.name),
                );
                if let Some((guard, condition)) = branch {
                    failure.branch = Some(Box::new(crate::Branch {
                        guard: guard.start..guard.end,
                        condition,
                        selected: body.start..body.end,
                        result: value,
                    }));
                }
                return Err(failure);
            }
        }
        Ok(value)
    }
}

pub fn verify(program: &Program, report: &mut Report) {
    let _verify = crate::profile::span("exhaustive.verify");
    for function in &program.functions {
        let total = function
            .params
            .iter()
            .try_fold(1usize, |n, (_, t)| match t {
                Type::U8 => n.checked_mul(256),
                Type::Bool => n.checked_mul(2),
                _ => None,
            });
        let Some(total) = total.filter(|n| *n <= MAX_CASES) else {
            report.functions.push(FunctionResult {
                name: function.name.clone(),
                status: "inconclusive",
                total_inputs: total.unwrap_or(usize::MAX),
                admitted_inputs: 0,
            });
            report.fail(error(&function.body, "verification-limit", format!("`{}` exceeds the {MAX_CASES}-input exhaustive verification limit; use `gilt prove` for symbolic verification", function.name)));
            continue;
        };
        let mut result = FunctionResult {
            name: function.name.clone(),
            status: "verified",
            total_inputs: total,
            admitted_inputs: 0,
        };
        let mut env = Env::new();
        for (name, ty) in &function.params {
            let initial = if *ty == Type::U8 {
                Value::Number(BigInt::zero())
            } else {
                Value::Bool(false)
            };
            env.insert(name.clone(), initial);
        }
        for index in 0..total {
            if index != 0 {
                let mut remaining = index;
                for (name, ty) in &function.params {
                    let radix = if *ty == Type::U8 { 256 } else { 2 };
                    let digit = remaining % radix;
                    *env.get_mut(name).unwrap() = if *ty == Type::U8 {
                        Value::Number(digit.into())
                    } else {
                        Value::Bool(digit != 0)
                    };
                    if digit != 0 {
                        break;
                    }
                    remaining /= radix;
                }
            }
            let outcome = admitted(function, &env, program).and_then(|allowed| {
                if allowed {
                    result.admitted_inputs += 1;
                    execute(function, &mut env, program)?;
                }
                Ok(())
            });
            if let Err(mut diagnostic) = outcome {
                if diagnostic.code == "execution-limit" {
                    result.status = "inconclusive";
                } else {
                    env.remove("result");
                    diagnostic.counterexample = Some(env);
                    result.status = "failed";
                }
                report.fail(diagnostic);
                break;
            }
        }
        if result.status == "verified" && result.admitted_inputs == 0 {
            result.status = "failed";
            report.fail(error(
                &function.body,
                "vacuous-contract",
                format!(
                    "`{}` admits no inputs; refusing vacuous verification",
                    function.name
                ),
            ));
        }
        report.functions.push(result);
    }
}

pub fn run_tests(program: &Program, report: &mut Report) {
    let _tests = crate::profile::span("test");
    crate::profile::count("tests", program.tests.len());
    for test in &program.tests {
        match eval(&test.body, &Env::new(), program, false) {
            Ok(Value::Bool(true)) => report.tests_passed += 1,
            Ok(_) => report.fail(error(
                &test.body,
                "test-failed",
                format!("test `{}` failed", test.name),
            )),
            Err(mut e) => {
                e.message = format!("test `{}`: {}", test.name, e.message);
                report.fail(e);
            }
        }
    }
}

pub fn lint(program: &Program) -> Vec<Diagnostic> {
    let mut diagnostics = Vec::new();
    for function in &program.functions {
        if function.ensures.is_empty() {
            diagnostics.push(error(&function.body, "missing-postcondition", format!("`{}` specifies no functional guarantee; verification checks runtime safety only", function.name)));
        }
        for expr in &function.ensures {
            if matches!(expr.kind, Kind::Bool(true)) {
                diagnostics.push(error(
                    expr,
                    "trivial-postcondition",
                    "`ensures true` imposes no functional guarantee",
                ));
            }
        }
    }
    diagnostics
}
