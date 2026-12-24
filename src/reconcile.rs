use crate::correlate::{labels_match, EstateContext};
use crate::herdr::{HerdrDiscovery, HerdrLogEvent};
use crate::model::{
    build_resume_command, AgentCli, Conflict, Correlation, Inventory, NativeSessionRecord,
    PriorSessionRef, SessionState, WorkspaceRecord,
};
use crate::time_util::format_utc_iso;
use std::collections::{BTreeMap, BTreeSet};

pub fn reconcile(
    herdr: &HerdrDiscovery,
    sessions: &[NativeSessionRecord],
    estate: &EstateContext,
    previous_snapshot: Option<&Inventory>,
    execution_host: &str,
    now_s: i64,
) -> Inventory {
    let mut warnings = herdr.warnings.clone();
    warnings.extend(estate.warnings.clone());

    let mut sessions_by_key: BTreeMap<(AgentCli, String), &NativeSessionRecord> = BTreeMap::new();
    for s in sessions {
        sessions_by_key
            .entry((s.cli, s.native_session_id.clone()))
            .or_insert(s);
    }

    // Track workspace_id reuse (close followed by create in server log).
    let reused_ws_ids = detect_reused_workspace_ids(&herdr.log_events);

    // Track label reuse across distinct live workspace_ids.
    let mut label_counts: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for w in &herdr.workspaces {
        label_counts
            .entry(w.label.to_ascii_lowercase())
            .or_default()
            .push(w.workspace_id.clone());
    }

    // Previous snapshot lookup for post-reboot fallback.
    let mut prev_by_ws: BTreeMap<String, &WorkspaceRecord> = BTreeMap::new();
    if let Some(prev) = previous_snapshot {
        for r in &prev.workspaces {
            prev_by_ws.insert(r.workspace_id.clone(), r);
        }
    }

    let mut snapshot_fallback_used = false;
    let mut workspace_records: Vec<WorkspaceRecord> = Vec::new();
    let mut session_owners: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for w in &herdr.workspaces {
        let mut evidence: Vec<String> = Vec::new();
        let mut conflicts: Vec<Conflict> = Vec::new();
        let mut prior_sessions: Vec<PriorSessionRef> = Vec::new();
        let mut candidates: Vec<PriorSessionRef> = Vec::new();

        // Detect reused workspace ID from log events.
        if let Some(close_ts) = reused_ws_ids.get(&w.workspace_id) {
            conflicts.push(Conflict {
                kind: "reused_workspace_id".to_string(),
                severity: "warning".to_string(),
                message: format!(
                    "workspace_id '{}' was previously closed at {} and later recreated",
                    w.workspace_id, close_ts
                ),
            });
        }

        // Detect duplicate labels across workspaces.
        if let Some(ids) = label_counts.get(&w.label.to_ascii_lowercase()) {
            if ids.len() > 1 {
                conflicts.push(Conflict {
                    kind: "reused_workspace_label".to_string(),
                    severity: "warning".to_string(),
                    message: format!(
                        "label '{}' is shared by workspaces: {}",
                        w.label,
                        ids.join(", ")
                    ),
                });
            }
        }

        // Collect historical snapshot sessions for this workspace_id.
        let mut seen_hist: BTreeSet<String> = BTreeSet::new();
        let mut hist_for_ws: Vec<_> = herdr
            .snapshot_sessions
            .iter()
            .filter(|s| s.workspace_id == w.workspace_id)
            .cloned()
            .collect();
        hist_for_ws.sort_by_key(|a| std::cmp::Reverse(a.snapshot_mtime_s));
        for h in &hist_for_ws {
            if seen_hist.insert(h.native_session_id.clone()) {
                let s_meta = sessions_by_key
                    .get(&(h.cli, h.native_session_id.clone()))
                    .copied();
                if w.live_session_id.as_deref() != Some(h.native_session_id.as_str()) {
                    let reason = if h.label != w.label {
                        format!(
                            "previous snapshot '{}' under former label '{}'",
                            h.snapshot_file, h.label
                        )
                    } else {
                        format!("previous snapshot '{}'", h.snapshot_file)
                    };
                    prior_sessions.push(PriorSessionRef {
                        cli: h.cli,
                        native_session_id: h.native_session_id.clone(),
                        title: s_meta.and_then(|m| m.title.clone()),
                        model: s_meta.and_then(|m| m.model.clone()),
                        cwd: h.cwd.clone().or_else(|| s_meta.and_then(|m| m.cwd.clone())),
                        last_activity_at: s_meta.and_then(|m| m.last_activity_at.clone()),
                        source: format!("herdr:snapshot ({})", h.snapshot_file),
                        reason,
                    });
                }
            }
        }

        let mut chosen_cli = w.live_agent.unwrap_or(AgentCli::Unknown);
        let mut chosen_sid: Option<String> = None;
        let mut match_source = "none".to_string();
        let mut confidence = "none".to_string();
        let mut state = SessionState::Unrecoverable;
        let mut resume_refused_reason: Option<String> = None;

        // Priority 1 & 2: Live Herdr or persisted session.json agent_session.
        if let Some(sid) = &w.live_session_id {
            chosen_sid = Some(sid.clone());
            match_source = w
                .live_session_source
                .clone()
                .unwrap_or_else(|| w.source.clone());
            confidence = "exact".to_string();
            evidence.push(format!("bound via {} -> {}", match_source, sid));

            let has_backing = sessions_by_key
                .get(&(chosen_cli, sid.clone()))
                .map(|m| m.backing_exists)
                .unwrap_or(false);
            if !has_backing {
                conflicts.push(Conflict {
                    kind: "missing_session_file".to_string(),
                    severity: "warning".to_string(),
                    message: format!(
                        "backing session storage for '{}' ({}) not found on disk",
                        sid, chosen_cli
                    ),
                });
                resume_refused_reason = Some(format!(
                    "backing session storage for '{}' ({}) not found on disk",
                    sid, chosen_cli
                ));
            }

            state = classify_live_state(herdr.live, w.live_agent_status.as_deref(), has_backing);
        }

        // Priority 3: Matching snapshot session with the same label (if no live session_id).
        if chosen_sid.is_none() {
            let matching_label_snaps: Vec<_> = hist_for_ws
                .iter()
                .filter(|h| h.label.eq_ignore_ascii_case(&w.label))
                .filter(|h| match w.live_agent {
                    Some(live_cli) => live_cli == h.cli,
                    None => true,
                })
                .collect();
            let mut uniq: Vec<_> = Vec::new();
            let mut seen_u = BTreeSet::new();
            for h in matching_label_snaps {
                if seen_u.insert(h.native_session_id.clone()) {
                    uniq.push(h);
                }
            }
            if uniq.len() == 1 {
                let h = uniq[0];
                chosen_sid = Some(h.native_session_id.clone());
                chosen_cli = h.cli;
                match_source = format!("herdr:snapshot ({})", h.snapshot_file);
                confidence = "high".to_string();
                let backing_ok = sessions_by_key
                    .get(&(h.cli, h.native_session_id.clone()))
                    .map(|m| m.backing_exists)
                    .unwrap_or(false);
                state = if backing_ok {
                    SessionState::Interrupted
                } else {
                    SessionState::Unrecoverable
                };
                if !backing_ok {
                    resume_refused_reason = Some(format!(
                        "snapshot session '{}' has no backing storage on disk",
                        h.native_session_id
                    ));
                }
                evidence.push(format!(
                    "recovered from Herdr snapshot {} (label='{}')",
                    h.snapshot_file, h.label
                ));
            } else if uniq.len() > 1 {
                // Multiple distinct sessions share this exact workspace_id + label in snapshots.
                // Check if one matches the latest agent_start timestamp; otherwise mark Ambiguous.
                let latest_start = latest_create_and_agents(&w.workspace_id, &herdr.log_events);
                if let Some((_create_ep, starts)) = latest_start {
                    if let Some(last_agent) = starts.last() {
                        if let Some(hit) = uniq.iter().find(|h| {
                            h.cli == last_agent.1
                                && sessions_by_key
                                    .get(&(h.cli, h.native_session_id.clone()))
                                    .and_then(|m| m.created_epoch_s)
                                    .map(|c| (c - last_agent.0).abs() <= 180)
                                    .unwrap_or(false)
                        }) {
                            let backing_ok = sessions_by_key
                                .get(&(hit.cli, hit.native_session_id.clone()))
                                .map(|m| m.backing_exists)
                                .unwrap_or(false);
                            chosen_sid = Some(hit.native_session_id.clone());
                            chosen_cli = hit.cli;
                            match_source = format!("herdr:snapshot+log ({})", hit.snapshot_file);
                            confidence = "high".to_string();
                            if backing_ok {
                                state = SessionState::Interrupted;
                            } else {
                                state = SessionState::Unrecoverable;
                                resume_refused_reason = Some(format!(
                                    "snapshot session '{}' has no backing storage on disk",
                                    hit.native_session_id
                                ));
                            }
                            evidence.push(format!(
                                "disambiguated snapshot by log agent_start at {}",
                                format_utc_iso(last_agent.0)
                            ));
                        }
                    }
                }
                if chosen_sid.is_none() {
                    state = SessionState::Ambiguous;
                    match_source = "herdr:snapshot:ambiguous".to_string();
                    confidence = "ambiguous".to_string();
                    resume_refused_reason = Some(format!(
                        "{} distinct sessions recorded in snapshots for workspace '{}'",
                        uniq.len(),
                        w.workspace_id
                    ));
                    for h in uniq {
                        let m = sessions_by_key
                            .get(&(h.cli, h.native_session_id.clone()))
                            .copied();
                        candidates.push(PriorSessionRef {
                            cli: h.cli,
                            native_session_id: h.native_session_id.clone(),
                            title: m.and_then(|x| x.title.clone()),
                            model: m.and_then(|x| x.model.clone()),
                            cwd: h.cwd.clone(),
                            last_activity_at: m.and_then(|x| x.last_activity_at.clone()),
                            source: format!("herdr:snapshot ({})", h.snapshot_file),
                            reason: "snapshot candidate".to_string(),
                        });
                    }
                }
            }
        }

        // Priority 4: Log-window correlation against native CLI session stores.
        if chosen_sid.is_none() && state != SessionState::Ambiguous {
            if let Some((create_ep, starts)) =
                latest_create_and_agents(&w.workspace_id, &herdr.log_events)
            {
                evidence.push(format!(
                    "herdr-server.log workspace.create at {}",
                    format_utc_iso(create_ep)
                ));
                // Record earlier agent runs in the same pane as prior_sessions.
                for (i, (st_ep, cli)) in starts.iter().enumerate() {
                    let is_last = i + 1 == starts.len();
                    let matches = find_sessions_in_window(sessions, *cli, w.cwd.as_deref(), *st_ep);
                    if is_last {
                        if matches.len() == 1 {
                            let m = matches[0];
                            chosen_sid = Some(m.native_session_id.clone());
                            chosen_cli = m.cli;
                            match_source = format!("log-window+{}", m.source);
                            confidence = "high".to_string();
                            state = if !m.backing_exists {
                                resume_refused_reason = Some(format!(
                                    "session '{}' matched log window but backing file is missing",
                                    m.native_session_id
                                ));
                                SessionState::Unrecoverable
                            } else if m.status_hint.as_deref() == Some("succeeded") {
                                SessionState::Completed
                            } else {
                                SessionState::Interrupted
                            };
                            evidence.push(format!(
                                "unique {} session '{}' created within window of agent_start {}",
                                m.cli,
                                m.native_session_id,
                                format_utc_iso(*st_ep)
                            ));
                        } else if matches.len() > 1 {
                            // Prefer the closest session created within [st_ep - 5, st_ep + 30] if strictly unique.
                            let tight: Vec<_> = matches
                                .iter()
                                .copied()
                                .filter(|m| {
                                    m.created_epoch_s
                                        .map(|c| c >= st_ep - 5 && c <= st_ep + 30)
                                        .unwrap_or(false)
                                })
                                .collect();
                            if tight.len() == 1 {
                                let m = tight[0];
                                chosen_sid = Some(m.native_session_id.clone());
                                chosen_cli = m.cli;
                                match_source = format!("log-window-tight+{}", m.source);
                                confidence = "high".to_string();
                                state = if !m.backing_exists {
                                    resume_refused_reason = Some(format!(
                                        "tight-window session '{}' matched log window but backing file is missing",
                                        m.native_session_id
                                    ));
                                    SessionState::Unrecoverable
                                } else if m.status_hint.as_deref() == Some("succeeded") {
                                    SessionState::Completed
                                } else {
                                    SessionState::Interrupted
                                };
                                evidence.push(format!(
                                    "tight-window {} session '{}' matched agent_start {} ({} wider candidates)",
                                    m.cli,
                                    m.native_session_id,
                                    format_utc_iso(*st_ep),
                                    matches.len()
                                ));
                                for other in matches {
                                    if other.native_session_id != m.native_session_id {
                                        candidates
                                            .push(to_prior_ref(other, "wider window candidate"));
                                    }
                                }
                            } else {
                                state = SessionState::Ambiguous;
                                chosen_cli = *cli;
                                match_source = "log-window:ambiguous".to_string();
                                confidence = "ambiguous".to_string();
                                resume_refused_reason = Some(format!(
                                    "{} {} sessions started in the same directory/window around {}",
                                    matches.len(),
                                    cli,
                                    format_utc_iso(*st_ep)
                                ));
                                for m in matches {
                                    candidates.push(to_prior_ref(m, "ambiguous window match"));
                                }
                            }
                        } else {
                            evidence.push(format!(
                                "no {} session found in window of agent_start {}",
                                cli,
                                format_utc_iso(*st_ep)
                            ));
                        }
                    } else {
                        for m in matches {
                            prior_sessions.push(to_prior_ref(
                                m,
                                &format!(
                                    "earlier {} run in pane at {}",
                                    cli,
                                    format_utc_iso(*st_ep)
                                ),
                            ));
                        }
                    }
                }
            }
        }

        // Priority 5: Previous herdr-recover snapshot fallback (post-reboot recovery).
        if chosen_sid.is_none() && state == SessionState::Unrecoverable {
            if let Some(prev) = prev_by_ws.get(&w.workspace_id) {
                if let Some(prev_sid) = &prev.native_session_id {
                    let cli_compatible = match w.live_agent {
                        Some(live_cli) => live_cli == prev.cli,
                        None => true,
                    };
                    if prev.label.eq_ignore_ascii_case(&w.label) && !cli_compatible {
                        conflicts.push(Conflict {
                            kind: "cli_mismatch".to_string(),
                            severity: "warning".to_string(),
                            message: format!(
                                "prior snapshot session '{}' is for {}, but live workspace runs {}",
                                prev_sid,
                                prev.cli,
                                w.live_agent.unwrap_or(AgentCli::Unknown)
                            ),
                        });
                    } else if prev.label.eq_ignore_ascii_case(&w.label) {
                        let prior_ambiguous = prev.state == SessionState::Ambiguous
                            || prev
                                .conflicts
                                .iter()
                                .any(|c| c.kind == "conflicting_identity");
                        let backing_ok = sessions_by_key
                            .get(&(prev.cli, prev_sid.clone()))
                            .map(|m| m.backing_exists)
                            .unwrap_or(false);
                        chosen_sid = Some(prev_sid.clone());
                        chosen_cli = prev.cli;
                        match_source = "herdr-recover:previous-snapshot".to_string();
                        confidence = "snapshot".to_string();
                        snapshot_fallback_used = true;
                        if prior_ambiguous {
                            state = SessionState::Ambiguous;
                            resume_refused_reason = Some(format!(
                                "prior snapshot session '{}' was recorded as {} / conflicting_identity",
                                prev_sid, prev.state
                            ));
                            evidence.push(format!(
                                "refused promotion of prior snapshot ({} -> {}): prior state={}",
                                prev.workspace_id, prev_sid, prev.state
                            ));
                        } else if !prev.state.allows_resume_command() || !backing_ok {
                            state = SessionState::Unrecoverable;
                            resume_refused_reason = Some(format!(
                                "prior snapshot session '{}' is unrecoverable or missing backing storage",
                                prev_sid
                            ));
                            evidence.push(format!(
                                "found in prior herdr-recover snapshot ({} -> {}), but prior state={} / backing_ok={}",
                                prev.workspace_id, prev_sid, prev.state, backing_ok
                            ));
                        } else {
                            state = SessionState::Interrupted;
                            evidence.push(format!(
                                "recovered from prior herdr-recover snapshot ({} -> {})",
                                prev.workspace_id, prev_sid
                            ));
                        }
                    }
                }
            }
        }

        // Enrich with native session metadata.
        let native_meta = chosen_sid
            .as_deref()
            .and_then(|id| sessions_by_key.get(&(chosen_cli, id.to_string())).copied());
        let model = native_meta.and_then(|m| m.model.clone());
        let session_title = native_meta
            .and_then(|m| m.title.clone())
            .or_else(|| w.terminal_title.clone());
        let last_activity_at = native_meta.and_then(|m| m.last_activity_at.clone());
        let backing_path = native_meta.and_then(|m| m.backing_path.clone());
        let backing_exists = native_meta.map(|m| m.backing_exists).unwrap_or(false);
        let cwd = w
            .cwd
            .clone()
            .or_else(|| native_meta.and_then(|m| m.cwd.clone()));

        if let Some(sid) = &chosen_sid {
            session_owners
                .entry(sid.clone())
                .or_default()
                .push(w.workspace_id.clone());
        }

        // Generate exact resume command only when unambiguous & recoverable.
        let resume_command = if state.allows_resume_command() {
            match &chosen_sid {
                Some(sid) => {
                    let cmd = build_resume_command(chosen_cli, sid, cwd.as_deref());
                    if cmd.is_none() && resume_refused_reason.is_none() {
                        resume_refused_reason = Some(format!(
                            "unsupported CLI '{}' or invalid session id",
                            chosen_cli
                        ));
                    }
                    cmd
                }
                None => {
                    if resume_refused_reason.is_none() {
                        resume_refused_reason = Some("no native session ID recovered".to_string());
                    }
                    None
                }
            }
        } else {
            if resume_refused_reason.is_none() {
                resume_refused_reason = Some(format!("state is '{state}'"));
            }
            None
        };

        // Correlate desks, claims, and Today records.
        let desks: Vec<_> = estate
            .desks
            .iter()
            .filter(|d| {
                labels_match(&w.label, &d.desk)
                    || session_title
                        .as_deref()
                        .map(|t| labels_match(t, &d.desk))
                        .unwrap_or(false)
            })
            .cloned()
            .collect();
        let desk_names: BTreeSet<_> = desks.iter().map(|d| d.desk.as_str()).collect();
        let claims: Vec<_> = estate
            .claims
            .iter()
            .filter(|c| {
                labels_match(&w.label, &c.thread)
                    || labels_match(&w.label, &c.desk)
                    || desk_names.contains(c.desk.as_str())
            })
            .cloned()
            .collect();
        for c in &claims {
            if c.stale {
                conflicts.push(Conflict {
                    kind: "stale_claim".to_string(),
                    severity: "warning".to_string(),
                    message: format!(
                        "claim '{}' (owner '{}') is active but stale",
                        c.thread, c.owner_instance
                    ),
                });
            }
        }
        let today_records: Vec<_> = estate
            .today_records
            .iter()
            .filter(|t| labels_match(&w.label, &t.project_id) || labels_match(&w.label, &t.title))
            .cloned()
            .collect();

        workspace_records.push(WorkspaceRecord {
            workspace_id: w.workspace_id.clone(),
            workspace_number: w.number,
            label: w.label.clone(),
            pane_id: w.pane_id.clone(),
            execution_host: execution_host.to_string(),
            cwd,
            state,
            cli: chosen_cli,
            model,
            native_session_id: chosen_sid,
            session_title,
            last_activity_at,
            herdr_agent_status: w.live_agent_status.clone(),
            match_source,
            confidence,
            backing_path,
            backing_exists,
            resume_command,
            resume_refused_reason,
            evidence,
            prior_sessions,
            candidates,
            correlation: Correlation {
                desks,
                claims,
                today_records,
            },
            conflicts,
        });
    }

    // Cross-workspace conflict: same native session ID bound to multiple workspaces.
    // Fail closed: mark ambiguous and refuse resume commands on all conflicting workspaces.
    for (sid, owners) in session_owners {
        if owners.len() > 1 {
            for rec in &mut workspace_records {
                if rec.native_session_id.as_deref() == Some(sid.as_str()) {
                    rec.conflicts.push(Conflict {
                        kind: "conflicting_identity".to_string(),
                        severity: "error".to_string(),
                        message: format!(
                            "native session '{}' is claimed by multiple workspaces: {}",
                            sid,
                            owners.join(", ")
                        ),
                    });
                    rec.state = SessionState::Ambiguous;
                    rec.resume_command = None;
                    rec.resume_refused_reason = Some(format!(
                        "conflicting_identity: native session '{}' is claimed by multiple workspaces: {}",
                        sid,
                        owners.join(", ")
                    ));
                }
            }
        }
    }

    Inventory {
        schema: "herdr-recover/1".to_string(),
        generated_at: format_utc_iso(now_s),
        execution_host: execution_host.to_string(),
        herdr_live: herdr.live,
        snapshot_fallback_used,
        warnings,
        workspaces: workspace_records,
    }
}

fn classify_live_state(
    herdr_live: bool,
    agent_status: Option<&str>,
    backing_exists: bool,
) -> SessionState {
    if !backing_exists {
        return SessionState::Unrecoverable;
    }
    if !herdr_live {
        return SessionState::Interrupted;
    }
    match agent_status {
        Some("blocked") => SessionState::Waiting,
        Some("working") | Some("idle") | Some("done") => SessionState::Live,
        _ => SessionState::Interrupted,
    }
}

fn detect_reused_workspace_ids(events: &[HerdrLogEvent]) -> BTreeMap<String, String> {
    let mut closed: BTreeMap<String, String> = BTreeMap::new();
    let mut reused: BTreeMap<String, String> = BTreeMap::new();
    for ev in events {
        let Some(wid) = &ev.workspace_id else {
            continue;
        };
        if ev.kind == "workspace.close" {
            closed.insert(wid.clone(), ev.timestamp.clone());
        } else if ev.kind == "workspace.create" {
            if let Some(close_ts) = closed.get(wid) {
                reused.insert(wid.clone(), close_ts.clone());
            }
        }
    }
    reused
}

/// Finds the latest workspace.create for `wid` (stopping at any later workspace.close)
/// and returns all agent_start events on its pane after creation.
fn latest_create_and_agents(
    wid: &str,
    events: &[HerdrLogEvent],
) -> Option<(i64, Vec<(i64, AgentCli)>)> {
    let mut create_idx: Option<usize> = None;
    let mut pane_num: Option<u64> = None;
    for (i, ev) in events.iter().enumerate() {
        if ev.kind == "workspace.create" && ev.workspace_id.as_deref() == Some(wid) {
            create_idx = Some(i);
            pane_num = ev.pane_num;
        }
    }
    let ci = create_idx?;
    let pnum = pane_num?;
    let create_ep = events[ci].epoch_s;

    let mut starts = Vec::new();
    for ev in &events[ci + 1..] {
        if ev.kind == "workspace.close" && ev.workspace_id.as_deref() == Some(wid) {
            break;
        }
        // Stop on a server restore because pane numbers get reassigned on restart.
        if ev.kind == "agent_start" && ev.pane_num == Some(pnum) {
            // Only consider pane events before next unrelated workspace.create reuses pane_num.
            if let Some(cli) = ev.cli {
                starts.push((ev.epoch_s, cli));
            }
        } else if ev.kind == "workspace.create" && ev.pane_num == Some(pnum) {
            break;
        }
    }
    Some((create_ep, starts))
}

fn find_sessions_in_window<'a>(
    sessions: &'a [NativeSessionRecord],
    cli: AgentCli,
    cwd: Option<&str>,
    agent_start_ep: i64,
) -> Vec<&'a NativeSessionRecord> {
    let mut hits: Vec<&NativeSessionRecord> = sessions
        .iter()
        .filter(|s| {
            if s.cli != cli {
                return false;
            }
            if let (Some(want), Some(have)) = (cwd, s.cwd.as_deref()) {
                if want != have {
                    return false;
                }
            }
            match s.created_epoch_s {
                Some(c) => c >= agent_start_ep - 10 && c <= agent_start_ep + 180,
                None => false,
            }
        })
        .collect();
    hits.sort_by_key(|s| {
        s.created_epoch_s
            .map(|c| (c - agent_start_ep).abs())
            .unwrap_or(i64::MAX)
    });
    hits
}

fn to_prior_ref(m: &NativeSessionRecord, reason: &str) -> PriorSessionRef {
    PriorSessionRef {
        cli: m.cli,
        native_session_id: m.native_session_id.clone(),
        title: m.title.clone(),
        model: m.model.clone(),
        cwd: m.cwd.clone(),
        last_activity_at: m.last_activity_at.clone(),
        source: m.source.clone(),
        reason: reason.to_string(),
    }
}
