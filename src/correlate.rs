use crate::model::{ClaimMatch, DeskMatch, TodayMatch};
use crate::time_util::parse_iso_utc_epoch;
use serde_json::Value;
use std::fs;
use std::path::Path;

const STALE_TTL_S: i64 = 30 * 60;

#[derive(Debug, Default)]
pub struct EstateContext {
    pub desks: Vec<DeskMatch>,
    pub claims: Vec<ClaimMatch>,
    pub today_records: Vec<TodayMatch>,
    pub warnings: Vec<String>,
}

pub fn load_estate_context(chief_root: &Path, now_s: i64) -> EstateContext {
    let mut ctx = EstateContext::default();

    // Chief desk instances
    let desks_dir = chief_root.join("state/chiefs/desks");
    if let Ok(entries) = fs::read_dir(&desks_dir) {
        let mut files: Vec<(i64, std::path::PathBuf)> = Vec::new();
        for ent in entries.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let mtime = ent
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            files.push((mtime, p));
        }
        files.sort_by_key(|a| std::cmp::Reverse(a.0));
        files.truncate(120);

        for (_m, p) in files {
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                ctx.warnings
                    .push(format!("corrupt desk JSON: {}", p.display()));
                continue;
            };
            let Some(desk) = v.get("desk").and_then(Value::as_str) else {
                continue;
            };
            let Some(instance_id) = v.get("instance_id").and_then(Value::as_str) else {
                continue;
            };
            let status = v
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let hb = v.get("heartbeat_at").and_then(Value::as_str);
            let stale = status == "active"
                && hb
                    .and_then(parse_iso_utc_epoch)
                    .map(|t| now_s - t > STALE_TTL_S)
                    .unwrap_or(true);
            ctx.desks.push(DeskMatch {
                desk: desk.to_string(),
                instance_id: instance_id.to_string(),
                status,
                started_at: v
                    .get("started_at")
                    .and_then(Value::as_str)
                    .map(String::from),
                heartbeat_at: hb.map(String::from),
                stale,
                objective: v.get("objective").and_then(Value::as_str).map(String::from),
            });
        }
    }

    // Chief claims (only active/stale claims or most recent 120)
    let claims_dir = chief_root.join("state/chiefs/claims");
    if let Ok(entries) = fs::read_dir(&claims_dir) {
        let mut files: Vec<(i64, std::path::PathBuf)> = Vec::new();
        for ent in entries.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let mtime = ent
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            files.push((mtime, p));
        }
        files.sort_by_key(|a| std::cmp::Reverse(a.0));
        files.truncate(120);

        for (_m, p) in files {
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                ctx.warnings
                    .push(format!("corrupt claim JSON: {}", p.display()));
                continue;
            };
            let Some(thread) = v.get("thread").and_then(Value::as_str) else {
                continue;
            };
            let status = v
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            let hb = v.get("heartbeat_at").and_then(Value::as_str);
            let stale = status == "active"
                && hb
                    .and_then(parse_iso_utc_epoch)
                    .map(|t| now_s - t > STALE_TTL_S)
                    .unwrap_or(true);
            ctx.claims.push(ClaimMatch {
                thread: thread.to_string(),
                desk: v
                    .get("desk")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                owner_instance: v
                    .get("owner_instance")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                status,
                heartbeat_at: hb.map(String::from),
                stale,
            });
        }
    }

    // Today records
    let today_dir = chief_root.join("state/today/records");
    if let Ok(entries) = fs::read_dir(&today_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.extension().and_then(|e| e.to_str()) != Some("json") {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&p) else {
                continue;
            };
            let Ok(v) = serde_json::from_str::<Value>(&raw) else {
                continue;
            };
            let Some(id) = v.get("id").and_then(Value::as_str) else {
                continue;
            };
            let title = v
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or(id)
                .to_string();
            ctx.today_records.push(TodayMatch {
                project_id: id.to_string(),
                title,
                updated_at: v
                    .get("updated_at")
                    .and_then(Value::as_str)
                    .map(String::from),
                record_path: format!("state/today/records/{id}.json"),
            });
        }
    }

    ctx
}

pub fn norm_token(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

pub fn labels_match(label: &str, candidate: &str) -> bool {
    let a = norm_token(label);
    let b = norm_token(candidate);
    if a.len() < 4 || b.len() < 4 {
        return false;
    }
    a == b || a.contains(&b) || b.contains(&a)
}
