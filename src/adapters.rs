use crate::model::{is_safe_session_id, AgentCli, NativeSessionRecord};
use crate::time_util::{format_utc_iso, parse_iso_utc_epoch};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::Path;
use std::process::Command;

#[derive(Debug, Default)]
pub struct SessionCatalog {
    pub records: Vec<NativeSessionRecord>,
    pub warnings: Vec<String>,
}

/// Runs a static, read-only SQLite query returning JSON rows via `sqlite3 -readonly -json`.
/// Never interpolates untrusted strings into SQL.
fn sqlite_query_json(db_path: &Path, sql: &str) -> Result<Vec<Value>, String> {
    if !db_path.is_file() {
        return Ok(Vec::new());
    }
    let output = Command::new("sqlite3")
        .arg("-readonly")
        .arg("-json")
        .arg(db_path)
        .arg(sql)
        .output()
        .map_err(|e| format!("spawn sqlite3 on {}: {e}", db_path.display()))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "sqlite3 failed on {}: {}",
            db_path.display(),
            stderr.trim()
        ));
    }
    let stdout = output.stdout;
    if stdout.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(Vec::new());
    }
    serde_json::from_slice(&stdout)
        .map_err(|e| format!("parse sqlite3 JSON from {}: {e}", db_path.display()))
}

pub fn load_all_sessions(home_dir: &Path) -> SessionCatalog {
    let mut cat = SessionCatalog::default();

    load_codex(home_dir, &mut cat);
    load_claude(home_dir, &mut cat);
    load_opencode(home_dir, &mut cat);
    load_agy(home_dir, &mut cat);
    load_omp(home_dir, &mut cat);

    cat
}

fn load_codex(home_dir: &Path, cat: &mut SessionCatalog) {
    let db = home_dir.join(".codex/state_5.sqlite");
    if db.is_file() {
        let sql = "SELECT id, name, title, cwd, model, reasoning_effort, created_at, updated_at, rollout_path FROM threads ORDER BY updated_at DESC LIMIT 500;";
        match sqlite_query_json(&db, sql) {
            Ok(rows) => {
                for r in rows {
                    let Some(id) = r.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if !is_safe_session_id(id) {
                        continue;
                    }
                    let created_s = r.get("created_at").and_then(Value::as_i64);
                    let updated_s = r.get("updated_at").and_then(Value::as_i64);
                    let model = r.get("model").and_then(Value::as_str).map(|m| {
                        match r.get("reasoning_effort").and_then(Value::as_str) {
                            Some(eff) if !eff.is_empty() => format!("{m} ({eff})"),
                            _ => m.to_string(),
                        }
                    });
                    let title = r
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| r.get("title").and_then(Value::as_str))
                        .map(|s| truncate_chars(s, 120));
                    let rollout = r
                        .get("rollout_path")
                        .and_then(Value::as_str)
                        .map(String::from);
                    let backing_exists = rollout
                        .as_deref()
                        .map(|p| Path::new(p).is_file())
                        .unwrap_or(false);

                    cat.records.push(NativeSessionRecord {
                        cli: AgentCli::Codex,
                        native_session_id: id.to_string(),
                        title,
                        model,
                        cwd: r.get("cwd").and_then(Value::as_str).map(String::from),
                        created_at: created_s.map(format_utc_iso),
                        created_epoch_s: created_s,
                        last_activity_at: updated_s.map(format_utc_iso),
                        last_activity_epoch_s: updated_s,
                        status_hint: None,
                        backing_path: rollout,
                        backing_exists,
                        source: "codex:state_5.sqlite".to_string(),
                    });
                }
            }
            Err(e) => cat.warnings.push(e),
        }
    }

    // Supplement titles from session_index.jsonl if missing.
    let idx_path = home_dir.join(".codex/session_index.jsonl");
    if let Ok(file) = File::open(&idx_path) {
        let mut by_id: BTreeMap<String, usize> = cat
            .records
            .iter()
            .enumerate()
            .filter(|(_, r)| r.cli == AgentCli::Codex)
            .map(|(i, r)| (r.native_session_id.clone(), i))
            .collect();
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let Ok(v) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let Some(id) = v.get("id").and_then(Value::as_str) else {
                continue;
            };
            let tname = v
                .get("thread_name")
                .and_then(Value::as_str)
                .map(|s| truncate_chars(s, 120));
            let uat = v.get("updated_at").and_then(Value::as_str);
            if let Some(&idx) = by_id.get(id) {
                if cat.records[idx].title.is_none() {
                    cat.records[idx].title = tname;
                }
            } else if is_safe_session_id(id) {
                let u_epoch = uat.and_then(parse_iso_utc_epoch);
                let pos = cat.records.len();
                cat.records.push(NativeSessionRecord {
                    cli: AgentCli::Codex,
                    native_session_id: id.to_string(),
                    title: tname,
                    model: None,
                    cwd: None,
                    created_at: None,
                    created_epoch_s: None,
                    last_activity_at: uat.map(String::from),
                    last_activity_epoch_s: u_epoch,
                    status_hint: None,
                    backing_path: None,
                    backing_exists: false,
                    source: "codex:session_index.jsonl".to_string(),
                });
                by_id.insert(id.to_string(), pos);
            }
        }
    }
}

fn load_opencode(home_dir: &Path, cat: &mut SessionCatalog) {
    let db = home_dir.join(".local/share/opencode/opencode.db");
    if !db.is_file() {
        return;
    }
    let queries = [
        (
            "opencode:session_v2",
            "SELECT id, title, directory, model, time_created, time_updated, idle_outcome FROM session_v2 ORDER BY time_updated DESC LIMIT 300;",
        ),
        (
            "opencode:session",
            "SELECT id, title, directory, model, time_created, time_updated, NULL as idle_outcome FROM session ORDER BY time_updated DESC LIMIT 100;",
        ),
    ];

    let mut seen: BTreeMap<String, ()> = BTreeMap::new();
    for (src, sql) in queries {
        match sqlite_query_json(&db, sql) {
            Ok(rows) => {
                for r in rows {
                    let Some(id) = r.get("id").and_then(Value::as_str) else {
                        continue;
                    };
                    if !is_safe_session_id(id) || seen.contains_key(id) {
                        continue;
                    }
                    seen.insert(id.to_string(), ());
                    let created_s = r
                        .get("time_created")
                        .and_then(Value::as_i64)
                        .map(|ms| ms / 1000);
                    let updated_s = r
                        .get("time_updated")
                        .and_then(Value::as_i64)
                        .map(|ms| ms / 1000);
                    let model = r
                        .get("model")
                        .and_then(Value::as_str)
                        .and_then(parse_opencode_model);
                    let title = r
                        .get("title")
                        .and_then(Value::as_str)
                        .map(|s| truncate_chars(s, 120));
                    let idle = r
                        .get("idle_outcome")
                        .and_then(Value::as_str)
                        .map(String::from);

                    cat.records.push(NativeSessionRecord {
                        cli: AgentCli::OpenCode,
                        native_session_id: id.to_string(),
                        title,
                        model,
                        cwd: r.get("directory").and_then(Value::as_str).map(String::from),
                        created_at: created_s.map(format_utc_iso),
                        created_epoch_s: created_s,
                        last_activity_at: updated_s.map(format_utc_iso),
                        last_activity_epoch_s: updated_s,
                        status_hint: idle,
                        backing_path: Some(db.display().to_string()),
                        backing_exists: true,
                        source: src.to_string(),
                    });
                }
            }
            Err(e) => cat.warnings.push(e),
        }
    }
}

fn parse_opencode_model(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Ok(v) = serde_json::from_str::<Value>(trimmed) {
        let id = v.get("id").and_then(Value::as_str)?;
        let provider = v.get("providerID").and_then(Value::as_str);
        let variant = v.get("variant").and_then(Value::as_str);
        let mut s = match provider {
            Some(p) if !p.is_empty() => format!("{p}/{id}"),
            _ => id.to_string(),
        };
        if let Some(var) = variant {
            if !var.is_empty() {
                s.push_str(&format!(" ({var})"));
            }
        }
        Some(s)
    } else {
        Some(trimmed.to_string())
    }
}

fn load_agy(home_dir: &Path, cat: &mut SessionCatalog) {
    let db = home_dir.join(".gemini/antigravity-cli/conversation_summaries.db");
    if !db.is_file() {
        return;
    }
    let conv_dir = home_dir.join(".gemini/antigravity-cli/conversations");
    let sql = "SELECT conversation_id, title, status, workspace_uris, last_modified_time FROM conversation_summaries ORDER BY last_modified_time DESC LIMIT 300;";
    match sqlite_query_json(&db, sql) {
        Ok(rows) => {
            for r in rows {
                let Some(id) = r.get("conversation_id").and_then(Value::as_str) else {
                    continue;
                };
                if !is_safe_session_id(id) {
                    continue;
                }
                let updated_raw = r.get("last_modified_time").and_then(Value::as_str);
                let updated_epoch = updated_raw.and_then(parse_iso_utc_epoch);
                let cwd = r
                    .get("workspace_uris")
                    .and_then(Value::as_str)
                    .and_then(parse_first_file_uri);
                let title = r
                    .get("title")
                    .and_then(Value::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .map(|s| truncate_chars(s, 120));
                let status_hint = r.get("status").and_then(Value::as_str).map(String::from);
                let backing = conv_dir.join(format!("{id}.db"));
                let backing_exists = backing.is_file();

                cat.records.push(NativeSessionRecord {
                    cli: AgentCli::Agy,
                    native_session_id: id.to_string(),
                    title,
                    model: None,
                    cwd,
                    created_at: None,
                    created_epoch_s: None,
                    last_activity_at: updated_epoch
                        .map(format_utc_iso)
                        .or_else(|| updated_raw.map(String::from)),
                    last_activity_epoch_s: updated_epoch,
                    status_hint,
                    backing_path: Some(backing.display().to_string()),
                    backing_exists,
                    source: "agy:conversation_summaries.db".to_string(),
                });
            }
        }
        Err(e) => cat.warnings.push(e),
    }
}

fn parse_first_file_uri(raw: &str) -> Option<String> {
    let arr: Vec<String> = serde_json::from_str(raw).ok()?;
    let first = arr.first()?;
    Some(first.strip_prefix("file://").unwrap_or(first).to_string())
}

fn load_claude(home_dir: &Path, cat: &mut SessionCatalog) {
    let mut by_id: BTreeMap<String, usize> = BTreeMap::new();

    // 1. Live/recent session metadata files under ~/.claude/sessions/*.json
    let sess_dir = home_dir.join(".claude/sessions");
    if let Ok(entries) = fs::read_dir(&sess_dir) {
        for ent in entries.flatten() {
            let path = ent.path();
            if path.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&path) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                cat.warnings
                    .push(format!("corrupt Claude session JSON: {}", path.display()));
                continue;
            };
            let Some(sid) = v.get("sessionId").and_then(Value::as_str) else {
                continue;
            };
            if !is_safe_session_id(sid) {
                continue;
            }
            let started_s = v
                .get("startedAt")
                .and_then(Value::as_i64)
                .map(|ms| ms / 1000);
            let updated_s = v
                .get("updatedAt")
                .and_then(Value::as_i64)
                .map(|ms| ms / 1000);
            let cwd = v.get("cwd").and_then(Value::as_str).map(String::from);
            let title = v
                .get("name")
                .and_then(Value::as_str)
                .map(|s| truncate_chars(s, 120));
            let status_hint = v.get("status").and_then(Value::as_str).map(String::from);

            let pos = cat.records.len();
            cat.records.push(NativeSessionRecord {
                cli: AgentCli::Claude,
                native_session_id: sid.to_string(),
                title,
                model: None,
                cwd,
                created_at: started_s.map(format_utc_iso),
                created_epoch_s: started_s,
                last_activity_at: updated_s.map(format_utc_iso),
                last_activity_epoch_s: updated_s,
                status_hint,
                backing_path: Some(path.display().to_string()),
                // Process metadata JSON alone is NOT a resumable transcript.
                // Mark backing_exists=true only when the matching .jsonl transcript is found below.
                backing_exists: false,
                source: "claude:sessions".to_string(),
            });
            by_id.insert(sid.to_string(), pos);
        }
    }

    // 2. Metadata-only scan of recent ~/.claude/projects/*/*.jsonl (never stores message text).
    let proj_dir = home_dir.join(".claude/projects");
    let Ok(project_dirs) = fs::read_dir(&proj_dir) else {
        return;
    };
    let mut jsonl_files: Vec<(i64, std::path::PathBuf)> = Vec::new();
    for pdir in project_dirs.flatten() {
        let p = pdir.path();
        if !p.is_dir() {
            continue;
        }
        let Ok(files) = fs::read_dir(&p) else {
            continue;
        };
        for f in files.flatten() {
            let fp = f.path();
            if fp.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let mtime = f
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            jsonl_files.push((mtime, fp));
        }
    }
    jsonl_files.sort_by_key(|a| std::cmp::Reverse(a.0));
    jsonl_files.truncate(80);

    for (_mtime, fp) in jsonl_files {
        let Some(stem) = fp.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        if !is_safe_session_id(stem) {
            continue;
        }
        let meta = scan_claude_jsonl_metadata(&fp);
        if let Some(&idx) = by_id.get(stem) {
            let rec = &mut cat.records[idx];
            if rec.model.is_none() {
                rec.model = meta.model;
            }
            if rec.cwd.is_none() {
                rec.cwd = meta.cwd;
            }
            if rec.title.is_none() {
                rec.title = meta.title;
            }
            if let Some(last_ep) = meta.last_epoch_s {
                if rec.last_activity_epoch_s.unwrap_or(0) < last_ep {
                    rec.last_activity_epoch_s = Some(last_ep);
                    rec.last_activity_at = Some(format_utc_iso(last_ep));
                }
            }
            rec.backing_path = Some(fp.display().to_string());
            rec.backing_exists = true;
        } else {
            let pos = cat.records.len();
            cat.records.push(NativeSessionRecord {
                cli: AgentCli::Claude,
                native_session_id: stem.to_string(),
                title: meta.title,
                model: meta.model,
                cwd: meta.cwd,
                created_at: meta.first_epoch_s.map(format_utc_iso),
                created_epoch_s: meta.first_epoch_s,
                last_activity_at: meta.last_epoch_s.map(format_utc_iso),
                last_activity_epoch_s: meta.last_epoch_s,
                status_hint: None,
                backing_path: Some(fp.display().to_string()),
                backing_exists: true,
                source: "claude:projects".to_string(),
            });
            by_id.insert(stem.to_string(), pos);
        }
    }
}

#[derive(Default)]
struct JsonlMeta {
    cwd: Option<String>,
    model: Option<String>,
    title: Option<String>,
    first_epoch_s: Option<i64>,
    last_epoch_s: Option<i64>,
}

/// Reads only metadata fields (`timestamp`, `cwd`, `customTitle`, `message.model`).
/// Never retains conversation content.
fn scan_claude_jsonl_metadata(path: &Path) -> JsonlMeta {
    let mut meta = JsonlMeta::default();
    let Ok(file) = File::open(path) else {
        return meta;
    };
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if !line.contains("\"timestamp\"")
            && !line.contains("\"cwd\"")
            && !line.contains("\"model\"")
            && !line.contains("\"custom-title\"")
        {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if let Some(ts) = v.get("timestamp").and_then(Value::as_str) {
            if let Some(ep) = parse_iso_utc_epoch(ts) {
                if meta.first_epoch_s.is_none() {
                    meta.first_epoch_s = Some(ep);
                }
                meta.last_epoch_s = Some(ep);
            }
        }
        if meta.cwd.is_none() {
            meta.cwd = v.get("cwd").and_then(Value::as_str).map(String::from);
        }
        if v.get("type").and_then(Value::as_str) == Some("custom-title") {
            if let Some(t) = v.get("customTitle").and_then(Value::as_str) {
                meta.title = Some(truncate_chars(t, 120));
            }
        }
        if let Some(m) = v.pointer("/message/model").and_then(Value::as_str) {
            if m != "<synthetic>" && !m.is_empty() {
                meta.model = Some(m.to_string());
            }
        }
    }
    meta
}

fn load_omp(home_dir: &Path, cat: &mut SessionCatalog) {
    let root = home_dir.join(".omp/agent/sessions");
    let Ok(dirs) = fs::read_dir(&root) else {
        return;
    };
    let mut files: Vec<(i64, std::path::PathBuf)> = Vec::new();
    for d in dirs.flatten() {
        let dp = d.path();
        if !dp.is_dir() {
            continue;
        }
        let Ok(entries) = fs::read_dir(&dp) else {
            continue;
        };
        for ent in entries.flatten() {
            let fp = ent.path();
            if fp.extension().and_then(|e| e.to_str()) != Some("jsonl") {
                continue;
            }
            let mtime = ent
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            files.push((mtime, fp));
        }
    }
    files.sort_by_key(|a| std::cmp::Reverse(a.0));
    files.truncate(50);

    for (mtime, fp) in files {
        let Ok(file) = File::open(&fp) else {
            continue;
        };
        let mut reader = BufReader::new(file);
        let mut first_line = String::new();
        if reader.read_line(&mut first_line).ok().unwrap_or(0) == 0 {
            continue;
        }
        let Ok(v) = serde_json::from_str::<Value>(&first_line) else {
            continue;
        };
        let Some(id) = v
            .get("id")
            .or_else(|| v.get("sessionId"))
            .and_then(Value::as_str)
        else {
            continue;
        };
        if !is_safe_session_id(id) {
            continue;
        }
        let cwd = v.get("cwd").and_then(Value::as_str).map(String::from);
        let created_raw = v.get("timestamp").and_then(Value::as_str);
        let created_s = created_raw.and_then(parse_iso_utc_epoch);
        cat.records.push(NativeSessionRecord {
            cli: AgentCli::Omp,
            native_session_id: id.to_string(),
            title: None,
            model: v.get("model").and_then(Value::as_str).map(String::from),
            cwd,
            created_at: created_s.map(format_utc_iso),
            created_epoch_s: created_s,
            last_activity_at: Some(format_utc_iso(mtime)),
            last_activity_epoch_s: Some(mtime),
            status_hint: None,
            backing_path: Some(fp.display().to_string()),
            backing_exists: true,
            source: "omp:sessions".to_string(),
        });
    }
}

fn truncate_chars(s: &str, max: usize) -> String {
    let single_line = s.replace(['\r', '\n'], " ");
    let trimmed = single_line.trim();
    if trimmed.chars().count() <= max {
        trimmed.to_string()
    } else {
        let mut out: String = trimmed.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
