//! `yog-script`: Yog Script's tool on its compiler (`yog-script-build`):
//! `yog-script check <file>...` checks sources, `yog-script test <file>...`
//! runs their tests, `yog-script source <path>`
//! checks one from stdin (for an editor), `yog-script index <mc>` builds a
//! version's class index.

mod commands;

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .build()
        .expect("initialize script runtime");
    // Warnings and errors go to stderr, said as the Yog CLI says them.
    let logging = runtime
        .block_on(async {
            yog_logging::install_current(|level, message| {
                let said = match level {
                    yog_logging::Level::Info => "note",
                    yog_logging::Level::Warn => "warning",
                    yog_logging::Level::Error => "error",
                };
                eprintln!("{said}: {message}");
            })
        })
        .expect("initialize process logging");
    let args: Vec<String> = std::env::args().collect();
    let rest = args.get(2..).unwrap_or_default();
    let word = args.get(1).map(String::as_str);
    let result = match commands::find(word) {
        Some(command) => (command.run)(rest),
        None => Err(format!(
            "unknown command: {}\n{}",
            word.unwrap_or_default(),
            commands::USAGE
        )),
    };
    let drained = runtime
        .block_on(logging.shutdown())
        .map_err(|error| error.to_string());
    if let Err(e) = result.and(drained) {
        eprintln!("{}: error: {e}", yog_ids::program::SCRIPT);
        std::process::exit(1);
    }
}
