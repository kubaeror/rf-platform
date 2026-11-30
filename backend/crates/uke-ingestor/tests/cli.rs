use clap::Parser;
use core_models::enums::INGEST_SOURCE_NAMES;
use uke_ingestor::Source;
use uke_ingestor::cli::{Cli, Command};
use uke_ingestor::progress::{DEFAULT_BATCH_SIZE, MAX_BATCH_SIZE};

#[test]
fn parses_run_all() {
    let cli = Cli::try_parse_from(["uke-ingestor", "run", "--all"]).unwrap();
    match cli.command {
        Command::Run(args) => assert!(args.all),
        _ => panic!("expected run"),
    }
}

#[test]
fn rejects_all_with_source() {
    assert!(Cli::try_parse_from(["uke-ingestor", "run", "--all", "--source", "rrl"]).is_err());
}

#[test]
fn batch_size_defaults_to_500() {
    let cli = Cli::try_parse_from(["uke-ingestor", "run", "--all"]).unwrap();
    match cli.command {
        Command::Run(args) => assert_eq!(args.batch_size as usize, DEFAULT_BATCH_SIZE),
        _ => panic!("expected run"),
    }
}

#[test]
fn batch_size_rejects_zero_and_above_max() {
    assert!(Cli::try_parse_from(["uke-ingestor", "run", "--all", "--batch-size", "0"]).is_err());

    let above_max = (MAX_BATCH_SIZE + 1).to_string();
    assert!(
        Cli::try_parse_from(["uke-ingestor", "run", "--all", "--batch-size", &above_max]).is_err()
    );

    let max = MAX_BATCH_SIZE.to_string();
    let cli = Cli::try_parse_from(["uke-ingestor", "run", "--all", "--batch-size", &max]).unwrap();
    match cli.command {
        Command::Run(args) => assert_eq!(args.batch_size as usize, MAX_BATCH_SIZE),
        _ => panic!("expected run"),
    }
}

#[test]
fn parses_source_list_and_limit() {
    let cli = Cli::try_parse_from([
        "uke-ingestor",
        "run",
        "--source",
        "rrl,radio",
        "--limit",
        "10",
        "--dry-run",
    ])
    .unwrap();
    match cli.command {
        Command::Run(args) => {
            assert_eq!(args.limit, Some(10));
            assert!(args.dry_run);
        }
        _ => panic!("expected run"),
    }
}

#[test]
fn ingest_source_names_match_source_all() {
    let mut expected: Vec<&str> = Source::all().iter().map(|source| source.as_str()).collect();
    expected.sort_unstable();

    let mut names = INGEST_SOURCE_NAMES.to_vec();
    names.sort_unstable();

    assert_eq!(
        names, expected,
        "INGEST_SOURCE_NAMES must match Source::all()"
    );
    assert_eq!(INGEST_SOURCE_NAMES.len(), 10);
}
