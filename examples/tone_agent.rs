//! A minimal agent with no AI in it, to check the plumbing end to end.
//!
//! It joins the room it is dispatched to, publishes an audio track and plays a short
//! beep every few seconds, showing "speaking" while it beeps and "listening" otherwise.
//! The job ends when the first non-agent participant leaves.
//!
//! ```sh
//! export LIVEKIT_URL=ws://localhost:7880 LIVEKIT_API_KEY=devkey LIVEKIT_API_SECRET=secret
//! cargo run --example tone_agent
//! ```

use std::time::Duration;

use livekit::ParticipantKind;
use livekit::prelude::*;
use livekit::webrtc::audio_frame::AudioFrame;
use livekit::webrtc::audio_source::native::NativeAudioSource;
use livekit::webrtc::audio_source::{AudioSourceOptions, RtcAudioSource};
use livekit_agents_rs::{AgentState, JobContext, Worker, WorkerOptions, set_agent_state};

const SAMPLE_RATE: u32 = 48_000;
const CHANNELS: u32 = 1;
/// WebRTC takes audio in 10 ms frames.
const FRAME_DURATION: Duration = Duration::from_millis(10);
/// Kept small so that `capture_frame` paces the beep in real time. With a large queue
/// the whole beep would be buffered at once and "speaking" would end before the user
/// hears anything.
const QUEUE_SIZE_MS: u32 = 50;

const BEEP_HZ: f32 = 440.0;
const BEEP_DURATION: Duration = Duration::from_millis(500);
const BEEP_EVERY: Duration = Duration::from_secs(3);

#[tokio::main]
async fn main() -> Result<(), livekit_agents_rs::Error> {
    // Without RUST_LOG, show this crate's logs and silence WebRTC, whose logs are noisy
    // (codec and network-interface warnings that are harmless on a laptop).
    let filter = tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        tracing_subscriber::EnvFilter::new(
            "error,libwebrtc=off,livekit_agents_rs=info,tone_agent=info",
        )
    });
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let options = WorkerOptions::from_env()?.with_participant_name("Tone agent");
    Worker::new(options).run(entrypoint).await
}

async fn entrypoint(ctx: JobContext) -> livekit_agents_rs::Result<()> {
    let (room, mut events) = ctx.connect().await?;
    let participant = room.local_participant();
    set_agent_state(&participant, AgentState::Initializing).await?;

    let source =
        NativeAudioSource::new(AudioSourceOptions::default(), SAMPLE_RATE, CHANNELS, QUEUE_SIZE_MS);
    let track =
        LocalAudioTrack::create_audio_track("agent-audio", RtcAudioSource::Native(source.clone()));
    let publish_options =
        TrackPublishOptions { source: TrackSource::Microphone, ..Default::default() };
    participant.publish_track(LocalTrack::Audio(track), publish_options).await?;
    set_agent_state(&participant, AgentState::Listening).await?;

    let mut beep_timer = tokio::time::interval(BEEP_EVERY);
    loop {
        tokio::select! {
            () = ctx.shutdown_requested() => break,
            event = events.recv() => match event {
                None | Some(RoomEvent::Disconnected { .. }) => break,
                Some(RoomEvent::ParticipantDisconnected(user)) if user.kind() != ParticipantKind::Agent => {
                    tracing::info!(identity = %user.identity(), "user left, ending the job");
                    break;
                }
                _ => {}
            },
            _ = beep_timer.tick() => {
                set_agent_state(&participant, AgentState::Speaking).await?;
                play_beep(&source).await?;
                set_agent_state(&participant, AgentState::Listening).await?;
            }
        }
    }

    // No need to close the room: the worker leaves it after reporting the job as finished.
    Ok(())
}

/// Plays a sine tone, one 10 ms frame at a time.
async fn play_beep(source: &NativeAudioSource) -> livekit_agents_rs::Result<()> {
    let samples_per_frame = SAMPLE_RATE / 100;
    let frame_count = BEEP_DURATION.as_millis() / FRAME_DURATION.as_millis();
    let mut sample_index: u32 = 0;

    for _ in 0..frame_count {
        let mut frame = AudioFrame::new(SAMPLE_RATE, CHANNELS, samples_per_frame);
        for sample in frame.data.to_mut().iter_mut() {
            let t = sample_index as f32 / SAMPLE_RATE as f32;
            // A quarter of full scale is loud enough without clipping.
            *sample = ((t * BEEP_HZ * std::f32::consts::TAU).sin() * i16::MAX as f32 * 0.25) as i16;
            sample_index += 1;
        }
        source.capture_frame(&frame).await?;
    }
    Ok(())
}
