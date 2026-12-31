use forensics::{
    core::artemis_collection,
    structs::{
        artifacts::os::{
            files::FileOptions,
            linux::JournalOptions,
            macos::{FseventsOptions, LoginitemsOptions},
            windows::{AmcacheOptions, JumplistsOptions},
        },
        toml::{ArtemisToml, Artifacts, OutputConfig, OutputDestination, OutputFormat},
    },
};
use serde::Deserialize;
use std::{
    fs::{self, File},
    path::{Path, PathBuf},
};

/// Benchmark Case details
#[derive(Debug)]
pub(crate) struct Case {
    /// Unique ID for a benchmark case
    pub(crate) id: &'static str,
    /// Path to the benchmark sample
    pub(crate) fixture: &'static str,
    /// Benchmark type
    pub(crate) tier: Tier,
    /// Artifact type
    kind: Kind,
}

/// Artifact type
#[derive(Debug)]
enum Kind {
    Amcache,
    Jumplist,
    Journal,
    Vhdx,
    Fsevents,
    LoginItems,
}

/// Benchmark type
#[derive(Debug, Copy, Clone, PartialEq)]
pub(crate) enum Tier {
    /// Default benchmark. Uses default sample size (100)
    Smoke,
    /// Large fixture samples. Runs with 10 samples instead of 100
    Large,
}

/// Benchmark supported artifacts
/// ID format is `<group>/<id>`: `smoke` or `large`, then case id.
pub(crate) const CASES: &[Case] = &[
    Case {
        id: "windows/amcache/win81",
        fixture: "tests/test_data/windows/amcache/win81/Amcache.hve",
        kind: Kind::Amcache,
        tier: Tier::Smoke,
    },
    Case {
        id: "windows/jumplists/win10/custom",
        fixture: "tests/test_data/windows/jumplists/win10/custom/1ced32d74a95c7bc.customDestinations-ms",
        kind: Kind::Jumplist,
        tier: Tier::Smoke,
    },
    Case {
        id: "windows/jumplists/win11/automatic",
        fixture: "tests/test_data/windows/jumplists/win11/automatic/3d2110c4a0cb6d15.automaticDestinations-ms",
        kind: Kind::Jumplist,
        tier: Tier::Smoke,
    },
    Case {
        id: "linux/journal/user-1000",
        fixture: "tests/test_data/linux/journal/user-1000@e755452aab34485787b6d73f3035fb8c-000000000000068d-0005ff8ae923c73b.journal",
        kind: Kind::Journal,
        tier: Tier::Smoke,
    },
    Case {
        id: "disks/vhdx/ntfs",
        fixture: "tests/test_data/disks/vhdx/ntfs.vhdx",
        kind: Kind::Vhdx,
        tier: Tier::Smoke,
    },
    Case {
        id: "macos/fsevents/dls2",
        fixture: "tests/test_data/macos/fsevents/DLS2/000000000002469c",
        kind: Kind::Fsevents,
        tier: Tier::Smoke,
    },
    Case {
        id: "macos/loginitems/v4",
        fixture: "tests/test_data/macos/loginitems/BackgroundItems-v4.btm",
        kind: Kind::LoginItems,
        tier: Tier::Smoke,
    },
];

/// Directory to use for benchmarking results
pub(crate) struct BenchDir {
    /// Output path
    path: PathBuf,
}

impl BenchDir {
    /// Create a new `BenchDir` instance
    pub(crate) fn new(count: u64) -> Self {
        let path =
            std::env::temp_dir().join(format!("artemis-bench-{}-{count}", std::process::id(),));

        fs::create_dir(&path).unwrap_or_else(|err| panic!("creating {}: {err}", path.display()));

        Self { path }
    }

    /// Return the benchmarking results directory
    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for BenchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

/// Run a benchmark
pub(crate) fn run(case: &Case, dir: &Path) {
    let collection = ArtemisToml {
        output: OutputConfig {
            name: String::from("bench"),
            directory: dir.to_path_buf(),
            destination: OutputDestination::Local,
            format: OutputFormat::Discard,
            compress: false,
            endpoint_id: String::from("bench"),
            collection_id: 0,
            logging: Some(String::from("error")),
            ..Default::default()
        },
        artifacts: vec![artifacts(case)],
        marker: None,
    };

    artemis_collection(collection).unwrap_or_else(|err| {
        panic!("{}: collection failed: {err}", case.id);
    });

    expect_completed(case, &dir.join("bench"));
}

/// Artifacts to benchmark
fn artifacts(case: &Case) -> Artifacts {
    let path = fixture(case).display().to_string();
    match case.kind {
        Kind::Amcache => Artifacts {
            artifact_name: String::from("amcache"),
            amcache: Some(AmcacheOptions {
                alt_file: Some(path),
            }),
            ..Default::default()
        },
        Kind::Jumplist => Artifacts {
            artifact_name: String::from("jumplists"),
            jumplists: Some(JumplistsOptions {
                alt_dir: Some(path),
            }),
            ..Default::default()
        },
        Kind::Journal => Artifacts {
            artifact_name: String::from("journal"),
            journal: Some(JournalOptions {
                alt_dir: Some(path),
            }),
            ..Default::default()
        },
        Kind::Fsevents => Artifacts {
            artifact_name: String::from("fsevents"),
            fsevents: Some(FseventsOptions {
                alt_file: Some(path),
            }),
            ..Default::default()
        },
        Kind::Vhdx => Artifacts {
            artifact_name: String::from("files"),
            files: Some(FileOptions {
                start_path: String::from("/"),
                depth: Some(99),
                md5: true,
                source: format!("vhdx:{path}"),
                ..Default::default()
            }),
            ..Default::default()
        },
        Kind::LoginItems => Artifacts {
            artifact_name: String::from("loginitems"),
            loginitems: Some(LoginitemsOptions {
                alt_file: Some(path),
            }),
            ..Default::default()
        },
    }
}

/// Path to the forensics base directory
fn fixture(case: &Case) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(case.fixture)
}

/// Report for an artifact run
#[derive(Debug, Deserialize)]
struct ReportFile {
    /// How many artifacts associated with a report
    artifact_runs: Vec<ArtifactRunFile>,
}

/// Output file for artifact benchmark result
#[derive(Debug, Deserialize)]
struct ArtifactRunFile {
    /// Artifact execution status
    status: String,
    /// Number of records from artifact
    record_count: u64,
}

/// Ensure the benchmark successfully completed
fn expect_completed(case: &Case, out: &Path) {
    let report = read_report(case, out);

    let runs = report.artifact_runs;
    let completed = runs.len() == 1 && runs[0].status == "completed" && runs[0].record_count > 0;

    if !completed {
        let log = read_log(case, out);
        panic!(
            "{}: expected a completed run with records, got {runs:?}. Logs: \n {log}",
            case.id
        );
    }
}

/// Read the artifact benchmark report
fn read_report(case: &Case, out: &Path) -> ReportFile {
    let path = report_path(case, out);
    let file = File::open(&path).unwrap_or_else(|err| {
        panic!("{}: opening {}: {err}", case.id, path.display());
    });

    serde_json::from_reader(file).unwrap_or_else(|err| {
        panic!("{}: parsing {}: {err}", case.id, path.display());
    })
}

/// Read associated log file for the artifact run
fn read_log(case: &Case, out: &Path) -> String {
    let entries = fs::read_dir(out).unwrap_or_else(|err| {
        panic!("{}: reading {}: {err}", case.id, out.display());
    });

    let mut logs = Vec::new();

    for entry in entries {
        let entry = entry.unwrap_or_else(|err| {
            panic!("{}: reading {}: {err}", case.id, out.display());
        });

        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };

        if name.starts_with("artemis_") && name.ends_with(".jsonl") {
            logs.push(path);
        }
    }

    if logs.is_empty() {
        return String::from("no collection log");
    }

    logs.iter()
        .map(|path| {
            fs::read_to_string(path).unwrap_or_else(|err| {
                panic!("{}: reading {}: {err}", case.id, path.display());
            })
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// Find the artifact report
fn report_path(case: &Case, out: &Path) -> PathBuf {
    let entries = fs::read_dir(out).unwrap_or_else(|err| {
        panic!("{}: reading {}: {err}", case.id, out.display());
    });
    let mut found = Vec::new();

    for entry in entries {
        let entry_value = entry.unwrap_or_else(|err| {
            panic!("{}: reading {}: {err}", case.id, out.display());
        });

        let path = entry_value.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.starts_with("report_") && name.ends_with(".json") {
            found.push(path);
        }
    }

    if found.len() != 1 {
        panic!(
            "{}: expected one report in {}, found {}",
            case.id,
            out.display(),
            found.len()
        );
    }

    found.remove(0)
}
