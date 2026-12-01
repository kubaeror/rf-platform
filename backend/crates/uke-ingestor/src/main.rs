//! Binary entry point for the UKE ingestor.

use anyhow::anyhow;
use clap::Parser;
use tracing_subscriber::EnvFilter;

use uke_ingestor::cli::{Cli, Command, RunArgs, SeedReferenceArgs};
use uke_ingestor::config::Config;
use uke_ingestor::db::DbWriter;
use uke_ingestor::error::{IngestError, Result};
use uke_ingestor::pipeline::{IngestContext, RunOptions, SourceReport};
use uke_ingestor::sources::Source;

#[tokio::main]
async fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    init_tracing();

    let cli = Cli::parse();
    let config = Config::from_env()?;
    dispatch(cli.command, config).await
}

fn init_tracing() {
    let filter = env_filter(std::env::var("RUST_LOG"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

/// Parse `RUST_LOG`, falling back to `info` when it is unset, empty,
/// whitespace-only, not Unicode, or contains invalid directives.
fn env_filter(raw: std::result::Result<String, std::env::VarError>) -> EnvFilter {
    raw.ok()
        .filter(|directives| !directives.trim().is_empty())
        .and_then(|directives| EnvFilter::try_new(directives).ok())
        .unwrap_or_else(|| EnvFilter::new("info"))
}

async fn dispatch(command: Command, config: Config) -> Result<()> {
    match command {
        Command::Run(args) => run(args, config).await,
        Command::Sources => {
            print_sources();
            Ok(())
        }
        Command::SeedReference(args) => seed_reference(args, config).await,
    }
}

async fn run(args: RunArgs, config: Config) -> Result<()> {
    let sources = selected_sources(&args)?;
    let options = RunOptions::from_args(&args);
    let ctx = IngestContext::connect(config, options).await?;

    let reports = if args.all {
        uke_ingestor::pipeline::run_all(&ctx).await
    } else {
        uke_ingestor::pipeline::run_selected(&ctx, &sources).await
    };
    print_reports(&reports);

    if reports.iter().any(|report| report.error.is_some()) {
        return Err(IngestError::Other(anyhow!(
            "one or more sources failed to ingest"
        )));
    }

    Ok(())
}

async fn seed_reference(args: SeedReferenceArgs, config: Config) -> Result<()> {
    let database_url = config.database_url.as_deref().ok_or_else(|| {
        IngestError::Config("DATABASE_URL must be set to seed the reference channels".to_string())
    })?;

    let pool = sqlx::PgPool::connect(database_url).await?;
    let writer = DbWriter::new(pool);
    let counts = uke_ingestor::sources::pkp::seed_reference(&writer, &args.file).await?;

    println!(
        "reference channels: {} read, {} inserted, {} updated",
        counts.rows_read, counts.inserted, counts.updated
    );
    Ok(())
}

fn selected_sources(args: &RunArgs) -> Result<Vec<Source>> {
    if args.all {
        return Ok(Source::all().to_vec());
    }
    if args.source.is_empty() {
        return Err(IngestError::Config(
            "specify --source <SOURCE> or --all".to_string(),
        ));
    }

    Ok(args.source.iter().copied().map(Source::from_arg).collect())
}

fn print_reports(reports: &[SourceReport]) {
    for report in reports {
        match &report.error {
            Some(error) => eprintln!("{:<18} FAILED  {error}", report.source.as_str()),
            None => println!(
                "{:<18} {:>3} snapshot(s)  {:>6} read  {:>6} skipped  {:>6} deduplicated  \
                 {:>6} inserted  {:>6} updated  {:>6} expired  {:>4} issue(s)",
                report.source.as_str(),
                report.snapshots,
                report.rows_read,
                report.rows_skipped,
                report.rows_deduplicated,
                report.inserted,
                report.updated,
                report.expired,
                report.issues.len()
            ),
        }
    }
}

fn print_sources() {
    println!("{:<18} {:<10} FORMAT", "SOURCE", "DATASET");
    for source in Source::all() {
        println!(
            "{:<18} {:<10} {}",
            source.as_str(),
            source.dane_dataset_id().unwrap_or("-"),
            source.format()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn env_filter_parses_valid_directives() {
        assert_eq!(env_filter(Ok("debug".to_string())).to_string(), "debug");
        assert_eq!(
            env_filter(Ok("uke_ingestor=warn".to_string())).to_string(),
            "uke_ingestor=warn"
        );
    }

    #[test]
    fn env_filter_falls_back_to_info_when_invalid() {
        assert_eq!(
            env_filter(Ok("uke_ingestor=bogus-level".to_string())).to_string(),
            "info"
        );
    }

    #[test]
    fn env_filter_falls_back_to_info_when_empty() {
        assert_eq!(env_filter(Ok(String::new())).to_string(), "info");
        assert_eq!(env_filter(Ok("   ".to_string())).to_string(), "info");
        assert_eq!(env_filter(Ok("\t\n".to_string())).to_string(), "info");
    }

    #[test]
    fn env_filter_falls_back_to_info_when_not_present() {
        assert_eq!(
            env_filter(Err(std::env::VarError::NotPresent)).to_string(),
            "info"
        );
    }

    #[cfg(unix)]
    #[test]
    fn env_filter_falls_back_to_info_when_not_unicode() {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;

        let raw = Err(std::env::VarError::NotUnicode(OsString::from_vec(vec![
            0xff,
        ])));
        assert_eq!(env_filter(raw).to_string(), "info");
    }
}
