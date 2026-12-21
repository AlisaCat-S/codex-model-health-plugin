use crate::{
    Service,
    domain::Method,
    host, invalid,
    management::{account_name_for_display, reply},
    now_ms,
    schedule::{
        AccountScheduleState, ActionTaken, CheckDecision, MAX_POLICIES, MAX_RETENTION_DAYS,
        MIN_RETENTION_DAYS, ScheduleConfig, SchedulePolicy, TargetType, compute_next_run_at_ms,
        next_random_u64, unique_id,
    },
    schedule_store::{self, LogFilter},
    scheduler,
};
use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    call::management::{ManagementRequest, ManagementResponse},
    client::{HostClient, TypedCall, TypedReply},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

fn input<T: serde::de::DeserializeOwned>(
    call: &TypedCall<ManagementRequest>,
) -> Result<T, PluginFault> {
    serde_json::from_slice(&call.payload).map_err(|_| invalid("请求参数格式错误"))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyPayload {
    #[serde(default)]
    id: Option<String>,
    name: String,
    #[serde(default = "default_true")]
    enabled: bool,
    target_type: TargetType,
    target_id: String,
    method: Method,
    key_id: String,
    request_model: String,
    #[serde(default)]
    claimed_model: Option<String>,
    expected_model: String,
    #[serde(default)]
    tier: Option<String>,
    schedule: ScheduleConfig,
}

const fn default_true() -> bool {
    true
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PolicyIdInput {
    id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DuplicateInput {
    id: String,
    #[serde(default)]
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ToggleInput {
    id: String,
    enabled: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TriggerInput {
    id: String,
    #[serde(default)]
    account_id: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsInput {
    retention_days: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EnableAccountInput {
    account_id: String,
}

pub async fn dispatch(
    service: &Service,
    call: TypedCall<ManagementRequest>,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    match (call.request.method.as_str(), call.request.path.as_str()) {
        ("GET", "api/schedules/overview") => overview(service, &call.host).await,
        ("POST", "api/schedules/create") => create(service, &call.host, input(&call)?).await,
        ("POST", "api/schedules/update") => update(service, &call.host, input(&call)?).await,
        ("POST", "api/schedules/duplicate") => duplicate(service, &call.host, input(&call)?).await,
        ("POST", "api/schedules/toggle") => toggle(service, &call.host, input(&call)?).await,
        ("POST", "api/schedules/trigger") => trigger(service, &call.host, input(&call)?).await,
        ("POST", "api/schedules/delete") => delete(service, &call.host, input(&call)?).await,
        ("POST", "api/schedules/settings") => {
            update_settings(service, &call.host, input(&call)?).await
        }
        ("POST", "api/schedules/logs") => logs(service, &call.host, input(&call)?).await,
        ("POST", "api/schedules/logs/get") => log_detail(&call.host, input(&call)?).await,
        ("POST", "api/schedules/accounts/enable") => {
            enable_account(service, &call.host, input(&call)?).await
        }
        _ => Err(PluginFault::new(
            ErrorCode::Unsupported,
            "未注册的定时巡检管理接口",
        )),
    }
}

async fn validate_policy_fields(
    service: &Service,
    host: &HostClient,
    payload: &PolicyPayload,
    inventory: &scheduler::HostInventory,
) -> Result<(String, String, String, String, String, String), PluginFault> {
    let name = payload.name.trim();
    if name.is_empty() || name.chars().count() > 100 {
        return Err(invalid("策略名称不能为空且不超过 100 个字符"));
    }
    payload.schedule.validate()?;

    let key = host::keys(host)
        .await?
        .into_iter()
        .find(|k| k.id == payload.key_id)
        .ok_or_else(|| invalid("请选择已启用的计量 Key"))?;

    let models = host::models(host, &key.id).await?.models;
    if !models.contains(&payload.request_model) {
        return Err(invalid("所选计量 Key 的可见模型列表不包含该请求模型"));
    }

    let catalog = service.engine.query(json!({"op": "catalog"})).await?;
    let method_str = match payload.method {
        Method::Meow => "meow",
        Method::ModelTrace => "modeltrace",
        Method::Dubias => "dubias",
    };
    let method_cat = catalog["methods"]
        .as_array()
        .and_then(|arr| arr.iter().find(|m| m["method"] == method_str))
        .ok_or_else(|| invalid("检测方法不可用"))?;

    let valid_models: BTreeSet<&str> = method_cat["models"]
        .as_array()
        .map(|arr| arr.iter().filter_map(|m| m["id"].as_str()).collect())
        .unwrap_or_default();

    let (claimed_model, expected_model, tier) = match payload.method {
        Method::Meow => {
            let expected = payload
                .claimed_model
                .as_deref()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(payload.expected_model.as_str())
                .trim();
            if !valid_models.contains(expected) {
                return Err(invalid("Meow 预期对照模型不在基线列表中"));
            }
            let tier = payload.tier.as_deref().unwrap_or("low");
            let valid_tiers: BTreeSet<&str> = method_cat["tiers"]
                .as_array()
                .map(|arr| arr.iter().filter_map(|t| t["id"].as_str()).collect())
                .unwrap_or_default();
            if !valid_tiers.contains(tier) {
                return Err(invalid("Meow 检测档位不合法"));
            }
            (expected.to_owned(), expected.to_owned(), tier.to_owned())
        }
        Method::ModelTrace | Method::Dubias => {
            let expected = payload.expected_model.trim();
            if !valid_models.contains(expected) {
                return Err(invalid("所选预期模型不在该检测方法的候选库中"));
            }
            ("unified".into(), expected.to_owned(), "fixed".into())
        }
    };

    let target_name = match payload.target_type {
        TargetType::Group => inventory
            .groups
            .iter()
            .find(|g| g.id == payload.target_id)
            .map(|g| g.name.clone())
            .ok_or_else(|| invalid("所选账号分组不存在"))?,
        TargetType::Account => {
            let acct = inventory
                .accounts
                .iter()
                .find(|a| a.account_id == payload.target_id)
                .ok_or_else(|| invalid("所选 OpenAI 账号不存在"))?;
            account_name_for_display(acct.email.as_deref(), &acct.name)
        }
    };

    Ok((
        name.to_owned(),
        target_name,
        key.name,
        claimed_model,
        expected_model,
        tier,
    ))
}

fn build_initial_account_states(
    target_type: TargetType,
    target_id: &str,
    schedule: &ScheduleConfig,
    inventory: &scheduler::HostInventory,
    now: u64,
    existing: Option<&BTreeMap<String, AccountScheduleState>>,
    reschedule: bool,
) -> BTreeMap<String, AccountScheduleState> {
    let mut rng = next_random_u64;
    let member_ids: Vec<String> = match target_type {
        TargetType::Group => scheduler::group_member_ids(inventory, target_id),
        TargetType::Account => vec![target_id.to_owned()],
    };
    let mut states = BTreeMap::new();
    for aid in member_ids {
        let Some(acct) = inventory.accounts.iter().find(|a| a.account_id == aid) else {
            continue;
        };
        let display = account_name_for_display(acct.email.as_deref(), &acct.name);
        if let Some(prev) = existing.and_then(|map| map.get(&aid)) {
            let mut copy = prev.clone();
            copy.account_name = display;
            if reschedule {
                copy.next_run_at_ms = compute_next_run_at_ms(schedule, now, true, &mut rng);
            }
            states.insert(aid, copy);
        } else {
            let next_run = compute_next_run_at_ms(schedule, now, true, &mut rng);
            states.insert(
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
        }
    }
    states
}

async fn overview(
    service: &Service,
    host: &HostClient,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let inventory = scheduler::fetch_host_inventory(host).await?;
    let keys = host::keys(host).await?;

    let (settings, policies, active_check, storage) = {
        let mut state = service.state.lock().await;
        let sync = scheduler::sync_with_host(host, &inventory).await?;
        state.last_schedule_sync_ms = now_ms();
        state.schedule_sync_dirty = false;
        let active_record = schedule_store::load_active_check(host).await?;
        let mut schedules_bytes = sync.schedules_bytes;
        let mut schedules_records = sync.schedules_records;
        let active = active_record.map(|(c, _, b)| {
            schedules_bytes = schedules_bytes.saturating_add(b as u64);
            schedules_records = schedules_records.saturating_add(1);
            c
        });
        let storage = schedule_store::storage_stats_with_schedules(
            host,
            sync.settings.retention_days,
            schedules_bytes,
            schedules_records,
        )
        .await?;
        (sync.settings, sync.policies, active, storage)
    };

    let accounts_by_id: BTreeMap<&str, &gateway_plugin_sdk::call::host::AuthRuntimeAccount> =
        inventory
            .accounts
            .iter()
            .map(|a| (a.account_id.as_str(), a))
            .collect();

    let groups_view: Vec<Value> = inventory
        .groups
        .iter()
        .map(|g| {
            let members = scheduler::group_member_ids(&inventory, &g.id);
            let enabled_count = members
                .iter()
                .filter(|id| accounts_by_id.get(id.as_str()).is_some_and(|a| a.enabled))
                .count();
            json!({
                "id": g.id,
                "name": g.name,
                "color": g.color,
                "enabled": g.enabled,
                "account_count": members.len(),
                "enabled_account_count": enabled_count,
            })
        })
        .collect();

    let accounts_view: Vec<Value> = inventory
        .accounts
        .iter()
        .map(|a| {
            let group_ids = inventory
                .facts_by_id
                .get(&a.account_id)
                .map(|f| f.group_ids.clone())
                .unwrap_or_default();
            json!({
                "id": a.account_id,
                "name": a.name,
                "email": a.email,
                "display_name": account_name_for_display(a.email.as_deref(), &a.name),
                "plan": a.plan_type,
                "enabled": a.enabled,
                "group_ids": group_ids,
            })
        })
        .collect();

    let mut clone_counts: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &policies {
        if let Some(parent_id) = p.cloned_from_policy_id.as_deref() {
            *clone_counts.entry(parent_id).or_default() += 1;
        }
    }

    let mut problem_accounts: Vec<Value> = Vec::new();
    let policies_view: Vec<Value> = policies
        .iter()
        .map(|p| {
            let mut accounts_list: Vec<Value> = Vec::new();
            let mut enabled_member_count = 0usize;
            let mut disabled_member_count = 0usize;
            let mut problem_count = 0usize;
            let mut next_run_at_ms: Option<u64> = None;

            for (aid, st) in &p.account_states {
                let host_enabled = accounts_by_id
                    .get(aid.as_str())
                    .map(|a| a.enabled)
                    .unwrap_or(false);
                if host_enabled {
                    enabled_member_count += 1;
                    next_run_at_ms = Some(match next_run_at_ms {
                        Some(cur) => cur.min(st.next_run_at_ms),
                        None => st.next_run_at_ms,
                    });
                } else {
                    disabled_member_count += 1;
                }
                let is_problem = st.auto_disabled
                    || st.last_decision == Some(CheckDecision::Degraded)
                    || st.last_action_taken == Some(ActionTaken::DisableFailed);
                if is_problem {
                    problem_count += 1;
                    problem_accounts.push(json!({
                        "policy_id": p.id,
                        "policy_name": p.name,
                        "target_type": p.target_type,
                        "group_id": (p.target_type == TargetType::Group).then(|| p.target_id.clone()),
                        "group_name": (p.target_type == TargetType::Group).then(|| p.target_name.clone()),
                        "account_id": aid,
                        "account_name": st.account_name,
                        "currently_enabled": host_enabled,
                        "auto_disabled": st.auto_disabled,
                        "auto_disabled_at_ms": st.auto_disabled_at_ms,
                        "last_run_at_ms": st.last_run_at_ms,
                        "last_decision": st.last_decision,
                        "last_action_taken": st.last_action_taken,
                        "last_verdict": st.last_verdict,
                        "last_top_model": st.last_top_model,
                        "last_top_probability": st.last_top_probability,
                        "last_reason": st.last_reason,
                        "last_log_id": st.last_log_id,
                        "method": p.method,
                        "request_model": p.request_model,
                        "expected_model": p.expected_model,
                    }));
                }
                accounts_list.push(json!({
                    "account_id": st.account_id,
                    "account_name": st.account_name,
                    "currently_enabled": host_enabled,
                    "next_run_at_ms": st.next_run_at_ms,
                    "last_run_at_ms": st.last_run_at_ms,
                    "last_decision": st.last_decision,
                    "last_action_taken": st.last_action_taken,
                    "last_log_id": st.last_log_id,
                    "last_verdict": st.last_verdict,
                    "last_top_model": st.last_top_model,
                    "last_top_probability": st.last_top_probability,
                    "last_reason": st.last_reason,
                    "auto_disabled": st.auto_disabled,
                    "auto_disabled_at_ms": st.auto_disabled_at_ms,
                }));
            }
            accounts_list.sort_by(|a, b| {
                let a_prob = a["auto_disabled"].as_bool().unwrap_or(false)
                    || a["last_action_taken"].as_str() == Some("disable_failed");
                let b_prob = b["auto_disabled"].as_bool().unwrap_or(false)
                    || b["last_action_taken"].as_str() == Some("disable_failed");
                b_prob.cmp(&a_prob).then_with(|| {
                    a["account_name"]
                        .as_str()
                        .unwrap_or("")
                        .cmp(b["account_name"].as_str().unwrap_or(""))
                })
            });

            json!({
                "id": p.id,
                "name": p.name,
                "enabled": p.enabled,
                "target_type": p.target_type,
                "target_id": p.target_id,
                "target_name": p.target_name,
                "target_missing": p.target_missing,
                "method": p.method,
                "key_id": p.key_id,
                "key_name": p.key_name,
                "request_model": p.request_model,
                "claimed_model": p.claimed_model,
                "expected_model": p.expected_model,
                "tier": p.tier,
                "schedule": p.schedule,
                "cloned_from_policy_id": p.cloned_from_policy_id,
                "cloned_from_policy_name": p.cloned_from_policy_name,
                "clone_count": clone_counts.get(p.id.as_str()).copied().unwrap_or(0),
                "created_at": p.created_at,
                "updated_at": p.updated_at,
                "member_count": p.account_states.len(),
                "enabled_member_count": enabled_member_count,
                "disabled_member_count": disabled_member_count,
                "problem_count": problem_count,
                "next_run_at_ms": next_run_at_ms,
                "accounts": accounts_list,
            })
        })
        .collect();

    problem_accounts.sort_by(|a, b| {
        let ta = a["auto_disabled_at_ms"]
            .as_u64()
            .or_else(|| a["last_run_at_ms"].as_u64())
            .unwrap_or(0);
        let tb = b["auto_disabled_at_ms"]
            .as_u64()
            .or_else(|| b["last_run_at_ms"].as_u64())
            .unwrap_or(0);
        tb.cmp(&ta)
    });

    let active_view = active_check.map(|c| {
        json!({
            "policy_id": c.policy_id,
            "policy_name": c.policy_name,
            "account_id": c.account_id,
            "account_name": c.account_name,
            "method": c.method,
            "request_model": c.request_model,
            "expected_model": c.expected_model,
            "started_at": c.started_at,
            "attempts": c.attempts.len(),
            "valid_samples": c.attempts.iter().filter(|a| a["status"] == "ok").count(),
            "planned": c.jobs().len(),
        })
    });

    reply(json!({
        "settings": { "retention_days": settings.retention_days },
        "storage": storage,
        "groups": groups_view,
        "accounts": accounts_view,
        "keys": keys,
        "policies": policies_view,
        "active_check": active_view,
        "problem_accounts": problem_accounts,
    }))
}

async fn create(
    service: &Service,
    host: &HostClient,
    payload: PolicyPayload,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let inventory = scheduler::fetch_host_inventory(host).await?;
    let (name, target_name, key_name, claimed_model, expected_model, tier) =
        validate_policy_fields(service, host, &payload, &inventory).await?;

    let state = service.state.lock().await;
    let (mut settings, settings_version) = schedule_store::load_or_default_settings(host).await?;
    if settings.policy_ids.len() >= MAX_POLICIES {
        return Err(invalid(format!("最多支持创建 {MAX_POLICIES} 条定时检测策略")));
    }

    let now = now_ms();
    let id = unique_id("pol");
    let account_states = build_initial_account_states(
        payload.target_type,
        &payload.target_id,
        &payload.schedule,
        &inventory,
        now,
        None,
        true,
    );
    let policy = SchedulePolicy {
        kind: "policy".into(),
        id: id.clone(),
        name,
        enabled: payload.enabled,
        target_type: payload.target_type,
        target_id: payload.target_id,
        target_name,
        target_missing: false,
        method: payload.method,
        key_id: payload.key_id,
        key_name,
        request_model: payload.request_model,
        claimed_model,
        expected_model,
        tier,
        schedule: payload.schedule,
        cloned_from_policy_id: None,
        cloned_from_policy_name: None,
        created_at: now,
        updated_at: now,
        account_states,
    };

    schedule_store::save_policy(host, &policy, None).await?;
    settings.policy_ids.push(id);
    settings.updated_at = now;
    schedule_store::save_settings(host, &settings, settings_version).await?;
    let storage = schedule_store::storage_stats(host).await?;
    drop(state);
    service.wake.notify_one();

    reply(json!({ "policy": policy, "storage": storage }))
}

async fn update(
    service: &Service,
    host: &HostClient,
    payload: PolicyPayload,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let id = payload
        .id
        .clone()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| invalid("缺少策略 ID"))?;
    let inventory = scheduler::fetch_host_inventory(host).await?;
    let (name, target_name, key_name, claimed_model, expected_model, tier) =
        validate_policy_fields(service, host, &payload, &inventory).await?;

    let state = service.state.lock().await;
    let (mut existing, version, _) = schedule_store::load_policy(host, &id)
        .await?
        .ok_or_else(|| PluginFault::new(ErrorCode::Unsupported, "定时检测策略不存在"))?;

    let now = now_ms();
    let schedule_changed = existing.schedule != payload.schedule
        || existing.target_type != payload.target_type
        || existing.target_id != payload.target_id;
    let account_states = build_initial_account_states(
        payload.target_type,
        &payload.target_id,
        &payload.schedule,
        &inventory,
        now,
        Some(&existing.account_states),
        schedule_changed,
    );

    existing.name = name;
    existing.enabled = payload.enabled;
    existing.target_type = payload.target_type;
    existing.target_id = payload.target_id;
    existing.target_name = target_name;
    existing.target_missing = false;
    existing.method = payload.method;
    existing.key_id = payload.key_id;
    existing.key_name = key_name;
    existing.request_model = payload.request_model;
    existing.claimed_model = claimed_model;
    existing.expected_model = expected_model;
    existing.tier = tier;
    existing.schedule = payload.schedule;
    existing.updated_at = now;
    existing.account_states = account_states;

    schedule_store::save_policy(host, &existing, Some(version)).await?;
    drop(state);
    service.wake.notify_one();

    reply(json!({ "policy": existing }))
}

async fn duplicate(
    service: &Service,
    host: &HostClient,
    query: DuplicateInput,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let inventory = scheduler::fetch_host_inventory(host).await?;
    let state = service.state.lock().await;
    let (mut settings, settings_version) = schedule_store::load_or_default_settings(host).await?;
    if settings.policy_ids.len() >= MAX_POLICIES {
        return Err(invalid(format!("最多支持创建 {MAX_POLICIES} 条定时检测策略")));
    }
    let (original, _, _) = schedule_store::load_policy(host, &query.id)
        .await?
        .ok_or_else(|| PluginFault::new(ErrorCode::Unsupported, "待复制的定时检测策略不存在"))?;

    let now = now_ms();
    let clone_name = query
        .name
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            let base = format!("{}（副本）", original.name);
            base.chars().take(100).collect()
        });
    if clone_name.chars().count() > 100 {
        return Err(invalid("策略名称不超过 100 个字符"));
    }

    let id = unique_id("pol");
    let account_states = build_initial_account_states(
        original.target_type,
        &original.target_id,
        &original.schedule,
        &inventory,
        now,
        None,
        true,
    );
    let cloned = SchedulePolicy {
        kind: "policy".into(),
        id: id.clone(),
        name: clone_name,
        enabled: original.enabled && !original.target_missing,
        target_type: original.target_type,
        target_id: original.target_id.clone(),
        target_name: original.target_name.clone(),
        target_missing: original.target_missing,
        method: original.method,
        key_id: original.key_id.clone(),
        key_name: original.key_name.clone(),
        request_model: original.request_model.clone(),
        claimed_model: original.claimed_model.clone(),
        expected_model: original.expected_model.clone(),
        tier: original.tier.clone(),
        schedule: original.schedule.clone(),
        cloned_from_policy_id: Some(original.id),
        cloned_from_policy_name: Some(original.name),
        created_at: now,
        updated_at: now,
        account_states,
    };

    schedule_store::save_policy(host, &cloned, None).await?;
    settings.policy_ids.push(id);
    settings.updated_at = now;
    schedule_store::save_settings(host, &settings, settings_version).await?;
    let storage = schedule_store::storage_stats(host).await?;
    drop(state);
    service.wake.notify_one();

    reply(json!({ "policy": cloned, "storage": storage }))
}

async fn toggle(
    service: &Service,
    host: &HostClient,
    query: ToggleInput,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let mut state = service.state.lock().await;
    let (mut policy, version, _) = schedule_store::load_policy(host, &query.id)
        .await?
        .ok_or_else(|| PluginFault::new(ErrorCode::Unsupported, "定时检测策略不存在"))?;
    let now = now_ms();
    policy.enabled = query.enabled;
    if query.enabled {
        let mut rng = next_random_u64;
        for acct in policy.account_states.values_mut() {
            if acct.next_run_at_ms <= now {
                acct.next_run_at_ms = compute_next_run_at_ms(&policy.schedule, now, true, &mut rng);
            }
        }
    }
    policy.updated_at = now;
    schedule_store::save_policy(host, &policy, Some(version)).await?;
    if query.enabled {
        state.schedule_sync_dirty = true;
    }
    drop(state);
    service.wake.notify_one();
    reply(json!({ "policy": policy }))
}

async fn trigger(
    service: &Service,
    host: &HostClient,
    query: TriggerInput,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let inventory = scheduler::fetch_host_inventory(host).await?;
    let enabled_ids: BTreeSet<String> = inventory
        .accounts
        .iter()
        .filter(|a| a.enabled)
        .map(|a| a.account_id.clone())
        .collect();

    let mut state = service.state.lock().await;
    scheduler::sync_with_host(host, &inventory).await?;
    let (mut policy, version, _) = schedule_store::load_policy(host, &query.id)
        .await?
        .ok_or_else(|| PluginFault::new(ErrorCode::Unsupported, "定时检测策略不存在"))?;
    if !policy.enabled {
        return Err(invalid("请先启用该策略后再立即触发检测"));
    }
    let now = now_ms();
    let mut triggered = 0usize;
    if let Some(target_aid) = query.account_id.as_deref().filter(|s| !s.is_empty()) {
        if !enabled_ids.contains(target_aid) {
            return Err(invalid("该账号当前处于禁用状态，已自动跳过，请先恢复启用后再检测"));
        }
        let Some(acct) = policy.account_states.get_mut(target_aid) else {
            return Err(invalid("该账号不在当前策略范围内"));
        };
        acct.next_run_at_ms = now;
        triggered = 1;
    } else {
        for (aid, acct) in &mut policy.account_states {
            if enabled_ids.contains(aid) {
                acct.next_run_at_ms = now;
                triggered += 1;
            }
        }
    }
    if triggered == 0 {
        return Err(invalid("当前策略下没有已启用的账号可供检测"));
    }
    policy.updated_at = now;
    schedule_store::save_policy(host, &policy, Some(version)).await?;
    state.last_schedule_sync_ms = now;
    state.schedule_sync_dirty = false;
    drop(state);
    service.wake.notify_one();
    reply(json!({ "triggered": triggered, "policy_id": policy.id }))
}

async fn delete(
    service: &Service,
    host: &HostClient,
    query: PolicyIdInput,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let _state = service.state.lock().await;
    let deleted_logs = schedule_store::delete_policy_and_logs(host, &query.id).await?;
    let storage = schedule_store::storage_stats(host).await?;
    drop(_state);
    service.wake.notify_one();
    reply(json!({
        "deleted": true,
        "policy_id": query.id,
        "deleted_logs": deleted_logs,
        "storage": storage,
    }))
}

async fn update_settings(
    service: &Service,
    host: &HostClient,
    query: SettingsInput,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    if !(MIN_RETENTION_DAYS..=MAX_RETENTION_DAYS).contains(&query.retention_days) {
        return Err(invalid(format!(
            "日志保留天数必须在 {MIN_RETENTION_DAYS} 到 {MAX_RETENTION_DAYS} 天之间"
        )));
    }
    let _lock = service.state.lock().await;
    let (mut settings, version) = schedule_store::load_or_default_settings(host).await?;
    let now = now_ms();
    settings.retention_days = query.retention_days;
    settings.updated_at = now;
    schedule_store::save_settings(host, &settings, version).await?;
    let pruned_logs = schedule_store::prune_expired_logs(host, query.retention_days, now).await?;
    let storage = schedule_store::storage_stats(host).await?;
    reply(json!({
        "retention_days": settings.retention_days,
        "pruned_logs": pruned_logs,
        "storage": storage,
    }))
}

async fn logs(
    service: &Service,
    host: &HostClient,
    filter: LogFilter,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let _lock = service.state.lock().await;
    let resolved_policy_ids = if filter.include_clones
        && let Some(root_id) = filter.policy_id.as_deref().filter(|s| !s.is_empty())
    {
        let (_, _, policies) = schedule_store::list_policies(host).await?;
        let mut set = BTreeSet::new();
        set.insert(root_id.to_owned());
        // Transitive closure over cloned_from_policy_id so clones-of-clones are included too.
        loop {
            let before = set.len();
            for (policy, _) in &policies {
                if policy
                    .cloned_from_policy_id
                    .as_deref()
                    .is_some_and(|parent| set.contains(parent))
                {
                    set.insert(policy.id.clone());
                }
            }
            if set.len() == before {
                break;
            }
        }
        Some(set)
    } else {
        None
    };
    let page = schedule_store::query_logs(host, &filter, resolved_policy_ids.as_ref()).await?;
    let storage = schedule_store::storage_stats(host).await?;
    reply(json!({
        "logs": page,
        "storage": storage,
    }))
}

async fn log_detail(
    host: &HostClient,
    query: PolicyIdInput,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    let record = schedule_store::get_log_detail(host, &query.id).await?;
    reply(json!({ "log": record }))
}

async fn enable_account(
    service: &Service,
    host: &HostClient,
    query: EnableAccountInput,
) -> Result<TypedReply<ManagementResponse>, PluginFault> {
    if query.account_id.trim().is_empty() {
        return Err(invalid("缺少账号 ID"));
    }
    host::set_account_enabled(host, &query.account_id, true).await?;

    let _state = service.state.lock().await;
    let (_, _, policies) = schedule_store::list_policies(host).await?;
    let now = now_ms();
    let mut rng = next_random_u64;
    for (mut policy, version) in policies {
        if let Some(acct) = policy.account_states.get_mut(&query.account_id) {
            acct.auto_disabled = false;
            acct.auto_disabled_at_ms = None;
            if acct.last_action_taken.is_some() {
                acct.last_action_taken = Some(ActionTaken::None);
            }
            acct.next_run_at_ms = compute_next_run_at_ms(&policy.schedule, now, true, &mut rng);
            policy.updated_at = now;
            let _ = schedule_store::save_policy(host, &policy, Some(version)).await;
        }
    }
    drop(_state);
    service.wake.notify_one();
    reply(json!({ "account_id": query.account_id, "enabled": true }))
}
