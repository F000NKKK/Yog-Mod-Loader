//! The independent Yog Script language server over standard input/output.

use std::process::ExitCode;

fn main() -> ExitCode {
    let mut args = std::env::args_os().skip(1);
    if let Some(arg) = args.next() {
        return match (arg.to_str(), args.next()) {
            (Some("--version" | "-V"), None) => {
                println!("yog-script-analyzer {}", env!("CARGO_PKG_VERSION"));
                ExitCode::SUCCESS
            }
            (Some("--help" | "-h"), None) => {
                println!(
                    "yog-script-analyzer [--version | --help]\nRuns the Yog Script language server over stdio."
                );
                ExitCode::SUCCESS
            }
            _ => {
                eprintln!("Usage: yog-script-analyzer [--version | --help]");
                ExitCode::FAILURE
            }
        };
    }
    // Never mix logging with the framed JSON-RPC stream.
    yog_logging::set_sink(|level, message| eprintln!("{level:?}: {message}"));
    match yog_script_analyzer::lsp::run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("yog-script-analyzer: {error}");
            ExitCode::FAILURE
        }
    }
}
