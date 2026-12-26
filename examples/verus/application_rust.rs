#[path = "accounts_rust.rs"]
mod accounts;

pub use accounts::{Account, Transfer};

pub struct Request {
    pub id: u128,
    pub transfer: Transfer,
}

pub struct State {
    pub accounts: Vec<Account>,
    pub history: Vec<Request>,
}

pub fn lookup(history: &Vec<Request>, id: u128) -> usize {
    let mut i = 0;
    while i < history.len() {
        if history[i].id == id {
            return i;
        }
        i += 1;
    }
    i
}

pub fn copy_request(request: &Request) -> Request {
    Request {
        id: request.id,
        transfer: Transfer {
            debit: request.transfer.debit,
            credit: request.transfer.credit,
            ledger: request.transfer.ledger,
            amount: request.transfer.amount,
        },
    }
}

pub fn compare(old: &Request, new: &Request) -> u8 {
    if old.transfer.debit != new.transfer.debit {
        7
    } else if old.transfer.credit != new.transfer.credit {
        8
    } else if old.transfer.ledger != new.transfer.ledger {
        9
    } else if old.transfer.amount != new.transfer.amount {
        10
    } else {
        6
    }
}

pub fn apply(s: State, request: Request) -> (State, u8) {
    if request.id == 0 {
        return (s, 11);
    }
    let index = lookup(&s.history, request.id);
    if index < s.history.len() {
        let code = compare(&s.history[index], &request);
        return (s, code);
    }
    let transfer = Transfer {
        debit: request.transfer.debit,
        credit: request.transfer.credit,
        ledger: request.transfer.ledger,
        amount: request.transfer.amount,
    };
    let (next, code) = accounts::apply(s.accounts, transfer);
    let mut history = s.history;
    if code == 0 {
        history.push(request);
    }
    (State { accounts: next, history }, code)
}

fn main() {}
