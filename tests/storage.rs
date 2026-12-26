use gilt::storage::{Balances, Request, STAGES, Stage, Store};
use std::{fs, io, process::Command};

fn initial() -> Balances {
    Balances {
        sender: 100,
        recipient: 20,
    }
}
fn request() -> Request {
    Request {
        id: "transfer-1".into(),
        amount: 30,
        authorized: true,
    }
}
fn setup() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    drop(
        Store::open(dir.path())
            .unwrap()
            .initialize(initial())
            .unwrap(),
    );
    dir
}

#[test]
fn every_io_boundary_recovers_and_retry_applies_once() {
    for stage in STAGES {
        let dir = setup();
        let result = Store::open(dir.path())
            .unwrap()
            .transfer_with_fault(request(), |at| {
                if at == stage {
                    Err(io::Error::other("injected interruption"))
                } else {
                    Ok(())
                }
            });
        assert!(result.is_err());
        let recovered = Store::open(dir.path()).unwrap();
        let committed = matches!(stage, Stage::Renamed | Stage::DirectorySynced);
        assert_eq!(
            recovered.balances().unwrap(),
            if committed {
                Balances {
                    sender: 70,
                    recipient: 50,
                }
            } else {
                initial()
            }
        );
        let outcome = recovered.transfer(request()).unwrap();
        assert_eq!(
            outcome.balances,
            Balances {
                sender: 70,
                recipient: 50
            }
        );
        assert_eq!(
            Store::open(dir.path())
                .unwrap()
                .transfer(request())
                .unwrap(),
            outcome
        );
        assert_eq!(
            Store::open(dir.path()).unwrap().balances().unwrap(),
            outcome.balances
        );
    }
}

#[test]
fn crash_child() {
    let Ok(path) = std::env::var("PROOF_STORAGE_CRASH_PATH") else {
        return;
    };
    let stage: usize = std::env::var("PROOF_STORAGE_CRASH_STAGE")
        .unwrap()
        .parse()
        .unwrap();
    Store::open(std::path::Path::new(&path))
        .unwrap()
        .transfer_with_fault(request(), |at| {
            if at == STAGES[stage] {
                std::process::exit(86);
            }
            Ok(())
        })
        .unwrap();
    panic!("crash injection was not reached");
}

#[test]
fn process_death_releases_lock_and_recovers_every_boundary() {
    for stage in 0..STAGES.len() {
        let dir = setup();
        let status = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "crash_child", "--nocapture"])
            .env("PROOF_STORAGE_CRASH_PATH", dir.path())
            .env("PROOF_STORAGE_CRASH_STAGE", stage.to_string())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(86));
        let outcome = Store::open(dir.path())
            .unwrap()
            .transfer(request())
            .unwrap();
        assert_eq!(
            outcome.balances,
            Balances {
                sender: 70,
                recipient: 50
            }
        );
    }
}

#[test]
fn rejection_and_identity_are_persistent() {
    let dir = setup();
    let denied = Request {
        authorized: false,
        ..request()
    };
    assert!(
        !Store::open(dir.path())
            .unwrap()
            .transfer(denied.clone())
            .unwrap()
            .accepted
    );
    assert!(
        Store::open(dir.path())
            .unwrap()
            .transfer(request())
            .is_err()
    );
    assert_eq!(
        Store::open(dir.path())
            .unwrap()
            .transfer(denied)
            .unwrap()
            .balances,
        initial()
    );
    for (id, amount) in [("too-large", 101), ("max", u64::MAX)] {
        assert!(
            !Store::open(dir.path())
                .unwrap()
                .transfer(Request {
                    id: id.into(),
                    amount,
                    authorized: true
                })
                .unwrap()
                .accepted
        );
    }
    let max = tempfile::tempdir().unwrap();
    let store = Store::open(max.path())
        .unwrap()
        .initialize(Balances {
            sender: 100,
            recipient: u64::MAX,
        })
        .unwrap();
    assert!(!store.transfer(request()).unwrap().accepted);
}

#[test]
fn corrupted_gapped_or_reordered_journal_fails_closed() {
    for mutation in 0..4 {
        let dir = setup();
        Store::open(dir.path())
            .unwrap()
            .transfer(request())
            .unwrap();
        let first = dir.path().join("00000000000000000000.json");
        let next = dir.path().join("00000000000000000001.json");
        match mutation {
            0 => {
                fs::write(next, b"{truncated").unwrap();
            }
            1 => {
                fs::remove_file(first).unwrap();
            }
            2 => {
                let text = fs::read_to_string(&next)
                    .unwrap()
                    .replace("\"sender\":70", "\"sender\":71");
                fs::write(next, text).unwrap();
            }
            _ => {
                fs::copy(next, dir.path().join("00000000000000000002.json")).unwrap();
            }
        }
        assert!(Store::open(dir.path()).is_err());
    }
}

#[test]
fn concurrent_writers_serialize_without_lost_updates() {
    let dir = setup();
    let mut threads = Vec::new();
    for index in 0..20 {
        let path = dir.path().to_owned();
        threads.push(std::thread::spawn(move || {
            Store::open(&path)
                .unwrap()
                .transfer(Request {
                    id: format!("parallel-{index}"),
                    amount: 1,
                    authorized: true,
                })
                .unwrap()
        }));
    }
    for thread in threads {
        assert!(thread.join().unwrap().accepted);
    }
    assert_eq!(
        Store::open(dir.path()).unwrap().balances().unwrap(),
        Balances {
            sender: 80,
            recipient: 40
        }
    );
}

#[test]
fn storage_policy_agrees_with_proved_recovery_model_at_boundaries() {
    use gilt::{
        engine::{self, Value},
        syntax,
    };
    let mut program = syntax::parse(include_str!("../examples/recovery.proof")).unwrap();
    engine::validate(&mut program).unwrap();
    for sender in [0, 1, 30, 100, u64::MAX] {
        for recipient in [0, 1, 20, u64::MAX - 1, u64::MAX] {
            for amount in [0, 1, 30, 101, u64::MAX] {
                for authorized in [false, true] {
                    let actual = gilt::storage::transition(
                        Balances { sender, recipient },
                        &Request {
                            id: "boundary".into(),
                            amount,
                            authorized,
                        },
                    );
                    for (name, expected) in [
                        ("debit", actual.balances.sender),
                        ("credit", actual.balances.recipient),
                    ] {
                        let mut env = std::collections::BTreeMap::from([
                            ("sender".into(), Value::Number(sender.into())),
                            ("recipient".into(), Value::Number(recipient.into())),
                            ("amount".into(), Value::Number(amount.into())),
                            ("authorized".into(), Value::Bool(authorized)),
                        ]);
                        let function = program.functions.iter().find(|f| f.name == name).unwrap();
                        assert_eq!(
                            engine::execute(function, &mut env, &program).unwrap(),
                            Value::Number(expected.into())
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn semantic_corruption_is_rejected_even_with_recomputed_checksum() {
    use sha2::{Digest, Sha256};
    let dir = setup();
    Store::open(dir.path())
        .unwrap()
        .transfer(request())
        .unwrap();
    let path = dir.path().join("00000000000000000001.json");
    let original = fs::read_to_string(&path).unwrap();
    let mut corrupted = original.replace("\"sender\":70", "\"sender\":71");
    assert_ne!(original, corrupted);
    let value: serde_json::Value = serde_json::from_str(&original).unwrap();
    let old_digest = value["digest"].as_str().unwrap();
    let payload = &corrupted["{\"payload\":".len()..corrupted.rfind(",\"digest\":").unwrap()];
    let digest = format!("{:x}", Sha256::digest(payload.as_bytes()));
    corrupted = corrupted.replace(old_digest, &digest);
    fs::write(path, corrupted).unwrap();
    let error = Store::open(dir.path()).err().unwrap();
    assert!(error.to_string().contains("transition"));
}
