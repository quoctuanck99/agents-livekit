# agents-livekit

**Unofficial** Rust framework for building [LiveKit](https://livekit.io) agents.

> [!IMPORTANT]
> This is an **unofficial** community project. It is not made, endorsed or supported by
> LiveKit, Inc. "LiveKit" is used only to say what this crate works with. For the official
> agent frameworks, see [`livekit/agents`](https://github.com/livekit/agents) (Python) and
> [`livekit/agents-js`](https://github.com/livekit/agents-js) (Node.js).
>
> The project is at an early stage and its API will change.

This crate follows the worker protocol of the official Python framework, so a Rust agent
fits into an existing LiveKit setup the way a Python agent does:

- **Dispatch.** The worker registers with the server and receives jobs: automatically for
  every new room, or by agent name through the dispatch API or a frontend token.
- **Agent identity.** The agent joins with the token the server issues, so it appears as
  an `AGENT` participant and frontends recognise it.
- **Frontend compatibility.** The agent publishes its state in the `lk.agent.state`
  attribute, which LiveKit's frontend SDKs read.

Joining a room as an agent is easy without this crate: sign a token with
`AccessToken::with_kind("agent")`. What the crate adds is the worker side: dispatch, job
lifecycle and status reporting, and graceful shutdown.

## Status

| Area | State |
|---|---|
| Worker: register, accept jobs, report job status, keepalive, graceful shutdown | Works against `livekit-server` 1.14.1 and LiveKit Cloud |
| Job: join the room, `lk.agent.state` | Works |
| Worker: reconnect, drain, load reporting, health check | Planned |
| Room I/O: pick the user, subscribe audio, interruption, transcripts (`lk.transcription`) | Planned |
| One realtime model (Gemini Live or OpenAI Realtime) | Planned |

## Quick start

You need a LiveKit server. For a local one:

```sh
livekit-server --dev            # or: docker run --rm -p 7880:7880 livekit/livekit-server --dev
```

Run the example agent, which plays a beep every few seconds:

```sh
export LIVEKIT_URL=ws://localhost:7880 LIVEKIT_API_KEY=devkey LIVEKIT_API_SECRET=secret
cargo run --example tone_agent
```

Then join any room, for example with the [LiveKit CLI](https://github.com/livekit/livekit-cli):
`lk room join --identity me my-room`. The agent joins too and leaves when you do.

To dispatch by name instead of to every room, set `LIVEKIT_AGENT_NAME=tone-agent` and run
`lk dispatch create --room my-room --agent-name tone-agent`.

## Writing an agent

```rust,no_run
use agents_livekit::{AgentState, JobContext, Worker, WorkerOptions, set_agent_state};

#[tokio::main]
async fn main() -> Result<(), agents_livekit::Error> {
    Worker::new(WorkerOptions::from_env()?).run(entrypoint).await
}

async fn entrypoint(ctx: JobContext) -> agents_livekit::Result<()> {
    let (room, _events) = ctx.connect().await?;
    set_agent_state(&room.local_participant(), AgentState::Listening).await?;
    ctx.shutdown_requested().await;
    // Return instead of closing the room: the worker reports the job as finished first,
    // then leaves the room.
    Ok(())
}
```

Each job runs in its own tokio task. Keep CPU-heavy work off the async runtime with
`tokio::task::spawn_blocking`, or it will slow down every other job in the process.

## Requirements

- Rust 1.94 or later (tested on 1.94; the minimum supported version is not settled yet).
- The `livekit` crate downloads a prebuilt WebRTC library at build time, so the first
  build needs network access and takes a few minutes.
- On Linux, clang 21 or later, with `CC` and `CXX` pointing at it (GCC and older clang are
  rejected), and the glib headers (`libglib2.0-dev` on Debian and Ubuntu). See the
  [Dockerfile](Dockerfile) and the [CI workflow](.github/workflows/ci.yml).

## Contributing

Contributions are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

Apache-2.0. See [LICENSE](LICENSE).
