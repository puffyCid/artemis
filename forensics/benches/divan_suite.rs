use crate::support::{BenchDir, CASES, run};

mod support;

fn case_ids() -> impl Iterator<Item = &'static str> {
    CASES.iter().map(|case| case.id)
}

#[divan::bench(args = case_ids())]
fn amcache(bencher: divan::Bencher, id: &str) {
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

fn main() {
    divan::main();
}
