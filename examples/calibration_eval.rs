//! Trusted stdin driver for the comparative benchmark; not part of the language.
use gilt::{
    engine::{self, Value},
    syntax::{self, Type},
};
use std::{
    collections::BTreeMap,
    io::{self, BufRead},
};

fn main() {
    let source = std::fs::read_to_string(std::env::args().nth(1).unwrap()).unwrap();
    let mut program = syntax::parse(&source).unwrap();
    engine::validate(&mut program).unwrap();
    let function = program
        .functions
        .iter()
        .find(|f| f.name == "candidate")
        .unwrap();
    for line in io::stdin().lock().lines() {
        let line = line.unwrap();
        let parts = line.split_whitespace().collect::<Vec<_>>();
        assert_eq!(parts.len(), function.params.len());
        let mut env = BTreeMap::new();
        for ((name, ty), value) in function.params.iter().zip(parts) {
            env.insert(
                name.clone(),
                match ty {
                    Type::Bool => Value::Bool(value.parse().unwrap()),
                    Type::U64 | Type::U8 => Value::Number(value.parse::<u64>().unwrap().into()),
                    Type::I8
                    | Type::I16
                    | Type::I32
                    | Type::I64
                    | Type::U16
                    | Type::U32
                    | Type::String
                    | Type::F32
                    | Type::F64
                    | Type::Decimal
                    | Type::Int
                    | Type::Option(_)
                    | Type::Result(..)
                    | Type::Enum(_)
                    | Type::Record(_) => {
                        panic!("unsupported entry type")
                    }
                },
            );
        }
        match engine::execute(function, &mut env, &program) {
            Ok(value) => println!("{}", serde_json::to_string(&value).unwrap()),
            Err(error) => {
                eprintln!("{}: {}", error.code, error.message);
                std::process::exit(1);
            }
        }
    }
}
