use clap::Parser;
use uke_ingestor::cli::{Cli, Command};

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
