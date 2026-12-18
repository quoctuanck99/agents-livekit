//! Constants and message builders for the LiveKit agent worker protocol.
//!
//! The worker talks to the server over a websocket at `<url>/agent`. Both sides send
//! binary protobuf: the worker sends `WorkerMessage`, the server sends `ServerMessage`
//! (see `livekit_agent.proto` in `livekit/protocol`).
//!
//! The functions here only build messages. They do no I/O, so they are easy to test.

use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use livekit_protocol as proto;
use proto::worker_message::Message;

use crate::agent_state::ATTRIBUTE_AGENT_NAME;

// Timings below match `livekit-agents/livekit/agents/worker.py`.

/// How often the worker pings the server.
pub(crate) const PING_INTERVAL: Duration = Duration::from_secs(1);
/// How long the worker waits for a pong before it treats the connection as dead.
pub(crate) const PONG_TIMEOUT: Duration = Duration::from_secs(2);
/// How often the worker reports its status and load.
pub(crate) const UPDATE_STATUS_INTERVAL: Duration = Duration::from_millis(1500);
/// How long the server has to answer the registration request.
pub(crate) const REGISTRATION_TIMEOUT: Duration = Duration::from_secs(10);

/// Not in the Python framework. A write that cannot finish within this time means the
/// server stopped reading; failing fast beats queueing messages for a dead peer.
pub(crate) const WRITE_TIMEOUT: Duration = Duration::from_secs(5);

/// The identity the agent participant gets when the entrypoint does not choose one.
pub(crate) fn default_participant_identity(job_id: &str) -> String {
    format!("agent-{job_id}")
}

/// Milliseconds since the Unix epoch, the unit the ping message uses.
pub(crate) fn unix_time_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX))
}

/// The first message on a new connection: who the worker is and what it may do.
// `ParticipantPermission::agent` is deprecated in favour of the participant kind, but the
// Python framework still sets it, so we do too until the server stops reading it.
#[allow(deprecated)]
pub(crate) fn register(agent_name: &str, version: &str) -> Message {
    Message::Register(proto::RegisterWorkerRequest {
        r#type: proto::JobType::JtRoom.into(),
        agent_name: agent_name.to_owned(),
        version: version.to_owned(),
        allowed_permissions: Some(proto::ParticipantPermission {
            can_subscribe: true,
            can_publish: true,
            can_publish_data: true,
            can_update_metadata: true,
            agent: true,
            ..Default::default()
        }),
        ..Default::default()
    })
}

/// Accepts a job request. The identity, name and attributes end up in the room token.
pub(crate) fn accept_job(job_id: &str, agent_name: &str, participant_name: &str) -> Message {
    let attributes = HashMap::from([(ATTRIBUTE_AGENT_NAME.to_owned(), agent_name.to_owned())]);
    Message::Availability(proto::AvailabilityResponse {
        job_id: job_id.to_owned(),
        available: true,
        participant_identity: default_participant_identity(job_id),
        participant_name: participant_name.to_owned(),
        participant_attributes: attributes,
        ..Default::default()
    })
}

/// Tells the server how busy the worker is, so it can route new jobs elsewhere.
pub(crate) fn worker_status(available: bool, load: f32, job_count: usize) -> Message {
    let status =
        if available { proto::WorkerStatus::WsAvailable } else { proto::WorkerStatus::WsFull };
    Message::UpdateWorker(proto::UpdateWorkerStatus {
        status: Some(status.into()),
        load,
        job_count: u32::try_from(job_count).unwrap_or(u32::MAX),
        ..Default::default()
    })
}

/// Reports a job as running, finished, or failed with an error message.
pub(crate) fn job_status(job_id: &str, status: proto::JobStatus, error: Option<&str>) -> Message {
    Message::UpdateJob(proto::UpdateJobStatus {
        job_id: job_id.to_owned(),
        status: status.into(),
        error: error.unwrap_or_default().to_owned(),
        ..Default::default()
    })
}

/// A keepalive ping. The server echoes `timestamp` back in its pong.
pub(crate) fn ping(timestamp: i64) -> Message {
    Message::Ping(proto::WorkerPing { timestamp })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn register_asks_for_room_jobs_with_agent_permission() {
        let Message::Register(request) = register("my-agent", "1.0.0") else {
            panic!("expected a register message");
        };
        assert_eq!(request.r#type, i32::from(proto::JobType::JtRoom));
        assert_eq!(request.agent_name, "my-agent");
        let permissions = request.allowed_permissions.unwrap_or_default();
        assert!(permissions.can_publish && permissions.can_subscribe);
    }

    #[test]
    fn accept_job_uses_python_default_identity_and_agent_name_attribute() {
        let Message::Availability(response) = accept_job("AJ_123", "my-agent", "") else {
            panic!("expected an availability message");
        };
        assert!(response.available);
        assert_eq!(response.participant_identity, "agent-AJ_123");
        assert_eq!(
            response.participant_attributes.get(ATTRIBUTE_AGENT_NAME).map(String::as_str),
            Some("my-agent")
        );
    }

    #[test]
    fn worker_status_reports_full_when_unavailable() {
        let Message::UpdateWorker(update) = worker_status(false, 0.9, 3) else {
            panic!("expected a worker status message");
        };
        assert_eq!(update.status, Some(proto::WorkerStatus::WsFull.into()));
        assert_eq!(update.job_count, 3);
    }

    #[test]
    fn job_status_carries_error_text() {
        let Message::UpdateJob(update) =
            job_status("AJ_1", proto::JobStatus::JsFailed, Some("boom"))
        else {
            panic!("expected a job status message");
        };
        assert_eq!(update.status, i32::from(proto::JobStatus::JsFailed));
        assert_eq!(update.error, "boom");
    }
}
