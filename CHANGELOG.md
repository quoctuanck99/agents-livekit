# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added

- Worker that registers with a LiveKit server, accepts jobs, reports job status, keeps
  the connection alive with pings, and shuts down gracefully on Ctrl-C.
- `JobContext` to join the job's room as an agent participant.
- `AgentState` and `set_agent_state` to publish the `lk.agent.state` attribute.
- `tone_agent` example.
