//! Binary entry point for the UKE ingestor.

use clap::Parser;
use tracing_subscriber::EnvFilter;

use uke_ingestor::cli::{Cli, Command};
use uke_ingestor::config::Config;
use uke_ingestor::error::{IngestError, Result};
use uke_ingestor::sources::Source;

fn main() -> Result<()> {
    let _ = dotenvy::dotenv();
    init_tracing();

    let cli = Cli::parse();
    let config = Config::from_env()?;
    dispatch(cli.command, &config)
}

fn init_tracing() {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();
}

fn dispatch(command: Command, _config: &Config) -> Result<()> {
    match command {
        Command::Run(_args) => Err(IngestError::Config(
            "run pipeline is not implemented yet".to_string(),
        )),
        Command::Sources => {
            print_sources();
            Ok(())
        }
        Command::SeedReference(_args) => {
            Err(IngestError::Config("not implemented yet".to_string()))
        }
    }
}

fn print_sources() {
    println!("{:<18} DATASET", "SOURCE");
    for source in Source::all() {
        println!(
            "{:<18} {}",
            source.as_str(),
            source.dane_dataset_id().unwrap_or("-")
        );
    }
}
