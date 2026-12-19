//! The `ov-creds` command.

use std::process::ExitCode;

use clap::{Parser, Subcommand};
use ov_core::OvError;
use ov_creds::host::make_host;
use ov_creds::prompt::Terminal;
use ov_creds::session::{Session, DEFAULT_ISSUER};

/// Keep git, Docker and SSH credentials in an OpenVireo vault.
#[derive(Parser)]
#[command(version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Sign in to your OpenVireo account
    Login {
        /// The account's email (asked for if you leave it out)
        email: Option<String>,
        /// The account server
        #[arg(long, default_value = DEFAULT_ISSUER)]
        issuer: String,
    },
    /// Show who is signed in (exit code 1 when nobody is)
    Status,
    /// Sign out
    Logout {
        /// Also remove the Secret Key from this device
        #[arg(long)]
        forget: bool,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    match run(Cli::parse().command).await {
        Ok(code) => code,
        Err(e) => {
            eprintln!("ov-creds: {}", e.message);
            ExitCode::FAILURE
        }
    }
}

async fn run(command: Command) -> Result<ExitCode, OvError> {
    let session = Session::new(make_host()?);
    match command {
        Command::Login { email, issuer } => {
            let account = session.login(&issuer, email, &Terminal).await?;
            println!("Signed in as {}.", account.email().unwrap_or_default());
        }
        Command::Status => {
            let Some(s) = session.status().await? else {
                println!("Not signed in.");
                return Ok(ExitCode::FAILURE);
            };
            println!("Signed in as {}", s.email);
            println!("  server   {}", s.issuer);
            println!("  session  {}", if s.offline { "not checked (offline)" } else { "active" });
            println!("  device   {}", if s.trusted { "trusted" } else { "not trusted" });
        }
        Command::Logout { forget } => match session.logout(forget).await? {
            Some(email) => println!("Signed out {email}."),
            None => println!("Not signed in."),
        },
    }
    Ok(ExitCode::SUCCESS)
}
