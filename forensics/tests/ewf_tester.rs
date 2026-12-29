use forensics::{
    core::artemis_collection,
    structs::{
        artifacts::os::files::FileOptions,
        toml::{ArtemisToml, Artifacts, OutputConfig, OutputDestination, OutputFormat},
    },
};
use glob::glob;
use serde_json::Value;
use std::{
    fs::{File, read},
    io::{BufRead, BufReader},
    path::PathBuf,
};

#[test]
fn test_ewf_parser() {
    let mut test_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    test_location.push("tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");

    let options = FileOptions {
        md5: true,
        sha1: false,
        sha256: false,
        path_regex: None,
        filename_regex: None,
        metadata: false,
        yara: None,
        exclude_directories: None,
        source: format!("ewf:{}", test_location.to_str().unwrap()),
        start_path: String::from("/"),
        depth: Some(99),
        verbose: false,
    };

    let out = OutputConfig {
        name: String::from("ewf_collection"),
        endpoint_id: String::from("ci"),
        collection_id: 0,
        directory: PathBuf::from("./tmp"),
        destination: OutputDestination::Local,
        format: OutputFormat::Jsonl,
        compress: false,
        ..Default::default()
    };

    let data = ArtemisToml {
        output: out,
        artifacts: vec![Artifacts {
            artifact_name: String::from("files"),
            files: Some(options),
            ..Default::default()
        }],
        marker: None,
    };

    artemis_collection(data).unwrap();

    let mut output_location = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    output_location.push("tmp/ewf_collection/*");

    let results = glob(output_location.to_str().unwrap()).unwrap();
    let mut found_hello = false;
    let mut found_listing = false;

    for result in results {
        let value = &result.unwrap();
        if value.to_str().unwrap().contains("report_") {
            let bytes = read(value).unwrap();
            let text = String::from_utf8(bytes).unwrap();
            if text.contains("\"total_output_files\":0,") {
                panic!("missing EWF??");
            }
            continue;
        }
        let output_file = value.to_str().unwrap();

        if output_file.contains("files_ewf")
            && output_file.ends_with(".jsonl")
            && !output_file.contains("/artemis_")
        {
            found_listing = true;
            if validate_output(value) {
                found_hello = true;
            }
        }
        if value.extension().unwrap() == "log" && !value.to_str().unwrap().contains("status_") {
            check_errors(value);
        }
    }

    assert!(found_listing, "missing files_ewf output");
    assert!(found_hello, "missing hello world listing");
}

fn validate_output(output: &PathBuf) -> bool {
    let file = File::open(output).unwrap();
    let reader = BufReader::new(file);
    let mut found_hello = false;

    for line in reader.lines() {
        let value = line.unwrap();
        let info: Value = serde_json::from_str(&value).unwrap();
        let full_path = info["full_path"].as_str().unwrap_or("");
        if full_path.is_empty() {
            println!("{value}");
            panic!("no path?")
        }

        let display_path = info["display_path"].as_str().unwrap_or("");
        assert!(display_path.contains("ewf:"), "{display_path}");
        assert!(display_path.contains("Partition0:"), "{display_path}");

        if full_path == "hello\\hello world.txt" {
            assert_eq!(info["filename"], "hello world.txt");
            assert_eq!(info["size"], 12);
            assert_eq!(info["md5"], "6f5902ac237024bdd0c176cb93063dc4");
            found_hello = true;
        }
    }

    found_hello
}

fn check_errors(output: &PathBuf) {
    let file = File::open(output).unwrap();
    let reader = BufReader::new(file);

    let mut count = 0;
    for line in reader.lines() {
        let value = line.unwrap();
        if value.contains("Did not read expected number of bytes") {
            continue;
        }
        println!("End2End test has error: {value}");

        count += 1;
    }

    if count != 0 {
        panic!("error count: {count}");
    }
}
