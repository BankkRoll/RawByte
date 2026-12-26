use super::{Caution, Difference, ScopeText, scope_change};

fn scope(include: &[&str], exclude: &[&str]) -> ScopeText {
    let owned = |all: &[&str]| all.iter().map(|text| (*text).to_owned()).collect();
    ScopeText {
        include: owned(include),
        exclude: owned(exclude),
        other: Vec::new(),
    }
}

fn cautions(existing: &[&str], added: &str) -> Vec<Caution> {
    let mut include = existing.to_vec();
    include.push(added);
    scope_change(&scope(existing, &[]), &scope(&include, &[])).cautions
}

#[test]
fn only_what_changes_is_listed() {
    let before = scope(&["a.test", "b.test"], &["x.a.test"]);
    let after = scope(&["b.test", "c.test"], &["x.a.test"]);
    let change = scope_change(&before, &after);
    let shown: Vec<_> = change
        .differences
        .iter()
        .map(|one| (one.before.as_deref(), one.after.as_deref()))
        .collect();
    assert_eq!(shown, [(Some("a.test"), None), (None, Some("c.test"))]);
    assert!(!change.tightens);
}

#[test]
fn only_a_pure_reduction_tightens() {
    let wide = scope(&["a.test", "b.test"], &["x.a.test"]);
    let tightens = |after: &ScopeText| scope_change(&wide, after).tightens;
    assert!(tightens(&scope(&["a.test"], &["x.a.test", "y.a.test"])));
    assert!(!tightens(&scope(&["a.test", "b.test"], &[])));
    assert!(!tightens(&scope(&["a.test", "c.a.test"], &["x.a.test"])));
    let mut later = wide.clone();
    later.other.push(("Ends", "never".into()));
    assert!(!tightens(&later));
}

#[test]
fn risky_rules_are_marked() {
    use Caution as C;
    let known = &["www.example.com", "*.shop.example.com"];
    for (rule, expected) in [
        ("api.example.com", vec![]),
        ("https://example.com/v2", vec![]),
        ("*.example.com", vec![C::Wildcard]),
        ("other.test", vec![C::UnrelatedDomain]),
        ("example.com.other.test", vec![C::UnrelatedDomain]),
        ("examp1e.com", vec![C::UnrelatedDomain, C::LookalikeName]),
        (
            "ex\u{430}mple.com",
            vec![C::UnrelatedDomain, C::LookalikeName],
        ),
        (
            "xn--exmple-4nf.com",
            vec![C::UnrelatedDomain, C::LookalikeName],
        ),
        (
            "*.github.io",
            vec![C::Wildcard, C::SharedHost, C::UnrelatedDomain],
        ),
        ("localhost", vec![C::PrivateAddress, C::UnrelatedDomain]),
        (
            "printer.local:80",
            vec![C::PrivateAddress, C::UnrelatedDomain],
        ),
        (
            "127.0.0.1:8080",
            vec![C::PrivateAddress, C::UnrelatedDomain],
        ),
        ("[::1]:80", vec![C::PrivateAddress, C::UnrelatedDomain]),
        (
            "10.0.0.0/24",
            vec![C::AddressRange, C::PrivateAddress, C::UnrelatedDomain],
        ),
        (
            "0.0.0.0/0",
            vec![C::AddressRange, C::PrivateAddress, C::UnrelatedDomain],
        ),
        ("8.8.8.0/24", vec![C::AddressRange, C::UnrelatedDomain]),
        ("8.8.8.8/32", vec![C::UnrelatedDomain]),
    ] {
        assert_eq!(cautions(known, rule), expected, "{rule}");
    }
}

#[test]
fn neighbours_on_a_shared_service_or_ending_are_unrelated() {
    for (known, added) in [
        ("one.github.io", "two.github.io"),
        ("shop.s3.amazonaws.com", "attacker.s3.amazonaws.com"),
        ("one.co.uk", "two.co.uk"),
        ("one.com", "two.com"),
        ("10.0.0.1", "10.0.0.2"),
    ] {
        assert!(
            cautions(&[known], added).contains(&Caution::UnrelatedDomain),
            "{added}"
        );
    }
    assert!(!cautions(&["a.one.co.uk"], "b.one.co.uk").contains(&Caution::UnrelatedDomain));
    // The first rule of a project has nothing to be compared with.
    assert_eq!(cautions(&[], "example.com"), []);
}

/// The order can matter, so a new one is a change and not only a tighter scope.
#[test]
fn values_in_a_new_order_are_a_change() {
    let with = |values: [&str; 2]| ScopeText {
        other: values.map(|value| ("Header", value.to_owned())).to_vec(),
        ..scope(&["a.test"], &[])
    };
    let change = scope_change(&with(["a: 1", "b: 2"]), &with(["b: 2", "a: 1"]));
    assert!(!change.tightens);
    assert_eq!(change.differences.len(), 1);
    assert_eq!(change.differences[0].after.as_deref(), Some("b: 2, a: 1"));
}

#[test]
fn only_a_new_rule_is_explained() {
    let change = scope_change(&scope(&["a.test"], &[]), &scope(&["b.test"], &["c.test"]));
    let rules: Vec<_> = change
        .differences
        .iter()
        .map(Difference::added_rule)
        .collect();
    assert_eq!(rules, [None, Some("b.test"), None]);
    assert_eq!(Difference::added("Name", "example.com").added_rule(), None);
}
