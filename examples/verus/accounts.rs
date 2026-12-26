use vstd::prelude::*;

verus! {

pub struct Account {
    pub ledger: u32,
    pub debits: u128,
    pub credits: u128,
}

// Positional account identities and one uniform balance constraint are local
// pilot choices. This is not the complete TigerBeetle transfer API.
pub struct Transfer {
    pub debit: usize,
    pub credit: usize,
    pub ledger: u32,
    pub amount: u128,
}

pub open spec fn valid(accounts: Seq<Account>) -> bool {
    forall|i: int| 0 <= i < accounts.len() ==> accounts[i].debits <= accounts[i].credits
}

pub open spec fn balance(a: Account) -> int {
    a.credits as int - a.debits as int
}

pub open spec fn net(accounts: Seq<Account>, n: int) -> int
    recommends 0 <= n <= accounts.len(),
    decreases n,
{
    if n <= 0 { 0 } else { net(accounts, n - 1) + balance(accounts[n - 1]) }
}

proof fn net_update(accounts: Seq<Account>, index: int, value: Account, n: int)
    requires 0 <= index < n <= accounts.len(),
    ensures net(accounts.update(index, value), n)
        == net(accounts, n) + balance(value) - balance(accounts[index]),
    decreases n,
{
    if index < n - 1 {
        net_update(accounts, index, value, n - 1);
    } else {
        assert(accounts.update(index, value).take(n - 1) =~= accounts.take(n - 1));
        // Prefix equality is sufficient even though suffixes may differ.
        net_prefix_equal(accounts.update(index, value), accounts, n - 1);
    }
}

proof fn net_prefix_equal(a: Seq<Account>, b: Seq<Account>, n: int)
    requires 0 <= n <= a.len(), n <= b.len(),
        forall|i: int| 0 <= i < n ==> a[i] == b[i],
    ensures net(a, n) == net(b, n),
    decreases n,
{
    if n > 0 {
        net_prefix_equal(a, b, n - 1);
    }
}

// Error precedence is frozen here for this local subset:
// 0 applied; 1 missing endpoint; 2 same endpoint; 3 ledger mismatch;
// 4 insufficient available credits; 5 credit-counter overflow.
pub open spec fn result_code(accounts: Seq<Account>, t: Transfer) -> u8 {
    if t.debit >= accounts.len() || t.credit >= accounts.len() { 1 }
    else if t.debit == t.credit { 2 }
    else if accounts[t.debit as int].ledger != t.ledger
        || accounts[t.credit as int].ledger != t.ledger { 3 }
    else if t.amount > accounts[t.debit as int].credits - accounts[t.debit as int].debits { 4 }
    else if t.amount > u128::MAX - accounts[t.credit as int].credits { 5 }
    else { 0 }
}

pub fn apply(mut accounts: Vec<Account>, t: Transfer) -> (r: (Vec<Account>, u8))
    requires valid(accounts@),
    ensures
        r.1 == result_code(accounts@, t),
        r.0@.len() == accounts@.len(),
        valid(r.0@),
        net(r.0@, r.0@.len() as int) == net(accounts@, accounts@.len() as int),
        r.1 != 0 ==> r.0@ == accounts@,
        r.1 == 0 ==> forall|i: int| 0 <= i < accounts@.len() ==>
            r.0@[i].ledger == accounts@[i].ledger
            && r.0@[i].debits as int == accounts@[i].debits + (if i == t.debit { t.amount as int } else { 0 })
            && r.0@[i].credits as int == accounts@[i].credits + (if i == t.credit { t.amount as int } else { 0 }),
{
    if t.debit >= accounts.len() || t.credit >= accounts.len() {
        return (accounts, 1);
    }
    if t.debit == t.credit {
        return (accounts, 2);
    }
    if accounts[t.debit].ledger != t.ledger || accounts[t.credit].ledger != t.ledger {
        return (accounts, 3);
    }
    if t.amount > accounts[t.debit].credits - accounts[t.debit].debits {
        return (accounts, 4);
    }
    if t.amount > u128::MAX - accounts[t.credit].credits {
        return (accounts, 5);
    }
    let ghost before = accounts@;
    let debit = Account { ledger: accounts[t.debit].ledger,
        debits: accounts[t.debit].debits + t.amount, credits: accounts[t.debit].credits };
    let credit = Account { ledger: accounts[t.credit].ledger,
        debits: accounts[t.credit].debits, credits: accounts[t.credit].credits + t.amount };
    proof { net_update(before, t.debit as int, debit, before.len() as int); }
    accounts.set(t.debit, debit);
    proof { net_update(accounts@, t.credit as int, credit, before.len() as int); }
    accounts.set(t.credit, credit);
    (accounts, 0)
}

}

fn main() {}
