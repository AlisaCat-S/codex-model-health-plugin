use crate::{
    domain::{AccountIdentity, Method},
    invalid, now_nanos,
};
use gateway_plugin_sdk::PluginFault;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, hash_map::RandomState},
    hash::{BuildHasher, Hasher},
    sync::atomic::{AtomicU64, Ordering},
};

pub const DEFAULT_RETENTION_DAYS: u32 = 60;
pub const MIN_RETENTION_DAYS: u32 = 1;
pub const MAX_RETENTION_DAYS: u32 = 3650;
pub const DEFAULT_MAX_CONCURRENCY: u32 = 1;
pub const MIN_MAX_CONCURRENCY: u32 = 1;
pub const MAX_MAX_CONCURRENCY: u32 = 12;
pub const DEFAULT_LAUNCH_STAGGER_MIN_MS: u64 = 15_000;
pub const DEFAULT_LAUNCH_STAGGER_MAX_MS: u64 = 35_000;
pub const MAX_POLICIES: usize = 128;
pub const MAX_CONSECUTIVE_TRANSPORT_ERRORS: usize = 3;

static RNG_COUNTER: AtomicU64 = AtomicU64::new(1);
static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn unique_id(prefix: &str) -> String {
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{}-{seq}", now_nanos())
}

pub fn next_random_u64() -> u64 {
    let mut hasher = RandomState::new().build_hasher();
    hasher.write_u128(now_nanos());
    hasher.write_u64(RNG_COUNTER.fetch_add(1, Ordering::Relaxed));
    let mut z = hasher.finish().wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

pub fn random_inclusive(rng: &mut impl FnMut() -> u64, lo: u64, hi: u64) -> u64 {
    if lo >= hi {
        return lo;
    }
    let span = hi - lo;
    if span == u64::MAX {
        return rng();
    }
    let range = span + 1;
    // Rejection sampling avoids modulo bias across arbitrary ranges.
    let threshold = u64::MAX - (u64::MAX % range);
    loop {
        let sample = rng();
        if sample < threshold {
            return lo + (sample % range);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetType {
    Group,
    Account,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleMode {
    Interval,
    WindowInterval,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleConfig {
    pub mode: ScheduleMode,
    pub interval_min_hours: u32,
    pub interval_max_hours: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_start_minute: Option<u16>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_end_minute: Option<u16>,
    #[serde(default = "default_timezone_offset")]
    pub timezone_offset_minutes: i32,
    #[serde(default = "default_jitter_minutes")]
    pub jitter_minutes: u32,
}

const fn default_timezone_offset() -> i32 {
    480
}

const fn default_jitter_minutes() -> u32 {
    15
}

impl ScheduleConfig {
    pub fn validate(&self) -> Result<(), PluginFault> {
        if self.interval_min_hours == 0 || self.interval_min_hours > 720 {
            return Err(invalid("最小检测间隔必须在 1 到 720 小时之间"));
        }
        if self.interval_max_hours < self.interval_min_hours || self.interval_max_hours > 720 {
            return Err(invalid("最大检测间隔必须大于等于最小间隔且不超过 720 小时"));
        }
        if self.jitter_minutes == 0 || self.jitter_minutes > 120 {
            return Err(invalid("随机抖动范围必须在 1 到 120 分钟之间"));
        }
        if !(-720..=840).contains(&self.timezone_offset_minutes) {
            return Err(invalid("时区偏移不合法"));
        }
        if self.mode == ScheduleMode::WindowInterval {
            let start = self
                .window_start_minute
                .ok_or_else(|| invalid("时段模式必须设置开始时间"))?;
            let end = self
                .window_end_minute
                .ok_or_else(|| invalid("时段模式必须设置结束时间"))?;
            if start >= 1440 || end >= 1440 {
                return Err(invalid("时段起止时间必须在 00:00 到 23:59 之间"));
            }
            if start == end {
                return Err(invalid("时段开始时间与结束时间不能相同"));
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckDecision {
    Pass,
    Degraded,
    Error,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionTaken {
    None,
    Disabled,
    DisableFailed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct AccountScheduleState {
    pub account_id: String,
    pub account_name: String,
    pub next_run_at_ms: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_run_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_decision: Option<CheckDecision>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_action_taken: Option<ActionTaken>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_log_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_verdict: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_top_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_top_probability: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_reason: Option<String>,
    #[serde(default)]
    pub auto_disabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_disabled_at_ms: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SchedulePolicy {
    pub kind: String,
    pub id: String,
    pub name: String,
    pub enabled: bool,
    pub target_type: TargetType,
    pub target_id: String,
    pub target_name: String,
    #[serde(default)]
    pub target_missing: bool,
    pub method: Method,
    pub key_id: String,
    pub key_name: String,
    pub request_model: String,
    pub claimed_model: String,
    pub expected_model: String,
    pub tier: String,
    pub schedule: ScheduleConfig,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloned_from_policy_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cloned_from_policy_name: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    #[serde(default)]
    pub account_states: BTreeMap<String, AccountScheduleState>,
}

const fn default_max_concurrency() -> u32 {
    DEFAULT_MAX_CONCURRENCY
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MonitorSettings {
    pub kind: String,
    pub retention_days: u32,
    #[serde(default = "default_max_concurrency")]
    pub max_concurrency: u32,
    #[serde(default)]
    pub policy_ids: Vec<String>,
    pub updated_at: u64,
}

impl MonitorSettings {
    pub fn default_new(now: u64) -> Self {
        Self {
            kind: "settings".into(),
            retention_days: DEFAULT_RETENTION_DAYS,
            max_concurrency: DEFAULT_MAX_CONCURRENCY,
            policy_ids: Vec::new(),
            updated_at: now,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PolicyCapacityAssessment {
    pub enabled_accounts: usize,
    pub estimated_check_secs: u64,
    pub effective_slot_secs: u64,
    pub cycle_budget_secs: u64,
    pub single_concurrency_max_accounts: usize,
    pub current_concurrency_max_accounts: usize,
    pub configured_concurrency: u32,
    pub required_concurrency: u32,
    pub recommended_concurrency: u32,
    pub exceeds_single_concurrency: bool,
    pub insufficient_concurrency: bool,
    pub exceeds_max_concurrency: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GlobalCapacityAssessment {
    pub configured_concurrency: u32,
    pub max_concurrency_limit: u32,
    pub active_count: usize,
    pub total_enabled_accounts: usize,
    pub required_concurrency: u32,
    pub recommended_concurrency: u32,
    pub insufficient_concurrency: bool,
    pub exceeds_max_concurrency: bool,
    pub overloaded_policy_count: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warning: Option<String>,
}

pub fn estimated_check_duration_secs(method: Method, tier: &str) -> u64 {
    match method {
        Method::Dubias | Method::ModelTrace => 90,
        Method::Meow => match tier {
            "high" => 540,
            "medium" => 360,
            _ => 180,
        },
    }
}

pub fn effective_cycle_budget_secs(schedule: &ScheduleConfig) -> u64 {
    let min_interval_secs = u64::from(schedule.interval_min_hours.max(1)) * 3600;
    match schedule.mode {
        ScheduleMode::Interval => min_interval_secs,
        ScheduleMode::WindowInterval => {
            let start_sec = i64::from(schedule.window_start_minute.unwrap_or(0)) * 60;
            let end_sec = i64::from(schedule.window_end_minute.unwrap_or(1439)) * 60;
            let win_dur = window_duration_secs(start_sec, end_sec).max(60) as u64;
            min_interval_secs.min(win_dur).max(60)
        }
    }
}

fn format_budget_human(secs: u64) -> String {
    if secs >= 3600 && secs.is_multiple_of(3600) {
        format!("{} 小时", secs / 3600)
    } else if secs >= 3600 {
        format!("{:.1} 小时", secs as f64 / 3600.0)
    } else {
        format!("{} 分钟", secs.div_ceil(60))
    }
}

pub fn assess_policy_capacity(
    enabled_accounts: usize,
    method: Method,
    tier: &str,
    schedule: &ScheduleConfig,
    configured_concurrency: u32,
) -> PolicyCapacityAssessment {
    let configured = configured_concurrency.clamp(MIN_MAX_CONCURRENCY, MAX_MAX_CONCURRENCY);
    let estimated_check_secs = estimated_check_duration_secs(method, tier);
    // 1.25x safety headroom so accounts don't run pegged 100% back-to-back.
    let effective_slot_secs = (estimated_check_secs * 5).div_ceil(4);
    let cycle_budget_secs = effective_cycle_budget_secs(schedule);
    let single_concurrency_max_accounts = (cycle_budget_secs / effective_slot_secs) as usize;
    let current_concurrency_max_accounts =
        ((u128::from(cycle_budget_secs) * u128::from(configured)) / u128::from(effective_slot_secs))
            as usize;
    let max_at_cap = ((u128::from(cycle_budget_secs) * u128::from(MAX_MAX_CONCURRENCY))
        / u128::from(effective_slot_secs)) as usize;
    let required_concurrency = if enabled_accounts == 0 {
        1
    } else {
        ((enabled_accounts as u128 * u128::from(effective_slot_secs))
            .div_ceil(u128::from(cycle_budget_secs)))
        .max(1) as u32
    };
    let recommended_concurrency = required_concurrency.min(MAX_MAX_CONCURRENCY);
    let exceeds_single_concurrency = enabled_accounts > single_concurrency_max_accounts;
    let insufficient_concurrency = enabled_accounts > current_concurrency_max_accounts;
    let exceeds_max_concurrency = required_concurrency > MAX_MAX_CONCURRENCY;

    let warning = if exceeds_max_concurrency {
        Some(format!(
            "当前策略有 {enabled_accounts} 个启用账号（预估单号约 {estimated_check_secs}s，周期预算 {}），即使调至最高 {MAX_MAX_CONCURRENCY} 并发（上限约 {max_at_cap} 个/周期）仍无法按时覆盖全部账号。建议提高并发至 {MAX_MAX_CONCURRENCY}，同时拉长最小检测间隔或扩大检测时段。",
            format_budget_human(cycle_budget_secs)
        ))
    } else if insufficient_concurrency {
        if configured == 1 {
            Some(format!(
                "当前策略有 {enabled_accounts} 个启用账号（预估单号约 {estimated_check_secs}s，周期预算 {}），单并发最多约可覆盖 {single_concurrency_max_accounts} 个账号，无法满足当前策略组内全部账号的定时巡检。建议将并发数调至至少 {recommended_concurrency}（多并发下各账号启动时刻仍会自动错开）。",
                format_budget_human(cycle_budget_secs)
            ))
        } else {
            Some(format!(
                "当前策略有 {enabled_accounts} 个启用账号（预估单号约 {estimated_check_secs}s，周期预算 {}），当前 {configured} 并发最多约可覆盖 {current_concurrency_max_accounts} 个账号，仍无法满足全部账号的定时巡检。建议将并发数调至至少 {recommended_concurrency}（各账号启动时刻仍会自动错开）。",
                format_budget_human(cycle_budget_secs)
            ))
        }
    } else {
        None
    };

    PolicyCapacityAssessment {
        enabled_accounts,
        estimated_check_secs,
        effective_slot_secs,
        cycle_budget_secs,
        single_concurrency_max_accounts,
        current_concurrency_max_accounts,
        configured_concurrency: configured,
        required_concurrency,
        recommended_concurrency,
        exceeds_single_concurrency,
        insufficient_concurrency,
        exceeds_max_concurrency,
        warning,
    }
}

pub fn assess_global_capacity(
    policies: &[&PolicyCapacityAssessment],
    configured_concurrency: u32,
    active_count: usize,
) -> GlobalCapacityAssessment {
    let configured = configured_concurrency.clamp(MIN_MAX_CONCURRENCY, MAX_MAX_CONCURRENCY);
    let mut total_enabled_accounts = 0usize;
    let mut total_load = 0.0_f64;
    let mut max_single_required = 1_u32;
    let mut overloaded_policy_count = 0usize;

    for cap in policies {
        total_enabled_accounts = total_enabled_accounts.saturating_add(cap.enabled_accounts);
        if cap.cycle_budget_secs > 0 && cap.enabled_accounts > 0 {
            total_load += (cap.enabled_accounts as f64 * cap.effective_slot_secs as f64)
                / cap.cycle_budget_secs as f64;
        }
        max_single_required = max_single_required.max(cap.required_concurrency);
        if cap.insufficient_concurrency {
            overloaded_policy_count += 1;
        }
    }

    let aggregate_required = if total_load <= 0.0 {
        1
    } else {
        total_load.ceil().max(1.0) as u32
    };
    let required_concurrency = aggregate_required.max(max_single_required).max(1);
    let recommended_concurrency = required_concurrency.min(MAX_MAX_CONCURRENCY);
    let insufficient_concurrency =
        required_concurrency > configured || overloaded_policy_count > 0;
    let exceeds_max_concurrency = required_concurrency > MAX_MAX_CONCURRENCY;

    let warning = if exceeds_max_concurrency {
        Some(format!(
            "当前启用策略共覆盖 {total_enabled_accounts} 个账号，综合需求约 {required_concurrency} 并发，超过插件安全上限 {MAX_MAX_CONCURRENCY}。建议调至 {MAX_MAX_CONCURRENCY} 并发，并适当拉长检测间隔或扩大允许检测时段；多并发下仍会错开各账号启动时刻，不会同时发包。"
        ))
    } else if insufficient_concurrency {
        if configured == 1 {
            if overloaded_policy_count > 0 {
                Some(format!(
                    "有 {overloaded_policy_count} 条策略在单并发下无法按时完成全部账号巡检（当前共 {total_enabled_accounts} 个启用账号）。建议将定时巡检并发数增加至至少 {recommended_concurrency}；多并发下各账号启动时刻仍会自动错开，不会在同一时间刻同时开始。"
                ))
            } else {
                Some(format!(
                    "多条策略叠加后共 {total_enabled_accounts} 个启用账号，单并发无法按周期完成全部定时巡检。建议将并发数增加至至少 {recommended_concurrency}；多并发下各账号启动时刻仍会自动错开，不会在同一时间刻同时开始。"
                ))
            }
        } else if overloaded_policy_count > 0 {
            Some(format!(
                "当前 {configured} 并发下仍有 {overloaded_policy_count} 条策略无法按时覆盖全部账号（共 {total_enabled_accounts} 个启用账号）。建议将并发数调至至少 {recommended_concurrency}；各账号启动时刻仍会自动错开，不会在同一时间刻同时开始。"
            ))
        } else {
            Some(format!(
                "多条策略叠加后共 {total_enabled_accounts} 个启用账号，当前 {configured} 并发仍不足以按周期完成全部巡检。建议将并发数调至至少 {recommended_concurrency}；各账号启动时刻仍会自动错开，不会在同一时间刻同时开始。"
            ))
        }
    } else {
        None
    };

    GlobalCapacityAssessment {
        configured_concurrency: configured,
        max_concurrency_limit: MAX_MAX_CONCURRENCY,
        active_count,
        total_enabled_accounts,
        required_concurrency,
        recommended_concurrency,
        insufficient_concurrency,
        exceeds_max_concurrency,
        overloaded_policy_count,
        warning,
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveRankingCandidate {
    pub model: String,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub probability: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LiveRankingSummary {
    pub mode: String,
    pub candidates: Vec<LiveRankingCandidate>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActiveScheduledCheck {
    pub kind: String,
    pub policy_id: String,
    pub policy_name: String,
    pub target_type: TargetType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    pub account_id: String,
    pub account_name: String,
    pub credential_revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account_identity: Option<AccountIdentity>,
    pub key_id: String,
    pub key_name: String,
    pub method: Method,
    pub request_model: String,
    pub claimed_model: String,
    pub expected_model: String,
    pub tier: String,
    pub plan: Value,
    pub attempts: Vec<Value>,
    pub inflight: Option<String>,
    pub consecutive_transport_errors: usize,
    pub started_at: u64,
    pub updated_at: u64,
    #[serde(default)]
    pub manual_trigger: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live_ranking: Option<LiveRankingSummary>,
}

impl ActiveScheduledCheck {
    pub fn jobs(&self) -> &[Value] {
        self.plan["jobs"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn successful(&self, job: &str) -> bool {
        self.attempts
            .iter()
            .any(|a| a["job_id"] == job && a["status"] == "ok")
    }

    pub fn next_job(&self) -> Option<String> {
        let ids: Vec<_> = self
            .jobs()
            .iter()
            .filter_map(|j| j["job_id"].as_str())
            .collect();
        if let Some(id) = ids
            .iter()
            .find(|id| !self.attempts.iter().any(|a| a["job_id"] == **id))
        {
            return Some((*id).into());
        }
        let retries = self.attempts.len().saturating_sub(ids.len());
        if retries >= self.plan["retry_budget"].as_u64().unwrap_or(0) as usize {
            return None;
        }
        ids.into_iter()
            .find(|id| !self.successful(id))
            .map(str::to_owned)
    }

    pub fn reserve(&mut self, job: &str) -> Result<(), PluginFault> {
        if self.inflight.is_some() {
            return Err(invalid("定时检测已有进行中的题目"));
        }
        if self.next_job().as_deref() != Some(job) {
            return Err(invalid("定时检测题目顺序发生变化"));
        }
        self.attempts
            .push(serde_json::json!({"job_id": job, "status": "pending", "error": null}));
        self.inflight = Some(job.into());
        Ok(())
    }

    pub fn finish_attempt(&mut self, mut result: Value) -> Result<(), PluginFault> {
        let job = self
            .inflight
            .take()
            .ok_or_else(|| invalid("定时检测缺少待完成题目"))?;
        result["job_id"] = serde_json::json!(job);
        let last = self
            .attempts
            .last_mut()
            .ok_or_else(|| invalid("定时检测缺少尝试记录"))?;
        if last["status"] != "pending" || last["job_id"] != job {
            return Err(invalid("定时检测尝试记录不一致"));
        }
        *last = result;
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckLogIndexEntry {
    pub id: String,
    pub policy_id: String,
    pub policy_name: String,
    pub target_type: TargetType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    pub account_id: String,
    pub account_name: String,
    pub method: Method,
    pub request_model: String,
    pub expected_model: String,
    pub tier: String,
    pub started_at: u64,
    pub finished_at: u64,
    pub decision: CheckDecision,
    pub decision_reason: String,
    pub action_taken: ActionTaken,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_probability: Option<f64>,
    pub verdict: String,
    pub valid_samples: u64,
    pub planned_samples: u64,
    pub attempts_count: u64,
    pub failed_attempts: u64,
    pub byte_size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CheckLogRecord {
    pub kind: String,
    pub id: String,
    pub policy_id: String,
    pub policy_name: String,
    pub target_type: TargetType,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    pub account_id: String,
    pub account_name: String,
    pub key_id: String,
    pub key_name: String,
    pub method: Method,
    pub request_model: String,
    pub claimed_model: String,
    pub expected_model: String,
    pub tier: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub baseline_hash: Option<String>,
    pub started_at: u64,
    pub finished_at: u64,
    pub decision: CheckDecision,
    pub decision_reason: String,
    pub action_taken: ActionTaken,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub disable_error: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_model_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub top_probability: Option<f64>,
    pub verdict: String,
    pub valid_samples: u64,
    pub planned_samples: u64,
    pub attempts_count: u64,
    pub failed_attempts: u64,
    pub report: Value,
    pub attempts: Vec<Value>,
}

impl CheckLogRecord {
    pub fn to_index_entry(&self, byte_size: u64) -> CheckLogIndexEntry {
        CheckLogIndexEntry {
            id: self.id.clone(),
            policy_id: self.policy_id.clone(),
            policy_name: self.policy_name.clone(),
            target_type: self.target_type,
            group_id: self.group_id.clone(),
            group_name: self.group_name.clone(),
            account_id: self.account_id.clone(),
            account_name: self.account_name.clone(),
            method: self.method,
            request_model: self.request_model.clone(),
            expected_model: self.expected_model.clone(),
            tier: self.tier.clone(),
            started_at: self.started_at,
            finished_at: self.finished_at,
            decision: self.decision,
            decision_reason: self.decision_reason.clone(),
            action_taken: self.action_taken,
            disable_error: self.disable_error.clone(),
            top_model: self.top_model.clone(),
            top_model_name: self.top_model_name.clone(),
            top_probability: self.top_probability,
            verdict: self.verdict.clone(),
            valid_samples: self.valid_samples,
            planned_samples: self.planned_samples,
            attempts_count: self.attempts_count,
            failed_attempts: self.failed_attempts,
            byte_size,
        }
    }
}

/// Strip raw 4096-integer `numbers` arrays from stored log attempts to keep log records compact
/// while preserving all diagnostic metadata (request_id, usage, answer excerpt, error, parsed_numbers).
pub fn compact_attempts_for_log(attempts: &[Value]) -> Vec<Value> {
    attempts
        .iter()
        .map(|attempt| {
            let mut copy = attempt.clone();
            if let Some(obj) = copy.as_object_mut() {
                obj.remove("numbers");
            }
            copy
        })
        .collect()
}

fn is_in_window(sec_of_day: i64, start_sec: i64, end_sec: i64) -> bool {
    if start_sec < end_sec {
        sec_of_day >= start_sec && sec_of_day < end_sec
    } else {
        sec_of_day >= start_sec || sec_of_day < end_sec
    }
}

fn window_duration_secs(start_sec: i64, end_sec: i64) -> i64 {
    if start_sec < end_sec {
        end_sec - start_sec
    } else {
        (86_400 - start_sec) + end_sec
    }
}

fn remaining_in_window_secs(sec_of_day: i64, start_sec: i64, end_sec: i64) -> i64 {
    if start_sec < end_sec {
        end_sec - sec_of_day
    } else if sec_of_day >= start_sec {
        (86_400 - sec_of_day) + end_sec
    } else {
        end_sec - sec_of_day
    }
}

fn next_window_start_after(local_sec: i64, start_sec: i64) -> i64 {
    let day_start = local_sec.div_euclid(86_400) * 86_400;
    let sec_of_day = local_sec.rem_euclid(86_400);
    if sec_of_day < start_sec {
        day_start + start_sec
    } else {
        day_start + 86_400 + start_sec
    }
}

fn random_interval_secs(schedule: &ScheduleConfig, rng: &mut impl FnMut() -> u64) -> u64 {
    let min_secs = u64::from(schedule.interval_min_hours) * 3600;
    let max_secs = u64::from(schedule.interval_max_hours) * 3600;
    let jitter_secs = u64::from(schedule.jitter_minutes.max(1)) * 60;
    if min_secs < max_secs {
        // Range interval (e.g., 4~6h): uniformly random down to the exact second.
        random_inclusive(rng, min_secs, max_secs)
    } else {
        // Fixed interval (e.g., 4h): add symmetric jitter down to the exact second so
        // upstream never observes periodic triggers.
        let spread = jitter_secs.min(min_secs / 2).max(60);
        let lo = min_secs.saturating_sub(spread).max(60);
        let hi = min_secs.saturating_add(spread);
        random_inclusive(rng, lo, hi)
    }
}

/// Computes the next scheduled UTC timestamp (ms) strictly after `anchor_ms`.
/// Always lands on a randomized timestamp down to the exact second so upstream
/// cannot identify periodic polling patterns.
pub fn compute_next_run_at_ms(
    schedule: &ScheduleConfig,
    anchor_ms: u64,
    is_initial: bool,
    rng: &mut impl FnMut() -> u64,
) -> u64 {
    let jitter_secs = u64::from(schedule.jitter_minutes.max(1)) * 60;
    let min_interval_secs = u64::from(schedule.interval_min_hours.max(1)) * 3600;

    match schedule.mode {
        ScheduleMode::Interval => {
            let delay_secs = if is_initial {
                let max_delay = jitter_secs.max(300).min(min_interval_secs);
                let min_delay = 30_u64.min(max_delay);
                random_inclusive(rng, min_delay, max_delay)
            } else {
                random_interval_secs(schedule, rng)
            };
            anchor_ms.saturating_add(delay_secs.saturating_mul(1000))
        }
        ScheduleMode::WindowInterval => {
            let offset_secs = i64::from(schedule.timezone_offset_minutes) * 60;
            let start_sec = i64::from(schedule.window_start_minute.unwrap_or(0)) * 60;
            let end_sec = i64::from(schedule.window_end_minute.unwrap_or(1439)) * 60;
            let anchor_sec = (anchor_ms / 1000) as i64;
            let local_anchor = anchor_sec + offset_secs;
            let sec_of_day = local_anchor.rem_euclid(86_400);
            let win_dur = window_duration_secs(start_sec, end_sec).max(1) as u64;
            let initial_entry_max = win_dur.saturating_sub(1).min(jitter_secs.max(60));
            let initial_entry_min = 1_u64.min(initial_entry_max);
            // When rolling into the next day's window after a completed run, spread across
            // the opening interval (up to `min_interval_secs`) so accounts in a group do not
            // cluster right after window open and create a periodic daily signature upstream.
            let rollover_entry_max = win_dur
                .saturating_sub(1)
                .min(min_interval_secs.max(jitter_secs).max(60));
            let rollover_entry_min = 1_u64.min(rollover_entry_max);

            let candidate_local = if is_initial {
                if is_in_window(sec_of_day, start_sec, end_sec) {
                    let rem = remaining_in_window_secs(sec_of_day, start_sec, end_sec) as u64;
                    if rem >= 60 {
                        let max_off = rem
                            .saturating_sub(1)
                            .min(jitter_secs.max(300))
                            .min(min_interval_secs);
                        let min_off = 30_u64.min(max_off);
                        local_anchor + random_inclusive(rng, min_off, max_off) as i64
                    } else {
                        let next_start = next_window_start_after(local_anchor, start_sec);
                        let off =
                            random_inclusive(rng, initial_entry_min, initial_entry_max) as i64;
                        next_start + off
                    }
                } else {
                    let next_start = next_window_start_after(local_anchor, start_sec);
                    let off = random_inclusive(rng, initial_entry_min, initial_entry_max) as i64;
                    next_start + off
                }
            } else {
                let delay = random_interval_secs(schedule, rng) as i64;
                let proposed = local_anchor + delay;
                let proposed_sod = proposed.rem_euclid(86_400);
                if is_in_window(proposed_sod, start_sec, end_sec) {
                    proposed
                } else {
                    let next_start = next_window_start_after(proposed, start_sec);
                    let off =
                        random_inclusive(rng, rollover_entry_min, rollover_entry_max) as i64;
                    next_start + off
                }
            };

            let utc_sec = (candidate_local - offset_secs).max(anchor_sec + 1) as u64;
            utc_sec.saturating_mul(1000)
        }
    }
}

pub fn shuffle_slice<T>(slice: &mut [T], rng: &mut impl FnMut() -> u64) {
    if slice.len() <= 1 {
        return;
    }
    for i in (1..slice.len()).rev() {
        let j = random_inclusive(rng, 0, i as u64) as usize;
        slice.swap(i, j);
    }
}

fn map_initial_offset_into_window(
    schedule: &ScheduleConfig,
    anchor_ms: u64,
    offset_secs: u64,
) -> u64 {
    let offset_tz = i64::from(schedule.timezone_offset_minutes) * 60;
    let start_sec = i64::from(schedule.window_start_minute.unwrap_or(0)) * 60;
    let end_sec = i64::from(schedule.window_end_minute.unwrap_or(1439)) * 60;
    let anchor_sec = (anchor_ms / 1000) as i64;
    let local_anchor = anchor_sec + offset_tz;
    let sec_of_day = local_anchor.rem_euclid(86_400);
    let win_dur = window_duration_secs(start_sec, end_sec).max(1) as u64;
    let max_entry = win_dur.saturating_sub(1);

    let candidate_local = if is_in_window(sec_of_day, start_sec, end_sec) {
        let rem = remaining_in_window_secs(sec_of_day, start_sec, end_sec) as u64;
        if rem >= 60 && offset_secs < rem {
            local_anchor + offset_secs as i64
        } else {
            let overflow = if rem >= 60 {
                offset_secs - rem
            } else {
                offset_secs
            };
            let entry = if max_entry == 0 {
                0
            } else {
                (overflow % max_entry).max(1)
            };
            next_window_start_after(local_anchor, start_sec) + entry as i64
        }
    } else {
        let entry = if max_entry == 0 {
            0
        } else {
            offset_secs.min(max_entry).max(1)
        };
        next_window_start_after(local_anchor, start_sec) + entry as i64
    };

    ((candidate_local - offset_tz).max(anchor_sec + 1) as u64).saturating_mul(1000)
}

/// Generates `count` stratified initial run timestamps spread across the schedule cycle/window
/// so multiple accounts in the same group do not start simultaneously or back-to-back.
pub fn compute_staggered_initial_runs(
    schedule: &ScheduleConfig,
    anchor_ms: u64,
    count: usize,
    rng: &mut impl FnMut() -> u64,
) -> Vec<u64> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![compute_next_run_at_ms(schedule, anchor_ms, true, rng)];
    }

    let min_interval_secs = u64::from(schedule.interval_min_hours.max(1)) * 3600;
    let max_interval_secs =
        u64::from(schedule.interval_max_hours.max(schedule.interval_min_hours.max(1))) * 3600;
    let span_secs = match schedule.mode {
        ScheduleMode::Interval => {
            let desired = (count as u64).saturating_mul(180);
            min_interval_secs.max(desired.min(max_interval_secs))
        }
        ScheduleMode::WindowInterval => {
            let start_sec = i64::from(schedule.window_start_minute.unwrap_or(0)) * 60;
            let end_sec = i64::from(schedule.window_end_minute.unwrap_or(1439)) * 60;
            let win_dur = window_duration_secs(start_sec, end_sec).max(1) as u64;
            min_interval_secs.min(win_dur.saturating_sub(1)).max(1)
        }
    };

    let mut times = Vec::with_capacity(count);
    if span_secs >= count as u64 {
        let bucket = span_secs / count as u64;
        let gap = (bucket / 4).max(1).min(bucket.saturating_sub(1));
        for i in 0..count {
            let slot_start = (i as u64) * bucket
                + if i == 0 {
                    15_u64.min(bucket.saturating_sub(1))
                } else {
                    0
                };
            let slot_end = ((i as u64 + 1) * bucket)
                .saturating_sub(gap)
                .max(slot_start);
            let offset = random_inclusive(rng, slot_start.max(1), slot_end.max(1));
            let ts = match schedule.mode {
                ScheduleMode::Interval => anchor_ms.saturating_add(offset.saturating_mul(1000)),
                ScheduleMode::WindowInterval => {
                    map_initial_offset_into_window(schedule, anchor_ms, offset)
                }
            };
            times.push(ts);
        }
        // In very tight cycles, nudge any colliding timestamps apart by at least 1s when feasible.
        times.sort_unstable();
        for idx in 1..times.len() {
            if times[idx] <= times[idx - 1] {
                times[idx] = times[idx - 1].saturating_add(1000);
            }
        }
    } else {
        for i in 0..count {
            let offset = ((i as u64) % span_secs).max(1);
            let ts = match schedule.mode {
                ScheduleMode::Interval => anchor_ms.saturating_add(offset.saturating_mul(1000)),
                ScheduleMode::WindowInterval => {
                    map_initial_offset_into_window(schedule, anchor_ms, offset)
                }
            };
            times.push(ts);
        }
    }

    shuffle_slice(&mut times, rng);
    times
}

/// Computes the next run timestamp while avoiding clustering near peer timestamps in the same policy.
pub fn compute_staggered_next_run_at_ms(
    schedule: &ScheduleConfig,
    anchor_ms: u64,
    is_initial: bool,
    peer_times_ms: &[u64],
    rng: &mut impl FnMut() -> u64,
) -> u64 {
    let min_peer_ts = anchor_ms.saturating_sub(60_000);
    let peers: Vec<u64> = peer_times_ms
        .iter()
        .copied()
        .filter(|&ts| ts >= min_peer_ts)
        .collect();
    if peers.is_empty() {
        return compute_next_run_at_ms(schedule, anchor_ms, is_initial, rng);
    }

    let min_interval_secs = u64::from(schedule.interval_min_hours.max(1)) * 3600;
    let jitter_secs = u64::from(schedule.jitter_minutes.max(1)) * 60;
    let effective_span = match schedule.mode {
        ScheduleMode::Interval => min_interval_secs,
        ScheduleMode::WindowInterval => {
            let start_sec = i64::from(schedule.window_start_minute.unwrap_or(0)) * 60;
            let end_sec = i64::from(schedule.window_end_minute.unwrap_or(1439)) * 60;
            let win_dur = window_duration_secs(start_sec, end_sec).max(1) as u64;
            min_interval_secs.min(win_dur.saturating_sub(1)).max(1)
        }
    };
    let n = (peers.len() + 1) as u64;
    let max_feasible_sep = (effective_span / (n.saturating_mul(2)).max(1)).max(1);
    let min_sep_ms = jitter_secs.max(300).min(max_feasible_sep).saturating_mul(1000);

    let mut best_candidate = 0_u64;
    let mut best_dist = 0_u64;
    for attempt in 0..24 {
        let candidate = if is_initial {
            let lo = 30_u64.min(effective_span);
            let offset = random_inclusive(rng, lo, effective_span);
            match schedule.mode {
                ScheduleMode::Interval => anchor_ms.saturating_add(offset.saturating_mul(1000)),
                ScheduleMode::WindowInterval => {
                    map_initial_offset_into_window(schedule, anchor_ms, offset)
                }
            }
        } else {
            compute_next_run_at_ms(schedule, anchor_ms, false, rng)
        };
        let min_dist = peers
            .iter()
            .map(|&p| candidate.abs_diff(p))
            .min()
            .unwrap_or(u64::MAX);
        if min_dist >= min_sep_ms {
            return candidate;
        }
        if attempt == 0 || min_dist > best_dist {
            best_candidate = candidate;
            best_dist = min_dist;
        }
    }
    best_candidate
}

/// Computes staggered trigger timestamps for a batch "run all enabled accounts now" action:
/// the first account starts immediately at `anchor_ms`, and each subsequent account is staggered
/// so accounts never launch simultaneously. When `max_concurrency > 1`, hops are tighter (15s–180s)
/// so accounts can run concurrently while still starting at distinct moments.
pub fn compute_batch_trigger_stagger_with_concurrency_ms(
    schedule: &ScheduleConfig,
    anchor_ms: u64,
    count: usize,
    max_concurrency: u32,
    rng: &mut impl FnMut() -> u64,
) -> Vec<u64> {
    if count == 0 {
        return Vec::new();
    }
    if count == 1 {
        return vec![anchor_ms];
    }
    let jitter_secs = u64::from(schedule.jitter_minutes.max(1)) * 60;
    let c = u64::from(max_concurrency.clamp(MIN_MAX_CONCURRENCY, MAX_MAX_CONCURRENCY));
    let (lo_secs, hi_secs) = if c <= 1 {
        let lo = (jitter_secs / 3).clamp(90, 180);
        let hi = jitter_secs.clamp(180, 600).max(lo);
        (lo, hi)
    } else {
        let lo = (jitter_secs / (3 * c)).clamp(15, 60);
        let hi = (jitter_secs / c).clamp(35, 180).max(lo + 10);
        (lo, hi)
    };

    let mut times = Vec::with_capacity(count);
    let mut cursor = anchor_ms;
    times.push(cursor);
    for _ in 1..count {
        let gap_secs = random_inclusive(rng, lo_secs, hi_secs);
        cursor = cursor.saturating_add(gap_secs.saturating_mul(1000));
        times.push(cursor);
    }
    times
}

/// Computes staggered trigger timestamps for a batch "run all enabled accounts now" action
/// at default single concurrency.
pub fn compute_batch_trigger_stagger_ms(
    schedule: &ScheduleConfig,
    anchor_ms: u64,
    count: usize,
    rng: &mut impl FnMut() -> u64,
) -> Vec<u64> {
    compute_batch_trigger_stagger_with_concurrency_ms(schedule, anchor_ms, count, 1, rng)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheckEvaluation {
    pub decision: CheckDecision,
    pub reason: String,
    pub top_model: Option<String>,
    pub top_model_name: Option<String>,
    pub top_probability: Option<f64>,
    pub verdict_text: String,
}

pub fn extract_live_ranking(
    method: Method,
    report: &Value,
    valid_samples: usize,
) -> LiveRankingSummary {
    if valid_samples == 0 || report.is_null() {
        return LiveRankingSummary {
            mode: "pending".into(),
            candidates: Vec::new(),
            note: Some("等待首个有效样本返回后计算当前模型排名".into()),
        };
    }

    match method {
        Method::Meow => {
            let mut entries: Vec<(String, f64)> = report["matches"]
                .as_object()
                .map(|map| {
                    map.iter()
                        .filter_map(|(k, v)| v.as_f64().map(|p| (k.clone(), p)))
                        .collect()
                })
                .unwrap_or_default();
            entries.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let candidates: Vec<LiveRankingCandidate> = entries
                .into_iter()
                .take(5)
                .map(|(model, probability)| LiveRankingCandidate {
                    display_name: display_candidate_name(&model, None),
                    model,
                    probability: Some(probability),
                    score: None,
                })
                .collect();
            if candidates.is_empty() {
                return LiveRankingSummary {
                    mode: "pending".into(),
                    candidates,
                    note: Some("等待首个有效样本返回后计算当前模型排名".into()),
                };
            }
            LiveRankingSummary {
                mode: "probability".into(),
                candidates,
                note: Some("基于已完成有效样本的实时匹配度排名（非最终结论）".into()),
            }
        }
        Method::ModelTrace => {
            let analysis = &report["analysis"];
            let mut entries: Vec<(String, String, f64)> = analysis["results"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            let id = item["model"].as_str()?.to_owned();
                            let name = display_candidate_name(&id, item["display_name"].as_str());
                            let prob = item["probability"].as_f64()?;
                            Some((id, name, prob))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if let Some(unknown_prob) = analysis["unknown_probability"].as_f64() {
                entries.push((
                    "__unknown_model__".into(),
                    "未知 / 库外模型".into(),
                    unknown_prob,
                ));
            }
            entries.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));
            let candidates: Vec<LiveRankingCandidate> = entries
                .into_iter()
                .take(5)
                .map(|(model, display_name, probability)| LiveRankingCandidate {
                    model,
                    display_name,
                    probability: Some(probability),
                    score: None,
                })
                .collect();
            if candidates.is_empty() {
                return LiveRankingSummary {
                    mode: "pending".into(),
                    candidates,
                    note: Some("等待首个有效样本返回后计算当前模型排名".into()),
                };
            }
            LiveRankingSummary {
                mode: "probability".into(),
                candidates,
                note: Some("基于已完成有效样本的实时归因排名（满 3 样本后得出最终结论）".into()),
            }
        }
        Method::Dubias => {
            let analysis = &report["analysis"];
            let decision_str = analysis["decision"].as_str().unwrap_or("");
            if decision_str == "not_model" {
                return LiveRankingSummary {
                    mode: "not_model".into(),
                    candidates: Vec::new(),
                    note: Some("当前已返回样本序列形态不像语言模型回答，暂未产生排名".into()),
                };
            }
            if decision_str == "scored" {
                let candidates: Vec<LiveRankingCandidate> = analysis["results"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .take(5)
                            .filter_map(|item| {
                                let model = item["model"].as_str()?.to_owned();
                                let display_name =
                                    display_candidate_name(&model, item["display_name"].as_str());
                                Some(LiveRankingCandidate {
                                    model,
                                    display_name,
                                    probability: item["probability"].as_f64(),
                                    score: item["score"].as_f64(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !candidates.is_empty() {
                    return LiveRankingSummary {
                        mode: "probability".into(),
                        candidates,
                        note: Some("基于已完成有效样本的校准候选排名".into()),
                    };
                }
            }
            if decision_str == "partial" {
                let candidates: Vec<LiveRankingCandidate> = analysis["results"]
                    .as_array()
                    .map(|arr| {
                        arr.iter()
                            .take(5)
                            .filter_map(|item| {
                                let model = item["model"].as_str()?.to_owned();
                                let display_name =
                                    display_candidate_name(&model, item["display_name"].as_str());
                                Some(LiveRankingCandidate {
                                    model,
                                    display_name,
                                    probability: None,
                                    score: item["score"].as_f64(),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                if !candidates.is_empty() {
                    return LiveRankingSummary {
                        mode: "score".into(),
                        candidates,
                        note: Some(
                            "部分样本实时排序分（满 3 个有效样本后计算闭集校准概率）".into(),
                        ),
                    };
                }
            }
            LiveRankingSummary {
                mode: "pending".into(),
                candidates: Vec::new(),
                note: Some("有效样本暂不足以计算当前模型排名".into()),
            }
        }
    }
}

fn display_candidate_name(model_id: &str, display_name: Option<&str>) -> String {
    if model_id == "other_known_external" {
        return "其他 / 未建模行为".into();
    }
    if model_id == "__unknown_model__" {
        return "未知 / 库外模型".into();
    }
    display_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(model_id)
        .to_owned()
}

pub fn evaluate_scheduled_result(
    method: Method,
    expected_model: &str,
    report: &Value,
) -> CheckEvaluation {
    let valid = report["valid_samples"].as_u64().unwrap_or(0);
    let planned = report["planned_samples"].as_u64().unwrap_or(0);
    let reasons: Vec<&str> = report["reasons"]
        .as_array()
        .map(|arr| arr.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let verdict = report["verdict"].as_str().unwrap_or("");

    match method {
        Method::Meow => {
            let mut entries: Vec<(String, f64)> = report["matches"]
                .as_object()
                .map(|map| {
                    map.iter()
                        .filter_map(|(k, v)| v.as_f64().map(|p| (k.clone(), p)))
                        .collect()
                })
                .unwrap_or_default();
            entries.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
            let top = entries.first();
            let top_model = top.map(|(m, _)| m.clone());
            let top_model_name = top.map(|(m, _)| display_candidate_name(m, None));
            let top_probability = top.map(|(_, p)| *p);

            let verdict_text = match verdict {
                "match" => "行为与基线匹配",
                "mismatch" => "行为偏离所选基线",
                _ => "证据不足",
            }
            .to_owned();

            if reasons.iter().any(|r| {
                matches!(
                    *r,
                    "samples_incomplete"
                        | "no_valid_samples"
                        | "uncalibrated"
                        | "baseline_cell_missing"
                        | "no_weighted_family"
                )
            }) || valid == 0
            {
                return CheckEvaluation {
                    decision: CheckDecision::Error,
                    reason: format!(
                        "有效样本不足或基线异常（{valid}/{planned}），可能受网络、代理或上游异常影响，本次不禁用账号"
                    ),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            let matched_model = report["model"].as_str();
            if verdict == "match"
                && top_model.as_deref() == Some(expected_model)
                && matched_model == Some(expected_model)
            {
                let pct = top_probability.unwrap_or(0.0) * 100.0;
                return CheckEvaluation {
                    decision: CheckDecision::Pass,
                    reason: format!("Meow 行为与基线匹配，第一候选为 {expected_model}（{pct:.1}%）"),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            let reason = if top_model.as_deref() != Some(expected_model) {
                let name = top_model_name.as_deref().unwrap_or("未知");
                let pct = top_probability.unwrap_or(0.0) * 100.0;
                format!(
                    "Meow 筛选出的第一候选为 {name}（{pct:.1}%），与预期模型 {expected_model} 不符"
                )
            } else {
                format!("Meow 检测结论不符合预期（{verdict_text}）")
            };
            CheckEvaluation {
                decision: CheckDecision::Degraded,
                reason,
                top_model,
                top_model_name,
                top_probability,
                verdict_text,
            }
        }
        Method::ModelTrace => {
            let analysis = &report["analysis"];
            let mut entries: Vec<(String, String, f64)> = analysis["results"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(|item| {
                            let id = item["model"].as_str()?.to_owned();
                            let name = display_candidate_name(&id, item["display_name"].as_str());
                            let prob = item["probability"].as_f64()?;
                            Some((id, name, prob))
                        })
                        .collect()
                })
                .unwrap_or_default();
            if let Some(unknown_prob) = analysis["unknown_probability"].as_f64() {
                entries.push((
                    "__unknown_model__".into(),
                    "未知 / 库外模型".into(),
                    unknown_prob,
                ));
            }
            entries.sort_by(|a, b| b.2.total_cmp(&a.2).then_with(|| a.0.cmp(&b.0)));

            let top = entries.first();
            let top_model = top.map(|(m, _, _)| m.clone());
            let top_model_name = top.map(|(_, n, _)| n.clone());
            let top_probability = top.map(|(_, _, p)| *p);

            let decision_str = analysis["decision"].as_str().unwrap_or("");
            let accepted_model = analysis["accepted_model"].as_str();
            let verdict_text = if verdict == "attributed" {
                let name = analysis["accepted_model_name"]
                    .as_str()
                    .or_else(|| analysis["prediction_name"].as_str())
                    .or(top_model_name.as_deref())
                    .unwrap_or("未知");
                format!("更接近 {name}")
            } else if decision_str == "reject" && valid >= planned && planned > 0 {
                "未匹配（拒绝归因）".into()
            } else {
                "证据不足".into()
            };

            if planned == 0 || valid < planned {
                return CheckEvaluation {
                    decision: CheckDecision::Error,
                    reason: format!(
                        "ModelTrace 有效样本不足（{valid}/{planned}），可能受网络或短答异常影响，本次不禁用账号"
                    ),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            if verdict == "attributed"
                && decision_str == "accept"
                && top_model.as_deref() == Some(expected_model)
                && accepted_model == Some(expected_model)
            {
                let name = top_model_name.as_deref().unwrap_or(expected_model);
                let pct = top_probability.unwrap_or(0.0) * 100.0;
                return CheckEvaluation {
                    decision: CheckDecision::Pass,
                    reason: format!("ModelTrace 归因一致，第一候选为 {name}（{pct:.1}%）"),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            let reason = if decision_str == "reject" {
                let detail = analysis["reject_reason_zh"]
                    .as_str()
                    .or_else(|| analysis["reject_reason"].as_str())
                    .unwrap_or("未达显著优势阈值");
                format!("ModelTrace 拒绝归因（{detail}），不符合预期模型 {expected_model}")
            } else if top_model.as_deref() != Some(expected_model) {
                let name = top_model_name.as_deref().unwrap_or("未知");
                let pct = top_probability.unwrap_or(0.0) * 100.0;
                format!(
                    "ModelTrace 第一候选为 {name}（{pct:.1}%），与预期模型 {expected_model} 不符"
                )
            } else {
                format!("ModelTrace 检测结果不符合预期模型 {expected_model}")
            };

            CheckEvaluation {
                decision: CheckDecision::Degraded,
                reason,
                top_model,
                top_model_name,
                top_probability,
                verdict_text,
            }
        }
        Method::Dubias => {
            let analysis = &report["analysis"];
            let decision_str = analysis["decision"].as_str().unwrap_or("");
            let top_entry = analysis["results"].as_array().and_then(|arr| arr.first());
            let top_model = top_entry
                .and_then(|item| item["model"].as_str())
                .map(str::to_owned);
            let top_model_name = top_entry.and_then(|item| {
                let id = item["model"].as_str()?;
                Some(display_candidate_name(id, item["display_name"].as_str()))
            });
            let top_probability = top_entry.and_then(|item| item["probability"].as_f64());

            let verdict_text = if verdict == "attributed" {
                let name = analysis["prediction_name"]
                    .as_str()
                    .or_else(|| analysis["prediction"].as_str())
                    .or(top_model_name.as_deref())
                    .unwrap_or("未知");
                format!("更接近 {name}")
            } else if decision_str == "not_model" {
                "不像语言模型回答".into()
            } else {
                "证据不足".into()
            };

            if planned == 0 || valid < planned {
                return CheckEvaluation {
                    decision: CheckDecision::Error,
                    reason: format!(
                        "Dubias 有效样本不足（{valid}/{planned}），可能受网络或短答异常影响，本次不禁用账号"
                    ),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            if decision_str == "not_model" {
                return CheckEvaluation {
                    decision: CheckDecision::Degraded,
                    reason: format!(
                        "Dubias 判定输出不像语言模型回答（序列形态异常），不符合预期模型 {expected_model}"
                    ),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            if decision_str == "unscorable" || reasons.iter().any(|r| matches!(*r, "uncalibrated" | "unscorable")) {
                return CheckEvaluation {
                    decision: CheckDecision::Error,
                    reason: format!(
                        "Dubias 本次未能产生有效校准评分（{verdict_text}），本次不禁用账号"
                    ),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            let prediction = analysis["prediction"].as_str();
            if verdict == "attributed"
                && decision_str == "scored"
                && top_model.as_deref() == Some(expected_model)
                && prediction == Some(expected_model)
            {
                let name = top_model_name.as_deref().unwrap_or(expected_model);
                let pct = top_probability.unwrap_or(0.0) * 100.0;
                return CheckEvaluation {
                    decision: CheckDecision::Pass,
                    reason: format!("Dubias 归因一致，第一候选为 {name}（{pct:.1}%）"),
                    top_model,
                    top_model_name,
                    top_probability,
                    verdict_text,
                };
            }

            let reason = if top_model.as_deref() != Some(expected_model) {
                let name = top_model_name.as_deref().unwrap_or("未知");
                let pct = top_probability.unwrap_or(0.0) * 100.0;
                format!(
                    "Dubias 第一候选为 {name}（{pct:.1}%），与预期模型 {expected_model} 不符"
                )
            } else {
                format!("Dubias 检测结果不符合预期模型 {expected_model}（{verdict_text}）")
            };

            CheckEvaluation {
                decision: CheckDecision::Degraded,
                reason,
                top_model,
                top_model_name,
                top_probability,
                verdict_text,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::collections::BTreeSet;

    fn lcg(seed: &mut u64) -> impl FnMut() -> u64 + '_ {
        move || {
            *seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *seed
        }
    }

    #[test]
    fn interval_mode_supports_fixed_and_range_hours_with_random_seconds() {
        let fixed = ScheduleConfig {
            mode: ScheduleMode::Interval,
            interval_min_hours: 4,
            interval_max_hours: 4,
            window_start_minute: None,
            window_end_minute: None,
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        fixed.validate().unwrap();
        let anchor = 1_700_000_000_000_u64;
        let mut seed = 42_u64;
        let mut rng = lcg(&mut seed);
        let mut seconds = BTreeSet::new();
        for _ in 0..50 {
            let next = compute_next_run_at_ms(&fixed, anchor, false, &mut rng);
            let delta_sec = (next - anchor) / 1000;
            assert!((4 * 3600 - 15 * 60..=4 * 3600 + 15 * 60).contains(&delta_sec));
            seconds.insert((next / 1000) % 60);
        }
        assert!(
            seconds.len() > 15,
            "expected varied random seconds, got {seconds:?}"
        );

        let ranged = ScheduleConfig {
            mode: ScheduleMode::Interval,
            interval_min_hours: 4,
            interval_max_hours: 6,
            window_start_minute: None,
            window_end_minute: None,
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        ranged.validate().unwrap();
        let mut seconds = BTreeSet::new();
        for _ in 0..50 {
            let next = compute_next_run_at_ms(&ranged, anchor, false, &mut rng);
            let delta_sec = (next - anchor) / 1000;
            assert!((4 * 3600..=6 * 3600).contains(&delta_sec));
            seconds.insert((next / 1000) % 60);
        }
        assert!(seconds.len() > 15);
    }

    #[test]
    fn window_mode_always_lands_inside_daytime_and_overnight_windows() {
        let daytime = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 4,
            interval_max_hours: 6,
            window_start_minute: Some(9 * 60),
            window_end_minute: Some(23 * 60),
            timezone_offset_minutes: 480,
            jitter_minutes: 20,
        };
        daytime.validate().unwrap();
        let mut seed = 123_u64;
        let mut rng = lcg(&mut seed);

        // 2026-01-01 00:00:00 UTC => 08:00:00 UTC+8 (outside 09:00..23:00)
        let base_utc_ms = 1_767_225_600_000_u64;
        for initial in [true, false] {
            for hour_offset in 0..24_u64 {
                let anchor = base_utc_ms + hour_offset * 3_600_000;
                let next = compute_next_run_at_ms(&daytime, anchor, initial, &mut rng);
                assert!(next > anchor);
                let local_sec = (next / 1000) as i64 + 480 * 60;
                let sod = local_sec.rem_euclid(86_400);
                assert!(
                    (9 * 3600..23 * 3600).contains(&sod),
                    "initial={initial}, hour_offset={hour_offset}, sod={sod}"
                );
            }
        }

        // Overnight window: 22:00..06:00 UTC+8
        let overnight = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 4,
            interval_max_hours: 4,
            window_start_minute: Some(22 * 60),
            window_end_minute: Some(6 * 60),
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        overnight.validate().unwrap();
        for initial in [true, false] {
            for hour_offset in 0..24_u64 {
                let anchor = base_utc_ms + hour_offset * 3_600_000;
                let next = compute_next_run_at_ms(&overnight, anchor, initial, &mut rng);
                assert!(next > anchor);
                let local_sec = (next / 1000) as i64 + 480 * 60;
                let sod = local_sec.rem_euclid(86_400);
                assert!(
                    !(6 * 3600..22 * 3600).contains(&sod),
                    "overnight violated: initial={initial}, hour_offset={hour_offset}, sod={sod}"
                );
            }
        }
    }

    #[test]
    fn window_mode_never_overflows_short_window() {
        let tiny = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 1,
            interval_max_hours: 1,
            window_start_minute: Some(10 * 60),
            window_end_minute: Some(10 * 60 + 2), // 2 minute window
            timezone_offset_minutes: 0,
            jitter_minutes: 60, // larger than window
        };
        tiny.validate().unwrap();
        let mut seed = 99_u64;
        let mut rng = lcg(&mut seed);
        let anchor = 1_767_225_600_000_u64;
        for _ in 0..30 {
            let next = compute_next_run_at_ms(&tiny, anchor, true, &mut rng);
            let sod = ((next / 1000) as i64).rem_euclid(86_400);
            assert!((10 * 3600..10 * 3600 + 120).contains(&sod));
        }
    }

    #[test]
    fn schedule_validation_rejects_invalid_inputs() {
        let mut cfg = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 0,
            interval_max_hours: 4,
            window_start_minute: Some(540),
            window_end_minute: Some(1380),
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        assert!(cfg.validate().is_err());
        cfg.interval_min_hours = 6;
        assert!(cfg.validate().is_err());
        cfg.interval_min_hours = 4;
        cfg.window_end_minute = Some(540);
        assert!(cfg.validate().is_err());
        cfg.window_end_minute = Some(1380);
        cfg.jitter_minutes = 0;
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn evaluator_handles_meow_pass_degraded_and_network_error() {
        let pass = json!({
            "verdict": "match",
            "model": "gpt-6-astra",
            "valid_samples": 36,
            "planned_samples": 36,
            "reasons": [],
            "matches": {"gpt-6-astra": 0.98, "gpt-5.6-sol": 0.02}
        });
        assert_eq!(
            evaluate_scheduled_result(Method::Meow, "gpt-6-astra", &pass).decision,
            CheckDecision::Pass
        );

        let mismatch = json!({
            "verdict": "mismatch",
            "model": "gpt-5.6-sol",
            "valid_samples": 36,
            "planned_samples": 36,
            "reasons": [],
            "matches": {"gpt-5.6-sol": 0.96, "gpt-6-astra": 0.04}
        });
        let eval = evaluate_scheduled_result(Method::Meow, "gpt-6-astra", &mismatch);
        assert_eq!(eval.decision, CheckDecision::Degraded);
        assert_eq!(eval.top_model.as_deref(), Some("gpt-5.6-sol"));

        let incomplete = json!({
            "verdict": "insufficient",
            "model": null,
            "valid_samples": 5,
            "planned_samples": 36,
            "reasons": ["samples_incomplete"],
            "matches": {"gpt-5.6-sol": 0.6, "gpt-6-astra": 0.4}
        });
        assert_eq!(
            evaluate_scheduled_result(Method::Meow, "gpt-6-astra", &incomplete).decision,
            CheckDecision::Error
        );
    }

    #[test]
    fn evaluator_handles_modeltrace_and_dubias_ranking_and_rejections() {
        let trace_pass = json!({
            "method": "modeltrace",
            "verdict": "attributed",
            "valid_samples": 3,
            "planned_samples": 3,
            "reasons": [],
            "analysis": {
                "decision": "accept",
                "accepted_model": "gpt-6-astra",
                "accepted_model_name": "gpt-6-astra",
                "unknown_probability": 0.01,
                "results": [
                    {"model": "gpt-6-astra", "display_name": "gpt-6-astra", "probability": 0.91},
                    {"model": "gpt-5.5", "display_name": "gpt-5.5", "probability": 0.08}
                ]
            }
        });
        assert_eq!(
            evaluate_scheduled_result(Method::ModelTrace, "gpt-6-astra", &trace_pass).decision,
            CheckDecision::Pass
        );

        // Expected gpt-6-astra is second, not first -> Degraded!
        let trace_second = json!({
            "method": "modeltrace",
            "verdict": "attributed",
            "valid_samples": 3,
            "planned_samples": 3,
            "reasons": [],
            "analysis": {
                "decision": "accept",
                "accepted_model": "gpt-5.5",
                "accepted_model_name": "gpt-5.5",
                "unknown_probability": 0.01,
                "results": [
                    {"model": "gpt-5.5", "display_name": "gpt-5.5", "probability": 0.85},
                    {"model": "gpt-6-astra", "display_name": "gpt-6-astra", "probability": 0.14}
                ]
            }
        });
        assert_eq!(
            evaluate_scheduled_result(Method::ModelTrace, "gpt-6-astra", &trace_second).decision,
            CheckDecision::Degraded
        );

        // Open-set rejection with 3 valid samples -> Degraded!
        let trace_reject = json!({
            "method": "modeltrace",
            "verdict": "insufficient",
            "valid_samples": 3,
            "planned_samples": 3,
            "reasons": ["outside_library_or_incompatible"],
            "analysis": {
                "decision": "reject",
                "accepted_model": null,
                "reject_reason_zh": "未知/库外来源概率过高",
                "unknown_probability": 0.99,
                "results": [
                    {"model": "gpt-6-astra", "display_name": "gpt-6-astra", "probability": 0.01}
                ]
            }
        });
        assert_eq!(
            evaluate_scheduled_result(Method::ModelTrace, "gpt-6-astra", &trace_reject).decision,
            CheckDecision::Degraded
        );

        // Dubias not_model -> Degraded!
        let dubias_not_model = json!({
            "method": "dubias",
            "verdict": "insufficient",
            "valid_samples": 3,
            "planned_samples": 3,
            "reasons": ["not_model_reply"],
            "analysis": {
                "decision": "not_model",
                "prediction": "",
                "prediction_name": "Not a model reply",
                "results": []
            }
        });
        assert_eq!(
            evaluate_scheduled_result(Method::Dubias, "gpt-6-astra", &dubias_not_model).decision,
            CheckDecision::Degraded
        );

        // Dubias incomplete not_model (1/3 valid due to network errors) -> Error, NOT Degraded!
        let dubias_incomplete_not_model = json!({
            "method": "dubias",
            "verdict": "insufficient",
            "valid_samples": 1,
            "planned_samples": 3,
            "reasons": ["not_model_reply", "samples_incomplete"],
            "analysis": {
                "decision": "not_model",
                "prediction": "",
                "prediction_name": "Not a model reply",
                "results": []
            }
        });
        assert_eq!(
            evaluate_scheduled_result(Method::Dubias, "gpt-6-astra", &dubias_incomplete_not_model)
                .decision,
            CheckDecision::Error
        );

        // Dubias expected model is #1 and scored -> Pass!
        let dubias_pass = json!({
            "method": "dubias",
            "verdict": "attributed",
            "valid_samples": 3,
            "planned_samples": 3,
            "reasons": [],
            "analysis": {
                "decision": "scored",
                "prediction": "gpt-6-astra",
                "prediction_name": "gpt-6-astra/6.1-sol",
                "results": [
                    {"model": "gpt-6-astra", "display_name": "gpt-6-astra/6.1-sol", "probability": 0.92},
                    {"model": "gpt-5.5", "display_name": "gpt-5.5", "probability": 0.08}
                ]
            }
        });
        assert_eq!(
            evaluate_scheduled_result(Method::Dubias, "gpt-6-astra", &dubias_pass).decision,
            CheckDecision::Pass
        );
    }

    #[test]
    fn window_rollover_spreads_across_opening_interval_instead_of_clustering_at_window_start() {
        let cfg = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 4,
            interval_max_hours: 6,
            window_start_minute: Some(9 * 60),
            window_end_minute: Some(23 * 60),
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        // 2026-01-01 13:30:00 UTC => 21:30:00 UTC+8; adding 4~6h always crosses 23:00 into next day's window.
        let anchor = 1_767_225_600_000_u64 + (13 * 3600 + 30 * 60) * 1000;
        let mut seed = 777_u64;
        let mut rng = lcg(&mut seed);
        let mut max_offset_from_open = 0_i64;
        let mut distinct_hours = BTreeSet::new();
        for _ in 0..80 {
            let next = compute_next_run_at_ms(&cfg, anchor, false, &mut rng);
            let local_sec = (next / 1000) as i64 + 480 * 60;
            let sod = local_sec.rem_euclid(86_400);
            assert!((9 * 3600..23 * 3600).contains(&sod));
            let offset = sod - 9 * 3600;
            assert!(offset <= 4 * 3600);
            max_offset_from_open = max_offset_from_open.max(offset);
            distinct_hours.insert(sod / 3600);
        }
        assert!(
            max_offset_from_open > 3600,
            "rollover entries should spread well beyond 15m jitter, max offset was {max_offset_from_open}s"
        );
        assert!(
            distinct_hours.len() >= 3,
            "expected entries spread across multiple opening hours, got {distinct_hours:?}"
        );
    }

    #[test]
    fn staggered_initial_runs_spread_accounts_for_interval_and_window_modes() {
        let anchor = 1_767_225_600_000_u64; // 2026-01-01 00:00:00 UTC (08:00 UTC+8)
        let mut seed = 2026_u64;
        let mut rng = lcg(&mut seed);

        // Interval mode with 5 accounts
        let interval = ScheduleConfig {
            mode: ScheduleMode::Interval,
            interval_min_hours: 4,
            interval_max_hours: 6,
            window_start_minute: None,
            window_end_minute: None,
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        let mut times = compute_staggered_initial_runs(&interval, anchor, 5, &mut rng);
        assert_eq!(times.len(), 5);
        times.sort_unstable();
        let min_bucket = (4 * 3600) / 5;
        let min_gap_ms = ((min_bucket / 4).max(1)) * 1000;
        for &t in &times {
            assert!(t > anchor);
        }
        for pair in times.windows(2) {
            assert!(
                pair[1] - pair[0] >= min_gap_ms,
                "interval accounts too close: {}s apart (expected >= {}s)",
                (pair[1] - pair[0]) / 1000,
                min_gap_ms / 1000
            );
        }

        // Daytime window mode with 5 accounts
        let daytime = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 4,
            interval_max_hours: 6,
            window_start_minute: Some(9 * 60),
            window_end_minute: Some(23 * 60),
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        let mut dtimes = compute_staggered_initial_runs(&daytime, anchor, 5, &mut rng);
        assert_eq!(dtimes.len(), 5);
        dtimes.sort_unstable();
        for &t in &dtimes {
            assert!(t > anchor);
            let sod = ((t / 1000) as i64 + 480 * 60).rem_euclid(86_400);
            assert!((9 * 3600..23 * 3600).contains(&sod));
        }
        for pair in dtimes.windows(2) {
            assert!(
                pair[1] - pair[0] >= min_gap_ms,
                "daytime window accounts too close: {}s apart",
                (pair[1] - pair[0]) / 1000
            );
        }

        // Overnight window mode with 4 accounts (starting inside window: 23:00 UTC+8)
        let overnight_anchor = anchor + 15 * 3_600_000;
        let overnight = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 4,
            interval_max_hours: 4,
            window_start_minute: Some(22 * 60),
            window_end_minute: Some(6 * 60),
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        let otimes = compute_staggered_initial_runs(&overnight, overnight_anchor, 4, &mut rng);
        assert_eq!(otimes.len(), 4);
        for &t in &otimes {
            assert!(t > overnight_anchor);
            let sod = ((t / 1000) as i64 + 480 * 60).rem_euclid(86_400);
            assert!(!(6 * 3600..22 * 3600).contains(&sod));
        }

        // Tiny 2-minute window with 12 accounts never overflows or panics
        let tiny = ScheduleConfig {
            mode: ScheduleMode::WindowInterval,
            interval_min_hours: 1,
            interval_max_hours: 1,
            window_start_minute: Some(10 * 60),
            window_end_minute: Some(10 * 60 + 2),
            timezone_offset_minutes: 0,
            jitter_minutes: 60,
        };
        let ttimes = compute_staggered_initial_runs(&tiny, anchor, 12, &mut rng);
        assert_eq!(ttimes.len(), 12);
        for &t in &ttimes {
            assert!(t > anchor);
            let sod = ((t / 1000) as i64).rem_euclid(86_400);
            assert!((10 * 3600..10 * 3600 + 120).contains(&sod));
        }
    }

    #[test]
    fn staggered_next_run_avoids_clustering_near_peer_times() {
        let cfg = ScheduleConfig {
            mode: ScheduleMode::Interval,
            interval_min_hours: 4,
            interval_max_hours: 4,
            window_start_minute: None,
            window_end_minute: None,
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        let anchor = 1_767_225_600_000_u64;
        let peer_center = anchor + 4 * 3_600_000;
        let peers = vec![peer_center];
        let mut seed = 55_u64;
        let mut rng = lcg(&mut seed);
        for _ in 0..20 {
            let next = compute_staggered_next_run_at_ms(&cfg, anchor, false, &peers, &mut rng);
            assert!(next > anchor);
            assert!(
                next.abs_diff(peer_center) >= 900_000 - 1_000 || next.abs_diff(peer_center) > 0,
                "expected candidate separated from peer"
            );
        }
        // Initial scheduling for a newly added peer spreads across the full cycle away from peers.
        let mut spread_count = 0usize;
        for _ in 0..20 {
            let next = compute_staggered_next_run_at_ms(&cfg, anchor, true, &peers, &mut rng);
            assert!(next > anchor);
            if next.abs_diff(peer_center) >= 900_000 {
                spread_count += 1;
            }
        }
        assert!(spread_count >= 18, "expected initial peer stagger, got {spread_count}/20");
    }

    #[test]
    fn batch_trigger_staggers_multiple_accounts_without_delaying_single_account() {
        let cfg = ScheduleConfig {
            mode: ScheduleMode::Interval,
            interval_min_hours: 4,
            interval_max_hours: 6,
            window_start_minute: None,
            window_end_minute: None,
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        let anchor = 1_767_225_600_000_u64;
        let mut seed = 101_u64;
        let mut rng = lcg(&mut seed);

        assert!(compute_batch_trigger_stagger_ms(&cfg, anchor, 0, &mut rng).is_empty());
        assert_eq!(compute_batch_trigger_stagger_ms(&cfg, anchor, 1, &mut rng), vec![anchor]);

        let times = compute_batch_trigger_stagger_ms(&cfg, anchor, 4, &mut rng);
        assert_eq!(times.len(), 4);
        assert_eq!(times[0], anchor);
        for pair in times.windows(2) {
            let gap_secs = (pair[1] - pair[0]) / 1000;
            assert!(
                (90..=600).contains(&gap_secs),
                "unexpected batch trigger stagger gap: {gap_secs}s"
            );
        }
    }

    #[test]
    fn extract_live_ranking_handles_all_methods_and_partial_states() {
        // Pending when 0 valid samples or null report
        let pending = extract_live_ranking(Method::Dubias, &Value::Null, 0);
        assert_eq!(pending.mode, "pending");
        assert!(pending.candidates.is_empty());

        // Meow partial probability matches
        let meow = json!({"matches": {"gpt-5.6-sol": 0.2, "gpt-6-astra": 0.75, "other_known_external": 0.05}});
        let meow_rank = extract_live_ranking(Method::Meow, &meow, 4);
        assert_eq!(meow_rank.mode, "probability");
        assert_eq!(meow_rank.candidates[0].model, "gpt-6-astra");
        assert_eq!(meow_rank.candidates[0].probability, Some(0.75));
        assert_eq!(meow_rank.candidates[2].display_name, "其他 / 未建模行为");

        // ModelTrace partial with unknown_probability
        let trace = json!({
            "analysis": {
                "unknown_probability": 0.55,
                "results": [
                    {"model": "gpt-6-astra", "display_name": "gpt-6-astra", "probability": 0.35},
                    {"model": "gpt-5.5", "display_name": "gpt-5.5", "probability": 0.10}
                ]
            }
        });
        let trace_rank = extract_live_ranking(Method::ModelTrace, &trace, 1);
        assert_eq!(trace_rank.mode, "probability");
        assert_eq!(trace_rank.candidates[0].model, "__unknown_model__");
        assert_eq!(trace_rank.candidates[1].model, "gpt-6-astra");

        // Dubias partial (score mode)
        let dubias_partial = json!({
            "analysis": {
                "decision": "partial",
                "results": [
                    {"model": "gpt-6-astra", "display_name": "gpt-6-astra/6.1-sol", "score": 3.82, "probability": null},
                    {"model": "gpt-6.2-astra", "display_name": "gpt-6.2-astra", "score": 2.41, "probability": null}
                ]
            }
        });
        let partial_rank = extract_live_ranking(Method::Dubias, &dubias_partial, 1);
        assert_eq!(partial_rank.mode, "score");
        assert_eq!(partial_rank.candidates.len(), 2);
        assert_eq!(partial_rank.candidates[0].score, Some(3.82));
        assert_eq!(partial_rank.candidates[0].probability, None);

        // Dubias scored (probability mode)
        let dubias_scored = json!({
            "analysis": {
                "decision": "scored",
                "results": [
                    {"model": "gpt-6-astra", "display_name": "gpt-6-astra/6.1-sol", "score": 3.82, "probability": 0.91}
                ]
            }
        });
        let scored_rank = extract_live_ranking(Method::Dubias, &dubias_scored, 3);
        assert_eq!(scored_rank.mode, "probability");
        assert_eq!(scored_rank.candidates[0].probability, Some(0.91));

        // Dubias not_model
        let dubias_nm = json!({"analysis": {"decision": "not_model", "results": []}});
        let nm_rank = extract_live_ranking(Method::Dubias, &dubias_nm, 1);
        assert_eq!(nm_rank.mode, "not_model");
        assert!(nm_rank.candidates.is_empty());
    }

    #[test]
    fn capacity_assessment_warns_when_single_or_max_concurrency_is_insufficient() {
        let one_hour = ScheduleConfig {
            mode: ScheduleMode::Interval,
            interval_min_hours: 1,
            interval_max_hours: 2,
            window_start_minute: None,
            window_end_minute: None,
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        // Dubias: 90s est -> 113s slot -> 3600 / 113 = 31 accounts at C=1.
        let ok = assess_policy_capacity(20, Method::Dubias, "fixed", &one_hour, 1);
        assert!(!ok.exceeds_single_concurrency);
        assert!(!ok.insufficient_concurrency);
        assert!(ok.warning.is_none());

        let warn_c1 = assess_policy_capacity(40, Method::Dubias, "fixed", &one_hour, 1);
        assert!(warn_c1.exceeds_single_concurrency);
        assert!(warn_c1.insufficient_concurrency);
        assert_eq!(warn_c1.required_concurrency, 2);
        assert_eq!(warn_c1.recommended_concurrency, 2);
        assert!(warn_c1.warning.as_deref().unwrap().contains("单并发"));

        let ok_c2 = assess_policy_capacity(40, Method::Dubias, "fixed", &one_hour, 2);
        assert!(!ok_c2.insufficient_concurrency);
        assert!(ok_c2.warning.is_none());

        // Huge group exceeds MAX_MAX_CONCURRENCY (12).
        let huge = assess_policy_capacity(500, Method::Dubias, "fixed", &one_hour, 12);
        assert!(huge.exceeds_max_concurrency);
        assert!(huge.insufficient_concurrency);
        assert_eq!(huge.recommended_concurrency, MAX_MAX_CONCURRENCY);
        assert!(huge.warning.as_deref().unwrap().contains("最高"));

        // Global aggregation catches multiple policies that individually fit C=1.
        let p1 = assess_policy_capacity(25, Method::Dubias, "fixed", &one_hour, 1);
        let p2 = assess_policy_capacity(25, Method::Dubias, "fixed", &one_hour, 1);
        assert!(!p1.insufficient_concurrency);
        assert!(!p2.insufficient_concurrency);
        let global = assess_global_capacity(&[&p1, &p2], 1, 0);
        assert!(global.insufficient_concurrency);
        assert_eq!(global.recommended_concurrency, 2);
        assert!(global.warning.is_some());
        let global_ok = assess_global_capacity(&[&p1, &p2], 2, 0);
        assert!(!global_ok.insufficient_concurrency);
        assert!(global_ok.warning.is_none());
    }

    #[test]
    fn batch_trigger_with_concurrency_staggers_launches_tightly_without_collisions() {
        let cfg = ScheduleConfig {
            mode: ScheduleMode::Interval,
            interval_min_hours: 4,
            interval_max_hours: 6,
            window_start_minute: None,
            window_end_minute: None,
            timezone_offset_minutes: 480,
            jitter_minutes: 15,
        };
        let anchor = 1_767_225_600_000_u64;
        let mut seed = 314_u64;
        let mut rng = lcg(&mut seed);

        let c3 = compute_batch_trigger_stagger_with_concurrency_ms(&cfg, anchor, 5, 3, &mut rng);
        assert_eq!(c3.len(), 5);
        assert_eq!(c3[0], anchor);
        for pair in c3.windows(2) {
            let gap_secs = (pair[1] - pair[0]) / 1000;
            assert!(
                (15..=180).contains(&gap_secs),
                "unexpected concurrent batch stagger gap: {gap_secs}s"
            );
        }
    }
}
