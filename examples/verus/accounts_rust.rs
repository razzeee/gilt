pub struct Account {
    pub ledger: u32,
    pub debits: u128,
    pub credits: u128,
}

pub struct Transfer {
    pub debit: usize,
    pub credit: usize,
    pub ledger: u32,
    pub amount: u128,
}

pub fn apply(mut accounts: Vec<Account>, t: Transfer) -> (Vec<Account>, u8) {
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
    let debit = Account {
        ledger: accounts[t.debit].ledger,
        debits: accounts[t.debit].debits + t.amount,
        credits: accounts[t.debit].credits,
    };
    let credit = Account {
        ledger: accounts[t.credit].ledger,
        debits: accounts[t.credit].debits,
        credits: accounts[t.credit].credits + t.amount,
    };
    accounts[t.debit] = debit;
    accounts[t.credit] = credit;
    (accounts, 0)
}

fn main() {}
