use crate::support::{BenchDir, CASES, Tier, run};

mod support;

/// Return all supported benchmark cases
fn case_ids(tier: Tier) -> impl Iterator<Item = &'static str> {
    CASES
        .iter()
        .filter(move |case| case.tier == tier)
        .map(|case| case.id)
}

/// Run Divan benchmarks
fn run_case(bencher: divan::Bencher, id: &str) {
    let case = CASES
        .iter()
        .find(|case| case.id == id)
        .unwrap_or_else(|| panic!("unknown benchmark {id}"));

    let mut count = 0u64;
    bencher
        .with_inputs(|| {
            count += 1;
            BenchDir::new(count)
        })
        .bench_local_values(|dir| {
            run(case, dir.path());
            dir
        });
}

/// Run fast benchmarks
#[divan::bench(args = case_ids(Tier::Smoke))]
fn smoke(bencher: divan::Bencher, id: &str) {
    run_case(bencher, id);
}

/// Run slower benchmarks
#[divan::bench(args = case_ids(Tier::Large))]
fn large(bencher: divan::Bencher, id: &str) {
    run_case(bencher, id);
}

fn main() {
    divan::main();
}
