use crate::model::AgentCli;
use crate::time_util::parse_iso_utc_epoch;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HerdrWorkspace {
    pub workspace_id: String,
    pub label: String,
    pub number: Option<u32>,
    pub pane_id: String,
    pub cwd: Option<String>,
    pub live_agent: Option<AgentCli>,
    pub live_agent_status: Option<String>,
    pub live_session_id: Option<String>,
    pub live_session_source: Option<String>,
    pub terminal_title: Option<String>,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotSessionRef {
    pub workspace_id: String,
    pub label: String,
    pub cwd: Option<String>,
    pub cli: AgentCli,
    pub native_session_id: String,
    pub snapshot_file: String,
    pub snapshot_mtime_s: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HerdrLogEvent {
    pub timestamp: String,
    pub epoch_s: i64,
    pub kind: String, // "workspace.create" | "workspace.rename" | "workspace.close" | "agent_start" | "agent_exit"
    pub workspace_id: Option<String>,
    pub pane_num: Option<u64>,
    pub cli: Option<AgentCli>,
}

#[derive(Debug, Default)]
pub struct HerdrDiscovery {
    pub live: bool,
    pub workspaces: Vec<HerdrWorkspace>,
    pub snapshot_sessions: Vec<SnapshotSessionRef>,
    pub log_events: Vec<HerdrLogEvent>,
    pub warnings: Vec<String>,
}

pub fn discover_herdr(herdr_config_dir: &Path, allow_live_cli: bool) -> HerdrDiscovery {
    let mut out = HerdrDiscovery::default();

    // 1. Live Herdr CLI (only read-only list commands) when allowed and available.
    let mut live_ws: Vec<HerdrWorkspace> = Vec::new();
    if allow_live_cli {
        match read_live_herdr() {
            Ok(ws) if !ws.is_empty() => {
                out.live = true;
                live_ws = ws;
            }
            Ok(_) => {}
            Err(e) => {
                out.warnings.push(format!("herdr live query unavailable: {e}"));
            }
        }
    }

    // 2. Persisted session.json (works even when Herdr server is stopped after reboot).
    let session_json_path = herdr_config_dir.join("session.json");
    let persisted_ws = match read_session_json(&session_json_path) {
        Ok(ws) => ws,
        Err(e) => {
            if session_json_path.exists() {
                out.warnings.push(format!(
                    "failed to parse {}: {e}",
                    session_json_path.display()
                ));
            }
            Vec::new()
        }
    };

    if !live_ws.is_empty() {
        // Merge persisted agent_session fallback if live pane somehow omitted it.
        let mut persisted_by_id: BTreeMap<String, HerdrWorkspace> = persisted_ws
            .into_iter()
            .map(|w| (w.workspace_id.clone(), w))
            .collect();
        for w in &mut live_ws {
            if let Some(p) = persisted_by_id.remove(&w.workspace_id) {
                if w.cwd.is_none() {
                    w.cwd = p.cwd;
                }
                if w.live_session_id.is_none() && p.live_session_id.is_some() {
                    let cli_compatible = match (w.live_agent, p.live_agent) {
                        (None, _) | (_, None) => true,
                        (Some(a), Some(b)) => a == b,
                    };
                    if cli_compatible {
                        w.live_session_id = p.live_session_id;
                        w.live_session_source = p.live_session_source;
                        if w.live_agent.is_none() {
                            w.live_agent = p.live_agent;
                        }
                    }
                }
            }
        }
        out.workspaces = live_ws;
    } else {
        out.workspaces = persisted_ws;
    }

    // 3. Historical session-snapshots/*.json
    let snaps_dir = herdr_config_dir.join("session-snapshots");
    if snaps_dir.is_dir() {
        match read_snapshots_dir(&snaps_dir) {
            Ok((refs, warns)) => {
                out.snapshot_sessions = refs;
                out.warnings.extend(warns);
            }
            Err(e) => out
                .warnings
                .push(format!("failed to read session-snapshots: {e}")),
        }
    }

    // 4. Bounded parse of herdr-server.log
    let log_path = herdr_config_dir.join("herdr-server.log");
    if log_path.is_file() {
        match read_server_log(&log_path) {
            Ok(ev) => out.log_events = ev,
            Err(e) => out
                .warnings
                .push(format!("failed to read herdr-server.log: {e}")),
        }
    }

    out
}

fn run_herdr_json(args: &[&str]) -> Result<Value, String> {
    let output = Command::new("herdr")
        .args(args)
        .output()
        .map_err(|e| format!("spawn herdr {:?}: {e}", args))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!(
            "herdr {:?} exited {}: {}",
            args,
            output.status,
            stderr.trim()
        ));
    }
    serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("parse herdr {:?} JSON: {e}", args))
}

fn read_live_herdr() -> Result<Vec<HerdrWorkspace>, String> {
    let ws_json = run_herdr_json(&["workspace", "list"])?;
    let pane_json = run_herdr_json(&["pane", "list"])?;
    let agent_json = run_herdr_json(&["agent", "list"]).ok();

    let mut panes_by_ws: BTreeMap<String, Vec<&Value>> = BTreeMap::new();
    if let Some(arr) = pane_json
        .pointer("/result/panes")
        .and_then(Value::as_array)
    {
        for p in arr {
            if let Some(wid) = p.get("workspace_id").and_then(Value::as_str) {
                panes_by_ws.entry(wid.to_string()).or_default().push(p);
            }
        }
    }

    let mut agents_by_pane: BTreeMap<String, &Value> = BTreeMap::new();
    if let Some(aj) = &agent_json {
        if let Some(arr) = aj.pointer("/result/agents").and_then(Value::as_array) {
            for a in arr {
                if let Some(pid) = a.get("pane_id").and_then(Value::as_str) {
                    agents_by_pane.insert(pid.to_string(), a);
                }
            }
        }
    }

    let mut out = Vec::new();
    let arr = ws_json
        .pointer("/result/workspaces")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing /result/workspaces".to_string())?;

    for w in arr {
        let Some(wid) = w.get("workspace_id").and_then(Value::as_str) else {
            continue;
        };
        let label = w
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or(wid)
            .to_string();
        let number = w.get("number").and_then(Value::as_u64).map(|n| n as u32);
        let ws_agent_status = w
            .get("agent_status")
            .and_then(Value::as_str)
            .map(String::from);

        let pane = panes_by_ws
            .get(wid)
            .and_then(|ps| ps.first().copied());
        let pane_id = pane
            .and_then(|p| p.get("pane_id").and_then(Value::as_str))
            .map(String::from)
            .unwrap_or_else(|| format!("{wid}:p1"));
        let cwd = pane
            .and_then(|p| {
                p.get("foreground_cwd")
                    .or_else(|| p.get("cwd"))
                    .and_then(Value::as_str)
            })
            .map(String::from);
        let terminal_title = pane
            .and_then(|p| p.get("terminal_title_stripped").and_then(Value::as_str))
            .map(String::from);

        let ag = agents_by_pane.get(&pane_id).copied();
        let live_agent = ag
            .and_then(|a| a.get("agent").and_then(Value::as_str))
            .or_else(|| pane.and_then(|p| p.get("agent").and_then(Value::as_str)))
            .map(AgentCli::from_loose);
        let live_agent_status = ag
            .and_then(|a| a.get("agent_status").and_then(Value::as_str))
            .map(String::from)
            .or_else(|| {
                pane.and_then(|p| p.get("agent_status").and_then(Value::as_str))
                    .map(String::from)
            })
            .or(ws_agent_status);
        let sess_obj = ag
            .and_then(|a| a.get("agent_session"))
            .or_else(|| pane.and_then(|p| p.get("agent_session")));
        let live_session_id = sess_obj
            .and_then(|s| s.get("value").and_then(Value::as_str))
            .map(String::from);
        let live_session_source = sess_obj
            .and_then(|s| s.get("source").and_then(Value::as_str))
            .map(|s| format!("herdr:live ({s})"));

        out.push(HerdrWorkspace {
            workspace_id: wid.to_string(),
            label,
            number,
            pane_id,
            cwd,
            live_agent,
            live_agent_status,
            live_session_id,
            live_session_source,
            terminal_title,
            source: "herdr:live".to_string(),
        });
    }
    Ok(out)
}

pub fn read_session_json(path: &Path) -> Result<Vec<HerdrWorkspace>, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read {}: {e}", path.display()))?;
    parse_session_json(&raw)
}

pub fn parse_session_json(raw: &str) -> Result<Vec<HerdrWorkspace>, String> {
    let v: Value = serde_json::from_str(raw).map_err(|e| format!("invalid JSON: {e}"))?;
    let ws_arr = v
        .get("workspaces")
        .and_then(Value::as_array)
        .ok_or_else(|| "missing workspaces array".to_string())?;
    let mut out = Vec::new();
    for (idx, w) in ws_arr.iter().enumerate() {
        let Some(wid) = w.get("id").and_then(Value::as_str) else {
            continue;
        };
        let identity_cwd = w
            .get("identity_cwd")
            .and_then(Value::as_str)
            .map(String::from);
        let custom_name = w
            .get("custom_name")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(String::from);
        let label = custom_name.unwrap_or_else(|| {
            identity_cwd
                .as_deref()
                .and_then(|p| Path::new(p).file_name().and_then(|n| n.to_str()))
                .unwrap_or(wid)
                .to_string()
        });

        let mut pane_id = format!("{wid}:p1");
        let mut cwd = identity_cwd.clone();
        let mut live_agent = None;
        let mut live_session_id = None;
        let mut live_session_source = None;

        if let Some(tabs) = w.get("tabs").and_then(Value::as_array) {
            if let Some(tab) = tabs.first() {
                if let Some(panes) = tab.get("panes").and_then(Value::as_object) {
                    if let Some((_key, pinfo)) = panes.iter().next() {
                        if let Some(pcwd) = pinfo.get("cwd").and_then(Value::as_str) {
                            cwd = Some(pcwd.to_string());
                        }
                        if let Some(asess) = pinfo.get("agent_session") {
                            if let Some(val) = asess.get("value").and_then(Value::as_str) {
                                live_session_id = Some(val.to_string());
                            }
                            if let Some(ag) = asess.get("agent").and_then(Value::as_str) {
                                live_agent = Some(AgentCli::from_loose(ag));
                            }
                            let src = asess
                                .get("source")
                                .and_then(Value::as_str)
                                .unwrap_or("session.json");
                            live_session_source = Some(format!("herdr:session.json ({src})"));
                        }
                        if let Some(ppn) = w
                            .get("public_pane_numbers")
                            .and_then(Value::as_object)
                            .and_then(|m| m.get(_key))
                            .and_then(Value::as_u64)
                        {
                            pane_id = format!("{wid}:p{ppn}");
                        }
                    }
                }
            }
        }

        out.push(HerdrWorkspace {
            workspace_id: wid.to_string(),
            label,
            number: Some((idx + 1) as u32),
            pane_id,
            cwd,
            live_agent,
            live_agent_status: None,
            live_session_id,
            live_session_source,
            terminal_title: None,
            source: "herdr:session.json".to_string(),
        });
    }
    Ok(out)
}

fn read_snapshots_dir(dir: &Path) -> Result<(Vec<SnapshotSessionRef>, Vec<String>), String> {
    let mut entries: Vec<(i64, std::path::PathBuf)> = Vec::new();
    for ent in fs::read_dir(dir).map_err(|e| format!("read_dir: {e}"))? {
        let Ok(ent) = ent else { continue };
        let path = ent.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let mtime_s = ent
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        entries.push((mtime_s, path));
    }
    // Oldest -> newest so we retain chronological history.
    entries.sort_by_key(|(t, p)| (*t, p.clone()));

    let mut refs = Vec::new();
    let mut warns = Vec::new();
    for (mtime_s, path) in entries {
        let fname = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("snapshot.json")
            .to_string();
        let Ok(raw) = fs::read_to_string(&path) else {
            warns.push(format!("unreadable snapshot: {fname}"));
            continue;
        };
        let Ok(ws_list) = parse_session_json(&raw) else {
            warns.push(format!("corrupt snapshot JSON: {fname}"));
            continue;
        };
        for w in ws_list {
            if let (Some(cli), Some(sid)) = (w.live_agent, w.live_session_id) {
                refs.push(SnapshotSessionRef {
                    workspace_id: w.workspace_id,
                    label: w.label,
                    cwd: w.cwd,
                    cli,
                    native_session_id: sid,
                    snapshot_file: fname.clone(),
                    snapshot_mtime_s: mtime_s,
                });
            }
        }
    }
    Ok((refs, warns))
}

fn read_server_log(path: &Path) -> Result<Vec<HerdrLogEvent>, String> {
    let raw = fs::read_to_string(path).map_err(|e| format!("read log: {e}"))?;
    Ok(parse_server_log(&raw))
}

pub fn parse_server_log(raw: &str) -> Vec<HerdrLogEvent> {
    let mut events = Vec::new();
    for line in raw.lines() {
        let Some(ts) = line.split_whitespace().next() else {
            continue;
        };
        let Some(epoch_s) = parse_iso_utc_epoch(ts) else {
            continue;
        };

        if line.contains("event=\"workspace.create\"") {
            events.push(HerdrLogEvent {
                timestamp: ts.to_string(),
                epoch_s,
                kind: "workspace.create".to_string(),
                workspace_id: extract_quoted(line, "workspace_id=\""),
                pane_num: extract_u64(line, "pane_id="),
                cli: None,
            });
        } else if line.contains("event=\"workspace.rename\"") {
            events.push(HerdrLogEvent {
                timestamp: ts.to_string(),
                epoch_s,
                kind: "workspace.rename".to_string(),
                workspace_id: extract_quoted(line, "workspace_id=\""),
                pane_num: None,
                cli: None,
            });
        } else if line.contains("event=\"workspace.close\"") {
            events.push(HerdrLogEvent {
                timestamp: ts.to_string(),
                epoch_s,
                kind: "workspace.close".to_string(),
                workspace_id: extract_quoted(line, "workspace_id=\""),
                pane_num: None,
                cli: None,
            });
        } else if line.contains("herdr::pane: agent changed") {
            let pane_num = extract_u64(line, "pane=");
            if let Some(proc_name) = extract_token(line, "process=") {
                events.push(HerdrLogEvent {
                    timestamp: ts.to_string(),
                    epoch_s,
                    kind: "agent_start".to_string(),
                    workspace_id: None,
                    pane_num,
                    cli: Some(AgentCli::from_loose(&proc_name)),
                });
            } else if line.contains("agent=None") {
                events.push(HerdrLogEvent {
                    timestamp: ts.to_string(),
                    epoch_s,
                    kind: "agent_exit".to_string(),
                    workspace_id: None,
                    pane_num,
                    cli: None,
                });
            }
        }
    }
    events
}

fn extract_quoted(line: &str, key: &str) -> Option<String> {
    let start = line.find(key)? + key.len();
    let rest = &line[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_token(line: &str, key: &str) -> Option<String> {
    let start = line.find(key)? + key.len();
    let rest = &line[start..];
    let tok = rest.split_whitespace().next()?;
    Some(tok.to_string())
}

fn extract_u64(line: &str, key: &str) -> Option<u64> {
    let tok = extract_token(line, key)?;
    tok.parse::<u64>().ok()
}
