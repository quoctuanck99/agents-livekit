//! The agent state that frontends read from the agent's participant attributes.

use std::collections::HashMap;
use std::fmt;

use livekit::prelude::LocalParticipant;

use crate::Result;

/// The participant attribute that carries the agent's [`AgentState`].
///
/// LiveKit frontend SDKs (for example `useVoiceAssistant` in React) read this attribute
/// to show whether the agent is listening, thinking or speaking.
pub const ATTRIBUTE_AGENT_STATE: &str = "lk.agent.state";

/// The participant attribute that carries the agent's name.
pub const ATTRIBUTE_AGENT_NAME: &str = "lk.agent.name";

/// What the agent is doing, as shown to the user.
///
/// The string values match the Python framework, so existing frontends work unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentState {
    /// The agent has joined but is not ready yet.
    Initializing,
    /// The agent is waiting and not listening to anyone.
    Idle,
    /// The agent is listening to the user.
    Listening,
    /// The agent is preparing a reply.
    Thinking,
    /// The agent is playing audio to the user.
    Speaking,
}

impl AgentState {
    /// The value written to the [`ATTRIBUTE_AGENT_STATE`] attribute.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Initializing => "initializing",
            Self::Idle => "idle",
            Self::Listening => "listening",
            Self::Thinking => "thinking",
            Self::Speaking => "speaking",
        }
    }
}

impl fmt::Display for AgentState {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Publishes `state` in the agent's [`ATTRIBUTE_AGENT_STATE`] attribute.
pub async fn set_agent_state(participant: &LocalParticipant, state: AgentState) -> Result<()> {
    let attributes = HashMap::from([(ATTRIBUTE_AGENT_STATE.to_owned(), state.as_str().to_owned())]);
    participant.set_attributes(attributes).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_match_python_framework() {
        // From `AgentState` in livekit-agents/livekit/agents/voice/events.py.
        let values: Vec<_> = [
            AgentState::Initializing,
            AgentState::Idle,
            AgentState::Listening,
            AgentState::Thinking,
            AgentState::Speaking,
        ]
        .iter()
        .map(|state| state.as_str())
        .collect();
        assert_eq!(values, ["initializing", "idle", "listening", "thinking", "speaking"]);
    }
}
