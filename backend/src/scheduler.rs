use crate::{
    Service,
    host::{self, AccountGroupOption},
    management::{account_name_for_display, excerpt},
    now_ms,
    schedule::{
        AccountScheduleState, ActionTaken, ActiveScheduledCheck, CheckDecision, CheckLogRecord,
        MAX_CONSECUTIVE_TRANSPORT_ERRORS, MonitorSettings, SchedulePolicy, TargetType,
        compact_attempts_for_log, compute_next_run_at_ms, evaluate_scheduled_result,
        next_random_u64, unique_id,
    },
    schedule_store,
};
use gateway_plugin_sdk::{
    PluginFault,
    call::{data::AccountFacts, host::AuthRuntimeAccount},
    client::HostClient,
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const SYNC_INTERVAL_MS: u64 = 60_000;

pub enum StepOutcome {
    RanWork,
    Idle { next_due_ms: Option<u64> },
}

pub struct HostInventory {
    pub accounts: Vec<AuthRuntimeAccount>,
    pub facts_by_id: BTreeMap<String, AccountFacts>,
    pub facts_available: bool,
    pub groups: Vec<AccountGroupOption>,
    pub groups_available: bool,
}

pub struct SyncSnapshot {
    pub settings: MonitorSettings,
    pub policies: Vec<SchedulePolicy>,
    pub schedules_bytes: u64,
    pub schedules_records: u64,
}

pub async fn fetch_host_inventory(host: &HostClient) -> Result<HostInventory, PluginFault> {
    let accounts = host::all_openai_accounts(host).await?;
    let (facts_list, facts_available) = match host::account_facts(host).await {
        Ok(list) => (list, true),
        Err(_) => (Vec::new(), false),
    };
    let mut facts_by_id = BTreeMap::new();
    let mut discovered_group_ids = BTreeSet::new();
    for fact in facts_list {
        for gid in &fact.group_ids {
            discovered_group_ids.insert(gid.clone());
        }
        facts_by_id.insert(fact.account_id.clone(), fact);
    }

    let (mut groups, groups_available) = match host::account_groups(host).await {
        Ok(list) => (list, true),
        Err(_) => (
            discovered_group_ids
                .iter()
                .map(|id| AccountGroupOption {
                    id: id.clone(),
                    name: id.clone(),
                    color: String::new(),
                    enabled: true,
                })
                .collect(),
            false,
        ),
    };
    let existing_group_ids: BTreeSet<String> = groups.iter().map(|g| g.id.clone()).collect();
    for gid in discovered_group_ids {
        if !existing_group_ids.contains(&gid) {
            groups.push(AccountGroupOption {
                id: gid.clone(),
                name: gid,
                color: String::new(),
                enabled: true,
            });
        }
    }

    Ok(HostInventory {
        accounts,
        facts_by_id,
        facts_available,
        groups,
        groups_available,
    })
}

pub fn group_member_ids(inventory: &HostInventory, group_id: &str) -> Vec<String> {
    let mut members = Vec::new();
    for account in &inventory.accounts {
        if let Some(fact) = inventory.facts_by_id.get(&account.account_id)
            && fact.group_ids.iter().any(|g| g == group_id)
        {
            members.push(account.account_id.clone());
        }
    }
    members
}

/// Syncs dynamic group memberships, purges deleted accounts and their logs, and prunes expired logs
/// in a single pass over stored policies, returning the fresh snapshot + schedules byte accounting.
pub async fn sync_with_host(
    host: &HostClient,
    inventory: &HostInventory,
) -> Result<SyncSnapshot, PluginFault> {
    let now = now_ms();
    let (settings, settings_ver, settings_bytes, policies_with_bytes) =
        schedule_store::list_policies_with_bytes(host).await?;
    if settings_ver.is_none() {
        return Ok(SyncSnapshot {
            settings,
            policies: Vec::new(),
            schedules_bytes: 0,
            schedules_records: 0,
        });
    }

    let existing_ids: BTreeSet<String> = inventory
        .accounts
        .iter()
        .map(|a| a.account_id.clone())
        .collect();
    let cutoff = schedule_store::expired_log_cutoff(settings.retention_days, now);
    let missing_account_policy_ids: BTreeSet<String> = policies_with_bytes
        .iter()
        .filter(|(policy, _, _)| {
            policy.target_type == TargetType::Account && !existing_ids.contains(&policy.target_id)
        })
        .map(|(policy, _, _)| policy.id.clone())
        .collect();
    let _ = schedule_store::remove_logs_matching(host, |entry| {
        (cutoff > 0 && entry.finished_at < cutoff)
            || !existing_ids.contains(&entry.account_id)
            || missing_account_policy_ids.contains(&entry.policy_id)
    })
    .await?;

    if let Some((active, _, _)) = schedule_store::load_active_check(host).await?
        && (!existing_ids.contains(&active.account_id)
            || missing_account_policy_ids.contains(&active.policy_id))
    {
        let _ = schedule_store::clear_active_check(host).await?;
    }

    let accounts_by_id: BTreeMap<&str, &AuthRuntimeAccount> = inventory
        .accounts
        .iter()
        .map(|a| (a.account_id.as_str(), a))
        .collect();
    let groups_by_id: BTreeMap<&str, &AccountGroupOption> = inventory
        .groups
        .iter()
        .map(|g| (g.id.as_str(), g))
        .collect();

    let mut rng = next_random_u64;
    let mut synced_policies = Vec::with_capacity(policies_with_bytes.len());
    let mut schedules_bytes: u64 = settings_bytes as u64;
    let mut schedules_records: u64 = 1;

    for (mut policy, version, raw_bytes) in policies_with_bytes {
        let mut changed = false;

        // First purge any deleted accounts from policy account_states.
        let before_purge = policy.account_states.len();
        policy
            .account_states
            .retain(|account_id, _| existing_ids.contains(account_id));
        if policy.account_states.len() != before_purge {
            changed = true;
        }

        match policy.target_type {
            TargetType::Group => {
                if let Some(group) = groups_by_id.get(policy.target_id.as_str()) {
                    if policy.target_name != group.name {
                        policy.target_name = group.name.clone();
                        changed = true;
                    }
                    if policy.target_missing {
                        policy.target_missing = false;
                        changed = true;
                    }
                } else if (inventory.groups_available || !inventory.groups.is_empty())
                    && !policy.target_missing
                {
                    policy.target_missing = true;
                    changed = true;
                }

                // Only prune non-members if we actually obtained account_facts from the host.
                if inventory.facts_available {
                    let members: BTreeSet<String> =
                        group_member_ids(inventory, &policy.target_id)
                            .into_iter()
                            .collect();
                    let before = policy.account_states.len();
                    policy
                        .account_states
                        .retain(|aid, _| members.contains(aid));
                    if policy.account_states.len() != before {
                        changed = true;
                    }
                    for aid in members {
                        let Some(acct) = accounts_by_id.get(aid.as_str()) else {
                            continue;
                        };
                        let display = account_name_for_display(acct.email.as_deref(), &acct.name);
                        if let Some(state) = policy.account_states.get_mut(&aid) {
                            if state.account_name != display {
                                state.account_name = display;
                                changed = true;
                            }
                            if acct.enabled && state.auto_disabled {
                                // Admin manually re-enabled the account in host.
                                state.auto_disabled = false;
                                state.auto_disabled_at_ms = None;
                                if state.last_action_taken == Some(ActionTaken::Disabled) {
                                    state.last_action_taken = Some(ActionTaken::None);
                                }
                                if state.next_run_at_ms <= now {
                                    state.next_run_at_ms = compute_next_run_at_ms(
                                        &policy.schedule,
                                        now,
                                        true,
                                        &mut rng,
                                    );
                                }
                                changed = true;
                            }
                        } else {
                            let next_run =
                                compute_next_run_at_ms(&policy.schedule, now, true, &mut rng);
                            policy.account_states.insert(
                                aid.clone(),
                                AccountScheduleState {
                                    account_id: aid,
                                    account_name: display,
                                    next_run_at_ms: next_run,
                                    last_run_at_ms: None,
                                    last_decision: None,
                                    last_action_taken: None,
                                    last_log_id: None,
                                    last_verdict: None,
                                    last_top_model: None,
                                    last_top_probability: None,
                                    last_reason: None,
                                    auto_disabled: false,
                                    auto_disabled_at_ms: None,
                                },
                            );
                            changed = true;
                        }
                    }
                }
            }
            TargetType::Account => {
                if let Some(acct) = accounts_by_id.get(policy.target_id.as_str()) {
                    let display = account_name_for_display(acct.email.as_deref(), &acct.name);
                    if policy.target_name != display {
                        policy.target_name = display.clone();
                        changed = true;
                    }
                    if policy.target_missing {
                        policy.target_missing = false;
                        changed = true;
                    }
                    if let Some(state) = policy.account_states.get_mut(&policy.target_id) {
                        if state.account_name != display {
                            state.account_name = display;
                            changed = true;
                        }
                        if acct.enabled && state.auto_disabled {
                            state.auto_disabled = false;
                            state.auto_disabled_at_ms = None;
                            if state.last_action_taken == Some(ActionTaken::Disabled) {
                                state.last_action_taken = Some(ActionTaken::None);
                            }
                            if state.next_run_at_ms <= now {
                                state.next_run_at_ms = compute_next_run_at_ms(
                                    &policy.schedule,
                                    now,
                                    true,
                                    &mut rng,
                                );
                            }
                            changed = true;
                        }
                    } else {
                        let next_run =
                            compute_next_run_at_ms(&policy.schedule, now, true, &mut rng);
                        policy.account_states.insert(
                            policy.target_id.clone(),
                            AccountScheduleState {
                                account_id: policy.target_id.clone(),
                                account_name: display,
                                next_run_at_ms: next_run,
                                last_run_at_ms: None,
                                last_decision: None,
                                last_action_taken: None,
                                last_log_id: None,
                                last_verdict: None,
                                last_top_model: None,
                                last_top_probability: None,
                                last_reason: None,
                                auto_disabled: false,
                                auto_disabled_at_ms: None,
                            },
                        );
                        changed = true;
                    }
                } else if !policy.target_missing || policy.enabled {
                    policy.target_missing = true;
                    policy.enabled = false;
                    changed = true;
                }
            }
        }
        let policy_bytes = if changed {
            policy.updated_at = now;
            let _ = schedule_store::save_policy(host, &policy, Some(version)).await?;
            serde_json::to_vec(&policy)
                .map(|v| v.len())
                .unwrap_or(raw_bytes)
        } else {
            raw_bytes
        };
        schedules_bytes = schedules_bytes.saturating_add(policy_bytes as u64);
        schedules_records = schedules_records.saturating_add(1);
        synced_policies.push(policy);
    }

    Ok(SyncSnapshot {
        settings,
        policies: synced_policies,
        schedules_bytes,
        schedules_records,
    })
}

/// Recovers any interrupted in-flight scheduled check after plugin/server restart.
pub async fn recover_on_start(host: &HostClient) -> Result<(), PluginFault> {
    let Some((mut check, _, _)) = schedule_store::load_active_check(host).await? else {
        return Ok(());
    };
    if check.inflight.is_some() {
        let _ = check.finish_attempt(json!({
            "status": "error",
            "error": "interrupted_unknown_result",
            "answer": "",
            "request_id": null
        }));
    }
    let finished = now_ms();
    let retention = schedule_store::load_settings(host)
        .await?
        .map(|(s, _, _)| s.retention_days)
        .unwrap_or(crate::schedule::DEFAULT_RETENTION_DAYS);
    let log_id = unique_id("log");
    let valid = check
        .attempts
        .iter()
        .filter(|a| a["status"] == "ok")
        .count() as u64;
    let failed = check
        .attempts
        .iter()
        .filter(|a| a["status"] == "error")
        .count() as u64;
    let record = CheckLogRecord {
        kind: "log".into(),
        id: log_id.clone(),
        policy_id: check.policy_id.clone(),
        policy_name: check.policy_name.clone(),
        target_type: check.target_type,
        group_id: check.group_id.clone(),
        group_name: check.group_name.clone(),
        account_id: check.account_id.clone(),
        account_name: check.account_name.clone(),
        key_id: check.key_id.clone(),
        key_name: check.key_name.clone(),
        method: check.method,
        request_model: check.request_model.clone(),
        claimed_model: check.claimed_model.clone(),
        expected_model: check.expected_model.clone(),
        tier: check.tier.clone(),
        baseline_version: check.plan["version"].as_str().map(str::to_owned),
        baseline_hash: check.plan["hash"].as_str().map(str::to_owned),
        started_at: check.started_at,
        finished_at: finished,
        decision: CheckDecision::Error,
        decision_reason: "服务或插件重启导致本次定时检测中断，已安排下一次随机检测".into(),
        action_taken: ActionTaken::None,
        disable_error: None,
        top_model: None,
        top_model_name: None,
        top_probability: None,
        verdict: "检测中断".into(),
        valid_samples: valid,
        planned_samples: check.jobs().len() as u64,
        attempts_count: check.attempts.len() as u64,
        failed_attempts: failed,
        report: Value::Null,
        attempts: compact_attempts_for_log(&check.attempts),
    };
    let _ = schedule_store::append_log(host, &record, retention).await;
    if let Some((mut policy, version, _)) =
        schedule_store::load_policy(host, &check.policy_id).await?
        && let Some(state) = policy.account_states.get_mut(&check.account_id)
    {
        let mut rng = next_random_u64;
        state.last_run_at_ms = Some(finished);
        state.last_decision = Some(CheckDecision::Error);
        state.last_action_taken = Some(ActionTaken::None);
        state.auto_disabled = false;
        state.auto_disabled_at_ms = None;
        state.last_log_id = Some(log_id);
        state.last_verdict = Some("检测中断".into());
        state.last_reason = Some(record.decision_reason);
        state.next_run_at_ms = compute_next_run_at_ms(&policy.schedule, finished, false, &mut rng);
        policy.updated_at = finished;
        let _ = schedule_store::save_policy(host, &policy, Some(version)).await;
    }
    let _ = schedule_store::clear_active_check(host).await?;
    Ok(())
}

/// Runs one step of scheduled monitoring if any policy is configured and due.
/// Caller must NOT hold `service.execution` or `service.state`.
pub async fn step_if_due(
    service: &Service,
    host: &HostClient,
) -> Result<StepOutcome, PluginFault> {
    // Fast path: if no schedules have ever been configured, do zero extra host RPC calls.
    let settings = {
        let _lock = service.state.lock().await;
        schedule_store::load_settings(host).await?
    };
    let Some((settings, _, _)) = settings else {
        return Ok(StepOutcome::Idle { next_due_ms: None });
    };

    // Periodic sync (prunes expired logs, purges deleted accounts, syncs dynamic groups).
    let should_sync = {
        let state = service.state.lock().await;
        state.schedule_sync_dirty || now_ms().saturating_sub(state.last_schedule_sync_ms) >= SYNC_INTERVAL_MS
    };
    if should_sync
        && let Ok(inventory) = fetch_host_inventory(host).await
    {
        let mut state = service.state.lock().await;
        if state.schedule_sync_dirty
            || now_ms().saturating_sub(state.last_schedule_sync_ms) >= SYNC_INTERVAL_MS
        {
            let _ = sync_with_host(host, &inventory).await;
            state.last_schedule_sync_ms = now_ms();
            state.schedule_sync_dirty = false;
        }
    }

    // 1. If there is an active scheduled check, advance it by one attempt.
    let has_active = {
        let _lock = service.state.lock().await;
        schedule_store::load_active_check(host).await?.is_some()
    };
    if has_active {
        let Ok(_execution) = service.execution.try_acquire() else {
            return Ok(StepOutcome::Idle {
                next_due_ms: Some(now_ms() + 250),
            });
        };
        advance_active_check(service, host, settings.retention_days).await?;
        return Ok(StepOutcome::RanWork);
    }

    // 2. Otherwise, check if any policy has a due account.
    if settings.policy_ids.is_empty() {
        return Ok(StepOutcome::Idle { next_due_ms: None });
    }

    let now = now_ms();
    let (due_candidates, earliest_future) = {
        let _lock = service.state.lock().await;
        let (_, _, policies) = schedule_store::list_policies(host).await?;
        let mut due: Vec<(u64, String, String)> = Vec::new();
        let mut future: Option<u64> = None;
        for (policy, _) in policies {
            if !policy.enabled || policy.target_missing {
                continue;
            }
            for (aid, state) in &policy.account_states {
                if state.next_run_at_ms <= now {
                    due.push((state.next_run_at_ms, policy.id.clone(), aid.clone()));
                } else {
                    future = Some(match future {
                        Some(cur) => cur.min(state.next_run_at_ms),
                        None => state.next_run_at_ms,
                    });
                }
            }
        }
        due.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2)));
        (due, future)
    };

    if due_candidates.is_empty() {
        return Ok(StepOutcome::Idle {
            next_due_ms: earliest_future,
        });
    }

    // Acquire execution permit before starting a new scheduled check.
    let Ok(_execution) = service.execution.try_acquire() else {
        return Ok(StepOutcome::Idle {
            next_due_ms: Some(now_ms() + 250),
        });
    };

    let Ok(inventory) = fetch_host_inventory(host).await else {
        return Ok(StepOutcome::Idle {
            next_due_ms: Some(now_ms() + 30_000),
        });
    };
    let Ok(keys) = host::keys(host).await else {
        return Ok(StepOutcome::Idle {
            next_due_ms: Some(now_ms() + 30_000),
        });
    };
    let accounts_by_id: BTreeMap<&str, &AuthRuntimeAccount> = inventory
        .accounts
        .iter()
        .map(|a| (a.account_id.as_str(), a))
        .collect();
    let keys_by_id: BTreeMap<&str, &gateway_plugin_sdk::call::host::ClientKey> =
        keys.iter().map(|k| (k.id.as_str(), k)).collect();

    for (_, policy_id, account_id) in due_candidates {
        let _lock = service.state.lock().await;
        let Some((mut policy, policy_version, _)) =
            schedule_store::load_policy(host, &policy_id).await?
        else {
            continue;
        };
        if !policy.enabled || policy.target_missing {
            continue;
        }
        let Some(acct) = accounts_by_id.get(account_id.as_str()) else {
            continue;
        };

        // Always skip disabled accounts on scheduled checks without touching them!
        if !acct.enabled {
            if let Some(state) = policy.account_states.get_mut(&account_id) {
                let mut rng = next_random_u64;
                state.next_run_at_ms =
                    compute_next_run_at_ms(&policy.schedule, now_ms(), false, &mut rng);
                policy.updated_at = now_ms();
                let _ = schedule_store::save_policy(host, &policy, Some(policy_version)).await;
            }
            continue;
        }

        // Verify dynamic group membership right before starting.
        if policy.target_type == TargetType::Group
            && inventory.facts_available
            && !inventory
                .facts_by_id
                .get(&account_id)
                .is_some_and(|f| f.group_ids.iter().any(|g| g == &policy.target_id))
        {
            policy.account_states.remove(&account_id);
            policy.updated_at = now_ms();
            let _ = schedule_store::save_policy(host, &policy, Some(policy_version)).await;
            continue;
        }

        let display_name = account_name_for_display(acct.email.as_deref(), &acct.name);
        let key_ok = keys_by_id.get(policy.key_id.as_str()).copied();
        let model_ok = match key_ok {
            Some(key) => host::models(host, &key.id)
                .await
                .map(|list| list.models.contains(&policy.request_model))
                .unwrap_or(false),
            None => false,
        };

        if key_ok.is_none() || !model_ok {
            let finished = now_ms();
            let reason = if key_ok.is_none() {
                "策略绑定的计量 Key 已停用或不存在，跳过本次检测"
            } else {
                "策略绑定的计量 Key 当前不包含所选请求模型，跳过本次检测"
            };
            record_precheck_error(
                host,
                &mut policy,
                policy_version,
                &account_id,
                &display_name,
                reason,
                finished,
                settings.retention_days,
            )
            .await?;
            continue;
        }

        let plan = match service
            .engine
            .query(json!({
                "op": "prepare",
                "method": policy.method,
                "tier": policy.tier,
                "claimed_model": policy.claimed_model,
                "request_model": policy.request_model,
            }))
            .await
        {
            Ok(plan) => plan,
            Err(error) => {
                record_precheck_error(
                    host,
                    &mut policy,
                    policy_version,
                    &account_id,
                    &display_name,
                    &format!("检测计划准备失败：{}", excerpt(&error.message)),
                    now_ms(),
                    settings.retention_days,
                )
                .await?;
                continue;
            }
        };

        let key = key_ok.unwrap();
        let started = now_ms();
        let check = ActiveScheduledCheck {
            kind: "active_check".into(),
            policy_id: policy.id.clone(),
            policy_name: policy.name.clone(),
            target_type: policy.target_type,
            group_id: (policy.target_type == TargetType::Group).then(|| policy.target_id.clone()),
            group_name: (policy.target_type == TargetType::Group)
                .then(|| policy.target_name.clone()),
            account_id: acct.account_id.clone(),
            account_name: display_name,
            credential_revision: acct.credential_revision,
            account_identity: Some(host::account_identity(acct)),
            key_id: key.id.clone(),
            key_name: key.name.clone(),
            method: policy.method,
            request_model: policy.request_model.clone(),
            claimed_model: policy.claimed_model.clone(),
            expected_model: policy.expected_model.clone(),
            tier: policy.tier.clone(),
            plan,
            attempts: Vec::new(),
            inflight: None,
            consecutive_transport_errors: 0,
            started_at: started,
            updated_at: started,
            manual_trigger: false,
        };
        schedule_store::save_active_check(host, &check, None).await?;
        return Ok(StepOutcome::RanWork);
    }

    Ok(StepOutcome::Idle {
        next_due_ms: earliest_future,
    })
}

#[allow(clippy::too_many_arguments)]
async fn record_precheck_error(
    host: &HostClient,
    policy: &mut SchedulePolicy,
    policy_version: u64,
    account_id: &str,
    account_name: &str,
    reason: &str,
    finished: u64,
    retention_days: u32,
) -> Result<(), PluginFault> {
    let log_id = unique_id("log");
    let record = CheckLogRecord {
        kind: "log".into(),
        id: log_id.clone(),
        policy_id: policy.id.clone(),
        policy_name: policy.name.clone(),
        target_type: policy.target_type,
        group_id: (policy.target_type == TargetType::Group).then(|| policy.target_id.clone()),
        group_name: (policy.target_type == TargetType::Group).then(|| policy.target_name.clone()),
        account_id: account_id.to_owned(),
        account_name: account_name.to_owned(),
        key_id: policy.key_id.clone(),
        key_name: policy.key_name.clone(),
        method: policy.method,
        request_model: policy.request_model.clone(),
        claimed_model: policy.claimed_model.clone(),
        expected_model: policy.expected_model.clone(),
        tier: policy.tier.clone(),
        baseline_version: None,
        baseline_hash: None,
        started_at: finished,
        finished_at: finished,
        decision: CheckDecision::Error,
        decision_reason: reason.to_owned(),
        action_taken: ActionTaken::None,
        disable_error: None,
        top_model: None,
        top_model_name: None,
        top_probability: None,
        verdict: "执行异常".into(),
        valid_samples: 0,
        planned_samples: 0,
        attempts_count: 0,
        failed_attempts: 0,
        report: Value::Null,
        attempts: Vec::new(),
    };
    let _ = schedule_store::append_log(host, &record, retention_days).await;
    if let Some(state) = policy.account_states.get_mut(account_id) {
        let mut rng = next_random_u64;
        state.last_run_at_ms = Some(finished);
        state.last_decision = Some(CheckDecision::Error);
        state.last_action_taken = Some(ActionTaken::None);
        state.auto_disabled = false;
        state.auto_disabled_at_ms = None;
        state.last_log_id = Some(log_id);
        state.last_verdict = Some("执行异常".into());
        state.last_reason = Some(reason.to_owned());
        state.next_run_at_ms = compute_next_run_at_ms(&policy.schedule, finished, false, &mut rng);
    }
    policy.updated_at = finished;
    let _ = schedule_store::save_policy(host, policy, Some(policy_version)).await;
    Ok(())
}

async fn advance_active_check(
    service: &Service,
    host: &HostClient,
    retention_days: u32,
) -> Result<(), PluginFault> {
    let prepared = {
        let _lock = service.state.lock().await;
        let Some((mut check, version, _)) = schedule_store::load_active_check(host).await? else {
            return Ok(());
        };
        let Some((policy, _, _)) = schedule_store::load_policy(host, &check.policy_id).await?
        else {
            let _ = schedule_store::clear_active_check(host).await?;
            return Ok(());
        };
        if !policy.enabled && !check.manual_trigger {
            let _ = schedule_store::clear_active_check(host).await?;
            return Ok(());
        }
        let Some(job) = check.next_job() else {
            drop(_lock);
            return finalize_active_check(service, host, check, retention_days).await;
        };

        if let Err(error) = host::validate_runtime_account(
            host,
            &check.account_id,
            &mut check.credential_revision,
            &mut check.account_identity,
            !check.attempts.is_empty(),
        )
        .await
        {
            // Account was disabled, deleted, or swapped mid-check: abort without banning.
            let _ = finalize_aborted_check(
                host,
                &check,
                &format!("账号状态变更，中止本次定时检测：{}", excerpt(&error.message)),
                retention_days,
            )
            .await;
            let _ = schedule_store::clear_active_check(host).await?;
            return Ok(());
        }

        let body = match service
            .engine
            .query(json!({"op": "payload", "plan": check.plan, "job_id": job}))
            .await
        {
            Ok(body) => body,
            Err(error) => {
                let _ = finalize_aborted_check(
                    host,
                    &check,
                    &format!("题目构造失败：{}", excerpt(&error.message)),
                    retention_days,
                )
                .await;
                let _ = schedule_store::clear_active_check(host).await?;
                return Ok(());
            }
        };

        check.reserve(&job)?;
        check.updated_at = now_ms();
        let next_ver = schedule_store::save_active_check(host, &check, Some(version)).await?;
        (check, next_ver, job, body)
    };

    let (snapshot, _version, job, body) = prepared;

    // Network call executes with `service.state` released.
    let (sample, is_transport_error) = match host::execute_model_stream(
        host,
        &snapshot.key_id,
        &snapshot.account_id,
        &snapshot.request_model,
        body,
    )
    .await
    {
        Ok((request_id, sse)) => match service
            .engine
            .query(json!({"op": "evaluate", "plan": snapshot.plan, "job_id": job, "sse": sse}))
            .await
        {
            Ok(mut sample) => {
                sample["request_id"] = json!(request_id);
                (sample, false)
            }
            Err(error) => (
                json!({"status": "error", "error": excerpt(&error.message), "request_id": request_id}),
                false,
            ),
        },
        Err(error) => (
            json!({
                "status": "error",
                "error": excerpt(&error.fault.message),
                "request_id": error.request_id,
                "error_code": error.fault.code,
                "http_status": error.fault.http_status,
                "send_state": error.fault.send_state,
            }),
            true,
        ),
    };

    let (latest, version, done) = {
        let _lock = service.state.lock().await;
        let Some((mut latest, version, _)) = schedule_store::load_active_check(host).await? else {
            return Ok(());
        };
        if latest.policy_id != snapshot.policy_id || latest.account_id != snapshot.account_id {
            return Ok(());
        }
        let succeeded = sample["status"] == "ok";
        latest.finish_attempt(sample)?;
        if is_transport_error {
            latest.consecutive_transport_errors += 1;
        } else if succeeded {
            latest.consecutive_transport_errors = 0;
        }
        latest.updated_at = now_ms();
        let done = latest.next_job().is_none()
            || latest.consecutive_transport_errors >= MAX_CONSECUTIVE_TRANSPORT_ERRORS;
        if !done {
            let next_ver = schedule_store::save_active_check(host, &latest, Some(version)).await?;
            (latest, next_ver, false)
        } else {
            (latest, version, true)
        }
    };

    if done {
        let _ = version;
        finalize_active_check(service, host, latest, retention_days).await?;
    }
    Ok(())
}

async fn finalize_aborted_check(
    host: &HostClient,
    check: &ActiveScheduledCheck,
    reason: &str,
    retention_days: u32,
) -> Result<(), PluginFault> {
    let finished = now_ms();
    let log_id = unique_id("log");
    let valid = check
        .attempts
        .iter()
        .filter(|a| a["status"] == "ok")
        .count() as u64;
    let failed = check
        .attempts
        .iter()
        .filter(|a| a["status"] == "error")
        .count() as u64;
    let record = CheckLogRecord {
        kind: "log".into(),
        id: log_id.clone(),
        policy_id: check.policy_id.clone(),
        policy_name: check.policy_name.clone(),
        target_type: check.target_type,
        group_id: check.group_id.clone(),
        group_name: check.group_name.clone(),
        account_id: check.account_id.clone(),
        account_name: check.account_name.clone(),
        key_id: check.key_id.clone(),
        key_name: check.key_name.clone(),
        method: check.method,
        request_model: check.request_model.clone(),
        claimed_model: check.claimed_model.clone(),
        expected_model: check.expected_model.clone(),
        tier: check.tier.clone(),
        baseline_version: check.plan["version"].as_str().map(str::to_owned),
        baseline_hash: check.plan["hash"].as_str().map(str::to_owned),
        started_at: check.started_at,
        finished_at: finished,
        decision: CheckDecision::Error,
        decision_reason: reason.to_owned(),
        action_taken: ActionTaken::None,
        disable_error: None,
        top_model: None,
        top_model_name: None,
        top_probability: None,
        verdict: "执行中止".into(),
        valid_samples: valid,
        planned_samples: check.jobs().len() as u64,
        attempts_count: check.attempts.len() as u64,
        failed_attempts: failed,
        report: Value::Null,
        attempts: compact_attempts_for_log(&check.attempts),
    };
    let _ = schedule_store::append_log(host, &record, retention_days).await;
    if let Some((mut policy, version, _)) =
        schedule_store::load_policy(host, &check.policy_id).await?
        && let Some(state) = policy.account_states.get_mut(&check.account_id)
    {
        let mut rng = next_random_u64;
        state.last_run_at_ms = Some(finished);
        state.last_decision = Some(CheckDecision::Error);
        state.last_action_taken = Some(ActionTaken::None);
        state.auto_disabled = false;
        state.auto_disabled_at_ms = None;
        state.last_log_id = Some(log_id);
        state.last_verdict = Some("执行中止".into());
        state.last_reason = Some(reason.to_owned());
        state.next_run_at_ms = compute_next_run_at_ms(&policy.schedule, finished, false, &mut rng);
        policy.updated_at = finished;
        let _ = schedule_store::save_policy(host, &policy, Some(version)).await;
    }
    Ok(())
}

async fn finalize_active_check(
    service: &Service,
    host: &HostClient,
    check: ActiveScheduledCheck,
    retention_days: u32,
) -> Result<(), PluginFault> {
    let aborted_by_transport = check.consecutive_transport_errors
        >= MAX_CONSECUTIVE_TRANSPORT_ERRORS
        && check.next_job().is_some();

    let (report, eval) = if aborted_by_transport {
        (
            Value::Null,
            crate::schedule::CheckEvaluation {
                decision: CheckDecision::Error,
                reason: format!(
                    "连续 {} 次网络、代理或上游传输异常，中止本次定时检测，本次不禁用账号",
                    check.consecutive_transport_errors
                ),
                top_model: None,
                top_model_name: None,
                top_probability: None,
                verdict_text: "传输异常".into(),
            },
        )
    } else {
        let scored = service
            .engine
            .query(json!({"op": "score", "plan": check.plan, "results": check.attempts}))
            .await;
        match scored {
            Ok(report) => {
                let eval = evaluate_scheduled_result(check.method, &check.expected_model, &report);
                (report, eval)
            }
            Err(error) => (
                Value::Null,
                crate::schedule::CheckEvaluation {
                    decision: CheckDecision::Error,
                    reason: format!("评分失败：{}，本次不禁用账号", excerpt(&error.message)),
                    top_model: None,
                    top_model_name: None,
                    top_probability: None,
                    verdict_text: "评分异常".into(),
                },
            ),
        }
    };

    // Confirm policy still exists (and was not paused/deleted while scoring) before applying
    // any host-level auto-disable side effect.
    let policy_still_active = {
        let _lock = service.state.lock().await;
        schedule_store::load_policy(host, &check.policy_id)
            .await?
            .is_some_and(|(p, _, _)| p.enabled || check.manual_trigger)
    };
    if !policy_still_active {
        let _lock = service.state.lock().await;
        let _ = schedule_store::clear_active_check(host).await?;
        return Ok(());
    }

    let (action_taken, disable_error) = if eval.decision == CheckDecision::Degraded {
        match host::set_account_enabled(host, &check.account_id, false).await {
            Ok(()) => (ActionTaken::Disabled, None),
            Err(error) => (ActionTaken::DisableFailed, Some(excerpt(&error.message))),
        }
    } else {
        (ActionTaken::None, None)
    };

    let finished = now_ms();
    let log_id = unique_id("log");
    let valid = check
        .attempts
        .iter()
        .filter(|a| a["status"] == "ok")
        .count() as u64;
    let failed = check
        .attempts
        .iter()
        .filter(|a| a["status"] == "error")
        .count() as u64;

    let decision_reason = match action_taken {
        ActionTaken::Disabled => format!("{}；已在项目中自动禁用该账号，等待人工恢复", eval.reason),
        ActionTaken::DisableFailed => format!(
            "{}；自动禁用账号失败：{}",
            eval.reason,
            disable_error.as_deref().unwrap_or("未知错误")
        ),
        ActionTaken::None => eval.reason.clone(),
    };

    let record = CheckLogRecord {
        kind: "log".into(),
        id: log_id.clone(),
        policy_id: check.policy_id.clone(),
        policy_name: check.policy_name.clone(),
        target_type: check.target_type,
        group_id: check.group_id.clone(),
        group_name: check.group_name.clone(),
        account_id: check.account_id.clone(),
        account_name: check.account_name.clone(),
        key_id: check.key_id.clone(),
        key_name: check.key_name.clone(),
        method: check.method,
        request_model: check.request_model.clone(),
        claimed_model: check.claimed_model.clone(),
        expected_model: check.expected_model.clone(),
        tier: check.tier.clone(),
        baseline_version: check.plan["version"].as_str().map(str::to_owned),
        baseline_hash: check.plan["hash"].as_str().map(str::to_owned),
        started_at: check.started_at,
        finished_at: finished,
        decision: eval.decision,
        decision_reason: decision_reason.clone(),
        action_taken,
        disable_error,
        top_model: eval.top_model.clone(),
        top_model_name: eval.top_model_name.clone(),
        top_probability: eval.top_probability,
        verdict: eval.verdict_text.clone(),
        valid_samples: valid,
        planned_samples: check.jobs().len() as u64,
        attempts_count: check.attempts.len() as u64,
        failed_attempts: failed,
        report,
        attempts: compact_attempts_for_log(&check.attempts),
    };

    let _lock = service.state.lock().await;
    // Policy might have been deleted while the final question was in flight.
    if let Some((mut policy, version, _)) =
        schedule_store::load_policy(host, &check.policy_id).await?
    {
        schedule_store::append_log(host, &record, retention_days).await?;
        let mut rng = next_random_u64;
        let next_run = compute_next_run_at_ms(&policy.schedule, finished, false, &mut rng);
        if let Some(entry) = policy.account_states.get_mut(&check.account_id) {
            entry.account_name = check.account_name.clone();
            entry.last_run_at_ms = Some(finished);
            entry.last_decision = Some(eval.decision);
            entry.last_action_taken = Some(action_taken);
            entry.last_log_id = Some(log_id);
            entry.last_verdict = Some(eval.verdict_text);
            entry.last_top_model = eval.top_model;
            entry.last_top_probability = eval.top_probability;
            entry.last_reason = Some(decision_reason);
            if action_taken == ActionTaken::Disabled {
                entry.auto_disabled = true;
                entry.auto_disabled_at_ms = Some(finished);
            } else {
                entry.auto_disabled = false;
                entry.auto_disabled_at_ms = None;
            }
            entry.next_run_at_ms = next_run;
            policy.updated_at = finished;
            schedule_store::save_policy(host, &policy, Some(version)).await?;
        }
    }
    let _ = schedule_store::clear_active_check(host).await?;
    Ok(())
}
