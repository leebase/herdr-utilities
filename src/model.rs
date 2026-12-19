use serde::{Deserialize, Serialize};
use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentCli {
    Codex,
    Claude,
    OpenCode,
    Agy,
    Omp,
    Unknown,
}

impl AgentCli {
    pub fn from_loose(s: &str) -> Self {
        let lower = s.trim().to_ascii_lowercase();
        match lower.as_str() {
            "codex" => Self::Codex,
            "claude" | "claude-code" => Self::Claude,
            "opencode" | "open-code" => Self::OpenCode,
            "agy" | "antigravity" | "antigravity_cli" | "antigravity-cli" => Self::Agy,
            "omp" => Self::Omp,
            _ => Self::Unknown,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Claude => "claude",
            Self::OpenCode => "opencode",
            Self::Agy => "agy",
            Self::Omp => "omp",
            Self::Unknown => "unknown",
        }
    }
}

impl fmt::Display for AgentCli {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SessionState {
    Live,
    Waiting,
    Interrupted,
    Completed,
    Ambiguous,
    Unrecoverable,
}

impl SessionState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Waiting => "waiting",
            Self::Interrupted => "interrupted",
            Self::Completed => "completed",
            Self::Ambiguous => "ambiguous",
            Self::Unrecoverable => "unrecoverable",
        }
    }

    pub fn allows_resume_command(&self) -> bool {
        !matches!(self, Self::Ambiguous | Self::Unrecoverable)
    }
}

impl fmt::Display for SessionState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NativeSessionRecord {
    pub cli: AgentCli,
    pub native_session_id: String,
    pub title: Option<String>,
    pub model: Option<String>,
    pub cwd: Option<String>,
    pub created_at: Option<String>,
    pub created_epoch_s: Option<i64>,
    pub last_activity_at: Option<String>,
    pub last_activity_epoch_s: Option<i64>,
    pub status_hint: Option<String>,
    pub backing_path: Option<String>,
    pub backing_exists: bool,
    pub source: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PriorSessionRef {
    pub cli: AgentCli,
    pub native_session_id: String,
    pub title: Option<String>,
    pub model: Option<String>,
    pub cwd: Option<String>,
    pub last_activity_at: Option<String>,
    pub source: String,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeskMatch {
    pub desk: String,
    pub instance_id: String,
    pub status: String,
    pub started_at: Option<String>,
    pub heartbeat_at: Option<String>,
    pub stale: bool,
    pub objective: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ClaimMatch {
    pub thread: String,
    pub desk: String,
    pub owner_instance: String,
    pub status: String,
    pub heartbeat_at: Option<String>,
    pub stale: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodayMatch {
    pub project_id: String,
    pub title: String,
    pub updated_at: Option<String>,
    pub record_path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Correlation {
    pub desks: Vec<DeskMatch>,
    pub claims: Vec<ClaimMatch>,
    pub today_records: Vec<TodayMatch>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Conflict {
    pub kind: String,
    pub severity: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WorkspaceRecord {
    pub workspace_id: String,
    pub workspace_number: Option<u32>,
    pub label: String,
    pub pane_id: String,
    pub execution_host: String,
    pub cwd: Option<String>,
    pub state: SessionState,
    pub cli: AgentCli,
    pub model: Option<String>,
    /// Explicitly separated from workspace_id, pane_id, desk instance_id, and claim thread.
    pub native_session_id: Option<String>,
    pub session_title: Option<String>,
    pub last_activity_at: Option<String>,
    pub herdr_agent_status: Option<String>,
    pub match_source: String,
    pub confidence: String,
    pub backing_path: Option<String>,
    pub backing_exists: bool,
    pub resume_command: Option<String>,
    pub resume_refused_reason: Option<String>,
    pub evidence: Vec<String>,
    pub prior_sessions: Vec<PriorSessionRef>,
    pub candidates: Vec<PriorSessionRef>,
    pub correlation: Correlation,
    pub conflicts: Vec<Conflict>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Inventory {
    pub schema: String,
    pub generated_at: String,
    pub execution_host: String,
    pub herdr_live: bool,
    pub snapshot_fallback_used: bool,
    pub warnings: Vec<String>,
    pub workspaces: Vec<WorkspaceRecord>,
}

/// Validates that an ID only contains safe characters for CLI arguments and SQL literals.
/// Must start with an ASCII alphanumeric character to prevent CLI option injection (e.g. `--version`).
pub fn is_safe_session_id(id: &str) -> bool {
    let len = id.len();
    if !(8..=128).contains(&len) {
        return false;
    }
    let bytes = id.as_bytes();
    if !bytes[0].is_ascii_alphanumeric() {
        return false;
    }
    bytes
        .iter()
        .all(|&b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// POSIX single-quote escaping for safe copyable shell commands.
pub fn shell_quote(s: &str) -> String {
    if !s.is_empty()
        && s.bytes().all(|b| {
            b.is_ascii_alphanumeric()
                || matches!(b, b'/' | b'.' | b'-' | b'_' | b':' | b'@' | b'+' | b'=')
        })
    {
        s.to_string()
    } else {
        let mut out = String::with_capacity(s.len() + 2);
        out.push('\'');
        for ch in s.chars() {
            if ch == '\'' {
                out.push_str("'\\''");
            } else {
                out.push(ch);
            }
        }
        out.push('\'');
        out
    }
}

pub fn build_resume_command(cli: AgentCli, session_id: &str, cwd: Option<&str>) -> Option<String> {
    if !is_safe_session_id(session_id) {
        return None;
    }
    let core = match cli {
        AgentCli::Codex => format!("codex resume {}", shell_quote(session_id)),
        AgentCli::Claude => format!("claude --resume {}", shell_quote(session_id)),
        AgentCli::OpenCode => format!("opencode --session {}", shell_quote(session_id)),
        AgentCli::Agy => format!("agy --conversation {}", shell_quote(session_id)),
        AgentCli::Omp => format!("omp --resume {}", shell_quote(session_id)),
        AgentCli::Unknown => return None,
    };
    match cwd {
        Some(dir) if !dir.trim().is_empty() => Some(format!("cd {} && {}", shell_quote(dir), core)),
        _ => Some(core),
    }
}
