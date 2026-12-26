#[path = "accounts.rs"]
mod accounts;

pub use accounts::{Account, Transfer};
use vstd::prelude::*;

verus! {

pub struct Request {
    pub id: u128,
    pub transfer: Transfer,
}

pub struct State {
    pub accounts: Vec<Account>,
    pub history: Vec<Request>,
}

pub struct Model {
    pub accounts: Seq<Account>,
    pub history: Seq<Request>,
}

pub open spec fn model(s: State) -> Model {
    Model { accounts: s.accounts@, history: s.history@ }
}

pub open spec fn total(m: Model) -> int {
    accounts::net(m.accounts, m.accounts.len() as int)
}

pub open spec fn unique(history: Seq<Request>) -> bool {
    (forall|i: int| 0 <= i < history.len() ==> history[i].id != 0)
    && (forall|i: int, j: int| 0 <= i < j < history.len() ==> history[i].id != history[j].id)
}

pub open spec fn valid(m: Model) -> bool {
    accounts::valid(m.accounts) && unique(m.history)
}

pub open spec fn position(history: Seq<Request>, id: u128) -> int {
    if exists|i: int| 0 <= i < history.len() && history[i].id == id {
        choose|i: int| 0 <= i < history.len() && history[i].id == id
    } else {
        history.len() as int
    }
}

pub open spec fn conflict(old: Request, new: Request) -> u8 {
    if old.transfer.debit != new.transfer.debit { 7 }
    else if old.transfer.credit != new.transfer.credit { 8 }
    else if old.transfer.ledger != new.transfer.ledger { 9 }
    else if old.transfer.amount != new.transfer.amount { 10 }
    else { 6 }
}

pub open spec fn result_code(m: Model, request: Request) -> u8 {
    let index = position(m.history, request.id);
    if request.id == 0 { 11 }
    else if index < m.history.len() { conflict(m.history[index], request) }
    else { accounts::result_code(m.accounts, request.transfer) }
}

pub open spec fn transferred(a: Seq<Account>, t: Transfer) -> Seq<Account>
    recommends t.debit < a.len(), t.credit < a.len(), t.debit != t.credit,
{
    let debit = a[t.debit as int];
    let credit = a[t.credit as int];
    a.update(t.debit as int, Account {
        ledger: debit.ledger, debits: (debit.debits + t.amount) as u128,
        credits: debit.credits,
    }).update(t.credit as int, Account {
        ledger: credit.ledger, debits: credit.debits,
        credits: (credit.credits + t.amount) as u128,
    })
}

pub open spec fn step(m: Model, request: Request) -> Model {
    if result_code(m, request) == 0 {
        Model { accounts: transferred(m.accounts, request.transfer), history: m.history.push(request) }
    } else { m }
}

pub fn lookup(history: &Vec<Request>, id: u128) -> (r: usize)
    requires unique(history@),
    ensures r as int == position(history@, id), r <= history.len(),
        r < history.len() ==> history@[r as int].id == id,
        r == history.len() ==> forall|i: int| 0 <= i < history.len() ==> history@[i].id != id,
{
    let mut i = 0;
    while i < history.len()
        invariant i <= history.len(), unique(history@),
            forall|j: int| 0 <= j < i ==> history@[j].id != id,
        decreases history.len() - i,
    {
        if history[i].id == id {
            proof {
                let chosen = position(history@, id);
                assert(0 <= chosen < history.len() && history@[chosen].id == id);
                assert(chosen == i);
            }
            return i;
        }
        i = i + 1;
    }
    i
}

pub fn copy_request(request: &Request) -> (r: Request)
    ensures r == *request,
{
    Request { id: request.id, transfer: Transfer {
        debit: request.transfer.debit, credit: request.transfer.credit,
        ledger: request.transfer.ledger, amount: request.transfer.amount,
    } }
}

pub fn compare(old: &Request, new: &Request) -> (r: u8)
    ensures r == conflict(*old, *new),
{
    if old.transfer.debit != new.transfer.debit { 7 }
    else if old.transfer.credit != new.transfer.credit { 8 }
    else if old.transfer.ledger != new.transfer.ledger { 9 }
    else if old.transfer.amount != new.transfer.amount { 10 }
    else { 6 }
}

pub fn apply(s: State, request: Request) -> (r: (State, u8))
    requires valid(model(s)),
    ensures
        valid(model(r.0)),
        r.1 == result_code(model(s), request),
        model(r.0) == step(model(s), request),
        r.0.accounts@.len() == s.accounts@.len(),
        accounts::net(r.0.accounts@, r.0.accounts@.len() as int)
            == accounts::net(s.accounts@, s.accounts@.len() as int),
{
    if request.id == 0 { return (s, 11); }
    let index = lookup(&s.history, request.id);
    if index < s.history.len() {
        let code = compare(&s.history[index], &request);
        return (s, code);
    }
    let ghost before = model(s);
    let transfer = Transfer { debit: request.transfer.debit, credit: request.transfer.credit,
        ledger: request.transfer.ledger, amount: request.transfer.amount };
    let (next, code) = accounts::apply(s.accounts, transfer);
    let mut history = s.history;
    if code == 0 {
        proof {
            assert(next@ =~= transferred(before.accounts, request.transfer));
        }
        history.push(request);
    }
    (State { accounts: next, history }, code)
}

}

fn main() {}
