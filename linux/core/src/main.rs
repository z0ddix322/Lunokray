//! Native helper shared by the Linux desktop front ends.
mod search;
use std::{env, process::ExitCode};

const HELP: &str = "Lunokray for Linux
Usage: lunokray-core search QUERY [--limit N] [--home-only | --root FOLDER ...]
       lunokray-core --version
Search prints newline-delimited JSON, with one result per line.";

fn main() -> ExitCode {
    let args: Vec<_> = env::args().skip(1).collect();
    let result = match args.first().map(String::as_str) {
        Some("search") => search::run(&args[1..]),
        Some("--version") => {
            println!("lunokray-core {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some("--help" | "-h") | None => {
            println!("{HELP}");
            Ok(())
        }
        _ => Err(HELP.into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::from(2)
        }
    }
}
