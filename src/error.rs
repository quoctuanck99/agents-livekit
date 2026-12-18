use std::time::Duration;

/// The error type for this crate.
#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A required setting was missing or invalid, for example an unset environment variable.
    #[error("invalid configuration: {0}")]
    Config(String),

    /// The worker could not sign its access token.
    #[error("failed to create access token: {0}")]
    AccessToken(#[from] livekit_api::access_token::AccessTokenError),

    /// The websocket to the LiveKit server failed.
    #[error("websocket error: {0}")]
    WebSocket(#[from] tokio_tungstenite::tungstenite::Error),

    /// The server sent a message that is not valid protobuf.
    #[error("failed to decode server message: {0}")]
    Decode(#[from] prost::DecodeError),

    /// The server did not answer the worker registration in time.
    #[error("worker registration timed out after {0:?}")]
    RegistrationTimeout(Duration),

    /// The server broke the worker protocol, for example by closing during registration.
    #[error("protocol error: {0}")]
    Protocol(String),

    /// Joining or using the room failed.
    #[error("room error: {0}")]
    Room(#[from] livekit::RoomError),

    /// WebRTC rejected media, for example an audio frame in the wrong format.
    #[error("webrtc error: {0}")]
    Rtc(#[from] livekit::webrtc::RtcError),
}

/// A specialized [`Result`](std::result::Result) for this crate.
pub type Result<T, E = Error> = std::result::Result<T, E>;
