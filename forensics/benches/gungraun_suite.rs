mod support;

#[cfg(target_os = "linux")]
mod linux {
    use gungraun::{
        Callgrind, LibraryBenchmarkConfig, library_benchmark, library_benchmark_group, main,
    };

    use crate::support::{BenchDir, CASES, Case, run};

    /// Benchmarking info to use for `gungraun`
    struct Prepared {
        /// Benchmark results location
        dir: BenchDir,
        /// Details associated with benchmark artifact
        case: &'static Case,
    }

    /// Setup benchmark for `gungraun`
    fn prepare(case_id: &str) -> Prepared {
        let case = CASES
            .iter()
            .find(|case| case.id == case_id)
            .unwrap_or_else(|| panic!("unknown benchmark case {case_id}"));

        Prepared {
            dir: BenchDir::new(0),
            case,
        }
    }

    /// Drop `Prepared` struct
    fn cleanup(prepared: Prepared) {
        drop(prepared);
    }

    // Craziest macros ever...
    #[library_benchmark(setup = prepare, teardown = cleanup)]
    #[bench::windows_amcache_win81("windows/amcache/win81")]
    #[bench::windows_jumplists_win10_custom("windows/jumplists/win10/custom")]
    #[bench::windows_jumplists_win11_automatic("windows/jumplists/win11/automatic")]
    #[bench::linux_journal_user_1000("linux/journal/user-1000")]
    fn run_case(prepared: Prepared) -> Prepared {
        run(prepared.case, prepared.dir.path());
        prepared
    }

    library_benchmark_group!(name = smoke, benchmarks = run_case);

    /// Start `gungraun` benchmarking
    pub fn start() {
        main!(
            config = LibraryBenchmarkConfig::default().tool(Callgrind::default()),
            library_benchmark_groups = smoke
        );
    }
}

#[cfg(target_os = "linux")]
fn main() {
    linux::start();
}

#[cfg(not(target_os = "linux"))]
fn main() {}
