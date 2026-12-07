use crate::support::{BenchDir, Tier};
use criterion::{BatchSize, Criterion, Throughput, criterion_group, criterion_main};
use std::{fs, path::PathBuf, time::Duration};
mod support;

/// Benchmark an artifact with `Criterion`
fn bench_artifact(crit: &mut Criterion) {
    bench_tier(crit, "smoke", Tier::Smoke);
    bench_tier(crit, "large", Tier::Large);
}

fn bench_tier(crit: &mut Criterion, name: &str, tier: Tier) {
    let cases: Vec<_> = support::CASES
        .iter()
        .filter(|case| case.tier == tier)
        .collect();

    if cases.is_empty() {
        return;
    }

    let mut group = crit.benchmark_group(name);
    if tier == support::Tier::Large {
        group.sample_size(10);
        group.measurement_time(Duration::from_secs(60));
    }

    for case in cases {
        group.throughput(Throughput::Bytes(fixture_bytes(case)));
        group.bench_function(case.id, |b| {
            let mut count = 0u64;
            b.iter_batched(
                || {
                    count += 1;
                    BenchDir::new(count)
                },
                |dir| {
                    support::run(case, dir.path());
                    dir
                },
                BatchSize::PerIteration,
            );
        });
    }

    group.finish();
}

/// Get size of test fixture
fn fixture_bytes(case: &support::Case) -> u64 {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(case.fixture);
    fs::metadata(&path)
        .unwrap_or_else(|err| panic!("{}: fixture {}: {err}", case.id, path.display()))
        .len()
}

criterion_group!(benches, bench_artifact);
criterion_main!(benches);
