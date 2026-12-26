use crate::{baseline, engine, symbolic, syntax::Program};
use std::collections::BTreeMap;

pub(super) fn keys(program: &Program) -> BTreeMap<&str, String> {
    let contracts = baseline::snapshot(program).functions;
    let mut keys = BTreeMap::new();
    for index in symbolic::dependency_order(program) {
        let function = &program.functions[index];
        let callees = engine::dependencies(function);
        let inputs = (
            &function.name,
            &contracts[&function.name],
            function.body.to_string(),
            callees
                .iter()
                .map(|name| &keys[name.as_str()])
                .collect::<Vec<_>>(),
        );
        let key = baseline::hash(serde_json::to_vec(&inputs).unwrap());
        keys.insert(function.name.as_str(), key);
    }
    keys
}
