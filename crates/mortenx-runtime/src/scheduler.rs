//! Lightweight background scheduler for scheduled tasks.
//!
//! Supported schedules:
//! - `every 30s` / `every 5m` / `every 2h` / `every 1d`
//! - `@hourly`, `@daily`
//! - an explicit RFC3339 `next_run_at` on the task (fires once)

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Duration as ChronoDuration, Utc};
use mortenx_core::Result;

use crate::manager::RunManager;

/// Parse an interval schedule such as `every 60s` into seconds.
pub fn parse_interval_secs(schedule: &str) -> Option<i64> {
    let s = schedule.trim().to_ascii_lowercase();
    match s.as_str() {
        "@hourly" => return Some(3600),
        "@daily" | "@midnight" => return Some(86_400),
        "@weekly" => return Some(7 * 86_400),
        _ => {}
    }
    let rest = s.strip_prefix("every")?.trim();
    let digits_end = rest
        .char_indices()
        .find(|(_, c)| !c.is_ascii_digit())
        .map(|(i, _)| i)
        .unwrap_or(rest.len());
    if digits_end == 0 {
        return None;
    }
    let amount: i64 = rest[..digits_end].parse().ok()?;
    if amount <= 0 {
        return None;
    }
    let unit = rest[digits_end..].trim();
    let multiplier = match unit {
        "s" | "sec" | "secs" | "second" | "seconds" => 1,
        "m" | "min" | "mins" | "minute" | "minutes" => 60,
        "h" | "hr" | "hrs" | "hour" | "hours" => 3600,
        "d" | "day" | "days" => 86_400,
        _ => return None,
    };
    amount.checked_mul(multiplier)
}

/// Compute the next run time from `from` according to an interval schedule.
pub fn next_run_after(schedule: &str, from: DateTime<Utc>) -> Option<DateTime<Utc>> {
    parse_interval_secs(schedule).map(|secs| from + ChronoDuration::seconds(secs))
}

fn format_time(t: DateTime<Utc>) -> String {
    t.to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
}

fn parse_time(raw: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|t| t.with_timezone(&Utc))
}

/// Run one scheduler pass at `now`, triggering all due enabled tasks.
///
/// Returns the number of tasks triggered. Errors for a single task are
/// recorded as `last_status = "error"` and do not abort the pass.
pub fn run_scheduler_tick(manager: &Arc<RunManager>, now: DateTime<Utc>) -> Result<usize> {
    let store = manager.store();
    let now_str = format_time(now);
    let mut triggered = 0usize;
    for task in store.list_scheduled_tasks()? {
        if !task.enabled {
            continue;
        }
        let due = task.next_run_at.as_deref().and_then(parse_time);
        let Some(due) = due else {
            // Initialize next_run_at for interval schedules on first sight.
            if task.next_run_at.is_none() {
                if let Some(next) = next_run_after(&task.schedule, now) {
                    store.set_scheduled_next_run(&task.id, Some(&format_time(next)))?;
                }
            }
            continue;
        };
        if due > now {
            continue;
        }
        let status = match manager.trigger_scheduled_task(&task.id) {
            Ok((_thread_id, _run)) => {
                triggered += 1;
                "triggered".to_string()
            }
            Err(e) => {
                tracing::warn!(task_id = %task.id, error = %e, "scheduled task failed to trigger");
                "error".to_string()
            }
        };
        let next = next_run_after(&task.schedule, now).map(format_time);
        store.record_scheduled_run(&task.id, &now_str, &status, next.as_deref())?;
    }
    Ok(triggered)
}

/// Spawn the background scheduler loop using `scheduler.poll_interval_secs`.
pub fn spawn_scheduler(manager: Arc<RunManager>) -> tokio::task::JoinHandle<()> {
    let poll = manager.config().scheduler.poll_interval_secs.max(1);
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(poll));
        loop {
            interval.tick().await;
            if let Err(e) = run_scheduler_tick(&manager, Utc::now()) {
                tracing::warn!(error = %e, "scheduler tick failed");
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewScheduledTask;
    use chrono::TimeZone;
    use mortenx_core::config::parse_config_str;
    use mortenx_core::RunStatus;

    #[test]
    fn parses_interval_schedules() {
        assert_eq!(parse_interval_secs("every 30s"), Some(30));
        assert_eq!(parse_interval_secs("Every 5 minutes"), Some(300));
        assert_eq!(parse_interval_secs("every 2h"), Some(7200));
        assert_eq!(parse_interval_secs("every 1d"), Some(86_400));
        assert_eq!(parse_interval_secs("@hourly"), Some(3600));
        assert_eq!(parse_interval_secs("@daily"), Some(86_400));
        assert_eq!(parse_interval_secs("every 0s"), None);
        assert_eq!(parse_interval_secs("every soon"), None);
        assert_eq!(parse_interval_secs("0 * * * *"), None);
    }

    #[tokio::test]
    async fn scheduler_tick_triggers_due_tasks_and_advances_next_run() {
        let dir = tempfile::tempdir().unwrap();
        let cfg = parse_config_str(
            r#"
models:
  - name: mock
    provider: mock
    model: mock-1
default_model: mock
"#,
        )
        .unwrap();
        let manager = Arc::new(RunManager::new(cfg, dir.path()).unwrap());
        let store = manager.store();
        let now = Utc.with_ymd_and_hms(2026, 1, 1, 12, 0, 0).unwrap();
        let past = format_time(now - ChronoDuration::seconds(5));
        let due = store
            .create_scheduled_task(NewScheduledTask {
                name: "due".into(),
                schedule: "every 60s".into(),
                prompt: "ping".into(),
                enabled: true,
                next_run_at: Some(past),
                ..Default::default()
            })
            .unwrap();
        let disabled = store
            .create_scheduled_task(NewScheduledTask {
                name: "off".into(),
                schedule: "every 60s".into(),
                prompt: "ping".into(),
                enabled: false,
                next_run_at: Some(format_time(now - ChronoDuration::seconds(5))),
                ..Default::default()
            })
            .unwrap();
        let future = store
            .create_scheduled_task(NewScheduledTask {
                name: "future".into(),
                schedule: "every 60s".into(),
                prompt: "ping".into(),
                enabled: true,
                next_run_at: Some(format_time(now + ChronoDuration::seconds(30))),
                ..Default::default()
            })
            .unwrap();

        assert_eq!(run_scheduler_tick(&manager, now).unwrap(), 1);
        let updated = store.get_scheduled_task(&due.id).unwrap();
        assert_eq!(updated.last_status.as_deref(), Some("triggered"));
        assert!(updated.last_run_at.is_some());
        let next = parse_time(updated.next_run_at.as_deref().unwrap()).unwrap();
        assert!(next > now);
        let threads = store.list_threads(10, 0, None).unwrap();
        let runs = store.list_runs(&threads[0].id, 10).unwrap();
        assert!(!runs.is_empty());
        assert_eq!(store.stats().unwrap()["runs"]["total"], 1);
        // Second tick at the same instant should not re-trigger.
        assert_eq!(run_scheduler_tick(&manager, now).unwrap(), 0);
        let _ = (disabled, future);

        // Triggered run finishes asynchronously with the mock provider.
        let done = manager
            .wait_run(&runs[0].id, Some(Duration::from_secs(5)))
            .await
            .unwrap();
        assert_eq!(done.status, RunStatus::Success);
        let stats = store.stats().unwrap();
        assert_eq!(stats["runs"]["by_status"]["success"], 1);
    }
}
