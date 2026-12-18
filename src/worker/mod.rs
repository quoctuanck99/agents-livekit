//! The worker: registers with a LiveKit server and runs the jobs it is given.

mod jobs;
mod protocol;
mod session;

use std::future::Future;
use std::sync::Arc;

use tokio_util::sync::CancellationToken;

use crate::{Error, JobContext, Result};

/// How to reach the LiveKit server and how the worker presents itself.
#[derive(Clone)]
pub struct WorkerOptions {
    /// The server URL, for example `ws://localhost:7880` or `wss://my-project.livekit.cloud`.
    pub url: String,
    /// The API key used to sign the worker's token.
    pub api_key: String,
    /// The API secret used to sign the worker's token.
    pub api_secret: String,
    /// The name used for explicit dispatch. Leave empty to be dispatched automatically
    /// to every new room.
    pub agent_name: String,
    /// The display name of the agent participant in the room.
    pub participant_name: String,
}

// Hand-written so the API secret never ends up in logs.
impl std::fmt::Debug for WorkerOptions {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorkerOptions")
            .field("url", &self.url)
            .field("api_key", &self.api_key)
            .field("api_secret", &"<redacted>")
            .field("agent_name", &self.agent_name)
            .field("participant_name", &self.participant_name)
            .finish()
    }
}

impl WorkerOptions {
    /// Reads the options from the same environment variables as the Python framework:
    /// `LIVEKIT_URL`, `LIVEKIT_API_KEY`, `LIVEKIT_API_SECRET` and, optionally,
    /// `LIVEKIT_AGENT_NAME`.
    pub fn from_env() -> Result<Self> {
        Ok(Self {
            url: required_env("LIVEKIT_URL")?,
            api_key: required_env("LIVEKIT_API_KEY")?,
            api_secret: required_env("LIVEKIT_API_SECRET")?,
            agent_name: std::env::var("LIVEKIT_AGENT_NAME").unwrap_or_default(),
            participant_name: String::new(),
        })
    }

    /// Sets the name used for explicit dispatch.
    pub fn with_agent_name(mut self, agent_name: impl Into<String>) -> Self {
        self.agent_name = agent_name.into();
        self
    }

    /// Sets the display name of the agent participant.
    pub fn with_participant_name(mut self, participant_name: impl Into<String>) -> Self {
        self.participant_name = participant_name.into();
        self
    }
}

fn required_env(name: &str) -> Result<String> {
    match std::env::var(name) {
        Ok(value) if !value.is_empty() => Ok(value),
        _ => Err(Error::Config(format!("environment variable {name} is not set"))),
    }
}

/// Registers with a LiveKit server and runs an entrypoint for every job it accepts.
#[derive(Debug)]
pub struct Worker {
    options: WorkerOptions,
    shutdown: CancellationToken,
}

impl Worker {
    /// Creates a worker. Nothing happens until [`Worker::run`] is awaited.
    pub fn new(options: WorkerOptions) -> Self {
        Self { options, shutdown: CancellationToken::new() }
    }

    /// A token that stops the worker when cancelled. Running jobs are asked to stop
    /// and given a short time to finish.
    ///
    /// [`Worker::run`] also stops on Ctrl-C, so most programs do not need this.
    pub fn shutdown_token(&self) -> CancellationToken {
        self.shutdown.clone()
    }

    /// Connects, registers and runs `entrypoint` once per assigned job, each in its own
    /// task, until Ctrl-C, the shutdown token, or a connection error.
    ///
    /// The job is reported as succeeded when the entrypoint returns `Ok`, and as failed
    /// when it returns an error or panics.
    ///
    /// The worker does not reconnect yet: a lost connection ends `run` with an error.
    pub async fn run<F, Fut>(self, entrypoint: F) -> Result<()>
    where
        F: Fn(JobContext) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<()>> + Send + 'static,
    {
        let shutdown = self.shutdown.clone();
        let stop_on_ctrl_c = async move {
            // If the signal handler cannot be installed, keep running and rely on the
            // shutdown token instead.
            if tokio::signal::ctrl_c().await.is_ok() {
                tracing::info!("received Ctrl-C, shutting down");
                shutdown.cancel();
            }
        };
        let ctrl_c_task = tokio::spawn(stop_on_ctrl_c);

        let result = session::run(&self.options, Arc::new(entrypoint), self.shutdown).await;
        ctrl_c_task.abort();
        result
    }
}
