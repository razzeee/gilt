#[path = "accounts.rs"]
mod accounts;

pub use accounts::{Account, Transfer};
use vstd::prelude::*;

verus! {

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

pub struct Model {
    pub accounts: Seq<Account>,
    pub history: Seq<Request>,
    pub status: Seq<u8>,
}

pub struct Decision {
    pub code: u8,
    pub index: usize,
    pub transfer: Transfer,
}

pub open spec fn model(s: State) -> Model {
    Model { accounts: s.accounts@, history: s.history@, status: s.status@ }
}

pub open spec fn total(m: Model) -> int {
    accounts::net(m.accounts, m.accounts.len() as int)
}

pub open spec fn unique(h: Seq<Request>) -> bool {
    (forall|i: int| 0 <= i < h.len() ==> h[i].id != 0)
    && (forall|i: int, j: int| 0 <= i < j < h.len() ==> h[i].id != h[j].id)
}

pub open spec fn contribution(request: Request, status: u8, account: int, outgoing: bool) -> int {
    if request.kind == 1 && status == 0
        && (if outgoing { request.transfer.debit as int } else { request.transfer.credit as int }) == account {
        request.transfer.amount as int
    } else { 0 }
}

pub open spec fn reserved(h: Seq<Request>, status: Seq<u8>, account: int, outgoing: bool, n: int) -> int
    recommends 0 <= n <= h.len(), h.len() == status.len(),
    decreases n,
{
    if n <= 0 { 0 }
    else { reserved(h, status, account, outgoing, n - 1) + contribution(h[n - 1], status[n - 1], account, outgoing) }
}

pub open spec fn total_reserved(m: Model, account: int, outgoing: bool) -> int {
    reserved(m.history, m.status, account, outgoing, m.history.len() as int)
}

pub open spec fn endpoints(a: Seq<Account>, t: Transfer) -> bool {
    t.debit < a.len() && t.credit < a.len() && t.debit != t.credit
        && a[t.debit as int].ledger == t.ledger && a[t.credit as int].ledger == t.ledger
}

pub open spec fn valid(m: Model) -> bool {
    accounts::valid(m.accounts) && unique(m.history) && m.status.len() == m.history.len()
    && (forall|i: int| #![trigger m.history[i]] 0 <= i < m.history.len() ==>
        m.history[i].kind <= 3 && if m.history[i].kind == 1 {
            endpoints(m.accounts, m.history[i].transfer)
            && (m.status[i] == 0 || m.status[i] == 2 || m.status[i] == 3)
        } else { m.status[i] == 1 })
    && (forall|a: int| #![trigger total_reserved(m, a, true)] #![trigger total_reserved(m, a, false)]
        #![trigger m.accounts[a]] 0 <= a < m.accounts.len() ==>
        0 <= total_reserved(m, a, true) <= m.accounts[a].credits - m.accounts[a].debits
        && 0 <= total_reserved(m, a, false) <= u128::MAX - m.accounts[a].credits)
}

proof fn reserved_monotone(h: Seq<Request>, status: Seq<u8>, a: int, outgoing: bool, lo: int, hi: int)
    requires h.len() == status.len(), 0 <= lo <= hi <= h.len(),
    ensures reserved(h, status, a, outgoing, lo) <= reserved(h, status, a, outgoing, hi),
    decreases hi - lo,
{
    if lo < hi { reserved_monotone(h, status, a, outgoing, lo, hi - 1); }
}

proof fn reserved_member(m: Model, i: int, a: int, outgoing: bool)
    requires m.history.len() == m.status.len(), 0 <= i < m.history.len(),
    ensures contribution(m.history[i], m.status[i], a, outgoing) <= total_reserved(m, a, outgoing),
{
    reserved_monotone(m.history, m.status, a, outgoing, 0, i);
    reserved_monotone(m.history, m.status, a, outgoing, i + 1, m.history.len() as int);
}

proof fn reserved_status_update(h: Seq<Request>, status: Seq<u8>, index: int, value: u8,
    a: int, outgoing: bool, n: int)
    requires h.len() == status.len(), 0 <= index < h.len(), 0 <= n <= h.len(),
    ensures reserved(h, status.update(index, value), a, outgoing, n)
        == reserved(h, status, a, outgoing, n) + if index < n {
            contribution(h[index], value, a, outgoing) - contribution(h[index], status[index], a, outgoing)
        } else { 0 },
    decreases n,
{
    if n > 0 { reserved_status_update(h, status, index, value, a, outgoing, n - 1); }
}

pub open spec fn position(h: Seq<Request>, id: u128) -> int {
    if exists|i: int| 0 <= i < h.len() && h[i].id == id {
        choose|i: int| 0 <= i < h.len() && h[i].id == id
    } else { h.len() as int }
}

pub open spec fn conflict(old: Request, new: Request) -> u8 {
    if old.kind != new.kind { 14 }
    else if old.pending_id != new.pending_id { 15 }
    else if old.transfer.debit != new.transfer.debit { 7 }
    else if old.transfer.credit != new.transfer.credit { 8 }
    else if old.transfer.ledger != new.transfer.ledger { 9 }
    else if old.transfer.amount != new.transfer.amount { 10 }
    else { 6 }
}

pub open spec fn result_code(m: Model, request: Request) -> u8 {
    let existing = position(m.history, request.id);
    let pending = position(m.history, request.pending_id);
    let t = request.transfer;
    if request.id == 0 { 11 }
    else if existing < m.history.len() { conflict(m.history[existing], request) }
    else if request.kind > 3 { 16 }
    else if request.kind < 2 {
        if request.pending_id != 0 { 22 }
        else if t.debit >= m.accounts.len() || t.credit >= m.accounts.len() { 1 }
        else if t.debit == t.credit { 2 }
        else if m.accounts[t.debit as int].ledger != t.ledger || m.accounts[t.credit as int].ledger != t.ledger { 3 }
        else if t.amount > m.accounts[t.debit as int].credits - m.accounts[t.debit as int].debits
            - total_reserved(m, t.debit as int, true) { 4 }
        else if t.amount > u128::MAX - m.accounts[t.credit as int].credits
            - total_reserved(m, t.credit as int, false) { 5 }
        else { 0 }
    } else {
        if pending >= m.history.len() { 17 }
        else if m.history[pending].kind != 1 { 18 }
        else if m.status[pending] != 0 { 19 }
        else if t.debit != 0 || t.credit != 0 || t.ledger != 0 { 21 }
        else if request.kind == 3 && t.amount != 0 { 20 }
        else if request.kind == 2 && t.amount != u128::MAX && t.amount > m.history[pending].transfer.amount { 20 }
        else { 0 }
    }
}

pub open spec fn effective(m: Model, request: Request) -> Transfer {
    if request.kind < 2 { request.transfer }
    else {
        let pending = m.history[position(m.history, request.pending_id)].transfer;
        Transfer { debit: pending.debit, credit: pending.credit, ledger: pending.ledger,
            amount: if request.kind == 3 { 0 }
                else if request.transfer.amount == u128::MAX { pending.amount }
                else { request.transfer.amount } }
    }
}

pub open spec fn transferred(a: Seq<Account>, t: Transfer) -> Seq<Account> {
    a.update(t.debit as int, Account { ledger: a[t.debit as int].ledger,
        debits: (a[t.debit as int].debits + t.amount) as u128, credits: a[t.debit as int].credits })
     .update(t.credit as int, Account { ledger: a[t.credit as int].ledger,
        debits: a[t.credit as int].debits, credits: (a[t.credit as int].credits + t.amount) as u128 })
}

pub open spec fn step(m: Model, request: Request) -> Model {
    if result_code(m, request) != 0 { m }
    else {
        let status = if request.kind >= 2 {
            m.status.update(position(m.history, request.pending_id), request.kind)
        } else { m.status };
        Model {
            accounts: if request.kind == 0 || request.kind == 2 { transferred(m.accounts, effective(m, request)) }
                else { m.accounts },
            history: m.history.push(request),
            status: status.push(if request.kind == 1 { 0 } else { 1 }),
        }
    }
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
    Request { id: request.id, kind: request.kind, pending_id: request.pending_id, transfer: Transfer {
        debit: request.transfer.debit, credit: request.transfer.credit,
        ledger: request.transfer.ledger, amount: request.transfer.amount,
    } }
}

pub fn compare(old: &Request, new: &Request) -> (r: u8)
    ensures r == conflict(*old, *new),
{
    if old.kind != new.kind { 14 }
    else if old.pending_id != new.pending_id { 15 }
    else if old.transfer.debit != new.transfer.debit { 7 }
    else if old.transfer.credit != new.transfer.credit { 8 }
    else if old.transfer.ledger != new.transfer.ledger { 9 }
    else if old.transfer.amount != new.transfer.amount { 10 }
    else { 6 }
}

pub fn reservation_total(s: &State, account: usize, outgoing: bool) -> (r: u128)
    requires valid(model(*s)), account < s.accounts.len(),
    ensures r as int == total_reserved(model(*s), account as int, outgoing),
{
    let ghost m = model(*s);
    let mut i = 0;
    let mut sum: u128 = 0;
    while i < s.history.len()
        invariant valid(m), m == model(*s), account < s.accounts.len(),
            i <= s.history.len(), sum as int == reserved(m.history, m.status, account as int, outgoing, i as int),
        decreases s.history.len() - i,
    {
        if s.history[i].kind == 1 && s.status[i] == 0
            && (if outgoing { s.history[i].transfer.debit } else { s.history[i].transfer.credit }) == account {
            proof {
                reserved_monotone(m.history, m.status, account as int, outgoing, i as int + 1, m.history.len() as int);
            }
            sum = sum + s.history[i].transfer.amount;
        }
        i = i + 1;
    }
    sum
}

pub fn admission_code(s: &State, request: &Request) -> (r: u8)
    requires valid(model(*s)),
    ensures r == result_code(model(*s), *request),
{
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

proof fn effective_valid(m: Model, request: Request)
    requires valid(m), result_code(m, request) == 0,
    ensures endpoints(m.accounts, effective(m, request)),
        accounts::result_code(m.accounts, effective(m, request)) == 0,
        request.kind <= 3,
{
    if request.kind >= 2 {
        let index = position(m.history, request.pending_id);
        let pending = m.history[index].transfer;
        reserved_member(m, index, pending.debit as int, true);
        reserved_member(m, index, pending.credit as int, false);
    }
}

proof fn reserved_prefix_equal(h1: Seq<Request>, s1: Seq<u8>, h2: Seq<Request>, s2: Seq<u8>,
    a: int, outgoing: bool, n: int)
    requires h1.len() == s1.len(), h2.len() == s2.len(),
        0 <= n <= h1.len(), n <= h2.len(),
        forall|i: int| 0 <= i < n ==> h1[i] == h2[i] && s1[i] == s2[i],
    ensures reserved(h1, s1, a, outgoing, n) == reserved(h2, s2, a, outgoing, n),
    decreases n,
{
    if n > 0 { reserved_prefix_equal(h1, s1, h2, s2, a, outgoing, n - 1); }
}

proof fn reserved_append(h: Seq<Request>, status: Seq<u8>, request: Request, value: u8, a: int, outgoing: bool)
    requires h.len() == status.len(),
    ensures reserved(h.push(request), status.push(value), a, outgoing, h.len() as int + 1)
        == reserved(h, status, a, outgoing, h.len() as int) + contribution(request, value, a, outgoing),
{
    reserved_prefix_equal(h.push(request), status.push(value), h, status, a, outgoing, h.len() as int);
}

proof fn step_preserves(m: Model, request: Request)
    requires valid(m), result_code(m, request) == 0,
    ensures valid(step(m, request)),
{
    effective_valid(m, request);
    let next = step(m, request);
    let index = position(m.history, request.pending_id);
    let status = if request.kind >= 2 { m.status.update(index, request.kind) } else { m.status };
    let appended = if request.kind == 1 { 0u8 } else { 1u8 };
    assert(next.accounts.len() == m.accounts.len());
    assert(accounts::valid(next.accounts));
    assert forall|i: int| 0 <= i < m.history.len() implies m.history[i].id != request.id by {
        if m.history[i].id == request.id {
            assert(position(m.history, request.id) < m.history.len());
        }
    }
    assert(unique(next.history));
    assert forall|a: int| #![trigger total_reserved(next, a, true)] 0 <= a < next.accounts.len() implies
        0 <= total_reserved(next, a, true) <= next.accounts[a].credits - next.accounts[a].debits
        && 0 <= total_reserved(next, a, false) <= u128::MAX - next.accounts[a].credits by {
        reserved_append(m.history, status, request, appended, a, true);
        reserved_append(m.history, status, request, appended, a, false);
        if request.kind >= 2 {
            reserved_status_update(m.history, m.status, index, request.kind, a, true, m.history.len() as int);
            reserved_status_update(m.history, m.status, index, request.kind, a, false, m.history.len() as int);
            reserved_member(m, index, a, true);
            reserved_member(m, index, a, false);
        }
    }
    assert forall|i: int| #![trigger next.history[i]] 0 <= i < next.history.len() implies
        next.history[i].kind <= 3 && if next.history[i].kind == 1 {
            endpoints(next.accounts, next.history[i].transfer)
            && (next.status[i] == 0 || next.status[i] == 2 || next.status[i] == 3)
        } else { next.status[i] == 1 } by {
        if i < m.history.len() {
            assert(m.history[i].kind <= 3);
        }
    }
    assert(next.status.len() == next.history.len());
    assert(forall|a: int| #![trigger total_reserved(next, a, true)] 0 <= a < next.accounts.len() ==>
        0 <= total_reserved(next, a, true) <= next.accounts[a].credits - next.accounts[a].debits
        && 0 <= total_reserved(next, a, false) <= u128::MAX - next.accounts[a].credits);
    assert(valid(next));
}

pub fn apply(s: State, request: Request) -> (r: (State, u8))
    requires valid(model(s)),
    ensures valid(model(r.0)), r.1 == result_code(model(s), request),
        model(r.0) == step(model(s), request),
        r.0.accounts.len() == s.accounts.len(),
        accounts::net(r.0.accounts@, r.0.accounts@.len() as int)
            == accounts::net(s.accounts@, s.accounts@.len() as int),
{
    let code = admission_code(&s, &request);
    if code != 0 { return (s, code); }
    let ghost before = model(s);
    proof { effective_valid(before, request); step_preserves(before, request); }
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
        proof { assert(posted@ =~= transferred(before.accounts, effective(before, request))); }
        next = posted;
    }
    let mut history = s.history;
    let mut status = s.status;
    if request.kind >= 2 { status.set(index, request.kind); }
    status.push(if request.kind == 1 { 0 } else { 1 });
    history.push(request);
    (State { accounts: next, history, status }, 0)
}

pub fn copy_state(s: &State) -> (r: State)
    ensures model(r) == model(*s),
{
    let mut accounts: Vec<Account> = Vec::new();
    let mut i = 0;
    while i < s.accounts.len()
        invariant i <= s.accounts.len(), accounts@ == s.accounts@.take(i as int),
        decreases s.accounts.len() - i,
    {
        accounts.push(Account { ledger: s.accounts[i].ledger,
            debits: s.accounts[i].debits, credits: s.accounts[i].credits });
        i = i + 1;
        proof { assert(accounts@ =~= s.accounts@.take(i as int)); }
    }
    let mut history: Vec<Request> = Vec::new();
    i = 0;
    while i < s.history.len()
        invariant i <= s.history.len(), history@ == s.history@.take(i as int), accounts@ == s.accounts@,
        decreases s.history.len() - i,
    {
        history.push(copy_request(&s.history[i]));
        i = i + 1;
        proof { assert(history@ =~= s.history@.take(i as int)); }
    }
    proof { assert(history@ =~= s.history@); }
    let mut status: Vec<u8> = Vec::new();
    i = 0;
    while i < s.status.len()
        invariant i <= s.status.len(), status@ == s.status@.take(i as int),
            accounts@ == s.accounts@, history@ == s.history@,
        decreases s.status.len() - i,
    {
        status.push(s.status[i]);
        i = i + 1;
        proof { assert(status@ =~= s.status@.take(i as int)); }
    }
    proof { assert(status@ =~= s.status@); }
    State { accounts, history, status }
}

}

fn main() {}
