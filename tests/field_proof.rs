use gilt::symbolic::{Verifier, solver_path};

const TRANSFER_POLICY: &str = "
fn reviewed_transfer(sender: u64, recipient: u64, amount: u64, authorized: bool) -> TransferResult
    ensures result.accepted == eligible(sender, recipient, amount, authorized);
    ensures result.accepted == (authorized && amount != 0 && sender >= amount
        && recipient <= 18446744073709551615 - amount);
    ensures sender - result.sender == result.recipient - recipient;
    ensures if result.accepted {
        sender - result.sender == amount && result.recipient - recipient == amount
    } else { result.sender == sender && result.recipient == recipient };
{
    transfer(sender, recipient, amount, authorized)
}";

#[test]
#[ignore = "requires Z3"]
fn transfer_policy_requires_exact_outcomes_even_if_eligibility_changes() {
    let implementation = include_str!("../examples/transfer_result.gilt");
    let source = format!("{implementation}{TRANSFER_POLICY}");
    let mut verifier = Verifier::new(&solver_path());
    let report = verifier.prove(&source, None).report;
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    for (original, faulty, authorized) in [
        (
            "if eligible(sender, recipient, amount, authorized)",
            "if false",
            true,
        ),
        ("authorized &&", "true &&", false),
        ("sender - amount", "sender", true),
        ("recipient + amount", "recipient", true),
    ] {
        let candidate = implementation.replacen(original, faulty, 1);
        let bad = format!("{candidate}{TRANSFER_POLICY}");
        let report = verifier.prove_functions(&bad, None).report;
        let clean = Verifier::new(&solver_path())
            .prove_functions(&bad, None)
            .report;
        assert_eq!(report.status, "failed", "{original}: {report:?}");
        assert_eq!(report.status, clean.status);
        let diagnostics = serde_json::to_value(&report.diagnostics).unwrap();
        assert_eq!(
            diagnostics,
            serde_json::to_value(&clean.diagnostics).unwrap()
        );
        assert!(
            report
                .functions
                .iter()
                .any(|f| f.name == "reviewed_transfer" && f.counterexample_replayed),
            "{report:?}"
        );
        let diagnostic = &diagnostics[0];
        assert_eq!(diagnostic["code"], "postcondition");
        let input = &diagnostic["counterexample"];
        eprintln!("Counterexample for replacing `{original}` with `{faulty}`: {input}");
        assert_eq!(input["authorized"], authorized);
        let amount = input["amount"].as_u64().unwrap();
        assert!(amount > 0 && amount <= input["sender"].as_u64().unwrap());
        assert!(
            input["recipient"]
                .as_u64()
                .unwrap()
                .checked_add(amount)
                .is_some()
        );
    }
}

#[test]
#[ignore = "requires Z3"]
fn modular_callers_can_use_the_fields_of_a_verified_result() {
    let source = "record Item { count: u64, full: bool }
        fn stock(n: u64) -> Item
        ensures result.count == n;
        ensures result.full == (n == 18446744073709551615);
        { Item { full: n == 18446744073709551615, count: n } }
        fn can_add(n: u64) -> bool
        ensures result == (n < 18446744073709551615);
        { !stock(n).full }";
    let report = Verifier::modular(&solver_path()).prove(source, None).report;
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
}

#[test]
#[ignore = "requires Z3"]
fn transfer_conserves_full_width_balances() {
    let source = include_str!("../examples/transfer_result.gilt").replace(
        "-> TransferResult",
        "-> TransferResult
        ensures result.accepted == eligible(sender, recipient, amount, authorized);
        ensures if result.accepted {
            sender - result.sender == amount && result.recipient - recipient == amount
        } else { result.sender == sender && result.recipient == recipient };",
    );
    let mut verifier = Verifier::new(&solver_path());
    let report = verifier.prove(&source, None).report;
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    let bad = source.replace("recipient + amount", "recipient");
    let report = verifier.prove(&bad, None).report;
    assert!(report.functions[1].counterexample_replayed, "{report:?}");
}

#[test]
#[ignore = "requires Z3"]
fn stock_bounds_hold_for_the_selected_item() {
    let source = "record Item { count: u8, capacity: u8 }
        enum Stock { Missing, Available(Item), Locked }
        fn adjust(stock: Stock) -> Result<Item, bool>
        requires match stock { Available(i) => i.count < i.capacity, Missing => true, Locked => true };
        ensures match result { Ok(i) => i.count <= i.capacity, Err(e) => true };
        { match stock { Missing => Err(false), Locked => Err(true),
            Available(i) => Ok(Item { count: i.count + 1, ..i }) } }";
    let mut verifier = Verifier::new(&solver_path());
    let report = verifier.prove(source, None).report;
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    let bad = source.replace("count: i.count + 1, ..i", "count: 5, capacity: 4");
    let report = verifier.prove(&bad, None).report;
    assert!(report.functions[0].counterexample_replayed, "{report:?}");
    let input = serde_json::to_value(&report.diagnostics[0]).unwrap();
    assert_eq!(input["code"], "postcondition");
    assert_eq!(input["counterexample"]["stock"]["case"], "Available");
    let fields = &input["counterexample"]["stock"]["payload"]["fields"];
    assert!(fields["count"].as_u64().unwrap() < fields["capacity"].as_u64().unwrap());
}

#[test]
fn nested_domains_count_all_inputs_before_admission() {
    let source = "record Pair { first: u8, second: u8 }
        enum Input { PairValue(Pair) }
        fn inspect(x: Input) -> bool
        requires match x { PairValue(p) => p.first < p.second };
        { true }";
    let report = gilt::check(source, false);
    assert_eq!(report.status, "passed", "{:?}", report.diagnostics);
    let pairs = (0..=255).flat_map(|a| (0..=255).map(move |b| (a, b)));
    assert_eq!(report.functions[0].total_inputs, pairs.clone().count());
    assert_eq!(
        report.functions[0].admitted_inputs,
        pairs.filter(|(a, b)| a < b).count()
    );
    let larger = source
        .replace("PairValue(Pair)", "PairValue(Pair), Missing")
        .replace("p.second }", "p.second, Missing => false }");
    let report = gilt::check(&larger, false);
    assert_eq!(report.functions[0].total_inputs, 65_537);
    assert_eq!(report.functions[0].status, "inconclusive");
    assert_eq!(report.functions[0].admitted_inputs, 0);
    assert_eq!(report.diagnostics[0].code, "verification-limit");
}
