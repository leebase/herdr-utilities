use herdr_recover::correlate::EstateContext;
use herdr_recover::herdr::{HerdrDiscovery, HerdrLogEvent, HerdrWorkspace, SnapshotSessionRef};
use herdr_recover::model::{
    build_resume_command, AgentCli, ClaimMatch, DeskMatch, NativeSessionRecord, SessionState,
};
use herdr_recover::reconcile::reconcile;
use herdr_recover::snapshot::{load_snapshot, write_snapshot_atomic};
use std::fs;

fn mk_ws(wid: &str, label: &str, cwd: &str) -> HerdrWorkspace {
    HerdrWorkspace {
        workspace_id: wid.to_string(),
        label: label.to_string(),
        number: Some(1),
        pane_id: format!("{wid}:p1"),
        cwd: Some(cwd.to_string()),
        live_agent: None,
        live_agent_status: None,
        live_session_id: None,
        live_session_source: None,
        terminal_title: None,
        source: "herdr:session.json".to_string(),
    }
}

fn mk_session(
    cli: AgentCli,
    id: &str,
    cwd: &str,
    created: i64,
    exists: bool,
) -> NativeSessionRecord {
    NativeSessionRecord {
        cli,
        native_session_id: id.to_string(),
        title: Some(format!("title-{id}")),
        model: Some("test-model".to_string()),
        cwd: Some(cwd.to_string()),
        created_at: Some("2026-12-19T16:55:11Z".to_string()),
        created_epoch_s: Some(created),
        last_activity_at: Some("2026-12-19T17:00:00Z".to_string()),
        last_activity_epoch_s: Some(created + 300),
        status_hint: None,
        backing_path: Some(format!("/fake/{id}.db")),
        backing_exists: exists,
        source: "test:store".to_string(),
    }
}

#[test]
fn resume_command_syntax_all_clis() {
    assert_eq!(
        build_resume_command(
            AgentCli::Codex,
            "01a29045-b28b-75b2-bb14-ac42b9875dab",
            Some("/home/lee/p")
        )
        .as_deref(),
        Some("cd /home/lee/p && codex resume 01a29045-b28b-75b2-bb14-ac42b9875dab")
    );
    assert_eq!(
        build_resume_command(
            AgentCli::Claude,
            "470a82d1-70e8-4f7a-b649-b4bd6d103449",
            Some("/home/lee/p")
        )
        .as_deref(),
        Some("cd /home/lee/p && claude --resume 470a82d1-70e8-4f7a-b649-b4bd6d103449")
    );
    assert_eq!(
        build_resume_command(
            AgentCli::OpenCode,
            "ses_d7ef0a23affe7cNEYyOqOO7QqL",
            Some("/home/lee/p")
        )
        .as_deref(),
        Some("cd /home/lee/p && opencode --session ses_d7ef0a23affe7cNEYyOqOO7QqL")
    );
    assert_eq!(
        build_resume_command(
            AgentCli::Agy,
            "4dfd1439-2b6c-4376-bc14-a3a4a1a03639",
            Some("/home/lee/p")
        )
        .as_deref(),
        Some("cd /home/lee/p && agy --conversation 4dfd1439-2b6c-4376-bc14-a3a4a1a03639")
    );
    assert_eq!(
        build_resume_command(
            AgentCli::Omp,
            "abc12345-6789-0000-0000-123456789abc",
            Some("/home/lee/dir with spaces")
        )
        .as_deref(),
        Some("cd '/home/lee/dir with spaces' && omp --resume abc12345-6789-0000-0000-123456789abc")
    );
    // Reject unsafe IDs (including leading hyphens / option injection) and Unknown CLI.
    assert!(build_resume_command(AgentCli::Codex, "bad;rm -rf /", Some("/tmp")).is_none());
    assert!(build_resume_command(AgentCli::Codex, "--version", Some("/tmp")).is_none());
    assert!(build_resume_command(AgentCli::Claude, "-dangerous", Some("/tmp")).is_none());
    assert!(build_resume_command(AgentCli::Unknown, "valid-id-12345", Some("/tmp")).is_none());
}

#[test]
fn detects_reused_workspace_id_and_reused_label() {
    let herdr = HerdrDiscovery {
        live: true,
        workspaces: vec![
            mk_ws("w69", "Shared", "/home/lee/a"),
            mk_ws("w70", "Shared", "/home/lee/b"),
        ],
        snapshot_sessions: vec![SnapshotSessionRef {
            workspace_id: "w69".to_string(),
            label: "OldLabel".to_string(),
            cwd: Some("/home/lee/old".to_string()),
            cli: AgentCli::Agy,
            native_session_id: "f8ffaeb3-1ce8-4362-a756-f494eaca652a".to_string(),
            snapshot_file: "snap1.json".to_string(),
            snapshot_mtime_s: 100,
        }],
        log_events: vec![
            HerdrLogEvent {
                timestamp: "2026-12-19T19:22:56Z".to_string(),
                epoch_s: 1000,
                kind: "workspace.create".to_string(),
                workspace_id: Some("w69".to_string()),
                pane_num: Some(94),
                cli: None,
            },
            HerdrLogEvent {
                timestamp: "2026-12-19T19:34:00Z".to_string(),
                epoch_s: 1664,
                kind: "workspace.close".to_string(),
                workspace_id: Some("w69".to_string()),
                pane_num: None,
                cli: None,
            },
            HerdrLogEvent {
                timestamp: "2026-12-19T21:46:12Z".to_string(),
                epoch_s: 2000,
                kind: "workspace.create".to_string(),
                workspace_id: Some("w69".to_string()),
                pane_num: Some(10),
                cli: None,
            },
        ],
        warnings: vec![],
    };

    let inv = reconcile(
        &herdr,
        &[],
        &EstateContext::default(),
        None,
        "testhost",
        3000,
    );
    let w69 = &inv.workspaces[0];
    assert!(w69
        .conflicts
        .iter()
        .any(|c| c.kind == "reused_workspace_id"));
    assert!(w69
        .conflicts
        .iter()
        .any(|c| c.kind == "reused_workspace_label"));
    assert_eq!(w69.prior_sessions.len(), 1);
    assert_eq!(
        w69.prior_sessions[0].native_session_id,
        "f8ffaeb3-1ce8-4362-a756-f494eaca652a"
    );
}

#[test]
fn ambiguous_multiple_sessions_same_dir_refuses_resume_command() {
    let cwd = "/home/lee/projects/chief-of-staff";
    let herdr = HerdrDiscovery {
        live: false,
        workspaces: vec![mk_ws("w62", "ChiefImprovement", cwd)],
        snapshot_sessions: vec![],
        log_events: vec![
            HerdrLogEvent {
                timestamp: "2026-12-19T00:45:33Z".to_string(),
                epoch_s: 1000,
                kind: "workspace.create".to_string(),
                workspace_id: Some("w62".to_string()),
                pane_num: Some(87),
                cli: None,
            },
            HerdrLogEvent {
                timestamp: "2026-12-19T00:45:41Z".to_string(),
                epoch_s: 1008,
                kind: "agent_start".to_string(),
                workspace_id: None,
                pane_num: Some(87),
                cli: Some(AgentCli::Codex),
            },
        ],
        warnings: vec![],
    };
    let sessions = vec![
        mk_session(
            AgentCli::Codex,
            "01a28bc3-02df-7e92-b8e5-ab8967b10b68",
            cwd,
            1010,
            true,
        ),
        mk_session(
            AgentCli::Codex,
            "01a28bc7-2401-7ea2-b268-15ec305ee467",
            cwd,
            1012,
            true,
        ),
    ];

    let inv = reconcile(
        &herdr,
        &sessions,
        &EstateContext::default(),
        None,
        "testhost",
        2000,
    );
    let w = &inv.workspaces[0];
    assert_eq!(w.state, SessionState::Ambiguous);
    assert!(w.resume_command.is_none());
    assert!(w.resume_refused_reason.is_some());
    assert_eq!(w.candidates.len(), 2);
}

#[test]
fn missing_session_file_marks_unrecoverable() {
    let cwd = "/home/lee/projects/chief-of-staff";
    let herdr = HerdrDiscovery {
        live: false,
        workspaces: vec![mk_ws("w5G", "RFP Employee", cwd)],
        snapshot_sessions: vec![SnapshotSessionRef {
            workspace_id: "w5G".to_string(),
            label: "RFP Employee".to_string(),
            cwd: Some(cwd.to_string()),
            cli: AgentCli::Claude,
            native_session_id: "827c703b-e6c4-4fde-98e1-acb9e02fecb7".to_string(),
            snapshot_file: "snap.json".to_string(),
            snapshot_mtime_s: 500,
        }],
        log_events: vec![],
        warnings: vec![],
    };
    let sessions = vec![mk_session(
        AgentCli::Claude,
        "827c703b-e6c4-4fde-98e1-acb9e02fecb7",
        cwd,
        400,
        false,
    )];

    let inv = reconcile(
        &herdr,
        &sessions,
        &EstateContext::default(),
        None,
        "testhost",
        2000,
    );
    let w = &inv.workspaces[0];
    assert_eq!(w.state, SessionState::Unrecoverable);
    assert!(w.resume_command.is_none());
    assert!(!w.backing_exists);
}

#[test]
fn correlates_closed_desk_and_stale_claim() {
    let herdr = HerdrDiscovery {
        live: false,
        workspaces: vec![mk_ws(
            "w66",
            "FolderChief",
            "/home/lee/projects/chief-of-staff",
        )],
        snapshot_sessions: vec![],
        log_events: vec![],
        warnings: vec![],
    };
    let estate = EstateContext {
        desks: vec![DeskMatch {
            desk: "folder-chief-improve".to_string(),
            instance_id: "folder-chief-improve-1234".to_string(),
            status: "closed".to_string(),
            started_at: Some("2026-12-19T16:30:26Z".to_string()),
            heartbeat_at: Some("2026-12-19T16:30:26Z".to_string()),
            stale: false,
            objective: Some("improve folder-chief".to_string()),
        }],
        claims: vec![ClaimMatch {
            thread: "folder-chief".to_string(),
            desk: "folder-chief-improve".to_string(),
            owner_instance: "folder-chief-improve-1234".to_string(),
            status: "active".to_string(),
            heartbeat_at: Some("2026-12-19T16:00:00Z".to_string()),
            stale: true,
        }],
        today_records: vec![],
        warnings: vec![],
    };

    let inv = reconcile(&herdr, &[], &estate, None, "testhost", 5000);
    let w = &inv.workspaces[0];
    assert_eq!(w.correlation.desks.len(), 1);
    assert_eq!(w.correlation.desks[0].status, "closed");
    assert_eq!(w.correlation.claims.len(), 1);
    assert!(w.conflicts.iter().any(|c| c.kind == "stale_claim"));
}

#[test]
fn corrupt_metadata_and_post_reboot_snapshot_recovery() {
    // 1. Corrupt session.json returns error cleanly.
    assert!(herdr_recover::herdr::parse_session_json("{not json").is_err());

    // 2. Post-reboot fallback uses previous herdr-recover atomic snapshot.
    let tmp = std::env::temp_dir().join(format!("herdr-recover-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let mut w_live = mk_ws("w61", "NewBook", "/home/lee/projects/chief-of-staff");
    w_live.live_agent = Some(AgentCli::Agy);
    w_live.live_agent_status = Some("idle".to_string());
    w_live.live_session_id = Some("4dfd1439-2b6c-4376-bc14-a3a4a1a03639".to_string());

    let pre_reboot_herdr = HerdrDiscovery {
        live: true,
        workspaces: vec![w_live],
        snapshot_sessions: vec![],
        log_events: vec![],
        warnings: vec![],
    };
    let sessions = vec![mk_session(
        AgentCli::Agy,
        "4dfd1439-2b6c-4376-bc14-a3a4a1a03639",
        "/home/lee/projects/chief-of-staff",
        1000,
        true,
    )];
    let pre_inv = reconcile(
        &pre_reboot_herdr,
        &sessions,
        &EstateContext::default(),
        None,
        "testhost",
        1500,
    );
    let snap_path = write_snapshot_atomic(&tmp, &pre_inv).unwrap();
    assert!(snap_path.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(&snap_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
    }

    let loaded = load_snapshot(&tmp).expect("snapshot should reload");
    let post_reboot_herdr = HerdrDiscovery {
        live: false,
        workspaces: vec![mk_ws("w61", "NewBook", "/home/lee/projects/chief-of-staff")],
        snapshot_sessions: vec![],
        log_events: vec![],
        warnings: vec![],
    };
    let post_inv = reconcile(
        &post_reboot_herdr,
        &sessions,
        &EstateContext::default(),
        Some(&loaded),
        "testhost",
        2000,
    );
    assert!(post_inv.snapshot_fallback_used);
    assert_eq!(post_inv.workspaces[0].state, SessionState::Interrupted);
    assert_eq!(
        post_inv.workspaces[0].native_session_id.as_deref(),
        Some("4dfd1439-2b6c-4376-bc14-a3a4a1a03639")
    );
    assert!(post_inv.workspaces[0].resume_command.is_some());

    // 3. Corrupt snapshot file fails closed to None (never panics).
    fs::write(&snap_path, "{corrupt").unwrap();
    assert!(load_snapshot(&tmp).is_none());

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn detects_conflicting_identity_across_workspaces() {
    let mut w1 = mk_ws("w1", "One", "/home/lee/p");
    w1.live_agent = Some(AgentCli::Claude);
    w1.live_session_id = Some("470a82d1-70e8-4f7a-b649-b4bd6d103449".to_string());
    let mut w2 = mk_ws("w2", "Two", "/home/lee/p");
    w2.live_agent = Some(AgentCli::Claude);
    w2.live_session_id = Some("470a82d1-70e8-4f7a-b649-b4bd6d103449".to_string());

    let herdr = HerdrDiscovery {
        live: true,
        workspaces: vec![w1, w2],
        snapshot_sessions: vec![],
        log_events: vec![],
        warnings: vec![],
    };
    let inv = reconcile(
        &herdr,
        &[],
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );
    assert!(inv.workspaces[0]
        .conflicts
        .iter()
        .any(|c| c.kind == "conflicting_identity"));
    assert!(inv.workspaces[1]
        .conflicts
        .iter()
        .any(|c| c.kind == "conflicting_identity"));
    assert_eq!(inv.workspaces[0].state, SessionState::Ambiguous);
    assert_eq!(inv.workspaces[1].state, SessionState::Ambiguous);
    assert!(inv.workspaces[0].resume_command.is_none());
    assert!(inv.workspaces[1].resume_command.is_none());
    assert!(inv.workspaces[0].resume_refused_reason.is_some());
    assert!(inv.workspaces[1].resume_refused_reason.is_some());
}

#[test]
fn previous_snapshot_fallback_refuses_when_backing_missing() {
    let mut w_live = mk_ws("w61", "NewBook", "/home/lee/projects/chief-of-staff");
    w_live.live_agent = Some(AgentCli::Agy);
    w_live.live_agent_status = Some("idle".to_string());
    w_live.live_session_id = Some("4dfd1439-2b6c-4376-bc14-a3a4a1a03639".to_string());
    let pre_inv = reconcile(
        &HerdrDiscovery {
            live: true,
            workspaces: vec![w_live],
            snapshot_sessions: vec![],
            log_events: vec![],
            warnings: vec![],
        },
        &[],
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );

    let post_inv = reconcile(
        &HerdrDiscovery {
            live: false,
            workspaces: vec![mk_ws("w61", "NewBook", "/home/lee/projects/chief-of-staff")],
            snapshot_sessions: vec![],
            log_events: vec![],
            warnings: vec![],
        },
        &[], // Empty session catalog -> backing storage unverified
        &EstateContext::default(),
        Some(&pre_inv),
        "testhost",
        2000,
    );
    assert!(post_inv.snapshot_fallback_used);
    assert_eq!(post_inv.workspaces[0].state, SessionState::Unrecoverable);
    assert!(post_inv.workspaces[0].resume_command.is_none());
    assert!(post_inv.workspaces[0].resume_refused_reason.is_some());
}

#[test]
fn atomic_snapshot_ignores_predictable_symlink() {
    let tmp = std::env::temp_dir().join(format!("herdr-recover-symtest-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    fs::create_dir_all(&tmp).unwrap();

    let victim = tmp.join("victim.txt");
    fs::write(&victim, "DO NOT TRUNCATE").unwrap();
    #[cfg(unix)]
    {
        let predictable = tmp.join(format!(".snapshot.json.tmp.{}", std::process::id()));
        std::os::unix::fs::symlink(&victim, &predictable).unwrap();
    }

    let inv = reconcile(
        &HerdrDiscovery::default(),
        &[],
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );
    let snap_path = write_snapshot_atomic(&tmp, &inv).unwrap();
    assert!(!fs::symlink_metadata(&snap_path)
        .unwrap()
        .file_type()
        .is_symlink());
    assert_eq!(fs::read_to_string(&victim).unwrap(), "DO NOT TRUNCATE");

    let _ = fs::remove_dir_all(&tmp);
}

#[test]
fn tight_window_missing_backing_refuses_resume() {
    let cwd = "/home/lee/projects/chief-of-staff";
    let herdr = HerdrDiscovery {
        live: false,
        workspaces: vec![mk_ws("w5Y", "RFPSearch", cwd)],
        snapshot_sessions: vec![],
        log_events: vec![
            HerdrLogEvent {
                timestamp: "2026-12-17T16:15:45Z".to_string(),
                epoch_s: 1000,
                kind: "workspace.create".to_string(),
                workspace_id: Some("w5Y".to_string()),
                pane_num: Some(83),
                cli: None,
            },
            HerdrLogEvent {
                timestamp: "2026-12-17T16:15:49Z".to_string(),
                epoch_s: 1004,
                kind: "agent_start".to_string(),
                workspace_id: None,
                pane_num: Some(83),
                cli: Some(AgentCli::Codex),
            },
        ],
        warnings: vec![],
    };
    let sessions = vec![
        mk_session(
            AgentCli::Codex,
            "01a284c9-ddc8-7202-8d66-1f8c63854cb2",
            cwd,
            1006,
            false,
        ),
        mk_session(
            AgentCli::Codex,
            "01a284ce-339b-7df1-8e23-d920ad6b953b",
            cwd,
            1120,
            true,
        ),
    ];
    let inv = reconcile(
        &herdr,
        &sessions,
        &EstateContext::default(),
        None,
        "testhost",
        2000,
    );
    let w = &inv.workspaces[0];
    assert_eq!(w.state, SessionState::Unrecoverable);
    assert!(w.resume_command.is_none());
}

#[test]
fn live_and_cli_mismatch_refuse_resume() {
    // 1. Live session without backing storage -> Unrecoverable & refused.
    let mut w_live = mk_ws("w5W", "SkyFly", "/home/lee/projects/chief-of-staff");
    w_live.live_agent = Some(AgentCli::OpenCode);
    w_live.live_agent_status = Some("idle".to_string());
    w_live.live_session_id = Some("ses_d7ef0a23affe7cNEYyOqOO7QqL".to_string());
    let inv = reconcile(
        &HerdrDiscovery {
            live: true,
            workspaces: vec![w_live],
            ..Default::default()
        },
        &[],
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );
    assert_eq!(inv.workspaces[0].state, SessionState::Unrecoverable);
    assert!(inv.workspaces[0].resume_command.is_none());

    // 2. CLI mismatch: live claims Codex, only Claude session exists for that ID.
    let mut w_mis = mk_ws("w99", "Mismatch", "/home/lee/p");
    w_mis.live_agent = Some(AgentCli::Codex);
    w_mis.live_agent_status = Some("idle".to_string());
    w_mis.live_session_id = Some("470a82d1-70e8-4f7a-b649-b4bd6d103449".to_string());
    let claude_sess = mk_session(
        AgentCli::Claude,
        "470a82d1-70e8-4f7a-b649-b4bd6d103449",
        "/home/lee/p",
        500,
        true,
    );
    let inv2 = reconcile(
        &HerdrDiscovery {
            live: true,
            workspaces: vec![w_mis],
            ..Default::default()
        },
        &[claude_sess],
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );
    assert_eq!(inv2.workspaces[0].state, SessionState::Unrecoverable);
    assert!(inv2.workspaces[0].resume_command.is_none());
}

#[test]
fn ambiguous_prior_snapshot_is_never_promoted() {
    let mut w1 = mk_ws("w1", "One", "/home/lee/p");
    w1.live_agent = Some(AgentCli::Claude);
    w1.live_session_id = Some("470a82d1-70e8-4f7a-b649-b4bd6d103449".to_string());
    let mut w2 = mk_ws("w2", "Two", "/home/lee/p");
    w2.live_agent = Some(AgentCli::Claude);
    w2.live_session_id = Some("470a82d1-70e8-4f7a-b649-b4bd6d103449".to_string());
    let sess = mk_session(
        AgentCli::Claude,
        "470a82d1-70e8-4f7a-b649-b4bd6d103449",
        "/home/lee/p",
        500,
        true,
    );
    let prior = reconcile(
        &HerdrDiscovery {
            live: true,
            workspaces: vec![w1, w2],
            ..Default::default()
        },
        std::slice::from_ref(&sess),
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );
    assert_eq!(prior.workspaces[0].state, SessionState::Ambiguous);

    let after = reconcile(
        &HerdrDiscovery {
            live: false,
            workspaces: vec![mk_ws("w1", "One", "/home/lee/p")],
            ..Default::default()
        },
        &[sess],
        &EstateContext::default(),
        Some(&prior),
        "testhost",
        2000,
    );
    assert_eq!(after.workspaces[0].state, SessionState::Ambiguous);
    assert!(after.workspaces[0].resume_command.is_none());
}

#[test]
fn format_sanitizes_newlines_and_utf8_timestamps() {
    let mut w = mk_ws("w1", "Good\nrm -rf /", "/home/lee/p");
    w.live_agent = Some(AgentCli::Codex);
    w.live_session_id = Some("01a29045-b28b-75b2-bb14-ac42b9875dab".to_string());
    let mut inv = reconcile(
        &HerdrDiscovery {
            live: true,
            workspaces: vec![w],
            ..Default::default()
        },
        &[],
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );
    inv.workspaces[0].last_activity_at = Some("éééééééééééééééééééééé".to_string());
    let cmds = herdr_recover::format::format_commands(&inv);
    assert!(!cmds.contains("\nrm -rf /"));
    let list = herdr_recover::format::format_list(&inv);
    assert!(list.contains("w1"));
}

#[test]
fn snapshot_fallbacks_reject_cli_mismatch_against_live_agent() {
    // Priority 3: Herdr snapshot has Claude, live pane runs Codex -> must refuse.
    let mut w_live = mk_ws("w1", "One", "/home/lee/p");
    w_live.live_agent = Some(AgentCli::Codex);
    w_live.live_agent_status = Some("working".to_string());
    let herdr_p3 = HerdrDiscovery {
        live: true,
        workspaces: vec![w_live.clone()],
        snapshot_sessions: vec![SnapshotSessionRef {
            workspace_id: "w1".to_string(),
            label: "One".to_string(),
            cwd: Some("/home/lee/p".to_string()),
            cli: AgentCli::Claude,
            native_session_id: "470a82d1-70e8-4f7a-b649-b4bd6d103449".to_string(),
            snapshot_file: "snap.json".to_string(),
            snapshot_mtime_s: 500,
        }],
        log_events: vec![],
        warnings: vec![],
    };
    let claude_sess = mk_session(
        AgentCli::Claude,
        "470a82d1-70e8-4f7a-b649-b4bd6d103449",
        "/home/lee/p",
        400,
        true,
    );
    let inv_p3 = reconcile(
        &herdr_p3,
        std::slice::from_ref(&claude_sess),
        &EstateContext::default(),
        None,
        "testhost",
        1000,
    );
    assert_eq!(inv_p3.workspaces[0].state, SessionState::Unrecoverable);
    assert!(inv_p3.workspaces[0].resume_command.is_none());

    // Priority 5: Previous herdr-recover snapshot has Claude, live pane runs Codex -> must refuse.
    let mut w_prior = mk_ws("w1", "One", "/home/lee/p");
    w_prior.live_agent = Some(AgentCli::Claude);
    w_prior.live_agent_status = Some("idle".to_string());
    w_prior.live_session_id = Some("470a82d1-70e8-4f7a-b649-b4bd6d103449".to_string());
    let prior_inv = reconcile(
        &HerdrDiscovery {
            live: true,
            workspaces: vec![w_prior],
            ..Default::default()
        },
        std::slice::from_ref(&claude_sess),
        &EstateContext::default(),
        None,
        "testhost",
        900,
    );
    let inv_p5 = reconcile(
        &HerdrDiscovery {
            live: true,
            workspaces: vec![w_live],
            ..Default::default()
        },
        &[claude_sess],
        &EstateContext::default(),
        Some(&prior_inv),
        "testhost",
        1000,
    );
    assert_eq!(inv_p5.workspaces[0].state, SessionState::Unrecoverable);
    assert!(inv_p5.workspaces[0].resume_command.is_none());
    assert!(inv_p5.workspaces[0]
        .conflicts
        .iter()
        .any(|c| c.kind == "cli_mismatch"));
}
