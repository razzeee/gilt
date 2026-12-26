//! Paired-state append-only journal. See docs/durable-storage.md for assumptions.
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::{self, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Balances {
    pub sender: u64,
    pub recipient: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub id: String,
    pub amount: u64,
    pub authorized: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Outcome {
    pub balances: Balances,
    pub accepted: bool,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Payload {
    version: u32,
    sequence: u64,
    previous: String,
    request: Option<Request>,
    outcome: Outcome,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    payload: Payload,
    digest: String,
}

/// Injection points are after each step; errors can leave an uncertain commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    PendingCreated,
    PartialWrite,
    Written,
    FileSynced,
    Renamed,
    DirectorySynced,
}

pub const STAGES: [Stage; 6] = [
    Stage::PendingCreated,
    Stage::PartialWrite,
    Stage::Written,
    Stage::FileSynced,
    Stage::Renamed,
    Stage::DirectorySynced,
];

pub struct Store {
    directory: PathBuf,
    _lock: File,
    records: Vec<Record>,
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn hash(payload: &Payload) -> io::Result<String> {
    Ok(format!(
        "{:x}",
        Sha256::digest(serde_json::to_vec(payload)?)
    ))
}
fn valid_request(request: &Request) -> bool {
    !request.id.is_empty()
        && request.id.len() <= 128
        && request
            .id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}
pub fn transition(before: Balances, request: &Request) -> Outcome {
    let accepted = request.authorized
        && request.amount <= before.sender
        && request.amount <= u64::MAX - before.recipient;
    Outcome {
        balances: if accepted {
            Balances {
                sender: before.sender - request.amount,
                recipient: before.recipient + request.amount,
            }
        } else {
            before
        },
        accepted,
    }
}

impl Store {
    /// Directory must already exist and have durable provenance. Holds OS lock until dropped.
    pub fn open(directory: &Path) -> io::Result<Self> {
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(directory.join(".lock"))?;
        lock.lock()?;
        File::open(directory)?.sync_all()?;
        let mut names = Vec::new();
        for entry in fs::read_dir(directory)? {
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| invalid("non-UTF8 journal entry"))?;
            if name == ".lock" || name == ".pending" {
                continue;
            }
            if name.len() != 25
                || !name.ends_with(".json")
                || !name.as_bytes()[..20].iter().all(|b| b.is_ascii_digit())
            {
                return Err(invalid("unexpected journal entry"));
            }
            names.push(name);
        }
        names.sort();
        let mut records: Vec<Record> = Vec::new();
        let mut identities = BTreeSet::new();
        for (index, name) in names.iter().enumerate() {
            if *name != format!("{index:020}.json") {
                return Err(invalid("journal sequence gap"));
            }
            let path = directory.join(name);
            if fs::metadata(&path)?.len() > 16384 {
                return Err(invalid("oversized journal record"));
            }
            let record: Record = serde_json::from_slice(&fs::read(path)?)?;
            let p = &record.payload;
            if p.version != 1 || p.sequence != index as u64 || hash(p)? != record.digest {
                return Err(invalid("invalid journal digest/version/sequence"));
            }
            if let Some(previous) = records.last() {
                let request = p
                    .request
                    .as_ref()
                    .ok_or_else(|| invalid("missing request"))?;
                if p.previous != previous.digest
                    || !valid_request(request)
                    || !identities.insert(request.id.clone())
                    || p.outcome != transition(previous.payload.outcome.balances, request)
                {
                    return Err(invalid("invalid journal transition or duplicate request"));
                }
            } else if p.request.is_some() || !p.previous.is_empty() || p.outcome.accepted {
                return Err(invalid("invalid genesis record"));
            }
            records.push(record);
        }
        Ok(Self {
            directory: directory.into(),
            _lock: lock,
            records,
        })
    }

    pub fn initialize(mut self, balances: Balances) -> io::Result<Self> {
        if !self.records.is_empty() {
            return Err(invalid("store already initialized"));
        }
        self.publish(
            Payload {
                version: 1,
                sequence: 0,
                previous: String::new(),
                request: None,
                outcome: Outcome {
                    balances,
                    accepted: false,
                },
            },
            &mut |_| Ok(()),
        )?;
        Ok(self)
    }

    pub fn balances(&self) -> io::Result<Balances> {
        self.records
            .last()
            .map(|r| r.payload.outcome.balances)
            .ok_or_else(|| invalid("store is not initialized"))
    }

    /// Consumes the lock-owning handle: even on uncertain I/O failure, reuse requires recovery.
    pub fn transfer(self, request: Request) -> io::Result<Outcome> {
        self.transfer_with_fault(request, |_| Ok(()))
    }

    pub fn transfer_with_fault(
        mut self,
        request: Request,
        mut fault: impl FnMut(Stage) -> io::Result<()>,
    ) -> io::Result<Outcome> {
        if !valid_request(&request) {
            return Err(invalid("invalid request identity"));
        }
        for record in &self.records {
            if let Some(old) = &record.payload.request
                && old.id == request.id
            {
                return if old == &request {
                    Ok(record.payload.outcome.clone())
                } else {
                    Err(invalid("request identity reused with different parameters"))
                };
            }
        }
        let outcome = transition(self.balances()?, &request);
        let previous = self.records.last().unwrap().digest.clone();
        self.publish(
            Payload {
                version: 1,
                sequence: self.records.len() as u64,
                previous,
                request: Some(request),
                outcome: outcome.clone(),
            },
            &mut fault,
        )?;
        Ok(outcome)
    }

    fn publish(
        &mut self,
        payload: Payload,
        fault: &mut impl FnMut(Stage) -> io::Result<()>,
    ) -> io::Result<()> {
        let digest = hash(&payload)?;
        let record = Record { payload, digest };
        let bytes = serde_json::to_vec(&record)?;
        let pending = self.directory.join(".pending");
        let destination = self
            .directory
            .join(format!("{:020}.json", record.payload.sequence));
        if destination.exists() {
            return Err(invalid("committed record already exists"));
        }
        let mut file = File::create(&pending)?;
        fault(Stage::PendingCreated)?;
        let split = bytes.len() / 2;
        file.write_all(&bytes[..split])?;
        fault(Stage::PartialWrite)?;
        file.write_all(&bytes[split..])?;
        fault(Stage::Written)?;
        file.sync_all()?;
        fault(Stage::FileSynced)?;
        fs::rename(pending, destination)?;
        fault(Stage::Renamed)?;
        File::open(&self.directory)?.sync_all()?;
        fault(Stage::DirectorySynced)?;
        self.records.push(record);
        Ok(())
    }
}
