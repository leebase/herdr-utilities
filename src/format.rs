use crate::model::{Inventory, WorkspaceRecord};

pub fn format_list(inv: &Inventory) -> String {
    let mut out = String::new();
    out.push_str(&format!(
        "HERDR-RECOVER  host={}  herdr_live={}  generated_at={}\n",
        inv.execution_host, inv.herdr_live, inv.generated_at
    ));
    if inv.snapshot_fallback_used {
        out.push_str(
            "NOTE: previous herdr-recover snapshot fallback used for one or more workspaces.\n",
        );
    }
    out.push_str(&format!(
        "{:<4} {:<17} {:<13} {:<8} {:<36} {:<20} {}\n",
        "WS", "LABEL", "STATE", "CLI", "NATIVE_SESSION_ID", "LAST_ACTIVITY", "CONFLICTS"
    ));
    out.push_str(&"-".repeat(118));
    out.push('\n');
    for w in &inv.workspaces {
        let sid = w.native_session_id.as_deref().unwrap_or("-");
        let act = w
            .last_activity_at
            .as_deref()
            .map(|s| truncate(s, 19))
            .unwrap_or_else(|| "-".to_string());
        let conf = if w.conflicts.is_empty() {
            "-".to_string()
        } else {
            w.conflicts
                .iter()
                .map(|c| c.kind.as_str())
                .collect::<Vec<_>>()
                .join(",")
        };
        out.push_str(&format!(
            "{:<4} {:<17} {:<13} {:<8} {:<36} {:<20} {}\n",
            w.workspace_id,
            truncate(&w.label, 17),
            w.state.as_str(),
            w.cli.as_str(),
            truncate(sid, 36),
            act,
            conf
        ));
    }
    if !inv.warnings.is_empty() {
        out.push_str("\nWarnings:\n");
        for warn in &inv.warnings {
            out.push_str(&format!("  - {warn}\n"));
        }
    }
    out
}

pub fn format_inspect(w: &WorkspaceRecord) -> String {
    let mut out = String::new();
    out.push_str(&format!("Workspace ID:       {}\n", w.workspace_id));
    out.push_str(&format!("Pane ID:            {}\n", w.pane_id));
    out.push_str(&format!("Label:              {}\n", w.label));
    out.push_str(&format!("Execution Host:     {}\n", w.execution_host));
    out.push_str(&format!("State:              {}\n", w.state));
    out.push_str(&format!("CLI:                {}\n", w.cli));
    out.push_str(&format!(
        "Model:              {}\n",
        w.model.as_deref().unwrap_or("-")
    ));
    out.push_str(&format!(
        "Native Session ID:  {}\n",
        w.native_session_id.as_deref().unwrap_or("(none)")
    ));
    out.push_str(&format!(
        "Session Title:      {}\n",
        w.session_title.as_deref().unwrap_or("-")
    ));
    out.push_str(&format!(
        "CWD:                {}\n",
        w.cwd.as_deref().unwrap_or("-")
    ));
    out.push_str(&format!(
        "Last Activity:      {}\n",
        w.last_activity_at.as_deref().unwrap_or("-")
    ));
    out.push_str(&format!(
        "Match Source:       {} ({})\n",
        w.match_source, w.confidence
    ));
    out.push_str(&format!(
        "Backing Storage:    {} (exists={})\n",
        w.backing_path.as_deref().unwrap_or("-"),
        w.backing_exists
    ));

    if let Some(cmd) = &w.resume_command {
        out.push_str(&format!("Resume Command:     {}\n", cmd));
    } else {
        out.push_str(&format!(
            "Resume Command:     REFUSED ({})\n",
            w.resume_refused_reason.as_deref().unwrap_or("unresolved")
        ));
    }

    if !w.evidence.is_empty() {
        out.push_str("\nEvidence:\n");
        for e in &w.evidence {
            out.push_str(&format!("  - {e}\n"));
        }
    }
    if !w.conflicts.is_empty() {
        out.push_str("\nConflicts:\n");
        for c in &w.conflicts {
            out.push_str(&format!("  - [{}] {}: {}\n", c.severity, c.kind, c.message));
        }
    }
    if !w.prior_sessions.is_empty() {
        out.push_str("\nPrior Sessions:\n");
        for p in &w.prior_sessions {
            out.push_str(&format!(
                "  - {} {}  ({}) — {}\n",
                p.cli,
                p.native_session_id,
                p.title.as_deref().unwrap_or("-"),
                p.reason
            ));
        }
    }
    if !w.candidates.is_empty() {
        out.push_str("\nAmbiguous / Wider Candidates:\n");
        for c in &w.candidates {
            out.push_str(&format!(
                "  - {} {}  ({}) — {}\n",
                c.cli,
                c.native_session_id,
                c.title.as_deref().unwrap_or("-"),
                c.reason
            ));
        }
    }
    if !w.correlation.desks.is_empty() {
        out.push_str("\nCorrelated Chief Desks:\n");
        for d in &w.correlation.desks {
            out.push_str(&format!(
                "  - desk={} instance_id={} status={} stale={}\n",
                d.desk, d.instance_id, d.status, d.stale
            ));
        }
    }
    if !w.correlation.claims.is_empty() {
        out.push_str("\nCorrelated Claims:\n");
        for c in &w.correlation.claims {
            out.push_str(&format!(
                "  - thread={} owner={} status={} stale={}\n",
                c.thread, c.owner_instance, c.status, c.stale
            ));
        }
    }
    if !w.correlation.today_records.is_empty() {
        out.push_str("\nCorrelated Today Records:\n");
        for t in &w.correlation.today_records {
            out.push_str(&format!(
                "  - {} ({}) — {}\n",
                t.project_id, t.title, t.record_path
            ));
        }
    }
    out
}

pub fn format_commands(inv: &Inventory) -> String {
    let mut out = String::new();
    for w in &inv.workspaces {
        let safe_label = sanitize_comment(&w.label);
        let safe_id = sanitize_comment(&w.workspace_id);
        out.push_str(&format!(
            "# {} {} [{}] ({})\n",
            safe_id,
            safe_label,
            w.state.as_str(),
            w.cli.as_str()
        ));
        if let Some(cmd) = &w.resume_command {
            out.push_str(cmd);
            out.push('\n');
        } else {
            let reason =
                sanitize_comment(w.resume_refused_reason.as_deref().unwrap_or("unresolved"));
            out.push_str(&format!("# REFUSED: {}\n", reason));
        }
    }
    out
}

fn sanitize_comment(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect()
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
