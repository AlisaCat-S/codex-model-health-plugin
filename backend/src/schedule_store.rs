use crate::{
    domain::SLOTS,
    host, invalid, now_ms,
    schedule::{
        ActiveScheduledCheck, CheckDecision, CheckLogIndexEntry, CheckLogRecord,
        DEFAULT_RETENTION_DAYS, MAX_MAX_CONCURRENCY, MonitorSettings, SchedulePolicy,
    },
};
use gateway_plugin_sdk::{ErrorCode, PluginFault, client::HostClient};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const SCHEDULES_NS: &str = "schedules";
pub const LOGS_NS: &str = "schedule_logs";

pub const RUNS_LIMIT_BYTES: u64 = 4_194_304;
pub const SCHEDULES_LIMIT_BYTES: u64 = 4_194_304;
pub const LOGS_LIMIT_BYTES: u64 = 16_777_216;

const SETTINGS_KEY: &str = "settings";
const ACTIVE_CHECK_KEY: &str = "active-check";
const INDEX_META_KEY: &str = "index-meta";
pub const MAX_ENTRIES_PER_SHARD: usize = 100;
pub const MAX_SHARD_BYTES: usize = 180_000;
const MAX_LOG_RECORDS: u64 = 9_500;
const MAX_LOG_BYTES: u64 = 14 * 1024 * 1024;
const MS_PER_DAY: u64 = 86_400_000;

fn policy_key(id: &str) -> String {
    format!("policy-{id}")
}

fn shard_key(id: u64) -> String {
    format!("shard-{id}")
}

fn log_key(id: &str) -> String {
    format!("log-{id}")
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexMeta {
    pub kind: String,
    pub shard_ids: Vec<u64>,
    pub next_shard_id: u64,
    pub total_records: u64,
    pub total_log_bytes: u64,
    pub index_bytes: u64,
    pub updated_at: u64,
}

impl IndexMeta {
    fn empty(now: u64) -> Self {
        Self {
            kind: "index_meta".into(),
            shard_ids: Vec::new(),
            next_shard_id: 1,
            total_records: 0,
            total_log_bytes: 0,
            index_bytes: 0,
            updated_at: now,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct IndexShard {
    pub kind: String,
    pub shard_id: u64,
    pub entries: Vec<CheckLogIndexEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StorageStats {
    pub runs_bytes: u64,
    pub runs_records: u64,
    pub runs_limit_bytes: u64,
    pub schedules_bytes: u64,
    pub schedules_records: u64,
    pub schedules_limit_bytes: u64,
    pub logs_bytes: u64,
    pub logs_records: u64,
    pub logs_limit_bytes: u64,
    pub total_bytes: u64,
    pub total_records: u64,
    pub total_limit_bytes: u64,
    pub retention_days: u32,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LogFilter {
    #[serde(default)]
    pub policy_id: Option<String>,
    #[serde(default)]
    pub include_clones: bool,
    #[serde(default)]
    pub group_id: Option<String>,
    #[serde(default)]
    pub account_id: Option<String>,
    #[serde(default)]
    pub decision: Option<CheckDecision>,
    #[serde(default)]
    pub only_disabled: bool,
    #[serde(default)]
    pub page: Option<usize>,
    #[serde(default)]
    pub page_size: Option<usize>,
}

#[derive(Clone, Debug, Serialize)]
pub struct LogPage {
    pub items: Vec<CheckLogIndexEntry>,
    pub total: usize,
    pub page: usize,
    pub page_size: usize,
    pub total_pages: usize,
}

async fn delete_if_exists(
    host: &HostClient,
    namespace: &str,
    key: &str,
) -> Result<bool, PluginFault> {
    let existing = host::state_get::<serde_json::Value>(host, namespace, key).await?;
    let Some((_, version, _)) = existing else {
        return Ok(false);
    };
    host::state_delete(host, namespace, key, version).await
}

pub async fn load_settings(
    host: &HostClient,
) -> Result<Option<(MonitorSettings, u64, usize)>, PluginFault> {
    host::state_get(host, SCHEDULES_NS, SETTINGS_KEY).await
}

pub async fn load_or_default_settings(
    host: &HostClient,
) -> Result<(MonitorSettings, Option<u64>), PluginFault> {
    match load_settings(host).await? {
        Some((settings, version, _)) => Ok((settings, Some(version))),
        None => Ok((MonitorSettings::default_new(now_ms()), None)),
    }
}

pub async fn save_settings(
    host: &HostClient,
    settings: &MonitorSettings,
    version: Option<u64>,
) -> Result<u64, PluginFault> {
    let (next_ver, _) = host::state_put(host, SCHEDULES_NS, SETTINGS_KEY, settings, version).await?;
    Ok(next_ver)
}

pub async fn load_policy(
    host: &HostClient,
    id: &str,
) -> Result<Option<(SchedulePolicy, u64, usize)>, PluginFault> {
    host::state_get(host, SCHEDULES_NS, &policy_key(id)).await
}

pub async fn save_policy(
    host: &HostClient,
    policy: &SchedulePolicy,
    version: Option<u64>,
) -> Result<u64, PluginFault> {
    let (next_ver, _) =
        host::state_put(host, SCHEDULES_NS, &policy_key(&policy.id), policy, version).await?;
    Ok(next_ver)
}

pub async fn list_policies(
    host: &HostClient,
) -> Result<(MonitorSettings, Option<u64>, Vec<(SchedulePolicy, u64)>), PluginFault> {
    let (settings, settings_version, _, policies_with_bytes) =
        list_policies_with_bytes(host).await?;
    let policies = policies_with_bytes
        .into_iter()
        .map(|(p, v, _)| (p, v))
        .collect();
    Ok((settings, settings_version, policies))
}

pub async fn list_policies_with_bytes(
    host: &HostClient,
) -> Result<
    (
        MonitorSettings,
        Option<u64>,
        usize,
        Vec<(SchedulePolicy, u64, usize)>,
    ),
    PluginFault,
> {
    let (settings, settings_version, settings_bytes) = match load_settings(host).await? {
        Some((s, v, b)) => (s, Some(v), b),
        None => (MonitorSettings::default_new(now_ms()), None, 0),
    };
    let mut policies = Vec::with_capacity(settings.policy_ids.len());
    for id in &settings.policy_ids {
        if let Some((policy, version, bytes)) = load_policy(host, id).await? {
            policies.push((policy, version, bytes));
        }
    }
    Ok((settings, settings_version, settings_bytes, policies))
}

pub fn active_check_key(slot: usize) -> String {
    if slot == 0 {
        ACTIVE_CHECK_KEY.into()
    } else {
        format!("{ACTIVE_CHECK_KEY}-{slot}")
    }
}

pub async fn load_active_check_slot(
    host: &HostClient,
    slot: usize,
) -> Result<Option<(ActiveScheduledCheck, u64, usize)>, PluginFault> {
    host::state_get(host, SCHEDULES_NS, &active_check_key(slot)).await
}

pub async fn save_active_check_slot(
    host: &HostClient,
    slot: usize,
    check: &ActiveScheduledCheck,
    version: Option<u64>,
) -> Result<u64, PluginFault> {
    let (next_ver, _) =
        host::state_put(host, SCHEDULES_NS, &active_check_key(slot), check, version).await?;
    Ok(next_ver)
}

pub async fn clear_active_check_slot(host: &HostClient, slot: usize) -> Result<bool, PluginFault> {
    delete_if_exists(host, SCHEDULES_NS, &active_check_key(slot)).await
}

pub async fn list_active_checks(
    host: &HostClient,
    slot_count: usize,
) -> Result<Vec<(usize, ActiveScheduledCheck, u64, usize)>, PluginFault> {
    let limit = slot_count.clamp(1, MAX_MAX_CONCURRENCY as usize);
    let mut active = Vec::new();
    for slot in 0..limit {
        if let Some((check, version, bytes)) = load_active_check_slot(host, slot).await? {
            active.push((slot, check, version, bytes));
        }
    }
    Ok(active)
}

async fn load_index_meta(
    host: &HostClient,
) -> Result<Option<(IndexMeta, u64, usize)>, PluginFault> {
    host::state_get(host, LOGS_NS, INDEX_META_KEY).await
}

async fn load_shard(
    host: &HostClient,
    id: u64,
) -> Result<Option<(IndexShard, u64, usize)>, PluginFault> {
    host::state_get(host, LOGS_NS, &shard_key(id)).await
}

pub async fn load_all_log_entries(host: &HostClient) -> Result<Vec<CheckLogIndexEntry>, PluginFault> {
    let Some((meta, _, _)) = load_index_meta(host).await? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::with_capacity(meta.total_records as usize);
    for shard_id in &meta.shard_ids {
        if let Some((shard, _, _)) = load_shard(host, *shard_id).await? {
            entries.extend(shard.entries);
        }
    }
    entries.sort_by(|a, b| b.finished_at.cmp(&a.finished_at).then_with(|| b.id.cmp(&a.id)));
    Ok(entries)
}

pub async fn query_logs(
    host: &HostClient,
    filter: &LogFilter,
    resolved_policy_ids: Option<&BTreeSet<String>>,
) -> Result<LogPage, PluginFault> {
    let page_size = filter.page_size.unwrap_or(30).clamp(1, 200);
    let page = filter.page.unwrap_or(1).max(1);
    let all = load_all_log_entries(host).await?;
    let filtered: Vec<CheckLogIndexEntry> = all
        .into_iter()
        .filter(|entry| {
            if let Some(allowed) = resolved_policy_ids {
                if !allowed.contains(&entry.policy_id) {
                    return false;
                }
            } else if let Some(pid) = &filter.policy_id
                && !pid.is_empty()
                && &entry.policy_id != pid
            {
                return false;
            }
            if let Some(gid) = &filter.group_id
                && !gid.is_empty()
                && entry.group_id.as_deref() != Some(gid.as_str())
            {
                return false;
            }
            if let Some(aid) = &filter.account_id
                && !aid.is_empty()
                && &entry.account_id != aid
            {
                return false;
            }
            if let Some(decision) = filter.decision
                && entry.decision != decision
            {
                return false;
            }
            if filter.only_disabled
                && !matches!(
                    entry.action_taken,
                    crate::schedule::ActionTaken::Disabled
                        | crate::schedule::ActionTaken::DisableFailed
                )
            {
                return false;
            }
            true
        })
        .collect();
    let total = filtered.len();
    let total_pages = if total == 0 {
        1
    } else {
        total.div_ceil(page_size)
    };
    let clamped_page = page.min(total_pages);
    let start = (clamped_page - 1) * page_size;
    let items = filtered
        .into_iter()
        .skip(start)
        .take(page_size)
        .collect();
    Ok(LogPage {
        items,
        total,
        page: clamped_page,
        page_size,
        total_pages,
    })
}

pub async fn get_log_detail(
    host: &HostClient,
    log_id: &str,
) -> Result<CheckLogRecord, PluginFault> {
    if log_id.is_empty()
        || log_id.len() > 100
        || !log_id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
    {
        return Err(invalid("日志 ID 格式错误"));
    }
    host::state_get::<CheckLogRecord>(host, LOGS_NS, &log_key(log_id))
        .await?
        .map(|(record, _, _)| record)
        .ok_or_else(|| PluginFault::new(ErrorCode::Unsupported, "检测日志不存在或已被清理"))
}

pub async fn remove_logs_matching<F>(host: &HostClient, predicate: F) -> Result<u64, PluginFault>
where
    F: Fn(&CheckLogIndexEntry) -> bool,
{
    let Some((mut meta, meta_version, _)) = load_index_meta(host).await? else {
        return Ok(0);
    };
    let mut removed_count: u64 = 0;
    let mut surviving_shards = Vec::with_capacity(meta.shard_ids.len());
    let mut total_records: u64 = 0;
    let mut total_log_bytes: u64 = 0;
    let mut index_bytes: u64 = 0;

    for shard_id in &meta.shard_ids {
        let Some((mut shard, shard_version, shard_bytes)) = load_shard(host, *shard_id).await? else {
            continue;
        };
        let mut removed = Vec::new();
        let mut kept = Vec::with_capacity(shard.entries.len());
        for entry in shard.entries.drain(..) {
            if predicate(&entry) {
                removed.push(entry);
            } else {
                kept.push(entry);
            }
        }
        if removed.is_empty() {
            surviving_shards.push(*shard_id);
            total_records += kept.len() as u64;
            total_log_bytes += kept.iter().map(|e| e.byte_size).sum::<u64>();
            index_bytes += shard_bytes as u64;
            continue;
        }
        for entry in &removed {
            let _ = delete_if_exists(host, LOGS_NS, &log_key(&entry.id)).await?;
            removed_count += 1;
        }
        if kept.is_empty() {
            let _ = host::state_delete(host, LOGS_NS, &shard_key(*shard_id), shard_version).await?;
        } else {
            shard.entries = kept;
            let (_, new_bytes) = host::state_put(
                host,
                LOGS_NS,
                &shard_key(*shard_id),
                &shard,
                Some(shard_version),
            )
            .await?;
            surviving_shards.push(*shard_id);
            total_records += shard.entries.len() as u64;
            total_log_bytes += shard.entries.iter().map(|e| e.byte_size).sum::<u64>();
            index_bytes += new_bytes as u64;
        }
    }

    if removed_count > 0 || surviving_shards != meta.shard_ids {
        meta.shard_ids = surviving_shards;
        meta.total_records = total_records;
        meta.total_log_bytes = total_log_bytes;
        meta.index_bytes = index_bytes;
        meta.updated_at = now_ms();
        let _ = host::state_put(host, LOGS_NS, INDEX_META_KEY, &meta, Some(meta_version)).await?;
    }
    Ok(removed_count)
}

pub fn expired_log_cutoff(retention_days: u32, now: u64) -> u64 {
    let retention_ms = u64::from(retention_days.max(1)).saturating_mul(MS_PER_DAY);
    now.saturating_sub(retention_ms)
}

pub async fn prune_expired_logs(
    host: &HostClient,
    retention_days: u32,
    now: u64,
) -> Result<u64, PluginFault> {
    let cutoff = expired_log_cutoff(retention_days, now);
    if cutoff == 0 {
        return Ok(0);
    }
    remove_logs_matching(host, |entry| entry.finished_at < cutoff).await
}

pub async fn append_log(
    host: &HostClient,
    record: &CheckLogRecord,
    retention_days: u32,
) -> Result<CheckLogIndexEntry, PluginFault> {
    let _ = prune_expired_logs(host, retention_days, record.finished_at).await?;

    let projected_log_bytes = serde_json::to_vec(record)
        .map_err(|_| invalid("检测日志编码失败"))?
        .len() as u64;
    let provisional_entry = record.to_index_entry(projected_log_bytes);
    let entry_bytes = serde_json::to_vec(&provisional_entry)
        .map_err(|_| invalid("检测日志索引编码失败"))?
        .len();

    // Ensure host record and byte quota headroom BEFORE writing the new log record,
    // accounting for both log bodies and index shards.
    if let Some((meta, _, _)) = load_index_meta(host).await? {
        let used_records = meta
            .total_records
            .saturating_add(meta.shard_ids.len() as u64)
            .saturating_add(2);
        let used_bytes = meta
            .total_log_bytes
            .saturating_add(meta.index_bytes)
            .saturating_add(projected_log_bytes)
            .saturating_add(entry_bytes as u64);
        if used_records >= MAX_LOG_RECORDS || used_bytes > MAX_LOG_BYTES {
            let mut all = load_all_log_entries(host).await?;
            // Sort oldest first so we evict the oldest records until under quota.
            all.sort_by(|a, b| a.finished_at.cmp(&b.finished_at).then_with(|| a.id.cmp(&b.id)));
            let mut evict_ids = BTreeSet::new();
            let mut projected_records = used_records;
            let mut projected_bytes = used_bytes;
            for old in &all {
                if projected_records < MAX_LOG_RECORDS && projected_bytes <= MAX_LOG_BYTES {
                    break;
                }
                evict_ids.insert(old.id.clone());
                projected_records = projected_records.saturating_sub(1);
                projected_bytes = projected_bytes.saturating_sub(old.byte_size);
            }
            if !evict_ids.is_empty() {
                let _ = remove_logs_matching(host, |e| evict_ids.contains(&e.id)).await?;
            }
        }
    }

    let (_, log_bytes_usize) =
        host::state_put(host, LOGS_NS, &log_key(&record.id), record, None).await?;
    let log_bytes = log_bytes_usize as u64;
    let entry = record.to_index_entry(log_bytes);

    let (mut meta, meta_version) = match load_index_meta(host).await? {
        Some((meta, ver, _)) => (meta, Some(ver)),
        None => (IndexMeta::empty(now_ms()), None),
    };

    let mut appended = false;
    if let Some(&last_id) = meta.shard_ids.last()
        && let Some((mut shard, shard_ver, old_bytes)) = load_shard(host, last_id).await?
        && shard.entries.len() < MAX_ENTRIES_PER_SHARD
        && old_bytes.saturating_add(entry_bytes).saturating_add(64) <= MAX_SHARD_BYTES
    {
        shard.entries.push(entry.clone());
        let (_, new_bytes) = host::state_put(
            host,
            LOGS_NS,
            &shard_key(last_id),
            &shard,
            Some(shard_ver),
        )
        .await?;
        meta.index_bytes = meta
            .index_bytes
            .saturating_sub(old_bytes as u64)
            .saturating_add(new_bytes as u64);
        appended = true;
    }

    if !appended {
        let new_id = meta.next_shard_id;
        meta.next_shard_id = meta.next_shard_id.saturating_add(1);
        let shard = IndexShard {
            kind: "index_shard".into(),
            shard_id: new_id,
            entries: vec![entry.clone()],
        };
        let (_, new_bytes) =
            host::state_put(host, LOGS_NS, &shard_key(new_id), &shard, None).await?;
        meta.shard_ids.push(new_id);
        meta.index_bytes = meta.index_bytes.saturating_add(new_bytes as u64);
    }

    meta.total_records = meta.total_records.saturating_add(1);
    meta.total_log_bytes = meta.total_log_bytes.saturating_add(log_bytes);
    meta.updated_at = now_ms();
    let _ = host::state_put(host, LOGS_NS, INDEX_META_KEY, &meta, meta_version).await?;
    Ok(entry)
}

pub async fn delete_policy_and_logs(
    host: &HostClient,
    policy_id: &str,
) -> Result<u64, PluginFault> {
    let (mut settings, settings_version) = load_or_default_settings(host).await?;
    let before = settings.policy_ids.len();
    settings.policy_ids.retain(|id| id != policy_id);
    if settings.policy_ids.len() == before {
        return Err(PluginFault::new(ErrorCode::Unsupported, "定时检测策略不存在"));
    }
    settings.updated_at = now_ms();
    save_settings(host, &settings, settings_version).await?;
    let _ = delete_if_exists(host, SCHEDULES_NS, &policy_key(policy_id)).await?;
    for slot in 0..MAX_MAX_CONCURRENCY as usize {
        if let Some((active, version, _)) = load_active_check_slot(host, slot).await?
            && active.policy_id == policy_id
        {
            let _ = host::state_delete(host, SCHEDULES_NS, &active_check_key(slot), version).await?;
        }
    }
    remove_logs_matching(host, |entry| entry.policy_id == policy_id).await
}

pub async fn storage_stats(host: &HostClient) -> Result<StorageStats, PluginFault> {
    let mut schedules_bytes: u64 = 0;
    let mut schedules_records: u64 = 0;
    let mut retention_days = DEFAULT_RETENTION_DAYS;
    if let Some((settings, _, bytes)) = load_settings(host).await? {
        retention_days = settings.retention_days;
        schedules_bytes += bytes as u64;
        schedules_records += 1;
        for id in &settings.policy_ids {
            if let Some(pbytes) =
                host::read_raw_bytes(host, SCHEDULES_NS, &policy_key(id)).await?
            {
                schedules_bytes += pbytes as u64;
                schedules_records += 1;
            }
        }
    }
    for slot in 0..MAX_MAX_CONCURRENCY as usize {
        if let Some(abytes) =
            host::read_raw_bytes(host, SCHEDULES_NS, &active_check_key(slot)).await?
        {
            schedules_bytes += abytes as u64;
            schedules_records += 1;
        }
    }
    storage_stats_with_schedules(host, retention_days, schedules_bytes, schedules_records).await
}

pub async fn storage_stats_with_schedules(
    host: &HostClient,
    retention_days: u32,
    schedules_bytes: u64,
    schedules_records: u64,
) -> Result<StorageStats, PluginFault> {
    let mut runs_bytes: u64 = 0;
    let mut runs_records: u64 = 0;
    for slot in 0..SLOTS {
        if let Some(bytes) = host::read_raw_bytes(host, "runs", &format!("run-{slot}")).await? {
            runs_bytes += bytes as u64;
            runs_records += 1;
        }
    }

    let (logs_bytes, logs_records) = match load_index_meta(host).await? {
        Some((meta, _, meta_bytes)) => (
            meta.total_log_bytes
                .saturating_add(meta.index_bytes)
                .saturating_add(meta_bytes as u64),
            meta.total_records,
        ),
        None => (0, 0),
    };

    let total_bytes = runs_bytes
        .saturating_add(schedules_bytes)
        .saturating_add(logs_bytes);
    let total_records = runs_records
        .saturating_add(schedules_records)
        .saturating_add(logs_records);
    let total_limit_bytes = RUNS_LIMIT_BYTES + SCHEDULES_LIMIT_BYTES + LOGS_LIMIT_BYTES;

    Ok(StorageStats {
        runs_bytes,
        runs_records,
        runs_limit_bytes: RUNS_LIMIT_BYTES,
        schedules_bytes,
        schedules_records,
        schedules_limit_bytes: SCHEDULES_LIMIT_BYTES,
        logs_bytes,
        logs_records,
        logs_limit_bytes: LOGS_LIMIT_BYTES,
        total_bytes,
        total_records,
        total_limit_bytes,
        retention_days,
    })
}
