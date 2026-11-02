//! Command-line interface for the watchdog bot.

use clap::{Args, Parser, Subcommand};

/// Watchdog matcher and alert delivery for the RF platform.
#[derive(Debug, Parser)]
#[command(name = "watchdog-bot", version, about)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

/// Watchdog subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Run the matcher loop.
    Run(RunArgs),
}

/// Arguments for `run`.
#[derive(Debug, Args)]
pub struct RunArgs {
    /// Run one matcher, dispatcher, health, and maintenance pass, then exit.
    #[arg(long)]
    pub once: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn run_defaults_to_looping() {
        let cli = Cli::try_parse_from(["watchdog-bot", "run"]).expect("parse");
        let Command::Run(args) = cli.command;
        assert!(!args.once);
    }

    #[test]
    fn run_parses_once() {
        let cli = Cli::try_parse_from(["watchdog-bot", "run", "--once"]).expect("parse");
        let Command::Run(args) = cli.command;
        assert!(args.once);
    }

    #[test]
    fn requires_a_subcommand() {
        assert!(Cli::try_parse_from(["watchdog-bot"]).is_err());
        assert!(Cli::try_parse_from(["watchdog-bot", "dispatch"]).is_err());
    }
}
