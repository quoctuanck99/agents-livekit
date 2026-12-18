//! What an entrypoint receives for each job the server assigns to the worker.

use std::sync::{Arc, Mutex, PoisonError};

use livekit::{Room, RoomEvent, RoomOptions};
use livekit_protocol as proto;
use tokio::sync::mpsc::UnboundedReceiver;
use tokio_util::sync::CancellationToken;

use crate::{Error, Result};

/// Everything an entrypoint needs to run one job.
///
/// A job is one agent session in one room. The server picks the room and signs a token
/// for the agent participant; the worker hands both to the entrypoint through this type.
#[derive(Debug, Clone)]
pub struct JobContext {
    job: proto::Job,
    url: String,
    token: String,
    shutdown: CancellationToken,
    /// The room once [`JobContext::connect`] has joined it. Shared between clones so the
    /// worker can leave the room after the entrypoint returns.
    room: Arc<Mutex<Option<Arc<Room>>>>,
}

impl JobContext {
    /// `shutdown` stops the job when cancelled; the worker passes a child of its own
    /// token so that stopping the worker stops every job.
    pub(crate) fn new(
        job: proto::Job,
        url: String,
        token: String,
        shutdown: CancellationToken,
    ) -> Self {
        Self { job, url, token, shutdown, room: Arc::new(Mutex::new(None)) }
    }

    /// The job as described by the server: its id, room, dispatch metadata and so on.
    pub fn job(&self) -> &proto::Job {
        &self.job
    }

    /// The name of the room this job runs in.
    pub fn room_name(&self) -> &str {
        self.job.room.as_ref().map_or("", |room| room.name.as_str())
    }

    /// Joins the job's room as the agent participant. Call it once per job.
    ///
    /// The participant identity, name and attributes come from the token the server
    /// issued, which in turn comes from the worker's answer to the job request.
    ///
    /// Do not close the room yourself: return from the entrypoint instead. The worker
    /// then reports the job as finished and only after that leaves the room. If the agent
    /// leaves first, the server records the job as failed ("agent worker left the room").
    pub async fn connect(&self) -> Result<(Arc<Room>, UnboundedReceiver<RoomEvent>)> {
        if self.room_slot().is_some() {
            return Err(Error::Config("JobContext::connect was already called".into()));
        }
        let (room, events) = Room::connect(&self.url, &self.token, RoomOptions::default()).await?;
        let room = Arc::new(room);
        *self.room_slot() = Some(Arc::clone(&room));
        Ok((room, events))
    }

    /// Completes when the job should stop: the server terminated it, the worker is
    /// shutting down, or the entrypoint called [`JobContext::shutdown`].
    pub async fn shutdown_requested(&self) {
        self.shutdown.cancelled().await;
    }

    /// Whether the job has been asked to stop.
    pub fn is_shutdown_requested(&self) -> bool {
        self.shutdown.is_cancelled()
    }

    /// Asks the job to stop. Code waiting on [`JobContext::shutdown_requested`] wakes up.
    pub fn shutdown(&self) {
        self.shutdown.cancel();
    }

    /// Leaves the room, if the job joined one. Called by the worker once the job's
    /// final status has been sent.
    pub(crate) async fn leave_room(&self) {
        let room = self.room_slot().take();
        if let Some(room) = room
            && let Err(error) = room.close().await
        {
            tracing::warn!(job_id = %self.job.id, %error, "failed to leave the room");
        }
    }

    fn room_slot(&self) -> std::sync::MutexGuard<'_, Option<Arc<Room>>> {
        // The slot holds no invariant that a panic elsewhere could break, so a poisoned
        // lock is safe to keep using.
        self.room.lock().unwrap_or_else(PoisonError::into_inner)
    }
}
