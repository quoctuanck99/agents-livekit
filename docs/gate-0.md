# Gate 0 and milestone 1: findings

- Date: 2026-12-18
- Reference: `livekit/agents` at `5435692ec` (Python, `livekit-agents` 1.9.4)
- Servers: `livekit-server` 1.14.1, the latest release (Docker, dev keys), and a
  LiveKit Cloud project (server 1.13.11)
- Rust: 1.94.0; `livekit` 0.14.0, `livekit-protocol` 0.12.0, `livekit-api` 0.12.2

## Questions and answers

### Does the worker protocol still work on the latest server?

Yes. Server 1.14.1 reports `agent_protocol=2` and `protocol=20` (1.8.3 reported 1 and 15).
A worker that authenticates with an API key and secret registers, receives availability
requests and assignments, and reports job status exactly as before. Assignments now also
carry an `lk.agent.job_attempt` attribute in the agent's token.

### Is token mode (`CreateJobToken`, agent protocol 2) required?

No, not for a worker that runs on our own machines. In the Python framework, token mode is
on only when the process has `LIVEKIT_TOKEN` and no API key or secret
(`livekit-agents/livekit/agents/_token_mode.py`), which is how agents hosted by LiveKit
Cloud run. A self-hosted worker uses its key and secret, also against LiveKit Cloud.

Verified on LiveKit Cloud: the project reports server 1.13.11 and `agent_protocol=2`, and a
worker with an API key and secret registers and serves jobs. The tests used a dedicated
agent name and explicit dispatch, so they could not take jobs meant for other agents in
the project, and every test room was deleted afterwards.

### Does a self-signed token make a participant an agent?

Yes. A token signed with `AccessToken::with_kind("agent")` and `VideoGrants { agent: true,
room_join: true, .. }` joins as `kind: AGENT` (`lk room participants get`). So agent
identity alone does not justify this crate. What it adds is dispatch (automatic or by
name, with the server routing jobs between workers), the job lifecycle with status
reporting, and compatibility with frontends.

### Can we build against the `livekit` crate as planned?

Not at the version first planned. `livekit` 0.13.0 no longer compiles in a fresh project:
newer patch releases of its dependencies (`livekit-common`, `livekit-data-stream`) moved to
`livekit-protocol` 0.12 while `livekit` 0.13.0 still uses 0.11, which gives two copies of the
protocol types. `livekit` 0.14.0 builds. Lesson: commit `Cargo.lock` and build CI with
`--locked`.

On Linux, `webrtc-sys` 0.4.1 needs **clang 21 or later**. It refuses GCC (the prebuilt
libwebrtc uses Chromium's libc++, whose `trivial_abi` annotations GCC ignores) and older
clang (Debian bookworm's clang 14 fails its version check; Ubuntu 24.04 ships 18). The
Dockerfile and CI install clang 21 from apt.llvm.org and set `CC`/`CXX`.

Linux build in Docker (`rust:1.94-bookworm`, linux/arm64 on Apple Silicon, no cache):

| | |
|---|---|
| Image build, including clang install | 213 s |
| `cargo build --release` | 150 s |
| `tone_agent` binary | 36 MB, links only libc, libm, libgcc_s |
| Runtime image (`debian:bookworm-slim`) | 200 MB, glibc 2.36 |

The container, run against the server, behaved exactly like the macOS build: audio
reached the probe, and `SIGINT` ended the job as `JS_SUCCESS`. linux/amd64 is not built
yet.

## Milestone 1 results

Tested end to end with the `tone_agent` example and `lk` (CLI 2.5.5) as the user:

| Check | Result |
|---|---|
| Automatic dispatch: user joins a new room, agent joins | Works |
| Dispatch by name (`LIVEKIT_AGENT_NAME`, `lk dispatch create`) | Works, `lk.agent.name` attribute set |
| Agent participant | `kind: AGENT`, one audio track (`MICROPHONE`) |
| `lk.agent.state` | `initializing`, then alternates `listening` / `speaking` |
| User leaves, job ends | Server records `JS_SUCCESS` |
| Ctrl-C while jobs run | Jobs stop, each recorded as `JS_SUCCESS`, worker exits |
| Audio reaches a listener | A Rust probe joined as a user and measured the received audio: 0.5 s of tone every 3 s at RMS ≈ 5,800, which matches a sine at a quarter of full scale (0.25 × 32767 / √2 ≈ 5,793), and silence (RMS 0) in between |

The same checks on LiveKit Cloud (explicit dispatch only): the agent joins as `AGENT` with
an audio track, `lk.agent.state` alternates, and both "user leaves" and Ctrl-C end the job
as `JS_SUCCESS` (read back with the dispatch API).

Not yet tested: dispatch through a frontend token (`RoomConfiguration.agents`) and the
Agents Playground.

### Finding: leaving the room before reporting marks the job as failed

The server ends a job as `JS_FAILED` with the error `agent worker left the room` when the
agent participant leaves before the worker reports a final status
(`pkg/agent/worker.go`, `TerminateJob`, livekit v1.14.1).

Our first version closed the room inside the entrypoint and reported afterwards, so every
job that ended normally was recorded as failed. The worker now owns the room: the
entrypoint returns, the worker sends `JS_SUCCESS`, and only then leaves the room.

The Python framework has the same ordering. Its job process disconnects from the room
during shutdown (`ipc/job_proc_lazy_main.py`, `_shutdown_job`), and the worker reports
`JS_SUCCESS` when the process exits (`worker.py`, `process_closed`). With
`livekit-agents` 1.9.4 and server 1.14.1, a minimal agent that calls `ctx.shutdown()` after
the user leaves is recorded as:

```
"version": "1.9.4", "jobID": "AJ_PFv6Fb8JRijS", "status": "JS_FAILED", "error": "agent worker left the room"
```

This may be worth reporting upstream.

### Finding: the worker must wait for its jobs to leave their rooms

On LiveKit Cloud, the first Ctrl-C test went wrong. The worker sent `JS_SUCCESS` and
exited within milliseconds, before the job task had left the room. The agent then stayed
in the room as an `ACTIVE` participant for more than 20 seconds, and the job stayed
`JS_RUNNING`. The local server had not shown this.

The worker now waits up to 5 s for every job to leave its room before `run` returns. After
that change, Ctrl-C on Cloud gives `JS_SUCCESS` with the agent gone immediately, and the
worker exits in about 0.3 s. Closing the websocket with a proper close handshake was added
at the same time, but a run without it also gave `JS_SUCCESS` (2 of 2), so the wait is
what fixed it.

## Environment notes

- On macOS, Docker Desktop's bridge interfaces make libwebrtc log many `UDP send ... failed`
  errors while gathering ICE candidates. Audio still flows (see the probe above). The
  example silences `libwebrtc` logs unless `RUST_LOG` is set.
- Every Room connection logs an SDP warning about an Opus payload type collision between
  the mono and stereo variants. It comes from the SDK and does not stop audio.
