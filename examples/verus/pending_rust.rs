#[path = "accounts_rust.rs"]
mod accounts;

pub use accounts::{Account, Transfer};

pub struct Request {
    pub id: u128,
    pub kind: u8,
    pub pending_id: u128,
    pub transfer: Transfer,
}

pub struct State {
    pub accounts: Vec<Account>,
    pub history: Vec<Request>,
    pub status: Vec<u8>,
}

pub fn lookup(history: &Vec<Request>, id: u128) -> usize {
    let mut i = 0;
    while i < history.len() {
        if history[i].id == id { return i; }
        i += 1;
    }
    i
}

pub fn copy_request(request: &Request) -> Request {
    Request { id: request.id, kind: request.kind, pending_id: request.pending_id,
        transfer: Transfer { debit: request.transfer.debit, credit: request.transfer.credit,
            ledger: request.transfer.ledger, amount: request.transfer.amount } }
}

pub fn compare(old: &Request, new: &Request) -> u8 {
    if old.kind != new.kind { 14 }
    else if old.pending_id != new.pending_id { 15 }
    else if old.transfer.debit != new.transfer.debit { 7 }
    else if old.transfer.credit != new.transfer.credit { 8 }
    else if old.transfer.ledger != new.transfer.ledger { 9 }
    else if old.transfer.amount != new.transfer.amount { 10 }
    else { 6 }
}

pub fn reservation_total(s: &State, account: usize, outgoing: bool) -> u128 {
    let mut i = 0;
    let mut sum: u128 = 0;
    while i < s.history.len() {
        if s.history[i].kind == 1 && s.status[i] == 0
            && (if outgoing { s.history[i].transfer.debit } else { s.history[i].transfer.credit }) == account {
            sum = sum + s.history[i].transfer.amount;
        }
        i += 1;
    }
    sum
}

pub fn admission_code(s: &State, request: &Request) -> u8 {
    if request.id == 0 { return 11; }
    let existing = lookup(&s.history, request.id);
    if existing < s.history.len() { return compare(&s.history[existing], request); }
    if request.kind > 3 { return 16; }
    if request.kind < 2 {
        if request.pending_id != 0 { return 22; }
        let t = &request.transfer;
        if t.debit >= s.accounts.len() || t.credit >= s.accounts.len() { return 1; }
        if t.debit == t.credit { return 2; }
        if s.accounts[t.debit].ledger != t.ledger || s.accounts[t.credit].ledger != t.ledger { return 3; }
        let outgoing = reservation_total(s, t.debit, true);
        if t.amount > s.accounts[t.debit].credits - s.accounts[t.debit].debits - outgoing { return 4; }
        let incoming = reservation_total(s, t.credit, false);
        if t.amount > u128::MAX - s.accounts[t.credit].credits - incoming { return 5; }
    } else {
        let pending = lookup(&s.history, request.pending_id);
        if pending == s.history.len() { return 17; }
        if s.history[pending].kind != 1 { return 18; }
        if s.status[pending] != 0 { return 19; }
        let t = &request.transfer;
        if t.debit != 0 || t.credit != 0 || t.ledger != 0 { return 21; }
        if request.kind == 3 && t.amount != 0 { return 20; }
        if request.kind == 2 && t.amount != u128::MAX && t.amount > s.history[pending].transfer.amount { return 20; }
    }
    0
}

pub fn apply(s: State, request: Request) -> (State, u8) {
    let code = admission_code(&s, &request);
    if code != 0 { return (s, code); }
    let mut index = s.history.len();
    let transfer;
    if request.kind >= 2 {
        index = lookup(&s.history, request.pending_id);
        let pending = &s.history[index].transfer;
        transfer = Transfer { debit: pending.debit, credit: pending.credit, ledger: pending.ledger,
            amount: if request.kind == 3 { 0 }
                else if request.transfer.amount == u128::MAX { pending.amount }
                else { request.transfer.amount } };
    } else {
        transfer = Transfer { debit: request.transfer.debit, credit: request.transfer.credit,
            ledger: request.transfer.ledger, amount: request.transfer.amount };
    }
    let mut next = s.accounts;
    if request.kind == 0 || request.kind == 2 {
        let (posted, _) = accounts::apply(next, transfer);
        next = posted;
    }
    let mut history = s.history;
    let mut status = s.status;
    if request.kind >= 2 { status[index] = request.kind; }
    status.push(if request.kind == 1 { 0 } else { 1 });
    history.push(request);
    (State { accounts: next, history, status }, 0)
}

pub fn copy_state(s: &State) -> State {
    let mut accounts = Vec::new();
    let mut i = 0;
    while i < s.accounts.len() {
        accounts.push(Account { ledger: s.accounts[i].ledger,
            debits: s.accounts[i].debits, credits: s.accounts[i].credits });
        i += 1;
    }
    let mut history = Vec::new();
    i = 0;
    while i < s.history.len() {
        history.push(copy_request(&s.history[i]));
        i += 1;
    }
    let mut status = Vec::new();
    i = 0;
    while i < s.status.len() {
        status.push(s.status[i]);
        i += 1;
    }
    State { accounts, history, status }
}

fn main() {}
