use clap::{Args, Subcommand};
use forensics::{
    disks::disk::{disk_boot, disk_filesystem, disk_image, disk_partition},
    structs::toml::{OutputConfig, OutputFormat},
};
use std::path::PathBuf;

/// Output flags used by the disk commands
#[derive(Args, Debug)]
pub(crate) struct DiskOutput {
    /// Directory for results
    #[arg(long, default_value_t = String::from("./tmp"))]
    output_dir: String,
    /// GZIP compress results
    #[arg(long)]
    compress: bool,
}

#[derive(Subcommand, Debug)]
pub(crate) enum DiskCommands {
    /// Logical disk layout
    Partition {
        /// Disk image source. Example: raw:/absolute/path/image.raw
        #[arg(long)]
        source: String,
        /// Flags for output
        #[command(flatten)]
        output: DiskOutput,
    },
    /// Boot sector and partition table
    Bootloader {
        /// Disk image source. Example: raw:/absolute/path/image.raw
        #[arg(long)]
        source: String,
        /// Flags for output
        #[command(flatten)]
        output: DiskOutput,
    },
    /// Filesystem details for each partition
    Filesystem {
        /// Disk image source. Example: raw:/absolute/path/image.raw
        #[arg(long)]
        source: String,
        /// Flags for output
        #[command(flatten)]
        output: DiskOutput,
    },
    /// Disk image details
    Image {
        /// Disk image source. Example: raw:/absolute/path/image.raw
        #[arg(long)]
        source: String,
        /// Flags for output
        #[command(flatten)]
        output: DiskOutput,
    },
}

/// Run support disk commands
pub(crate) fn run_disk(command: &DiskCommands, mut config: OutputConfig) {
    let result = match command {
        DiskCommands::Partition { source, output } => {
            disk_output(&mut config, output);
            disk_partition(source, config)
        }
        DiskCommands::Bootloader { source, output } => {
            disk_output(&mut config, output);
            disk_boot(source, config)
        }
        DiskCommands::Filesystem { source, output } => {
            disk_output(&mut config, output);
            disk_filesystem(source, config)
        }
        DiskCommands::Image { source, output } => {
            disk_output(&mut config, output);
            disk_image(source, config)
        }
    };

    if let Err(err) = result {
        println!("Failed to query disk: {err}");
    }
}

/// For now disk info commands writes only to JSON
fn disk_output(output: &mut OutputConfig, disk: &DiskOutput) {
    output.compress = disk.compress;
    output.format = OutputFormat::Json;
    if !disk.output_dir.is_empty() {
        output.directory = PathBuf::from(&disk.output_dir);
    }
    println!("[artemis] Writing output to: {:?}", output.directory);
}

#[cfg(test)]
mod tests {
    use super::{DiskCommands, run_disk};
    use forensics::structs::toml::{OutputConfig, OutputDestination, OutputFormat};
    use std::{fs, path::PathBuf};

    fn test_image() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../forensics/tests/test_data/filesystems/ntfs/test.raw");
        path
    }

    fn output(name: &str) -> OutputConfig {
        OutputConfig {
            name: name.to_string(),
            directory: PathBuf::from("./tmp"),
            format: OutputFormat::Json,
            compress: false,
            endpoint_id: String::from("abcd"),
            destination: OutputDestination::Local,
            ..Default::default()
        }
    }

    fn json_contains(name: &str, stem: &str, expected: &str) {
        let output_dir = PathBuf::from("./tmp").join(name);
        let mut json = String::new();

        for entry in fs::read_dir(&output_dir).unwrap() {
            let file = entry.unwrap().path();
            let filename = file.file_name().unwrap().to_string_lossy();
            if filename.starts_with(stem) && filename.ends_with(".json") {
                json.push_str(&fs::read_to_string(&file).unwrap());
            }
        }

        assert!(json.contains(expected), "{stem} missing {expected}");
    }

    fn vhdx_image() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../forensics/tests/test_data/disks/vhdx/ntfs.vhdx");
        path
    }

    fn ewf_image() -> PathBuf {
        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("../forensics/tests/test_data/disks/ewf/split/ntfs-ftk-split.E01");
        path
    }

    #[test]
    fn test_run_disk_commands() {
        let source = format!("raw:{}", test_image().display());
        let _ = fs::remove_dir_all("./tmp/disk_cli");

        let commands = [
            DiskCommands::Partition {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Bootloader {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Filesystem {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Image {
                source,
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
        ];

        for command in &commands {
            run_disk(command, output("disk_cli"));
        }

        json_contains("disk_cli", "disk_partition_", "Partition0");
        json_contains("disk_cli", "disk_boot_", "\"boot_type\":\"none\"");
        json_contains("disk_cli", "disk_filesystem_", "\"volume_name\":\"test\"");
        json_contains("disk_cli", "disk_image_", "\"format\":\"Raw\"");
    }

    #[test]
    fn test_run_disk_vhdx_commands() {
        let source = format!("vhdx:{}", vhdx_image().display());
        let _ = fs::remove_dir_all("./tmp/disk_cli_vhdx");

        let commands = [
            DiskCommands::Partition {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Bootloader {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Filesystem {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Image {
                source,
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
        ];

        for command in &commands {
            run_disk(command, output("disk_cli_vhdx"));
        }

        json_contains("disk_cli_vhdx", "disk_partition_", "Partition0");
        json_contains("disk_cli_vhdx", "disk_boot_", "\"boot_type\":\"none\"");
        json_contains(
            "disk_cli_vhdx",
            "disk_filesystem_",
            "\"volume_name\":\"test\"",
        );
        json_contains("disk_cli_vhdx", "disk_image_", "\"format\":\"Vhdx\"");
    }

    #[test]
    fn test_run_disk_relative_source_is_error() {
        run_disk(
            &DiskCommands::Partition {
                source: String::from("raw:image.raw"),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            output("disk_cli_relative"),
        );
    }

    #[test]
    fn test_run_disk_ewf_commands() {
        let source = format!("ewf:{}", ewf_image().display());
        let _ = fs::remove_dir_all("./tmp/disk_cli_ewf");

        let commands = [
            DiskCommands::Partition {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Bootloader {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Filesystem {
                source: source.clone(),
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
            DiskCommands::Image {
                source,
                output: super::DiskOutput {
                    output_dir: String::from("./tmp"),
                    compress: false,
                },
            },
        ];

        for command in &commands {
            run_disk(command, output("disk_cli_ewf"));
        }

        json_contains("disk_cli_ewf", "disk_partition_", "Partition0");
        json_contains("disk_cli_ewf", "disk_partition_", "\"format\":\"ewf\"");
        json_contains("disk_cli_ewf", "disk_partition_", "\"image_size\":8000000");
        json_contains("disk_cli_ewf", "disk_partition_", "\"filesystem\":\"ntfs\"");

        json_contains("disk_cli_ewf", "disk_boot_", "\"boot_type\":\"none\"");
        json_contains(
            "disk_cli_ewf",
            "disk_filesystem_",
            "\"volume_name\":\"test\"",
        );

        json_contains("disk_cli_ewf", "disk_image_", "\"format\":\"Ewf\"");
        json_contains("disk_cli_ewf", "disk_image_", "\"file_size\":8011279");
        json_contains("disk_cli_ewf", "disk_image_", "\"virtual_size\":8000000");

        json_contains("disk_cli_ewf", "disk_image_", "\"examiner\":\"PuffyCid\"");
        json_contains(
            "disk_cli_ewf",
            "disk_image_",
            "\"md5\":\"559bbb1cf89c971519e80aa5ab36758e\"",
        );
        json_contains(
            "disk_cli_ewf",
            "disk_image_",
            "\"sha1\":\"e56604e1ab2f88b4bd3c4c23c0067740c245800d\"",
        );
    }
}
