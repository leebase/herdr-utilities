use herdr_recover::{adapters, correlate, format, herdr, reconcile, snapshot, time_util};

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Debug)]
struct CliArgs {
    command: String,
    target: Option<String>,
    json: bool,
    offline: bool,
    dry_run: bool,
    home_dir: PathBuf,
    herdr_config_dir: PathBuf,
    state_dir: PathBuf,
    chief_root: PathBuf,
}

fn default_home() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn detect_host() -> String {
    if let Ok(h) = std::fs::read_to_string("/etc/hostname") {
        let t = h.trim();
        if !t.is_empty() {
            return t.to_string();
        }
    }
    env::var("HOSTNAME").unwrap_or_else(|_| "unknown".to_string())
}

fn parse_args() -> Result<CliArgs, String> {
    let mut args = env::args().skip(1);
    let Some(command) = args.next() else {
        return Err(usage());
    };
    if matches!(command.as_str(), "-h" | "--help" | "help") {
        return Err(usage());
    }

    let home = default_home();
    let mut herdr_config_dir = home.join(".config/herdr");
    let mut state_dir = home.join(".local/state/herdr-recover");
    let mut chief_root = home.join("projects/chief-of-staff");
    let mut home_dir = home;
    let mut json = false;
    let mut offline = false;
    let mut dry_run = false;
    let mut target: Option<String> = None;

    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--json" => json = true,
            "--offline" => offline = true,
            "--dry-run" => dry_run = true,
            "--home" => {
                home_dir = PathBuf::from(args.next().ok_or("missing value for --home")?);
                herdr_config_dir = home_dir.join(".config/herdr");
            }
            "--herdr-config" => {
                herdr_config_dir =
                    PathBuf::from(args.next().ok_or("missing value for --herdr-config")?);
            }
            "--state-dir" => {
                state_dir = PathBuf::from(args.next().ok_or("missing value for --state-dir")?);
            }
            "--chief-root" => {
                chief_root = PathBuf::from(args.next().ok_or("missing value for --chief-root")?);
            }
            "-h" | "--help" => return Err(usage()),
            other if other.starts_with('-') => {
                return Err(format!("unknown flag: {other}\n\n{}", usage()));
            }
            other => {
                if target.is_none() {
                    target = Some(other.to_string());
                } else {
                    return Err(format!("unexpected argument: {other}\n\n{}", usage()));
                }
            }
        }
    }

    if !matches!(
        command.as_str(),
        "list" | "inspect" | "snapshot" | "commands" | "resume"
    ) {
        return Err(format!("unknown command: {command}\n\n{}", usage()));
    }
    if matches!(command.as_str(), "inspect" | "resume") && target.is_none() {
        return Err(format!(
            "{command} requires a WORKSPACE argument\n\n{}",
            usage()
        ));
    }

    Ok(CliArgs {
        command,
        target,
        json,
        offline,
        dry_run,
        home_dir,
        herdr_config_dir,
        state_dir,
        chief_root,
    })
}

fn usage() -> String {
    "Usage:
  herdr-recover list [--json]
  herdr-recover inspect <WORKSPACE> [--json]
  herdr-recover commands [--json]
  herdr-recover resume <WORKSPACE> [--dry-run]
  herdr-recover snapshot [--json]

Options:
  --offline              Skip live `herdr` CLI queries; use persisted state/snapshots only
  --dry-run              With `resume`, print the command without launching the CLI
  --home <PATH>          Override HOME directory
  --herdr-config <PATH>  Override Herdr config directory (~/.config/herdr)
  --state-dir <PATH>     Override snapshot directory (~/.local/state/herdr-recover)
  --chief-root <PATH>    Override Chief of Staff repo root (~/projects/chief-of-staff)
  --json                 Emit deterministic JSON"
        .to_string()
}

fn main() -> ExitCode {
    let args = match parse_args() {
        Ok(a) => a,
        Err(msg) => {
            eprintln!("{msg}");
            return if msg.starts_with("Usage:") {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            };
        }
    };

    let now_s = time_util::now_epoch_s();
    let host = detect_host();
    let allow_live = !args.offline && env::var("HERDR_ENV").ok().as_deref() == Some("1");

    let herdr_disc = herdr::discover_herdr(&args.herdr_config_dir, allow_live);
    let session_cat = adapters::load_all_sessions(&args.home_dir);
    let estate_ctx = correlate::load_estate_context(&args.chief_root, now_s);
    let prev_snap = snapshot::load_snapshot(&args.state_dir);

    let mut inv = reconcile::reconcile(
        &herdr_disc,
        &session_cat.records,
        &estate_ctx,
        prev_snap.as_ref(),
        &host,
        now_s,
    );
    inv.warnings.extend(session_cat.warnings);

    match args.command.as_str() {
        "list" => {
            if args.json {
                println!("{}", serde_json::to_string_pretty(&inv).unwrap());
            } else {
                print!("{}", format::format_list(&inv));
            }
            ExitCode::SUCCESS
        }
        "inspect" => {
            let needle = args.target.as_deref().unwrap_or("");
            let found = inv.workspaces.iter().find(|w| {
                w.workspace_id.eq_ignore_ascii_case(needle) || w.label.eq_ignore_ascii_case(needle)
            });
            match found {
                Some(w) => {
                    if args.json {
                        println!("{}", serde_json::to_string_pretty(w).unwrap());
                    } else {
                        print!("{}", format::format_inspect(w));
                    }
                    ExitCode::SUCCESS
                }
                None => {
                    eprintln!("workspace not found: {needle}");
                    ExitCode::from(1)
                }
            }
        }
        "commands" => {
            if args.json {
                let rows: Vec<_> = inv
                    .workspaces
                    .iter()
                    .map(|w| {
                        serde_json::json!({
                            "workspace_id": w.workspace_id,
                            "label": w.label,
                            "state": w.state,
                            "cli": w.cli,
                            "native_session_id": w.native_session_id,
                            "resume_command": w.resume_command,
                            "resume_refused_reason": w.resume_refused_reason,
                        })
                    })
                    .collect();
                println!("{}", serde_json::to_string_pretty(&rows).unwrap());
            } else {
                print!("{}", format::format_commands(&inv));
            }
            ExitCode::SUCCESS
        }
        "resume" => {
            let needle = args.target.as_deref().unwrap_or("");
            let matches: Vec<_> = inv
                .workspaces
                .iter()
                .filter(|w| {
                    w.workspace_id.eq_ignore_ascii_case(needle)
                        || w.label.eq_ignore_ascii_case(needle)
                })
                .collect();
            if matches.is_empty() {
                eprintln!("workspace not found: {needle}");
                return ExitCode::from(1);
            }
            if matches.len() > 1 {
                eprintln!(
                    "refusing resume: '{needle}' matches {} workspaces",
                    matches.len()
                );
                return ExitCode::from(1);
            }
            let w = matches[0];
            if !w.state.allows_resume_command() || !w.backing_exists || w.resume_command.is_none() {
                eprintln!(
                    "refusing resume for {} ({}): {}",
                    w.workspace_id,
                    w.label,
                    w.resume_refused_reason.as_deref().unwrap_or("unresolved")
                );
                return ExitCode::from(1);
            }
            let sid = match w.native_session_id.as_deref() {
                Some(s) if herdr_recover::model::is_safe_session_id(s) => s,
                _ => {
                    eprintln!("refusing resume: invalid or missing native session ID");
                    return ExitCode::from(1);
                }
            };
            let (bin, cli_args): (&str, Vec<&str>) = match w.cli {
                herdr_recover::model::AgentCli::Codex => ("codex", vec!["resume", sid]),
                herdr_recover::model::AgentCli::Claude => ("claude", vec!["--resume", sid]),
                herdr_recover::model::AgentCli::OpenCode => ("opencode", vec!["--session", sid]),
                herdr_recover::model::AgentCli::Agy => ("agy", vec!["--conversation", sid]),
                herdr_recover::model::AgentCli::Omp => ("omp", vec!["--resume", sid]),
                herdr_recover::model::AgentCli::Unknown => {
                    eprintln!("refusing resume: unsupported CLI");
                    return ExitCode::from(1);
                }
            };
            eprintln!(
                "Resuming {} ({}): {}",
                w.workspace_id,
                w.label,
                w.resume_command.as_deref().unwrap_or("")
            );
            if args.dry_run {
                println!("{}", w.resume_command.as_deref().unwrap_or(""));
                return ExitCode::SUCCESS;
            }
            if let Some(dir) = w.cwd.as_deref() {
                if let Err(e) = env::set_current_dir(dir) {
                    eprintln!("failed to chdir to {dir}: {e}");
                    return ExitCode::from(1);
                }
            }
            #[cfg(unix)]
            {
                use std::os::unix::process::CommandExt;
                let err = std::process::Command::new(bin).args(&cli_args).exec();
                eprintln!("failed to exec {bin}: {err}");
                ExitCode::from(1)
            }
            #[cfg(not(unix))]
            {
                match std::process::Command::new(bin).args(&cli_args).status() {
                    Ok(st) if st.success() => ExitCode::SUCCESS,
                    Ok(st) => ExitCode::from(st.code().unwrap_or(1) as u8),
                    Err(e) => {
                        eprintln!("failed to launch {bin}: {e}");
                        ExitCode::from(1)
                    }
                }
            }
        }
        "snapshot" => match snapshot::write_snapshot_atomic(&args.state_dir, &inv) {
            Ok(path) => {
                if args.json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&serde_json::json!({
                            "snapshot_path": path.display().to_string(),
                            "workspace_count": inv.workspaces.len(),
                            "generated_at": inv.generated_at,
                        }))
                        .unwrap()
                    );
                } else {
                    println!(
                        "Wrote atomic snapshot ({} workspaces) to {}",
                        inv.workspaces.len(),
                        path.display()
                    );
                }
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("snapshot failed: {e}");
                ExitCode::from(1)
            }
        },
        _ => ExitCode::from(2),
    }
}
