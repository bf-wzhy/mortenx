//! Run pause/resume control and pending tool approval records.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use mortenx_core::{MortenxError, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

use mortenx_harness::RunGate;

/// A tool call waiting for manual approval.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PendingApproval {
    pub approval_id: String,
    pub run_id: String,
    pub thread_id: String,
    pub tool_call_id: String,
    pub tool: String,
    pub arguments: Value,
    pub created_at: String,
}

/// Cooperative control handle for a running agent run.
pub struct RunControl {
    cancel: CancellationToken,
    paused: AtomicBool,
    auto_approve: AtomicBool,
    notify: Notify,
}

impl RunControl {
    pub fn new(cancel: CancellationToken) -> Self {
        Self {
            cancel,
            paused: AtomicBool::new(false),
            auto_approve: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }

    pub fn token(&self) -> &CancellationToken {
        &self.cancel
    }

    pub fn cancel(&self) {
        self.cancel.cancel();
        self.notify.notify_waiters();
    }

    pub fn pause(&self) {
        self.paused.store(true, Ordering::SeqCst);
    }

    pub fn resume(&self) {
        self.paused.store(false, Ordering::SeqCst);
        self.notify.notify_waiters();
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::SeqCst)
    }

    pub fn auto_approve(&self) -> bool {
        self.auto_approve.load(Ordering::SeqCst)
    }

    pub fn set_auto_approve(&self, enabled: bool) {
        self.auto_approve.store(enabled, Ordering::SeqCst);
    }
}

#[async_trait::async_trait]
impl RunGate for RunControl {
    async fn checkpoint(&self) -> Result<()> {
        loop {
            if self.cancel.is_cancelled() {
                return Err(MortenxError::Cancelled("run cancelled".into()));
            }
            if !self.paused.load(Ordering::SeqCst) {
                return Ok(());
            }
            tokio::select! {
                _ = self.cancel.cancelled() => {
                    return Err(MortenxError::Cancelled("run cancelled".into()));
                }
                _ = self.notify.notified() => {}
            }
        }
    }
}

impl std::fmt::Debug for RunControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RunControl")
            .field("paused", &self.is_paused())
            .field("auto_approve", &self.auto_approve())
            .field("cancelled", &self.cancel.is_cancelled())
            .finish()
    }
}

/// Convenience helper for sharing a control handle.
pub type SharedRunControl = Arc<RunControl>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[tokio::test]
    async fn pause_gate_waits_until_resumed_or_cancelled() {
        let control = Arc::new(RunControl::new(CancellationToken::new()));
        control.pause();
        let c2 = control.clone();
        let task = tokio::spawn(async move { c2.checkpoint().await });
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert!(!task.is_finished());
        control.resume();
        tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap()
            .unwrap();
        control.pause();
        let c3 = control.clone();
        let task = tokio::spawn(async move { c3.checkpoint().await });
        tokio::time::sleep(Duration::from_millis(20)).await;
        control.cancel();
        let res = tokio::time::timeout(Duration::from_secs(1), task)
            .await
            .unwrap()
            .unwrap();
        assert!(matches!(res, Err(MortenxError::Cancelled(_))));
    }
}
