//! One websocket connection to the server, from registration until it ends.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use livekit_api::access_token::{AccessToken, VideoGrants};
use livekit_protocol as proto;
use prost::Message as _;
use proto::server_message::Message as ServerMessage;
use proto::worker_message::Message as WorkerMessage;
use tokio::net::TcpStream;
use tokio::sync::mpsc;
use tokio::time::{Instant, MissedTickBehavior};
use tokio_tungstenite::tungstenite::{self, client::IntoClientRequest};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream};
use tokio_util::sync::CancellationToken;
use tokio_util::task::TaskTracker;

use super::jobs::{self, JobDone, Jobs};
use super::{WorkerOptions, protocol};
use crate::{Error, JobContext, Result};

/// How long running jobs get to finish after the worker is asked to stop.
/// Matches the default `shutdown_process_timeout` of the Python framework.
const JOB_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(10);

/// How long finished jobs get to leave their rooms before `run` returns.
///
/// Without this wait, a worker stopped with Ctrl-C exited before its jobs left their
/// rooms. On LiveKit Cloud the agent then stayed in the room for over 20 s, and the job
/// stayed `JS_RUNNING` although `JS_SUCCESS` had been sent.
const LEAVE_ROOMS_TIMEOUT: Duration = Duration::from_secs(5);

/// How long to wait for the server to answer our close frame.
const CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

type WsStream = WebSocketStream<MaybeTlsStream<TcpStream>>;

/// Runs one connection: registers, then serves jobs until shutdown or an error.
///
/// Returns only once every job has stopped and left its room, or after a timeout.
pub(super) async fn run<F, Fut>(
    options: &WorkerOptions,
    entrypoint: Arc<F>,
    shutdown: CancellationToken,
) -> Result<()>
where
    F: Fn(JobContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    // Parent of every job's shutdown token, and the tasks running the jobs.
    let jobs_shutdown = CancellationToken::new();
    let job_tasks = TaskTracker::new();

    let result = serve(options, entrypoint, shutdown, &jobs_shutdown, &job_tasks).await;

    // However the connection ended, no job may outlive it.
    jobs_shutdown.cancel();
    job_tasks.close();
    if tokio::time::timeout(LEAVE_ROOMS_TIMEOUT, job_tasks.wait()).await.is_err() {
        tracing::warn!(count = job_tasks.len(), "jobs did not leave their rooms in time");
    }
    result
}

/// The connection itself: register, then handle server messages until shutdown.
async fn serve<F, Fut>(
    options: &WorkerOptions,
    entrypoint: Arc<F>,
    shutdown: CancellationToken,
    jobs_shutdown: &CancellationToken,
    job_tasks: &TaskTracker,
) -> Result<()>
where
    F: Fn(JobContext) -> Fut + Send + Sync + 'static,
    Fut: Future<Output = Result<()>> + Send + 'static,
{
    let (sink, mut stream) = connect(options).await?.split();
    let mut sender = Sender { sink };
    register(options, &mut sender, &mut stream).await?;

    let mut jobs = Jobs::default();
    let (done_tx, mut done_rx) = mpsc::unbounded_channel::<JobDone>();
    let mut keepalive = Keepalive::new();
    let mut status_interval = tokio::time::interval(protocol::UPDATE_STATUS_INTERVAL);
    status_interval.set_missed_tick_behavior(MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            () = shutdown.cancelled() => break,

            _ = keepalive.interval.tick() => keepalive.on_tick(&mut sender).await?,

            _ = status_interval.tick() => {
                // Load reporting is not implemented yet: always report as available.
                sender.send(protocol::worker_status(true, 0.0, jobs.len())).await?;
            }

            Some(done) = done_rx.recv() => {
                jobs.remove(&done.job_id);
                report_job_done(&mut sender, done).await?;
            }

            message = next_message(&mut stream) => match message? {
                Some(ServerMessage::Pong(pong)) => keepalive.on_pong(&pong),
                Some(ServerMessage::Availability(request)) => {
                    accept_job(options, &mut sender, request).await?;
                }
                Some(ServerMessage::Assignment(assignment)) => {
                    let ctx =
                        start_job(options, &mut sender, assignment, jobs_shutdown.child_token())
                            .await?;
                    jobs::spawn(job_tasks, Arc::clone(&entrypoint), ctx.clone(), done_tx.clone());
                    jobs.insert(ctx);
                }
                Some(ServerMessage::Termination(termination)) => {
                    tracing::info!(job_id = %termination.job_id, "server terminated job");
                    jobs.request_shutdown(&termination.job_id);
                }
                Some(other) => tracing::debug!(message = ?other, "ignored server message"),
                None => {}
            },
        }
    }

    stop_jobs(&mut sender, jobs, &mut done_rx).await;
    close(sender, stream).await;
    Ok(())
}

/// Closes the connection with a proper websocket handshake: send a close frame, then
/// read until the server answers with its own, as the websocket protocol expects.
async fn close(mut sender: Sender, mut stream: SplitStream<WsStream>) {
    // The connection is going away anyway; a failed close is not worth reporting.
    let _ = sender.sink.close().await;
    let drain = async { while let Some(Ok(_)) = stream.next().await {} };
    let _ = tokio::time::timeout(CLOSE_TIMEOUT, drain).await;
}

/// Opens the websocket at `<url>/agent`, authenticated with a token that carries
/// only the `agent` grant.
async fn connect(options: &WorkerOptions) -> Result<WsStream> {
    let token = AccessToken::with_api_key(&options.api_key, &options.api_secret)
        .with_grants(VideoGrants { agent: true, ..Default::default() })
        .to_jwt()?;

    let mut request = agent_url(&options.url).into_client_request()?;
    let header = format!("Bearer {token}")
        .parse()
        .map_err(|_| Error::Config("API key or secret contains invalid characters".into()))?;
    request.headers_mut().insert("Authorization", header);

    let (stream, _response) = tokio_tungstenite::connect_async(request).await?;
    Ok(stream)
}

/// The worker endpoint for a server URL. Accepts `http(s)://` as well as `ws(s)://`.
fn agent_url(url: &str) -> String {
    let url = url.trim_end_matches('/');
    let url = if let Some(rest) = url.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if let Some(rest) = url.strip_prefix("https://") {
        format!("wss://{rest}")
    } else {
        url.to_owned()
    };
    format!("{url}/agent")
}

/// Sends the register request and waits for the server to accept it.
async fn register(
    options: &WorkerOptions,
    sender: &mut Sender,
    stream: &mut SplitStream<WsStream>,
) -> Result<()> {
    sender.send(protocol::register(&options.agent_name, env!("CARGO_PKG_VERSION"))).await?;

    let response = tokio::time::timeout(protocol::REGISTRATION_TIMEOUT, next_message(stream))
        .await
        .map_err(|_| Error::RegistrationTimeout(protocol::REGISTRATION_TIMEOUT))??;
    let Some(ServerMessage::Register(response)) = response else {
        return Err(Error::Protocol(format!("expected a register response, got {response:?}")));
    };

    let server = response.server_info.unwrap_or_default();
    tracing::info!(
        worker_id = %response.worker_id,
        server_version = %server.version,
        agent_protocol = server.agent_protocol,
        "registered worker"
    );
    Ok(())
}

/// Answers a job request. Every request is accepted for now; load-based refusal
/// comes with load reporting.
async fn accept_job(
    options: &WorkerOptions,
    sender: &mut Sender,
    request: proto::AvailabilityRequest,
) -> Result<()> {
    let job = request.job.unwrap_or_default();
    let room = job.room.as_ref().map_or("", |room| room.name.as_str());
    tracing::info!(job_id = %job.id, room, "accepting job");
    sender.send(protocol::accept_job(&job.id, &options.agent_name, &options.participant_name)).await
}

/// Turns an assignment into a job context and tells the server the job is running.
async fn start_job(
    options: &WorkerOptions,
    sender: &mut Sender,
    assignment: proto::JobAssignment,
    shutdown: CancellationToken,
) -> Result<JobContext> {
    // An empty URL means "the server you are connected to".
    let url = assignment.url.filter(|url| !url.is_empty()).unwrap_or_else(|| options.url.clone());
    let ctx = JobContext::new(assignment.job.unwrap_or_default(), url, assignment.token, shutdown);
    tracing::info!(job_id = %ctx.job().id, room = ctx.room_name(), "job assigned");
    sender.send(protocol::job_status(&ctx.job().id, proto::JobStatus::JsRunning, None)).await?;
    Ok(ctx)
}

/// Sends a finished job's status, then lets the job leave its room.
async fn report_job_done(sender: &mut Sender, done: JobDone) -> Result<()> {
    let message = match &done.outcome {
        Ok(()) => protocol::job_status(&done.job_id, proto::JobStatus::JsSuccess, None),
        Err(error) => protocol::job_status(&done.job_id, proto::JobStatus::JsFailed, Some(error)),
    };
    let result = sender.send(message).await;
    // Release the job even if sending failed, so it does not wait out its timeout.
    let _ = done.reported.send(());
    result
}

/// Asks every running job to stop and reports each one that ends in time.
async fn stop_jobs(
    sender: &mut Sender,
    mut jobs: Jobs,
    done_rx: &mut mpsc::UnboundedReceiver<JobDone>,
) {
    if jobs.is_empty() {
        return;
    }
    tracing::info!(count = jobs.len(), "stopping running jobs");
    jobs.request_shutdown_all();

    let deadline = Instant::now() + JOB_SHUTDOWN_TIMEOUT;
    while !jobs.is_empty() {
        let Ok(Some(done)) = tokio::time::timeout_at(deadline, done_rx.recv()).await else {
            tracing::warn!(count = jobs.len(), "jobs did not stop in time");
            return;
        };
        jobs.remove(&done.job_id);
        if report_job_done(sender, done).await.is_err() {
            return;
        }
    }
}

/// Reads the next server message, skipping websocket frames that carry none.
/// Returns an error when the connection closes, since the server never closes a
/// healthy worker connection on its own.
async fn next_message(stream: &mut SplitStream<WsStream>) -> Result<Option<ServerMessage>> {
    loop {
        let frame = match stream.next().await {
            Some(frame) => frame?,
            None => return Err(Error::Protocol("server closed the connection".into())),
        };
        match frame {
            tungstenite::Message::Binary(bytes) => {
                return Ok(proto::ServerMessage::decode(bytes.as_ref())?.message);
            }
            tungstenite::Message::Close(frame) => {
                return Err(Error::Protocol(format!("server closed the connection: {frame:?}")));
            }
            // Text, ping and pong frames carry no worker protocol message.
            _ => {}
        }
    }
}

/// The write half of the connection.
struct Sender {
    sink: SplitSink<WsStream, tungstenite::Message>,
}

impl Sender {
    /// Sends one message, giving up after [`protocol::WRITE_TIMEOUT`] so that a server
    /// that stopped reading cannot block the worker forever.
    async fn send(&mut self, message: WorkerMessage) -> Result<()> {
        let bytes = proto::WorkerMessage { message: Some(message) }.encode_to_vec();
        tokio::time::timeout(protocol::WRITE_TIMEOUT, self.sink.send(bytes.into()))
            .await
            .map_err(|_| Error::Protocol("timed out writing to the server".into()))??;
        Ok(())
    }
}

/// Application-level pings. The server answers each with a pong carrying the same
/// timestamp; a missing pong means the connection is dead even if TCP has not noticed.
struct Keepalive {
    interval: tokio::time::Interval,
    /// The ping still waiting for its pong: (timestamp sent, when it was sent).
    pending: Option<(i64, Instant)>,
}

impl Keepalive {
    fn new() -> Self {
        let mut interval = tokio::time::interval(protocol::PING_INTERVAL);
        interval.set_missed_tick_behavior(MissedTickBehavior::Delay);
        Self { interval, pending: None }
    }

    async fn on_tick(&mut self, sender: &mut Sender) -> Result<()> {
        match self.pending {
            Some((_, sent_at)) if sent_at.elapsed() > protocol::PONG_TIMEOUT => {
                Err(Error::Protocol("server stopped answering pings".into()))
            }
            // Still within the timeout: wait for the pong before sending another ping.
            Some(_) => Ok(()),
            None => {
                let timestamp = protocol::unix_time_ms();
                sender.send(protocol::ping(timestamp)).await?;
                self.pending = Some((timestamp, Instant::now()));
                Ok(())
            }
        }
    }

    fn on_pong(&mut self, pong: &proto::WorkerPong) {
        if self.pending.is_some_and(|(timestamp, _)| timestamp == pong.last_timestamp) {
            self.pending = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_url_accepts_http_and_ws_schemes() {
        assert_eq!(agent_url("ws://localhost:7880"), "ws://localhost:7880/agent");
        assert_eq!(agent_url("http://localhost:7880/"), "ws://localhost:7880/agent");
        assert_eq!(agent_url("https://x.livekit.cloud"), "wss://x.livekit.cloud/agent");
        assert_eq!(agent_url("wss://x.livekit.cloud"), "wss://x.livekit.cloud/agent");
    }
}
