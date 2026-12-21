//! End-to-end protocol tests for scheduled degradation detection, auto-disable,
//! dynamic group sync, log retention, DB size reporting, and cascade deletion.
use super::*;
use super::background::Background;

fn setup_group_host() -> Host {
    let mut host = Host {
        custom_accounts: Some(vec![
            json!({"account_id":"acct-bad","provider_id":"openai","credential_revision":1,"name":"月抛号1","email":"bad@example.com","upstream_user_id":"user-bad","upstream_account_id":"up-bad","plan_type":"plus","authentication_kind":"oauth","enabled":true,"credential_state":"ready","has_refresh_token":true,"access_token_expires_at_ms":null,"next_refresh_at_ms":null}),
            json!({"account_id":"acct-good","provider_id":"openai","credential_revision":1,"name":"月抛号2","email":"good@example.com","upstream_user_id":"user-good","upstream_account_id":"up-good","plan_type":"plus","authentication_kind":"oauth","enabled":true,"credential_state":"ready","has_refresh_token":true,"access_token_expires_at_ms":null,"next_refresh_at_ms":null}),
            json!({"account_id":"acct-other","provider_id":"openai","credential_revision":1,"name":"主力号","email":"other@example.com","upstream_user_id":"user-other","upstream_account_id":"up-other","plan_type":"pro","authentication_kind":"oauth","enabled":true,"credential_state":"ready","has_refresh_token":true,"access_token_expires_at_ms":null,"next_refresh_at_ms":null}),
        ]),
        custom_groups: vec![
            json!({"id":"grp-monthly","name":"月抛账号分组","color":"#FF8800FF","enabled":true}),
            json!({"id":"grp-stable","name":"主力账号分组","color":"#00AA88FF","enabled":true}),
        ],
        numeric_answer: true,
        ..Host::default()
    };
    host.account_groups_map
        .insert("acct-bad".into(), vec!["grp-monthly".into()]);
    host.account_groups_map
        .insert("acct-good".into(), vec!["grp-monthly".into()]);
    host.account_groups_map
        .insert("acct-other".into(), vec!["grp-stable".into()]);
    // Sorted sequence triggers Dubias's `not_model` rejection reliably across runs.
    let sorted_seq = (1..=320)
        .map(|n| n.to_string())
        .collect::<Vec<_>>()
        .join(", ");
    host.account_answer_overrides
        .insert("acct-bad".into(), sorted_seq);
    host
}

#[tokio::test]
async fn group_policy_auto_disables_degraded_account_skips_disabled_and_tracks_dynamic_members() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    let mut bg = Background::new(peer, 3_600_000).await;

    let created = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "月抛分组定时巡检",
                "enabled": true,
                "target_type": "group",
                "target_id": "grp-monthly",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "window_interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 6,
                    "window_start_minute": 540,
                    "window_end_minute": 1380,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap();
    let policy_id = created["policy"]["id"].as_str().unwrap().to_owned();
    assert_eq!(created["policy"]["target_name"], "月抛账号分组");
    assert_eq!(
        created["policy"]["account_states"]
            .as_object()
            .unwrap()
            .len(),
        2
    );

    // Trigger only acct-bad immediately.
    let triggered = bg
        .api(
            "api/schedules/trigger",
            Some(json!({"id": policy_id, "account_id": "acct-bad"})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(triggered["triggered"], 1);

    // Wait for the scheduled Dubias check on acct-bad to complete and auto-disable it.
    bg.until(&mut host, |h| {
        h.disabled_accounts.iter().any(|id| id == "acct-bad")
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;

    // Only acct-bad was disabled; peer acct-good and other-group acct-other remain enabled.
    assert_eq!(host.disabled_accounts, vec!["acct-bad".to_owned()]);
    assert!(
        host.custom_accounts
            .as_ref()
            .unwrap()
            .iter()
            .find(|a| a["account_id"] == "acct-good")
            .unwrap()["enabled"]
            == true
    );
    assert!(
        host.custom_accounts
            .as_ref()
            .unwrap()
            .iter()
            .find(|a| a["account_id"] == "acct-other")
            .unwrap()["enabled"]
            == true
    );

    // Overview lists acct-bad as a problem account and reports non-zero DB size.
    let overview = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(overview["settings"]["retention_days"], 60);
    assert!(overview["storage"]["logs_bytes"].as_u64().unwrap() > 0);
    assert_eq!(overview["storage"]["logs_records"].as_u64().unwrap(), 1);
    let problems = overview["problem_accounts"].as_array().unwrap();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0]["account_id"], "acct-bad");
    assert_eq!(problems[0]["auto_disabled"], true);
    assert_eq!(problems[0]["currently_enabled"], false);
    let log_id = problems[0]["last_log_id"].as_str().unwrap().to_owned();

    // Log detail includes full report and attempts without giant raw numbers arrays.
    let detail = bg
        .api(
            "api/schedules/logs/get",
            Some(json!({"id": log_id})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(detail["log"]["decision"], "degraded");
    assert_eq!(detail["log"]["action_taken"], "disabled");
    assert_eq!(detail["log"]["account_id"], "acct-bad");
    assert_eq!(detail["log"]["group_id"], "grp-monthly");
    assert_eq!(detail["log"]["attempts"].as_array().unwrap().len(), 3);
    assert!(detail["log"]["attempts"][0].get("numbers").is_none());

    // Attempting to trigger disabled acct-bad directly is rejected; group trigger skips acct-bad and only triggers enabled acct-good.
    let err = bg
        .api(
            "api/schedules/trigger",
            Some(json!({"id": policy_id, "account_id": "acct-bad"})),
            &mut host,
        )
        .await
        .unwrap_err();
    assert!(err.message.contains("禁用"));

    let group_trigger = bg
        .api(
            "api/schedules/trigger",
            Some(json!({"id": policy_id})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(group_trigger["triggered"], 1);

    // Wait for acct-good check to finish (3 executions on acct-bad + 3 on acct-good = 6).
    bg.until(&mut host, |h| {
        h.executions.len() >= 6
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;
    assert_eq!(
        host.executions
            .iter()
            .filter(|e| e["account_id"] == "acct-bad")
            .count(),
        3
    );

    // Dynamically add a new account to grp-monthly -> overview sync picks it up automatically.
    host.custom_accounts.as_mut().unwrap().push(json!({
        "account_id":"acct-new","provider_id":"openai","credential_revision":1,"name":"新月抛号","email":"new@example.com","upstream_user_id":"user-new","upstream_account_id":"up-new","plan_type":"plus","authentication_kind":"oauth","enabled":true,"credential_state":"ready","has_refresh_token":true,"access_token_expires_at_ms":null,"next_refresh_at_ms":null
    }));
    host.account_groups_map
        .insert("acct-new".into(), vec!["grp-monthly".into()]);
    let overview2 = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    let policy_view = &overview2["policies"][0];
    assert_eq!(policy_view["member_count"], 3);
    assert!(
        policy_view["accounts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a["account_id"] == "acct-new")
    );

    // Manual recovery re-enables acct-bad in host and clears auto_disabled.
    bg.api(
        "api/schedules/accounts/enable",
        Some(json!({"account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    assert_eq!(host.enabled_accounts, vec!["acct-bad".to_owned()]);
    assert!(
        host.custom_accounts
            .as_ref()
            .unwrap()
            .iter()
            .find(|a| a["account_id"] == "acct-bad")
            .unwrap()["enabled"]
            == true
    );

    bg.cancel(&mut host).await;
}

#[tokio::test]
async fn deleting_policy_or_account_automatically_purges_associated_logs_and_retention_prunes() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    let mut bg = Background::new(peer, 3_600_000).await;

    // Create policy A on grp-monthly and duplicate it as policy B.
    let pol_a = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "策略 A",
                "enabled": true,
                "target_type": "group",
                "target_id": "grp-monthly",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 4,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let pol_b = bg
        .api(
            "api/schedules/duplicate",
            Some(json!({"id": pol_a, "name": "策略 A 副本"})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(pol_b["policy"]["cloned_from_policy_id"], pol_a);
    let pol_b_id = pol_b["policy"]["id"].as_str().unwrap().to_owned();

    // Run acct-good on pol_a and acct-good on pol_b (using acct-good so it stays enabled, wait:
    // acct-good might also be degraded if numeric_answer doesn't match gpt-6-astra, so run acct-bad on pol_a
    // and acct-good on pol_b!).
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol_a, "account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 3
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;

    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol_b_id, "account_id": "acct-good"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 6
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;

    let all_logs = bg
        .api("api/schedules/logs", Some(json!({})), &mut host)
        .await
        .unwrap();
    assert_eq!(all_logs["logs"]["total"], 2);

    // Filter logs by policy_id (exact vs including clones).
    let only_a = bg
        .api(
            "api/schedules/logs",
            Some(json!({"policy_id": pol_a})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(only_a["logs"]["total"], 1);
    assert_eq!(only_a["logs"]["items"][0]["account_id"], "acct-bad");

    let with_clones = bg
        .api(
            "api/schedules/logs",
            Some(json!({"policy_id": pol_a, "include_clones": true})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(with_clones["logs"]["total"], 2);

    let ov_before_del = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    let pol_a_view = ov_before_del["policies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == pol_a)
        .unwrap();
    assert_eq!(pol_a_view["clone_count"], 1);

    // Delete policy A -> automatically deletes policy A's log, keeping policy B's log!
    let del = bg
        .api(
            "api/schedules/delete",
            Some(json!({"id": pol_a})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(del["deleted_logs"], 1);
    assert_eq!(del["storage"]["logs_records"], 1);

    let after_del = bg
        .api("api/schedules/logs", Some(json!({})), &mut host)
        .await
        .unwrap();
    assert_eq!(after_del["logs"]["total"], 1);
    assert_eq!(after_del["logs"]["items"][0]["policy_id"], pol_b_id);

    // Now simulate acct-good being deleted from the host -> overview sync auto-deletes its logs!
    host.custom_accounts
        .as_mut()
        .unwrap()
        .retain(|a| a["account_id"] != "acct-good");
    host.account_groups_map.remove("acct-good");
    let after_acct_del = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(after_acct_del["storage"]["logs_records"], 0);
    let logs_now = bg
        .api("api/schedules/logs", Some(json!({})), &mut host)
        .await
        .unwrap();
    assert_eq!(logs_now["logs"]["total"], 0);

    // Test adjustable retention days: re-enable acct-bad, run once, backdate log by 10 days, set retention=7 -> pruned!
    bg.api(
        "api/schedules/accounts/enable",
        Some(json!({"account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol_b_id, "account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 9
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;

    // Backdate the stored shard entry's finished_at by 10 days.
    let ten_days_ms = 10 * 86_400_000_u64;
    for (k, (v, _)) in host.extra_state.get_mut("schedule_logs").unwrap().iter_mut() {
        if k.starts_with("shard-") {
            for entry in v["entries"].as_array_mut().unwrap() {
                let ts = entry["finished_at"].as_u64().unwrap();
                entry["finished_at"] = json!(ts.saturating_sub(ten_days_ms));
            }
        }
    }

    let settings_res = bg
        .api(
            "api/schedules/settings",
            Some(json!({"retention_days": 7})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(settings_res["retention_days"], 7);
    assert_eq!(settings_res["pruned_logs"], 1);
    assert_eq!(settings_res["storage"]["logs_records"], 0);

    // Deleting ALL groups in host marks remaining group policy as target_missing.
    host.custom_groups.clear();
    host.account_groups_map.clear();
    let after_group_del = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    let pol_b_view = after_group_del["policies"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == pol_b_id)
        .unwrap();
    assert_eq!(pol_b_view["target_missing"], true);

    bg.cancel(&mut host).await;
}

#[tokio::test]
async fn network_errors_do_not_auto_disable_scheduled_account() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    host.fail = true;
    let mut bg = Background::new(peer, 3_600_000).await;

    let pol = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "单账号异常测试",
                "enabled": true,
                "target_type": "account",
                "target_id": "acct-other",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 2,
                    "interval_max_hours": 3,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 10
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol})),
        &mut host,
    )
    .await
    .unwrap();

    // After 3 consecutive transport errors, scheduled check aborts with Error decision and DOES NOT disable account.
    bg.until(&mut host, |h| {
        h.executions.len() >= 3
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;

    assert!(host.disabled_accounts.is_empty());
    let logs = bg
        .api("api/schedules/logs", Some(json!({"policy_id": pol})), &mut host)
        .await
        .unwrap();
    assert_eq!(logs["logs"]["total"], 1);
    assert_eq!(logs["logs"]["items"][0]["decision"], "error");
    assert_eq!(logs["logs"]["items"][0]["action_taken"], "none");

    bg.cancel(&mut host).await;
}

#[tokio::test]
async fn update_toggle_and_restart_recovery_preserve_integrity_without_false_disable() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    let mut bg = Background::new(peer, 3_600_000).await;

    let pol = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "单账号更新测试",
                "enabled": true,
                "target_type": "account",
                "target_id": "acct-other",
                "method": "modeltrace",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 4,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Update schedule to overnight window 22:00..06:00 and toggle off -> trigger rejected.
    let updated = bg
        .api(
            "api/schedules/update",
            Some(json!({
                "id": pol,
                "name": "夜间窗口策略",
                "enabled": true,
                "target_type": "account",
                "target_id": "acct-other",
                "method": "modeltrace",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "window_interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 6,
                    "window_start_minute": 1320,
                    "window_end_minute": 360,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 20
                }
            })),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(updated["policy"]["name"], "夜间窗口策略");

    bg.api(
        "api/schedules/toggle",
        Some(json!({"id": pol, "enabled": false})),
        &mut host,
    )
    .await
    .unwrap();
    assert!(
        bg.api("api/schedules/trigger", Some(json!({"id": pol})), &mut host)
            .await
            .is_err()
    );

    // Re-enable, trigger, and drop plugin mid-flight after 1 execution to simulate crash/restart!
    bg.api(
        "api/schedules/toggle",
        Some(json!({"id": pol, "enabled": true})),
        &mut host,
    )
    .await
    .unwrap();
    bg.api("api/schedules/trigger", Some(json!({"id": pol})), &mut host)
        .await
        .unwrap();
    bg.until(&mut host, |h| h.executions.len() == 1).await;
    drop(bg);
    host.model_open = false;
    host.model_events = None;

    // Fresh plugin instance recovers active-check as interrupted error log without disabling account.
    let mut peer2 = Peer::new().await;
    let overview = peer2
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert!(overview["active_check"].is_null());
    assert!(host.disabled_accounts.is_empty());
    let logs = peer2
        .api("api/schedules/logs", Some(json!({"policy_id": pol})), &mut host)
        .await
        .unwrap();
    assert_eq!(logs["logs"]["total"], 1);
    assert_eq!(logs["logs"]["items"][0]["decision"], "error");
    assert_eq!(logs["logs"]["items"][0]["action_taken"], "none");
}

#[tokio::test]
async fn meow_scheduled_policy_auto_disables_mismatch_and_respects_transport_abort() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    host.numeric_answer = false;
    // Use protocol fixture's default valid Meow answers ("robin"/"canada"/"3"), which yield
    // 36/36 valid samples that do not match the gpt-6-astra baseline -> degraded!
    host.account_answer_overrides.clear();
    let mut bg = Background::new(peer, 3_600_000).await;

    let pol = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "Meow 定时巡检",
                "enabled": true,
                "target_type": "group",
                "target_id": "grp-monthly",
                "method": "meow",
                "tier": "low",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "claimed_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 6,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // 1) Full 36-question Meow check on acct-bad -> degrades & auto-disables acct-bad.
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol, "account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 36
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;
    assert_eq!(host.disabled_accounts, vec!["acct-bad".to_owned()]);
    let after_first = host.executions.len();

    // 2) Trigger acct-good, let 25 probes complete (>60% valid), then fail transport for 3 consecutive probes ->
    //    aborted_by_transport MUST classify as Error and NEVER auto-disable acct-good!
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol, "account_id": "acct-good"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| h.executions.len() >= after_first + 26).await;
    host.fail = true;
    bg.until(&mut host, |h| {
        h.extra_state
            .get("schedules")
            .and_then(|m| m.get("active-check"))
            .is_none()
    })
    .await;
    assert_eq!(host.disabled_accounts, vec!["acct-bad".to_owned()]);

    let good_logs = bg
        .api(
            "api/schedules/logs",
            Some(json!({"policy_id": pol, "account_id": "acct-good"})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(good_logs["logs"]["total"], 1);
    assert_eq!(good_logs["logs"]["items"][0]["decision"], "error");
    assert_eq!(good_logs["logs"]["items"][0]["action_taken"], "none");

    bg.cancel(&mut host).await;
}

#[tokio::test]
async fn multi_shard_logs_split_across_shards_and_cascade_delete_cleanly() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    let mut bg = Background::new(peer, 3_600_000).await;

    let pol_a = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "分片测试策略 A",
                "enabled": true,
                "target_type": "account",
                "target_id": "acct-bad",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 4,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let pol_b = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "分片测试策略 B",
                "enabled": true,
                "target_type": "account",
                "target_id": "acct-good",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 4,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Seed 100 entries in shard-1 (all pol_a) and 25 entries in shard-2 (10 pol_a + 15 pol_b),
    // then trigger 1 real run on pol_b to verify appending creates/updates shard cleanly.
    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let logs_ns = host
        .extra_state
        .entry("schedule_logs".into())
        .or_default();
    let mut shard1_entries = Vec::new();
    let mut shard2_entries = Vec::new();
    let mut total_log_bytes = 0_u64;

    for i in 0..125_u64 {
        let is_a = i < 110;
        let log_id = format!("seed-log-{i}");
        let pid = if is_a { &pol_a } else { &pol_b };
        let aid = if is_a { "acct-bad" } else { "acct-good" };
        let log_doc = json!({
            "kind": "log",
            "id": log_id,
            "policy_id": pid,
            "policy_name": if is_a { "分片测试策略 A" } else { "分片测试策略 B" },
            "target_type": "account",
            "account_id": aid,
            "account_name": aid,
            "key_id": "key-b",
            "key_name": "Key B",
            "method": "dubias",
            "request_model": "gpt-6-astra",
            "claimed_model": "unified",
            "expected_model": "gpt-6-astra",
            "tier": "fixed",
            "started_at": now_ms - (200 - i) * 1000,
            "finished_at": now_ms - (200 - i) * 1000 + 500,
            "decision": "pass",
            "decision_reason": "ok",
            "action_taken": "none",
            "verdict": "ok",
            "valid_samples": 3,
            "planned_samples": 3,
            "attempts_count": 3,
            "failed_attempts": 0,
            "report": null,
            "attempts": []
        });
        let b = serde_json::to_vec(&log_doc).unwrap().len() as u64;
        total_log_bytes += b;
        logs_ns.insert(format!("log-{log_id}"), (log_doc, 1));
        let entry = json!({
            "id": log_id,
            "policy_id": pid,
            "policy_name": if is_a { "分片测试策略 A" } else { "分片测试策略 B" },
            "target_type": "account",
            "account_id": aid,
            "account_name": aid,
            "method": "dubias",
            "request_model": "gpt-6-astra",
            "expected_model": "gpt-6-astra",
            "tier": "fixed",
            "started_at": now_ms - (200 - i) * 1000,
            "finished_at": now_ms - (200 - i) * 1000 + 500,
            "decision": "pass",
            "decision_reason": "ok",
            "action_taken": "none",
            "verdict": "ok",
            "valid_samples": 3,
            "planned_samples": 3,
            "attempts_count": 3,
            "failed_attempts": 0,
            "byte_size": b
        });
        if i < 100 {
            shard1_entries.push(entry);
        } else {
            shard2_entries.push(entry);
        }
    }
    let shard1 = json!({"kind": "index_shard", "shard_id": 1, "entries": shard1_entries});
    let shard2 = json!({"kind": "index_shard", "shard_id": 2, "entries": shard2_entries});
    let index_bytes = (serde_json::to_vec(&shard1).unwrap().len()
        + serde_json::to_vec(&shard2).unwrap().len()) as u64;
    logs_ns.insert("shard-1".into(), (shard1, 1));
    logs_ns.insert("shard-2".into(), (shard2, 1));
    logs_ns.insert(
        "index-meta".into(),
        (
            json!({
                "kind": "index_meta",
                "shard_ids": [1, 2],
                "next_shard_id": 3,
                "total_records": 125,
                "total_log_bytes": total_log_bytes,
                "index_bytes": index_bytes,
                "updated_at": now_ms
            }),
            1,
        ),
    );

    // Pagination across 2 shards works.
    let page2 = bg
        .api(
            "api/schedules/logs",
            Some(json!({"page": 2, "page_size": 50})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(page2["logs"]["total"], 125);
    assert_eq!(page2["logs"]["total_pages"], 3);
    assert_eq!(page2["logs"]["items"].as_array().unwrap().len(), 50);

    // Deleting pol_a removes ALL 110 of pol_a's logs across BOTH shards, drops empty shard-1,
    // and keeps all 15 of pol_b's logs intact in shard-2!
    let del_a = bg
        .api(
            "api/schedules/delete",
            Some(json!({"id": pol_a})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(del_a["deleted_logs"], 110);
    assert_eq!(del_a["storage"]["logs_records"], 15);
    assert!(
        !host
            .extra_state
            .get("schedule_logs")
            .unwrap()
            .contains_key("shard-1")
    );
    assert!(
        host.extra_state
            .get("schedule_logs")
            .unwrap()
            .contains_key("shard-2")
    );
    let remaining = bg
        .api("api/schedules/logs", Some(json!({})), &mut host)
        .await
        .unwrap();
    assert_eq!(remaining["logs"]["total"], 15);
    assert!(
        remaining["logs"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|e| e["policy_id"] == pol_b)
    );

    bg.cancel(&mut host).await;
}

#[tokio::test]
async fn disable_failed_persists_last_action_taken_and_recovers_accurately() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    host.fail_disable_account = true;
    let mut bg = Background::new(peer, 3_600_000).await;

    let pol = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "禁用失败状态测试",
                "enabled": true,
                "target_type": "group",
                "target_id": "grp-monthly",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 6,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // 1) Trigger degraded acct-bad while host batch-update disable returns HTTP 500 -> DisableFailed.
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol, "account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 3
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;
    assert!(host.disabled_accounts.is_empty());

    // Overview must expose last_action_taken = "disable_failed" on both problem_accounts and policy accounts.
    for _ in 0..2 {
        let ov = bg
            .api("api/schedules/overview", None, &mut host)
            .await
            .unwrap();
        let problems = ov["problem_accounts"].as_array().unwrap();
        assert_eq!(problems.len(), 1);
        assert_eq!(problems[0]["account_id"], "acct-bad");
        assert_eq!(problems[0]["currently_enabled"], true);
        assert_eq!(problems[0]["auto_disabled"], false);
        assert_eq!(problems[0]["last_decision"], "degraded");
        assert_eq!(problems[0]["last_action_taken"], "disable_failed");

        let acct_rows = ov["policies"][0]["accounts"].as_array().unwrap();
        assert_eq!(acct_rows[0]["account_id"], "acct-bad");
        assert_eq!(acct_rows[0]["currently_enabled"], true);
        assert_eq!(acct_rows[0]["auto_disabled"], false);
        assert_eq!(acct_rows[0]["last_decision"], "degraded");
        assert_eq!(acct_rows[0]["last_action_taken"], "disable_failed");
    }

    // 2) Simulate admin manually disabling acct-bad externally in host -> still auto_disabled=false, currently_enabled=false.
    host.custom_accounts
        .as_mut()
        .unwrap()
        .iter_mut()
        .find(|a| a["account_id"] == "acct-bad")
        .unwrap()["enabled"] = json!(false);
    let ov_manual_off = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov_manual_off["problem_accounts"][0]["currently_enabled"], false);
    assert_eq!(ov_manual_off["problem_accounts"][0]["auto_disabled"], false);
    assert_eq!(
        ov_manual_off["problem_accounts"][0]["last_action_taken"],
        "disable_failed"
    );

    // 3) Manual re-enable via plugin API resets last_action_taken to "none".
    bg.api(
        "api/schedules/accounts/enable",
        Some(json!({"account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    let ov_after_enable = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov_after_enable["problem_accounts"][0]["currently_enabled"], true);
    assert_eq!(ov_after_enable["problem_accounts"][0]["auto_disabled"], false);
    assert_eq!(
        ov_after_enable["problem_accounts"][0]["last_action_taken"],
        "none"
    );

    // 4) Allow disable to succeed, re-trigger acct-bad -> last_action_taken becomes "disabled" and auto_disabled = true.
    host.fail_disable_account = false;
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol, "account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 6
            && h.disabled_accounts.iter().any(|id| id == "acct-bad")
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;
    let ov_disabled = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov_disabled["problem_accounts"][0]["currently_enabled"], false);
    assert_eq!(ov_disabled["problem_accounts"][0]["auto_disabled"], true);
    assert_eq!(
        ov_disabled["problem_accounts"][0]["last_action_taken"],
        "disabled"
    );

    // 5) Admin re-enables acct-bad directly in host -> sync_with_host clears auto_disabled and resets last_action_taken to "none".
    host.custom_accounts
        .as_mut()
        .unwrap()
        .iter_mut()
        .find(|a| a["account_id"] == "acct-bad")
        .unwrap()["enabled"] = json!(true);
    let ov_host_recovered = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(
        ov_host_recovered["problem_accounts"][0]["currently_enabled"],
        true
    );
    assert_eq!(
        ov_host_recovered["problem_accounts"][0]["auto_disabled"],
        false
    );
    assert_eq!(
        ov_host_recovered["problem_accounts"][0]["last_action_taken"],
        "none"
    );

    // 6) Trigger DisableFailed again, then feed enrolled gpt-6-astra Dubias answers ->
    //    subsequent Pass check MUST clear problem_accounts and set last_decision="pass", last_action_taken="none".
    host.fail_disable_account = true;
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol, "account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 9
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;
    let ov_failed_again = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(
        ov_failed_again["problem_accounts"][0]["last_action_taken"],
        "disable_failed"
    );

    let enrolled_gpt6_astra = VecDeque::from([
        "247,83,319,14,176,291,52,338,125,203,67,354,159,28,232,104,307,191,46,268,117,342,75,221,9,286,164,331,58,198,143,24,312,95,254,181,37,349,130,216,302,61,170,11,239,88,326,152,277,43,209,119,351,72,194,263,18,335,146,225,97,284,56,173,323,35,248,111,299,162,7,218,340,81,257,134,26,188,315,69,231,149,348,102,274,49,183,320,16,242,91,167,293,64,355,121,206,31,281,155,336,78,227,12,305,139,266,54,197,344,108,251,39,178,314,86,235,160,22,289,128,347,73,214,300,45,185,259,6,153,329,99,244,59,280,116,201,33,352,171,90,267,145,308,21,223,335,65,192,252,110,296,48,179,324,84,237,13,158,275,41,211,343,126,287,70,196,318,29,246,101,165,353,55,228,137,304,19,261,187,76,332,120,249,44,294,163,8,217,310,93,272,151,36,341,205,62,283,132,234,17,177,321,107,258,47,199,350,82,240,144,298,25,213,327,68,182,269".to_owned(),
        "274,19,338,107,56,221,143,309,82,195,47,326,168,12,251,94,287,133,354,61,204,117,298,36,173,242,89,315,151,8,267,64,186,345,124,29,213,98,302,159,73,231,14,280,192,52,341,110,257,165,320,41,146,224,77,293,18,179,332,103,238,69,311,155,26,201,349,87,264,128,54,282,171,9,216,137,305,93,247,184,31,329,115,263,72,198,353,148,45,229,163,296,21,252,101,337,58,189,276,132,307,84,240,16,177,323,109,66,218,291,38,154,344,203,91,269,122,6,235,181,299,49,212,141,352,80,258,24,194,316,113,281,57,227,174,335,96,11,249,160,70,304,136,219,34,288,183,104,346,246,153,27,262,88,197,321,119,50,233,295,13,167,340,75,206,127,278,43,185,312,99,244,55,330,145,22,270,178,308,116,236,81,351,162,35,290,208,62,254,139,317,102,225,17,193,283,76,342,150,48,260,125,7,214,334,90,172,300,59,228,147,273,33,188,319,106,241,68,355,134,286,20,202,158,327,79,250,112,39,297,176,53,223".to_owned(),
        "284,17,139,352,66,211,98,307,43,175,326,8,247,119,301,54,193,331,82,155,24,268,103,344,71,229,14,187,312,95,258,36,146,320,63,204,277,121,338,49,163,293,5,234,88,351,126,215,57,179,304,21,260,111,340,76,198,30,242,157,318,93,283,12,171,346,68,223,132,299,45,185,324,107,253,9,209,61,335,148,275,33,196,310,84,239,18,167,354,102,288,52,218,141,265,79,327,25,182,296,115,248,4,159,342,91,227,64,302,137,273,40,201,316,123,286,16,235,350,73,190,256,47,164,309,99,221,7,280,152,337,58,207,269,108,32,321,177,245,86,353,134,213,55,291,20,161,332,97,250,69,184,315,42,230,118,278,11,199,345,81,263,150,306,27,174,241,104,329,60,216,143,294,6,252,188,74,333,127,219,48,282,165,23,308,94,237,349,112,203,35,272,158,322,87,244,15,180,300,65,225,136,355,51,266,194,109,317,29,233,83,347,145,261,3,206,290,120,339,56,169,255,92,313,38,222,154,281,70,325,19,197,274,114,246,46,334,160,212,89,298,26,231,140,305,59,178".to_owned(),
    ]);
    host.account_answer_queues
        .insert("acct-bad".into(), enrolled_gpt6_astra);
    bg.api(
        "api/schedules/trigger",
        Some(json!({"id": pol, "account_id": "acct-bad"})),
        &mut host,
    )
    .await
    .unwrap();
    bg.until(&mut host, |h| {
        h.executions.len() >= 12
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;
    let ov_passed = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert!(
        ov_passed["problem_accounts"].as_array().unwrap().is_empty(),
        "passing check should clear problem_accounts, got {:?}",
        ov_passed["problem_accounts"]
    );
    let bad_row = ov_passed["policies"][0]["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .find(|a| a["account_id"] == "acct-bad")
        .unwrap();
    assert_eq!(bad_row["currently_enabled"], true);
    assert_eq!(bad_row["auto_disabled"], false);
    assert_eq!(bad_row["last_decision"], "pass");
    assert_eq!(bad_row["last_action_taken"], "none");

    bg.cancel(&mut host).await;
}

#[tokio::test]
async fn sync_with_host_prunes_expired_deleted_account_and_missing_policy_logs_in_single_pass() {
    let mut peer = Peer::new().await;
    let mut host = setup_group_host();

    let mut create_account_policy = async |name: &str, target_id: &str, host: &mut Host| {
        peer.api(
            "api/schedules/create",
            Some(json!({
                "name": name,
                "enabled": true,
                "target_type": "account",
                "target_id": target_id,
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 4,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            host,
        )
        .await
        .unwrap()["policy"]["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };

    let pol_keep = create_account_policy("保留策略", "acct-other", &mut host).await;
    let pol_missing_1 = create_account_policy("缺失目标策略 1", "acct-bad", &mut host).await;
    let pol_missing_2 = create_account_policy("缺失目标策略 2", "acct-good", &mut host).await;

    let now_ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    let expired_ts = now_ms - 70 * 86_400_000_u64;
    let recent_ts = now_ms - 60_000_u64;

    // Seed 2 shards, each containing all 4 categories:
    // (1) expired log on active policy/account -> prune
    // (2) recent log on deleted account -> prune
    // (3) recent log on existing account but belonging to missing single-account policy -> prune
    // (4) recent log on active policy/account -> KEEP
    let specs: Vec<(&str, &str, &str, u64, bool)> = vec![
        ("s1-expired", &pol_keep, "acct-other", expired_ts, true),
        ("s1-del-acct", &pol_missing_1, "acct-bad", recent_ts, true),
        ("s1-miss-pol", &pol_missing_2, "acct-other", recent_ts, true),
        ("s1-keep", &pol_keep, "acct-other", recent_ts, true),
        ("s2-expired", &pol_keep, "acct-other", expired_ts, false),
        ("s2-del-acct", &pol_missing_1, "acct-bad", recent_ts, false),
        ("s2-miss-pol", &pol_missing_2, "acct-other", recent_ts, false),
        ("s2-keep", &pol_keep, "acct-other", recent_ts, false),
    ];

    let logs_ns = host
        .extra_state
        .entry("schedule_logs".into())
        .or_default();
    let mut shard1_entries = Vec::new();
    let mut shard2_entries = Vec::new();
    let mut total_log_bytes = 0_u64;

    for (id, pid, aid, finished_at, in_shard1) in specs {
        let log_doc = json!({
            "kind": "log",
            "id": id,
            "policy_id": pid,
            "policy_name": "seed",
            "target_type": "account",
            "account_id": aid,
            "account_name": aid,
            "key_id": "key-b",
            "key_name": "Key B",
            "method": "dubias",
            "request_model": "gpt-6-astra",
            "claimed_model": "unified",
            "expected_model": "gpt-6-astra",
            "tier": "fixed",
            "started_at": finished_at - 1000,
            "finished_at": finished_at,
            "decision": "pass",
            "decision_reason": "ok",
            "action_taken": "none",
            "verdict": "ok",
            "valid_samples": 3,
            "planned_samples": 3,
            "attempts_count": 3,
            "failed_attempts": 0,
            "report": null,
            "attempts": []
        });
        let b = serde_json::to_vec(&log_doc).unwrap().len() as u64;
        total_log_bytes += b;
        logs_ns.insert(format!("log-{id}"), (log_doc, 1));
        let entry = json!({
            "id": id,
            "policy_id": pid,
            "policy_name": "seed",
            "target_type": "account",
            "account_id": aid,
            "account_name": aid,
            "method": "dubias",
            "request_model": "gpt-6-astra",
            "expected_model": "gpt-6-astra",
            "tier": "fixed",
            "started_at": finished_at - 1000,
            "finished_at": finished_at,
            "decision": "pass",
            "decision_reason": "ok",
            "action_taken": "none",
            "verdict": "ok",
            "valid_samples": 3,
            "planned_samples": 3,
            "attempts_count": 3,
            "failed_attempts": 0,
            "byte_size": b
        });
        if in_shard1 {
            shard1_entries.push(entry);
        } else {
            shard2_entries.push(entry);
        }
    }
    let shard1 = json!({"kind": "index_shard", "shard_id": 1, "entries": shard1_entries});
    let shard2 = json!({"kind": "index_shard", "shard_id": 2, "entries": shard2_entries});
    let index_bytes = (serde_json::to_vec(&shard1).unwrap().len()
        + serde_json::to_vec(&shard2).unwrap().len()) as u64;
    logs_ns.insert("shard-1".into(), (shard1, 1));
    logs_ns.insert("shard-2".into(), (shard2, 1));
    logs_ns.insert(
        "index-meta".into(),
        (
            json!({
                "kind": "index_meta",
                "shard_ids": [1, 2],
                "next_shard_id": 3,
                "total_records": 8,
                "total_log_bytes": total_log_bytes,
                "index_bytes": index_bytes,
                "updated_at": now_ms
            }),
            1,
        ),
    );

    // Delete both acct-bad and acct-good from host.
    host.custom_accounts
        .as_mut()
        .unwrap()
        .retain(|a| a["account_id"] == "acct-other");
    host.account_groups_map.remove("acct-bad");
    host.account_groups_map.remove("acct-good");

    // 1) Overview cleanup pass must prune all 6 matching logs while reading each shard ONLY ONCE!
    host.state_gets.clear();
    let ov1 = peer
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov1["storage"]["logs_records"], 2);
    let shard1_reads = host
        .state_gets
        .iter()
        .filter(|(ns, key)| ns == "schedule_logs" && key == "shard-1")
        .count();
    let shard2_reads = host
        .state_gets
        .iter()
        .filter(|(ns, key)| ns == "schedule_logs" && key == "shard-2")
        .count();
    assert_eq!(shard1_reads, 1, "shard-1 should be scanned once, got {shard1_reads}");
    assert_eq!(shard2_reads, 1, "shard-2 should be scanned once, got {shard2_reads}");

    for missing_id in [&pol_missing_1, &pol_missing_2] {
        let p = ov1["policies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["id"] == *missing_id)
            .unwrap();
        assert_eq!(p["target_missing"], true);
        assert_eq!(p["enabled"], false);
    }

    // Verify deleted log bodies are gone while kept log bodies remain.
    let logs_map = host.extra_state.get("schedule_logs").unwrap();
    for pruned in [
        "log-s1-expired",
        "log-s1-del-acct",
        "log-s1-miss-pol",
        "log-s2-expired",
        "log-s2-del-acct",
        "log-s2-miss-pol",
    ] {
        assert!(!logs_map.contains_key(pruned), "{pruned} should be deleted");
    }
    assert!(logs_map.contains_key("log-s1-keep"));
    assert!(logs_map.contains_key("log-s2-keep"));

    // 2) Subsequent overview poll with multiple missing-target policies still scans each shard ONLY ONCE!
    host.state_gets.clear();
    let ov2 = peer
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov2["storage"]["logs_records"], 2);
    let shard1_reads_2 = host
        .state_gets
        .iter()
        .filter(|(ns, key)| ns == "schedule_logs" && key == "shard-1")
        .count();
    let shard2_reads_2 = host
        .state_gets
        .iter()
        .filter(|(ns, key)| ns == "schedule_logs" && key == "shard-2")
        .count();
    assert_eq!(shard1_reads_2, 1);
    assert_eq!(shard2_reads_2, 1);

    let surviving = peer
        .api("api/schedules/logs", Some(json!({})), &mut host)
        .await
        .unwrap();
    assert_eq!(surviving["logs"]["total"], 2);
    let ids: BTreeSet<&str> = surviving["logs"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, BTreeSet::from(["s1-keep", "s2-keep"]));
}

#[tokio::test]
async fn multi_account_group_staggers_schedule_batch_trigger_and_exposes_live_ranking() {
    let peer = Peer::new().await;
    let mut host = setup_group_host();
    // Add a 3rd enabled account to grp-monthly so batch staggering spans 3 accounts.
    host.custom_accounts.as_mut().unwrap().push(json!({
        "account_id":"acct-third","provider_id":"openai","credential_revision":1,"name":"月抛号3","email":"third@example.com","upstream_user_id":"user-third","upstream_account_id":"up-third","plan_type":"plus","authentication_kind":"oauth","enabled":true,"credential_state":"ready","has_refresh_token":true,"access_token_expires_at_ms":null,"next_refresh_at_ms":null
    }));
    host.account_groups_map
        .insert("acct-third".into(), vec!["grp-monthly".into()]);
    let enrolled_seq = "247,83,319,14,176,291,52,338,125,203,67,354,159,28,232,104,307,191,46,268,117,342,75,221,9,286,164,331,58,198,143,24,312,95,254,181,37,349,130,216,302,61,170,11,239,88,326,152,277,43,209,119,351,72,194,263,18,335,146,225,97,284,56,173,323,35,248,111,299,162,7,218,340,81,257,134,26,188,315,69,231,149,348,102,274,49,183,320,16,242,91,167,293,64,355,121,206,31,281,155,336,78,227,12,305,139,266,54,197,344,108,251,39,178,314,86,235,160,22,289,128,347,73,214,300,45,185,259,6,153,329,99,244,59,280,116,201,33,352,171,90,267,145,308,21,223,335,65,192,252,110,296,48,179,324,84,237,13,158,275,41,211,343,126,287,70,196,318,29,246,101,165,353,55,228,137,304,19,261,187,76,332,120,249,44,294,163,8,217,310,93,272,151,36,341,205,62,283,132,234,17,177,321,107,258,47,199,350,82,240,144,298,25,213,327,68,182,269";
    for aid in ["acct-bad", "acct-good", "acct-third"] {
        host.account_answer_overrides
            .insert(aid.into(), enrolled_seq.into());
    }

    let mut bg = Background::new(peer, 3_600_000).await;

    // 1) Initial creation staggers all 3 accounts across the cycle rather than clustering them.
    let created = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "多账号错峰与实时排名测试",
                "enabled": true,
                "target_type": "group",
                "target_id": "grp-monthly",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 6,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap();
    let policy_id = created["policy"]["id"].as_str().unwrap().to_owned();
    let mut initial_times: Vec<u64> = created["policy"]["account_states"]
        .as_object()
        .unwrap()
        .values()
        .map(|s| s["next_run_at_ms"].as_u64().unwrap())
        .collect();
    assert_eq!(initial_times.len(), 3);
    initial_times.sort_unstable();
    for pair in initial_times.windows(2) {
        assert!(
            pair[1] - pair[0] >= 10 * 60 * 1000,
            "initial group runs should be staggered, got {}s apart",
            (pair[1] - pair[0]) / 1000
        );
    }

    // 2) Batch trigger starts 1 account immediately and staggers remaining 2 by >= 90s each.
    let trig = bg
        .api("api/schedules/trigger", Some(json!({"id": policy_id})), &mut host)
        .await
        .unwrap();
    assert_eq!(trig["triggered"], 3);
    assert_eq!(trig["staggered"], true);

    let ov_after_trig = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    let mut trig_times: Vec<u64> = ov_after_trig["policies"][0]["accounts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a["next_run_at_ms"].as_u64().unwrap())
        .collect();
    trig_times.sort_unstable();
    assert!(
        trig_times[1] - trig_times[0] >= 90_000,
        "batch trigger 2nd account should be staggered >= 90s, got {}ms",
        trig_times[1] - trig_times[0]
    );
    assert!(
        trig_times[2] - trig_times[1] >= 90_000,
        "batch trigger 3rd account should be staggered >= 90s, got {}ms",
        trig_times[2] - trig_times[1]
    );

    // 3) Mid-check (after 1st valid Dubias sample finishes), persisted active-check exposes partial live_ranking.
    bg.until(&mut host, |h| {
        h.extra_state
            .get("schedules")
            .and_then(|m| m.get("active-check"))
            .and_then(|(v, _)| v.get("live_ranking"))
            .is_some_and(|r| {
                r["mode"] == "score"
                    && r["candidates"]
                        .as_array()
                        .is_some_and(|arr| !arr.is_empty())
            })
    })
    .await;

    let live_doc = &host.extra_state["schedules"]["active-check"].0["live_ranking"];
    assert_eq!(live_doc["mode"], "score");
    assert!(live_doc["candidates"].as_array().unwrap().len() <= 5);

    // Wait for first account check to complete cleanly (only 3 executions total, other 2 still staggered in future).
    bg.until(&mut host, |h| {
        h.executions.len() >= 3
            && h.extra_state
                .get("schedules")
                .and_then(|m| m.get("active-check"))
                .is_none()
    })
    .await;
    assert_eq!(host.executions.len(), 3);

    // 4) Verify `api/schedules/overview` exposes live_ranking for an in-flight Meow check too.
    host.numeric_answer = false;
    host.account_answer_overrides.clear();
    let meow_pol = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "Meow 实时排名 API 测试",
                "enabled": true,
                "target_type": "account",
                "target_id": "acct-other",
                "method": "meow",
                "tier": "low",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "claimed_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 4,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let meow_trig = bg
        .api(
            "api/schedules/trigger",
            Some(json!({"id": meow_pol, "account_id": "acct-other"})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(meow_trig["staggered"], false);
    bg.until(&mut host, |h| {
        h.extra_state
            .get("schedules")
            .and_then(|m| m.get("active-check"))
            .and_then(|(v, _)| v.get("live_ranking"))
            .is_some_and(|r| {
                r["mode"] == "probability"
                    && r["candidates"]
                        .as_array()
                        .is_some_and(|arr| !arr.is_empty())
            })
    })
    .await;
    let ov_live = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov_live["active_check"]["account_id"], "acct-other");
    assert_eq!(ov_live["active_check"]["live_ranking"]["mode"], "probability");
    assert!(!ov_live["active_check"]["live_ranking"]["candidates"].as_array().unwrap().is_empty());

    bg.cancel(&mut host).await;
}

#[tokio::test]
async fn large_group_warns_single_concurrency_and_concurrent_execution_staggers_launches() {
    let peer = Peer::with_launch_stagger((60, 100)).await;
    let mut host = setup_group_host();
    host.allow_concurrent_streams = true;
    host.stream_extra_chunks = 10;
    host.numeric_answer = false;
    host.account_answer_overrides.clear();
    host.custom_groups.push(json!({
        "id": "grp-huge",
        "name": "大号池分组",
        "color": "#4477FFFF",
        "enabled": true
    }));
    // Add 35 enabled accounts to grp-huge so 1h Dubias exceeds single concurrency capacity (~31).
    let huge_ids: Vec<String> = (1..=35).map(|i| format!("acct-huge-{i}")).collect();
    for id in &huge_ids {
        host.custom_accounts.as_mut().unwrap().push(json!({
            "account_id": id,
            "provider_id": "openai",
            "credential_revision": 1,
            "name": id,
            "email": format!("{id}@example.com"),
            "upstream_user_id": format!("user-{id}"),
            "upstream_account_id": format!("up-{id}"),
            "plan_type": "plus",
            "authentication_kind": "oauth",
            "enabled": true,
            "credential_state": "ready",
            "has_refresh_token": true,
            "access_token_expires_at_ms": null,
            "next_refresh_at_ms": null
        }));
        host.account_groups_map
            .insert(id.clone(), vec!["grp-huge".into()]);
    }

    let mut bg = Background::new(peer, 3_600_000).await;

    // 1) Create a 1h Dubias policy on grp-huge at default max_concurrency = 1 -> warns!
    let huge_pol = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "大号池容量告警测试",
                "enabled": true,
                "target_type": "group",
                "target_id": "grp-huge",
                "method": "dubias",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 1,
                    "interval_max_hours": 2,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let ov_warn = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov_warn["settings"]["max_concurrency"], 1);
    assert_eq!(ov_warn["capacity_summary"]["insufficient_concurrency"], true);
    assert_eq!(ov_warn["capacity_summary"]["recommended_concurrency"], 2);
    assert!(ov_warn["capacity_summary"]["warning"].as_str().is_some());
    assert_eq!(ov_warn["policies"][0]["capacity"]["insufficient_concurrency"], true);
    assert!(ov_warn["policies"][0]["capacity"]["warning"].as_str().is_some());

    // 2) Increase concurrency to 3 -> warning clears!
    let updated_settings = bg
        .api(
            "api/schedules/settings",
            Some(json!({"max_concurrency": 3})),
            &mut host,
        )
        .await
        .unwrap();
    assert_eq!(updated_settings["max_concurrency"], 3);
    let ov_ok = bg
        .api("api/schedules/overview", None, &mut host)
        .await
        .unwrap();
    assert_eq!(ov_ok["capacity_summary"]["insufficient_concurrency"], false);
    assert!(ov_ok["capacity_summary"]["warning"].is_null());

    // Pause huge_pol so it doesn't interfere with the 3-account concurrent execution check below.
    bg.api(
        "api/schedules/toggle",
        Some(json!({"id": huge_pol, "enabled": false})),
        &mut host,
    )
    .await
    .unwrap();

    // 3) Create a 3-account Meow policy (36 probes each) with all 3 accounts due NOW.
    host.custom_accounts.as_mut().unwrap().push(json!({
        "account_id":"acct-third","provider_id":"openai","credential_revision":1,"name":"月抛号3","email":"third@example.com","upstream_user_id":"user-third","upstream_account_id":"up-third","plan_type":"plus","authentication_kind":"oauth","enabled":true,"credential_state":"ready","has_refresh_token":true,"access_token_expires_at_ms":null,"next_refresh_at_ms":null
    }));
    host.account_groups_map
        .insert("acct-third".into(), vec!["grp-monthly".into()]);
    let conc_pol = bg
        .api(
            "api/schedules/create",
            Some(json!({
                "name": "并发错峰执行测试",
                "enabled": true,
                "target_type": "group",
                "target_id": "grp-monthly",
                "method": "meow",
                "tier": "low",
                "key_id": "key-b",
                "request_model": "gpt-6-astra",
                "claimed_model": "gpt-6-astra",
                "expected_model": "gpt-6-astra",
                "schedule": {
                    "mode": "interval",
                    "interval_min_hours": 4,
                    "interval_max_hours": 4,
                    "timezone_offset_minutes": 480,
                    "jitter_minutes": 15
                }
            })),
            &mut host,
        )
        .await
        .unwrap()["policy"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // Make all 3 accounts due immediately right in persisted state to test runtime launch gating.
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    if let Some((pol_val, _)) = host
        .extra_state
        .get_mut("schedules")
        .and_then(|m| m.get_mut(&format!("policy-{conc_pol}")))
    {
        for (_, st) in pol_val["account_states"].as_object_mut().unwrap() {
            st["next_run_at_ms"] = json!(now);
        }
    }
    host.first_execution_at_ms.clear();
    host.peak_concurrent_streams = 0;

    // Trigger immediate scheduler wake-up without waiting for the 5s idle timer.
    bg.api(
        "api/schedules/settings",
        Some(json!({"max_concurrency": 2})),
        &mut host,
    )
    .await
    .unwrap();
    bg.api(
        "api/schedules/settings",
        Some(json!({"max_concurrency": 3})),
        &mut host,
    )
    .await
    .unwrap();

    // Wait until at least 2 active checks run concurrently and all 3 finish cleanly.
    let saw_concurrent_active_checks = std::cell::Cell::new(false);
    bg.until(&mut host, |h| {
        let active_count = h
            .extra_state
            .get("schedules")
            .map(|m| m.keys().filter(|k| k.starts_with("active-check")).count())
            .unwrap_or(0);
        if active_count >= 2 {
            saw_concurrent_active_checks.set(true);
        }
        h.first_execution_at_ms.len() >= 3
            && h.extra_state
                .get("schedules")
                .is_some_and(|m| !m.keys().any(|k| k.starts_with("active-check")))
    })
    .await;

    assert!(
        saw_concurrent_active_checks.get(),
        "expected >= 2 active checks concurrently under max_concurrency=3"
    );
    assert!(
        host.peak_concurrent_streams >= 2,
        "expected >= 2 concurrent host model streams, peak was {}",
        host.peak_concurrent_streams
    );

    // Every account's first execution timestamp must be strictly staggered by >= 50ms (60-100ms configured).
    let mut launch_times: Vec<u64> = host.first_execution_at_ms.values().copied().collect();
    assert_eq!(launch_times.len(), 3);
    launch_times.sort_unstable();
    for pair in launch_times.windows(2) {
        assert!(
            pair[1].saturating_sub(pair[0]) >= 50,
            "concurrent accounts started too close together: {}ms apart",
            pair[1].saturating_sub(pair[0])
        );
    }

    let logs = bg
        .api("api/schedules/logs", Some(json!({"policy_id": conc_pol})), &mut host)
        .await
        .unwrap();
    assert_eq!(logs["logs"]["total"], 3);

    bg.cancel(&mut host).await;
}
