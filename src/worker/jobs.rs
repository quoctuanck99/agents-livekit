//! Running jobs: one task per job, and how each job's end is reported.

use std::collections::HashMap;
use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use tokio::sync::{mpsc, oneshot};
use tokio_util::task::TaskTracker;

use crate::{JobContext, Result};

/// How long a finished job waits for its status to be sent before it leaves the room
/// anyway. Sending normally takes milliseconds; this only guards against a stuck worker.
const REPORT_TIMEOUT: Duration = Duration::from_secs(2);

/// Sent by a job task when its entrypoint has returned.
pub(super) struct JobDone {
    pub job_id: String,
    /// `Ok`, or `Err` with a message for the server.
    pub outcome: std::result::Result<(), String>,
    /// Completed by the worker once the final status is sent. The job leaves the room
    /// only then: the server records a job whose agent left first as failed.
    pub reported: oneshot::Sender<()>,
}

/// Jobs that are currently running, by job id.
#[derive(Default)]
pub(super) struct Jobs(HashMap<String, JobContext>);

impl Jobs {
    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn insert(&mut self, ctx: JobContext) {
        self.0.insert(ctx.job().id.clone(), ctx);
    }

    pub fn remove(&mut self, job_id: &str) {
        self.0.remove(job_id);
    }

    /// Asks one job to stop, if it is still running.
    pub fn request_shutdown(&self, job_id: &str) {
        if let Some(ctx) = self.0.get(job_id) {
            ctx.shutdown();
        }
    }

    /// Asks every job to stop.
    pub fn request_shutdown_all(&self) {
        self.0.values().for_each(JobContext::shutdown);
    }
}

/// Runs the entrypoint for one job in a new task on `tasks` and reports its end on `done`.
/// The task ends after the job has left its room.
pub(super) fn spawn<F, Fut>(
    tasks: &TaskTracker,
    entrypoint: Arc<F>,
    ctx: JobContext,
    done: mpsc::UnboundedSender<JobDone>,
) where
    F: Fn(JobContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    tasks.spawn(async move {
        let job_id = ctx.job().id.clone();
        let entrypoint_ctx = ctx.clone();

        // The entrypoint runs in its own task so that a panic is caught as a JoinError
        // and reported as a failed job, instead of being lost with this task.
        let outcome = match tokio::spawn(async move { entrypoint(entrypoint_ctx).await }).await {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(error.to_string()),
            Err(join_error) if join_error.is_panic() => Err("job panicked".to_owned()),
            Err(_) => Err("job was cancelled".to_owned()),
        };
        match &outcome {
            Ok(()) => tracing::info!(%job_id, "job finished"),
            Err(error) => tracing::warn!(%job_id, %error, "job failed"),
        }

        let (reported, report_sent) = oneshot::channel();
        // If the worker is gone there is no one to report to; still leave the room.
        if done.send(JobDone { job_id, outcome, reported }).is_ok() {
            let _ = tokio::time::timeout(REPORT_TIMEOUT, report_sent).await;
        }
        ctx.leave_room().await;
    });
}
