//! The independent Yog Script language server.

use std::{io, process::ExitCode};

const USAGE: &str = "Usage: yog-script-analyzer [--stdio | --listen <endpoint> [--health-listen <endpoint>] | --version | --help]";

fn main() -> ExitCode {
    // Never mix logging with the framed JSON-RPC stream.
    yog_logging::set_sink(|level, message| eprintln!("{level:?}: {message}"));
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let result = match args.as_slice() {
        [] => yog_script_analyzer::lsp::run(),
        [arg] if arg == "--stdio" => yog_script_analyzer::lsp::run(),
        [arg] if arg == "--version" || arg == "-V" => {
            println!("yog-script-analyzer {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        [arg] if arg == "--help" || arg == "-h" => {
            println!("{USAGE}\nStarts stdio LSP or a private local daemon; no TCP listener.");
            Ok(())
        }
        [arg, endpoint] if arg == "--listen" => match endpoint.to_str() {
            Some(endpoint) => yog_script_analyzer::lsp::listen(endpoint),
            None => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "IPC endpoint must be UTF-8",
            )),
        },
        [arg, endpoint, health_arg, health]
            if arg == "--listen" && health_arg == "--health-listen" =>
        {
            match (endpoint.to_str(), health.to_str()) {
                (Some(endpoint), Some(health)) => {
                    yog_script_analyzer::lsp::listen_with_health(endpoint, health)
                }
                _ => Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "IPC endpoints must be UTF-8",
                )),
            }
        }
        _ => Err(io::Error::new(io::ErrorKind::InvalidInput, USAGE)),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("yog-script-analyzer: {error}");
            ExitCode::FAILURE
        }
    }
}
