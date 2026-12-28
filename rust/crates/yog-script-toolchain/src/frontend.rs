//! The public command groups and worker boundaries. Each worker uses the same
//! project operations, but the coordinator never runs a grouped worker inline.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Role {
    Coordinator,
    Generator,
    Compiler,
    Analyzer,
}

type CommandSpec = (&'static str, &'static [&'static str]);
type GroupSpec = (&'static str, &'static [CommandSpec]);

const GROUPS: &[GroupSpec] = &[
    (
        "project",
        &[
            ("new", &["new"]),
            ("add", &["add"]),
            ("remove", &["remove"]),
        ],
    ),
    (
        "generate",
        &[
            ("workspace", &["prepare"]),
            ("script", &["emit-native"]),
            ("imports", &["generate-import"]),
            ("ui", &["ui", "gen"]),
            ("resources", &["res", "check"]),
            ("content", &["content", "check"]),
        ],
    ),
    (
        "compile",
        &[
            ("build", &["build"]),
            ("native", &["compile-native"]),
            ("check", &["check"]),
            ("clean", &["clean-generated"]),
            ("bench", &["bench"]),
            ("designer", &["designer-lib"]),
        ],
    ),
    ("game", &[("run", &["run"]), ("control", &["control"])]),
    ("package", &[("publish", &["publish"])]),
    (
        "tools",
        &[
            ("setup", &["setup"]),
            ("doctor", &["doctor"]),
            ("sdk", &["sdk"]),
            ("schema", &["schema"]),
            ("data", &["data"]),
            ("import", &["import"]),
            ("mappings", &["mappings"]),
            ("version", &["version"]),
        ],
    ),
];

fn group(name: &str) -> Option<&'static [CommandSpec]> {
    GROUPS
        .iter()
        .find(|(group, _)| *group == name)
        .map(|(_, commands)| *commands)
}

fn usage(group: &str, name: &str) -> &'static str {
    match (group, name) {
        ("project", "new") => "<name>    Create a mod project",
        ("project", "add") => "<crate>    Add a Rust dependency",
        ("project", "remove") => "<crate>    Remove a Rust dependency",
        ("generate", "script") => {
            "<file.ys>...    Generate a standalone native Rust compilation unit"
        }
        ("generate", "imports") => {
            "<metadata.ydata> <address> <class> [--required]    Generate typed Rust import declarations"
        }
        ("generate", "workspace") => "[--json]    Generate the IDE workspace and bindings",
        ("generate", "ui") => "[files | --editor]    Generate UI source from YUI",
        ("generate", "resources") => "    Validate and generate resources",
        ("generate", "content") => "    Validate and generate content bindings",
        ("compile", "native") => {
            "<file.g.rs> --out <libname.rlib> --crate-name <name>    Compile generated Rust without regenerating"
        }
        ("compile", "build") => "[debug|release] [--dev]    Build and package the mod",
        ("compile", "clean") => {
            "    Remove generated build outputs while holding the project lease"
        }
        ("compile", "check") => "    Check the mod for this machine",
        ("compile", "bench") => "[filter]    Run native benchmarks",
        ("compile", "designer") => "    Compile the designer library",
        ("game", "run") => "<target> [--debug] | --list    Launch or list game targets",
        ("game", "control") => "hot-reload <mod.yog>... | reload-resources",
        ("package", "publish") => "exports    Publish a mod's exported API",
        ("tools", "setup") => "    Install build dependencies",
        ("tools", "doctor") => "[--json]    Report toolchain dependencies",
        ("tools", "schema") => "<format>    Print the format schema",
        ("tools", "data") => "text <file> | bin <file>... | git",
        ("tools", "import") => "resourcepack <zip|dir> | bbmodel <file.bbmodel>",
        ("tools", "mappings") => "    Manage Minecraft mappings",
        ("tools", "version") => "    Print the CLI version",
        _ => "",
    }
}

fn invocation(role: Role, group: &str) -> String {
    if role == Role::Coordinator {
        format!("yog {group}")
    } else {
        worker_name(role).to_owned()
    }
}

fn help(role: Role, group_name: &str) {
    println!("Usage: {} <command> [args]\n", invocation(role, group_name));
    if let Some(commands) = group(group_name) {
        for (name, _) in commands {
            println!("  {name} {}", usage(group_name, name));
        }
    }
    if matches!(group_name, "generate" | "compile") {
        if role == Role::Coordinator {
            println!("\nThe coordinator connects to the supervised profile service automatically.");
        } else {
            println!("\nThis worker runs standalone. --version prints its installed version.");
        }
    }
}

fn command_help(role: Role, group_name: &str, name: &str) -> Result<(), String> {
    let commands = group(group_name).ok_or("unknown command group")?;
    if !commands.iter().any(|(sub, _)| *sub == name) {
        return Err(format!("unknown {group_name} command: {name}"));
    }
    println!(
        "Usage: {} {name} {}",
        invocation(role, group_name),
        usage(group_name, name)
    );
    Ok(())
}

fn is_help(word: Option<&String>) -> bool {
    word.is_none_or(|word| matches!(word.as_str(), "help" | "--help" | "-h"))
}

pub(crate) fn arguments(group_name: &str, rest: &[String]) -> Result<Vec<String>, String> {
    let name = rest.first().ok_or("command required")?;
    let commands = group(group_name).ok_or("unknown command group")?;
    let (_, prefix) = commands
        .iter()
        .find(|(sub, _)| *sub == name)
        .ok_or_else(|| format!("unknown {group_name} command: {name}"))?;
    Ok(std::iter::once("yog".into())
        .chain(prefix.iter().map(|s| (*s).into()))
        .chain(rest[1..].iter().cloned())
        .collect())
}

pub(crate) fn worker_group(role: Role) -> &'static str {
    match role {
        Role::Generator => "generate",
        Role::Compiler => "compile",
        Role::Analyzer => "",
        Role::Coordinator => "",
    }
}

pub(crate) fn worker_name(role: Role) -> &'static str {
    match role {
        Role::Generator => "yog-script-generator",
        Role::Compiler => "yog-script-compiler",
        Role::Analyzer => "yog-script-analyzer",
        Role::Coordinator => "yog",
    }
}

#[cfg(unix)]
pub(crate) async fn cancellation() -> std::io::Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result,
        _ = terminate.recv() => Ok(()),
    }
}

#[cfg(not(unix))]
pub(crate) async fn cancellation() -> std::io::Result<()> {
    tokio::signal::ctrl_c().await
}

pub(crate) async fn stop_worker(
    child: &mut yog_worker_channel::process::ManagedChild,
) -> std::io::Result<()> {
    child.stop().await
}

// The two service types can work on different projects concurrently,
// but neither may regenerate or compile the same workspace while the other
// owns it. The OS releases this lease if the actual job process exits.
fn lock_project(role: Role, build: &str) -> Result<Option<std::fs::File>, String> {
    crate::project::sdk::require(role, build)?;
    crate::cli::require_profile_toolchain()?;
    let Ok(root) = crate::project::manifest::project_root() else {
        return Ok(None); // the operation will report its own no-project error
    };
    let dir = root.join(yog_ids::project::OBJ);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let lock = dir.join("worker.lock");
    if std::fs::symlink_metadata(&lock).is_ok_and(|m| !m.is_file()) {
        return Err("project worker lock is not a regular file".into());
    }
    let file = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(&lock)
        .map_err(|e| e.to_string())?;
    file.try_lock()
        .map_err(|e| format!("project already has an active worker job: {e}"))?;
    Ok(Some(file))
}

async fn local(args: Vec<String>) -> Result<i32, String> {
    tokio::task::spawn_blocking(move || crate::cli::main(&args))
        .await
        .map_err(|e| e.to_string())
}

async fn run(role: Role, build: &'static str, mut args: Vec<String>) -> Result<i32, String> {
    if role != Role::Coordinator {
        #[cfg(unix)]
        if args.get(1).is_some_and(|s| s == "--guard") {
            arguments(worker_group(role), &args[2..])?;
            let result = crate::service::guardian::run(&args[2..]).await;
            // Tokio's blocking stdin task cannot be interrupted after the
            // actual child has exited; the guardian has already reaped its
            // job before dropping the OS process and its control pipe.
            match result {
                Ok(code) => std::process::exit(code),
                Err(message) => {
                    eprintln!("job guardian: {message}");
                    std::process::exit(1);
                }
            }
        }
        if args.get(1).is_some_and(|s| s == "--job") {
            use tokio::io::AsyncReadExt;
            if tokio::io::stdin()
                .read_u8()
                .await
                .map_err(|e| e.to_string())?
                != 1
            {
                return Err("invalid worker launch gate".into());
            }
            args.remove(1);
        }
        if args.get(1).is_some_and(|s| s == "--stdio") {
            if args.len() != 2 {
                return Err("usage: worker --stdio".into());
            }
            crate::service::stdio(role, build).await?;
            return Ok(0);
        }
        if args.get(1).is_some_and(|s| s == "--listen") {
            let [_, _, endpoint] = args.as_slice() else {
                return Err("usage: worker --listen <local endpoint>".into());
            };
            crate::service::listen(role, build, endpoint).await?;
            return Ok(0);
        }
        let group = worker_group(role);
        if args.len() == 2 && matches!(args[1].as_str(), "--version" | "-V") {
            println!("{} {}", worker_name(role), build);
            return Ok(0);
        }
        if is_help(args.get(1)) {
            help(role, group);
            return Ok(0);
        }
        if args
            .get(2)
            .is_some_and(|s| matches!(s.as_str(), "--help" | "-h"))
        {
            command_help(role, group, &args[1])?;
            return Ok(0);
        }
        let legacy = arguments(group, &args[1..])?;
        let _project = lock_project(role, build)?;
        return local(legacy).await;
    }
    if args.get(1).is_some_and(|s| s == "tools")
        && args.get(2).is_some_and(|s| s == "sdk")
        && args.get(3).is_some_and(|s| s == "--json")
        && args.len() == 4
    {
        println!("{}", crate::project::sdk::describe()?);
        return Ok(0);
    }
    // A maintenance stop is tied to this executable and product, never to a
    // potentially missing or changed project SDK.
    if args.get(1).is_some_and(|s| s == "services")
        && args.get(2).is_some_and(|s| s == "stop-all")
        && args.len() == 3
    {
        crate::service::control::stop_all().await?;
        return Ok(0);
    }
    if !is_help(args.get(1))
        && !args
            .iter()
            .skip(1)
            .any(|s| matches!(s.as_str(), "--help" | "-h"))
        && !matches!(
            args.get(1).map(String::as_str),
            Some("--version" | "-V" | "version")
        )
        && !(args.get(1).is_some_and(|s| s == "tools")
            && args.get(2).is_some_and(|s| s == "version"))
    {
        if let Some(code) = crate::project::dispatch::dispatch(build, &args[1..]).await? {
            return Ok(code);
        }
        crate::project::sdk::require(role, build)?;
    }
    if args.get(1).is_some_and(|s| s == "services") {
        match args.get(2).map(String::as_str) {
            Some("supervise") if args.len() == 3 || (args.len() == 4 && args[3] == "--local") => {
                crate::service::supervise(args.len() == 4).await?;
                return Ok(0);
            }
            Some("lsp") if args.len() == 3 => {
                let result = crate::service::lsp::run().await;
                // Tokio's stdin reader may remain blocked after a daemon
                // disconnect. The relay has already flushed all output.
                match result {
                    Ok(()) => std::process::exit(0),
                    Err(message) => {
                        eprintln!("yog lsp transport: {message}");
                        std::process::exit(1);
                    }
                }
            }
            Some("start") if args.len() == 3 => {
                crate::service::control::start().await?;
                return Ok(0);
            }
            Some("status")
                if args[3..]
                    .iter()
                    .all(|arg| matches!(arg.as_str(), "--json" | "--require-ready")) =>
            {
                let status = crate::service::control::status().await?;
                println!("{status}");
                return Ok(
                    if args[3..].iter().any(|arg| arg == "--require-ready")
                        && !crate::service::control::ready(&status)
                    {
                        1
                    } else {
                        0
                    },
                );
            }
            Some("stop") if args.len() == 3 => {
                crate::service::control::stop().await?;
                return Ok(0);
            }
            None | Some("--help" | "-h" | "help") => {
                println!(
                    "Usage: yog services <start|status|stop|stop-all|lsp|supervise>\nManage this product/version’s background services. status --json prints health; lsp opens a standard stdio language-server session."
                );
                return Ok(0);
            }
            _ => return Err("unknown services command".into()),
        }
    }
    if is_help(args.get(1)) {
        if let Some(group_name) = args.get(2) {
            if group(group_name).is_none() {
                return Err(format!("unknown command group: {group_name}"));
            }
            if let Some(command) = args.get(3) {
                command_help(role, group_name, command)?;
            } else {
                help(role, group_name);
            }
            return Ok(0);
        }
        println!("Yog mod toolchain\n\nUsage: yog <group> <command> [args]\n");
        println!(
            "  project    Create and manage a project\n  generate   Generate source and bindings\n  compile    Build, check and benchmark\n  game       Run and control the game\n  package    Publish packages\n  tools      Toolchain and data utilities\n  services   Run the worker supervisor\n\nUse yog <group> --help for commands."
        );
        return Ok(0);
    }
    if let Some(group_name) = args.get(1)
        && group(group_name).is_some()
    {
        if is_help(args.get(2)) {
            help(role, group_name);
            return Ok(0);
        }
        if matches!(group_name.as_str(), "generate" | "compile")
            && args.get(2).is_some_and(|s| s == "--channel")
        {
            let endpoint = args.get(3).ok_or("missing worker channel endpoint")?;
            let rest = args.get(4..).unwrap_or_default();
            arguments(group_name, rest)?;
            let role = if group_name == "generate" {
                Role::Generator
            } else {
                Role::Compiler
            };
            return crate::service::execute(role, endpoint, rest).await;
        }
        if args
            .get(3)
            .is_some_and(|s| matches!(s.as_str(), "--help" | "-h"))
        {
            command_help(role, group_name, &args[2])?;
            return Ok(0);
        }
        let legacy = arguments(group_name, &args[2..])?;
        match group_name.as_str() {
            "generate" => {
                return crate::service::control::execute(Role::Generator, &args[2..]).await;
            }
            "compile" => return crate::service::control::execute(Role::Compiler, &args[2..]).await,
            _ => return local(legacy).await,
        }
    }
    if args.get(1).is_some_and(|word| word == "clean-generated") {
        return Err("use yog compile clean".into());
    }
    // Existing editor calls remain operational until IDLE migrates to the
    // grouped interface. They share the implementation, not separate logic.
    local(args).await
}

pub(crate) fn main(role: Role, build: &'static str) {
    #[cfg(windows)]
    if let Err(error) = crate::service::stdio_inheritance::protect() {
        eprintln!(
            "{}: could not isolate standard handles: {error}",
            worker_name(role)
        );
        std::process::exit(1);
    }
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build();
    let result = runtime.map_err(|e| e.to_string()).and_then(|runtime| {
        runtime.block_on(async {
            let logging = yog_logging::install_current(|level, message| {
                let said = match level {
                    yog_logging::Level::Info => "note",
                    yog_logging::Level::Warn => "warning",
                    yog_logging::Level::Error => "error",
                };
                eprintln!("{said}: {message}");
            })
            .map_err(|error| error.to_string())?;
            let result = run(role, build, std::env::args().collect()).await;
            logging
                .shutdown()
                .await
                .map_err(|error| error.to_string())?;
            result
        })
    });
    let code = result.unwrap_or_else(|e| {
        eprintln!("{}: error: {e}", worker_name(role));
        1
    });
    std::process::exit(code);
}
