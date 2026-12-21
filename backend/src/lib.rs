pub mod domain;
pub mod engine;
mod host;
mod management;
mod runner;
pub mod schedule;
mod schedule_api;
mod schedule_store;
mod scheduler;
mod updates;

use gateway_plugin_sdk::{
    ErrorCode, PluginFault,
    client::{AuthorError, ComposedPlugin, Empty, PluginBuilder, TypedReply, methods},
};
use std::{
    collections::BTreeSet,
    ops::{Deref, DerefMut},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};
use tokio::sync::{Mutex, MutexGuard, Notify, Semaphore};

#[derive(Default)]
pub(crate) struct RuntimeState {
    initialized: bool,
    recovery_reason: Option<String>,
    last_schedule_sync_ms: u64,
    schedule_sync_dirty: bool,
    in_flight_scheduled_slots: BTreeSet<usize>,
    next_scheduled_launch_allowed_ms: u64,
}

pub(crate) struct ScheduledStateGuard<'a> {
    guard: Option<MutexGuard<'a, RuntimeState>>,
    counter: &'a AtomicUsize,
}

impl Deref for ScheduledStateGuard<'_> {
    type Target = RuntimeState;
    fn deref(&self) -> &Self::Target {
        self.guard.as_ref().expect("guard active before drop")
    }
}

impl DerefMut for ScheduledStateGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.guard.as_mut().expect("guard active before drop")
    }
}

impl Drop for ScheduledStateGuard<'_> {
    fn drop(&mut self) {
        // Release the mutex BEFORE decrementing so `scheduled_holds_shared_lock()` only
        // turns false after the lock is actually unlocked.
        drop(self.guard.take());
        self.counter.fetch_sub(1, Ordering::Release);
    }
}

struct ScheduledWaitGuard<'a>(&'a AtomicUsize);

impl Drop for ScheduledWaitGuard<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Release);
    }
}

pub(crate) struct Service {
    engine: engine::Engine,
    state: Mutex<RuntimeState>,
    scheduled_shared_lock_holders: AtomicUsize,
    execution: Semaphore,
    wake: Notify,
    updates: updates::UpdateChecker,
    launch_stagger_ms: (u64, u64),
}

impl Service {
    pub(crate) fn scheduled_holds_shared_lock(&self) -> bool {
        self.scheduled_shared_lock_holders.load(Ordering::Acquire) > 0
    }

    pub(crate) async fn lock_state_for_scheduled(&self) -> ScheduledStateGuard<'_> {
        // Increment BEFORE awaiting the FIFO mutex so `scheduled_holds_shared_lock()` stays > 0
        // whenever any scheduled task is either waiting for OR holding `self.state`.
        self.scheduled_shared_lock_holders
            .fetch_add(1, Ordering::AcqRel);
        let wait_guard = ScheduledWaitGuard(&self.scheduled_shared_lock_holders);
        let guard = self.state.lock().await;
        std::mem::forget(wait_guard);
        ScheduledStateGuard {
            guard: Some(guard),
            counter: &self.scheduled_shared_lock_holders,
        }
    }

    pub(crate) async fn query_engine_for_scheduled(
        &self,
        request: serde_json::Value,
    ) -> Result<serde_json::Value, PluginFault> {
        self.scheduled_shared_lock_holders
            .fetch_add(1, Ordering::AcqRel);
        let _guard = ScheduledWaitGuard(&self.scheduled_shared_lock_holders);
        self.engine.query(request).await
    }
}

pub fn plugin(engine: engine::Engine) -> Result<ComposedPlugin, AuthorError> {
    plugin_with_launch_stagger(
        engine,
        (
            schedule::DEFAULT_LAUNCH_STAGGER_MIN_MS,
            schedule::DEFAULT_LAUNCH_STAGGER_MAX_MS,
        ),
    )
}

pub fn plugin_with_launch_stagger(
    engine: engine::Engine,
    launch_stagger_ms: (u64, u64),
) -> Result<ComposedPlugin, AuthorError> {
    let min_ms = launch_stagger_ms.0;
    let max_ms = launch_stagger_ms.1.max(min_ms);
    let service = Arc::new(Service {
        engine,
        state: Mutex::new(RuntimeState::default()),
        scheduled_shared_lock_holders: AtomicUsize::new(0),
        execution: Semaphore::new(1),
        wake: Notify::new(),
        updates: updates::UpdateChecker::default(),
        launch_stagger_ms: (min_ms, max_ms),
    });
    let maintenance = Arc::clone(&service);
    PluginBuilder::from_json(include_bytes!("../../plugin.json"))?
        .on(methods::RECONCILE, move |call| {
            let service = Arc::clone(&maintenance);
            async move {
                runner::reconcile(&service, &call.host).await?;
                Ok(TypedReply::new(Empty {}))
            }
        })?
        .management(management::registration(), move |call| {
            let service = Arc::clone(&service);
            async move { management::handle(&service, call).await }
        })?
        .build()
}
pub(crate) fn invalid(message: impl Into<String>) -> PluginFault {
    PluginFault::new(ErrorCode::InvalidInput, message)
}
pub fn call_budgets() -> gateway_plugin_sdk::CallBudgets {
    [(gateway_plugin_sdk::Stage::Maintenance, 3_600_000)].into()
}
pub(crate) fn now_nanos() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock before Unix epoch")
        .as_nanos()
}
pub(crate) fn now_ms() -> u64 {
    (now_nanos() / 1_000_000) as u64
}
