# Builds the tone_agent example into a small runtime image.
#   docker build -t tone-agent .
#   docker run --rm -e LIVEKIT_URL -e LIVEKIT_API_KEY -e LIVEKIT_API_SECRET tone-agent

FROM rust:1.94-bookworm AS build
# webrtc-sys requires clang 21 or later on Linux: the prebuilt libwebrtc is built against
# Chromium's libc++, whose ABI annotations GCC ignores and older clang cannot parse.
# Debian ships clang 14, so install it from apt.llvm.org.
ARG CLANG_VERSION=21
RUN apt-get update \
    && apt-get install -y --no-install-recommends lsb-release wget gnupg software-properties-common \
    && wget -qO /tmp/llvm.sh https://apt.llvm.org/llvm.sh \
    && bash /tmp/llvm.sh ${CLANG_VERSION} \
    && rm -rf /var/lib/apt/lists/* /tmp/llvm.sh
ENV CC=clang-${CLANG_VERSION} CXX=clang++-${CLANG_VERSION}
WORKDIR /src
COPY . .
RUN cargo build --release --locked --example tone_agent

FROM debian:bookworm-slim
# ca-certificates: TLS for wss:// servers such as LiveKit Cloud.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/examples/tone_agent /usr/local/bin/tone_agent
USER nobody
ENTRYPOINT ["/usr/local/bin/tone_agent"]
