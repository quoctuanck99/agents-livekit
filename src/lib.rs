//! Build [LiveKit](https://livekit.io) agents in Rust.
//!
//! **Unofficial.** This is a community project, not made, endorsed or supported by
//! LiveKit, Inc.
//! It follows the behaviour of the official Python framework,
//! [`livekit/agents`](https://github.com/livekit/agents), which serves as its reference.
//!
//! A *worker* registers with a LiveKit server and waits for jobs. When the server
//! dispatches a job, the worker runs your *entrypoint* with a [`JobContext`] that knows
//! how to join the job's room as an agent participant.
//!
//! ```no_run
//! use agents_livekit::{JobContext, Worker, WorkerOptions};
//!
//! #[tokio::main]
//! async fn main() -> Result<(), agents_livekit::Error> {
//!     let options = WorkerOptions::from_env()?;
//!     Worker::new(options)
//!         .run(|ctx: JobContext| async move {
//!             let (room, _events) = ctx.connect().await?;
//!             tracing::info!(room = %room.name(), "joined");
//!             ctx.shutdown_requested().await;
//!             Ok(())
//!         })
//!         .await
//! }
//! ```

pub mod agent_state;
mod error;
pub mod job;
pub mod worker;

pub use agent_state::{AgentState, set_agent_state};
pub use error::{Error, Result};
pub use job::JobContext;
pub use worker::{Worker, WorkerOptions};

// Compiles the Rust snippets in the README as doc tests, so they cannot go stale.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;
