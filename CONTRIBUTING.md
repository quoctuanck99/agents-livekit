# Contributing

Thanks for your interest. Issues, questions and pull requests are all welcome.

## Before you start

- For anything bigger than a small fix, open an issue first so we can agree on the approach.
- Issues labelled `good first issue` are a good place to begin.

## Development setup

```sh
git clone <this repository>
cd agents-livekit
cargo build          # the first build downloads a prebuilt WebRTC library
cargo test
```

For end-to-end checks you need a LiveKit server and the
[LiveKit CLI](https://github.com/livekit/livekit-cli) (`lk`):

```sh
livekit-server --dev
export LIVEKIT_URL=ws://localhost:7880 LIVEKIT_API_KEY=devkey LIVEKIT_API_SECRET=secret
cargo run --example tone_agent
lk room join --identity me my-room    # in another terminal
```

## Before opening a pull request

CI runs the same checks:

```sh
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo deny check      # licenses and security advisories; install with `cargo install cargo-deny`
```

Dependabot opens weekly pull requests for dependency updates. The `livekit*` crates are
grouped into one pull request because they only build when upgraded together.

## Code style

- **Readable first.** Small modules with one job each, clear names, and no generics or
  macros that the code does not need. Optimise only with a measurement to show for it.
- **Comments and docs are in English.** Every public item has a doc comment. Comments say
  *why*, not what the code already says.
- **Follow the Rust conventions:** `rustfmt`, `clippy`, and the
  [Rust API Guidelines](https://rust-lang.github.io/api-guidelines/).
- **Errors:** library code returns `crate::Error` and does not `unwrap`, `expect` or
  `panic`. Tests may.
- **Logging:** use `tracing` with structured fields (`job_id`, `room`), not `println!`.
- **Async:** never block the runtime. Use `tokio::task::spawn_blocking` for CPU-heavy work.

## Matching the Python framework

The reference for behaviour is the official Python framework,
[`livekit/agents`](https://github.com/livekit/agents). When you port a behaviour, link the
Python source it comes from in a comment or the PR description (file and line, at a
commit), so reviewers can check it. Where this crate deliberately differs, say why in a
comment.

## Commits

Use [Conventional Commits](https://www.conventionalcommits.org/): `feat:`, `fix:`, `docs:`,
`test:`, `refactor:`, `chore:`. Add user-visible changes to `CHANGELOG.md` under
*Unreleased*.

## License

By contributing, you agree that your contributions are licensed under Apache-2.0.
