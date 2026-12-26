use vstd::prelude::*;

verus! {

spec fn allowed(sender: u64, recipient: u64, amount: u64, authorized: bool) -> bool {
    authorized && amount <= sender && amount <= u64::MAX - recipient
}

fn can_transfer(sender: u64, recipient: u64, amount: u64, authorized: bool) -> (result: bool)
    ensures result == allowed(sender, recipient, amount, authorized),
{
    authorized && amount <= sender && amount <= u64::MAX - recipient
}

fn transfer(sender: u64, recipient: u64, amount: u64, authorized: bool) -> (balances: (u64, u64))
    ensures
        allowed(sender, recipient, amount, authorized) ==> (
            balances.0 == sender - amount && balances.1 == recipient + amount),
        !allowed(sender, recipient, amount, authorized) ==> (
            balances.0 == sender && balances.1 == recipient),
        balances.0 as int + balances.1 as int == sender as int + recipient as int,
{
    if can_transfer(sender, recipient, amount, authorized) {
        (sender - amount, recipient + amount)
    } else {
        (sender, recipient)
    }
}

}
