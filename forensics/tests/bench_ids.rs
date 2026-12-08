use std::collections::BTreeSet;

#[path = "../benches/support.rs"]
mod support;

#[test]
fn test_gungraun_ids_match_cases() {
    let source = include_str!("../benches/gungraun_suite.rs");
    let registered = registered_benches(source);

    let cases: BTreeSet<_> = support::CASES.iter().map(|case| case.id).collect();
    let gungraun_ids: BTreeSet<_> = registered.iter().map(|(_, id)| *id).collect();

    assert_eq!(gungraun_ids, cases, "Gungraun benches and CASES drifted");

    for (ident, id) in registered {
        let expected = id.replace(['/', '-'], "_");
        assert_eq!(ident, expected, "{id}");
    }
}

fn registered_benches(source: &str) -> Vec<(&str, &str)> {
    source
        .lines()
        .filter_map(|line| {
            let rest = line.trim().strip_prefix("#[bench::")?;
            let (ident, rest) = rest.split_once("(\"")?;
            let id = rest.strip_suffix("\")]")?;
            Some((ident, id))
        })
        .collect()
}
