# Khảo sát khả thi: agent LiveKit "chuẩn" viết bằng Rust

- Ngày: 2026-12-17
- Đối chiếu với: `livekit/agents` @ `5435692ec`
- Crate Rust đã đọc: `livekit-protocol` 0.11.0, `livekit` 0.13.0, `livekit-token` 0.6.1, `libwebrtc` 0.5.0
- Server dùng để thử: `livekit-server` 1.8.3 (dev, local)

> **Cập nhật 2026-12-18 (Cổng 0, chi tiết ở `docs/gate-0.md`):**
> - Server mới nhất 1.14.1 báo `agent_protocol=2`, `protocol=20`. Luồng worker cũ (key/secret) vẫn chạy y nguyên. Token mode chỉ dùng khi agent được LiveKit Cloud host (`LIVEKIT_TOKEN`, không có key/secret), nên nằm ngoài phạm vi.
> - `livekit` 0.13.0 **không còn build được**: các crate con nhận bản vá kéo `livekit-protocol` lên 0.12. Đã chuyển sang `livekit` 0.14.0 và commit `Cargo.lock`.
> - Token tự ký bằng `with_kind("agent")` cũng hiện là AGENT. Danh tính agent không phải lý do làm dự án; lý do là dispatch và tương thích frontend.
> - `Room::connect` cùng build WebRTC đã chạy trên macOS; trên Linux, xem `docs/gate-0.md`.

## Kết luận ngắn

**Khả thi.** Phần trước đây tưởng là rủi ro nhất, giao thức worker ↔ server, hóa ra **dễ nhất** và đã chạy được bằng Rust. Một spike 159 dòng, build trong 33 giây, đã đi trọn vòng: đăng ký → nhận job → chấp nhận → nhận token → báo trạng thái. Phần khó thật nằm ở lớp hội thoại (realtime model, đồng bộ transcript với audio, ngắt lời), giống hệt bên Python.

## Kết quả spike (`livekit-agents-rs-survey/rust-worker-spike/`, ngoài repo này; nay đã được thay bằng `src/worker/`)

1. Worker kết nối `ws://localhost:7880/agent` bằng JWT chỉ có grant `agent: true`. Server trả `worker_id`, `agent_protocol=1`, `protocol=15`.
2. `lk dispatch create --agent-name rust-spike --room spike-room` → worker nhận `AvailabilityRequest`, trả lời `available=true` kèm identity/name/attribute `lk.agent.name`.
3. Server gửi `JobAssignment`. Token phòng do **server ký** chứa sẵn `"kind": "agent"`, `video.agent: true`, `roomJoin`, `room`, và attribute `lk.agent.name`.
   - Hệ quả: đi qua dispatch thì **danh tính agent tự đúng**. adk-realtime tự ký token, nhưng chỉ cần thêm `with_kind("agent")` là cũng đúng (đã thử, xem `docs/gate-0.md`). Thứ nó thật sự thiếu là dispatch.
4. Báo `JS_RUNNING` rồi `JS_SUCCESS`. Ping/pong 1 giây đều có phản hồi (6 pong).

**Chưa làm trong spike:** vào room thật (`Room::connect`, cần build WebRTC), các nhánh lỗi, reconnect.

## Bản đồ độ khó

| # | Thành phần | Bên Python | Rust đã có sẵn | Độ khó |
|---|---|---|---|---|
| 1 | Giao thức worker: register, ping 1 s / timeout 2 s, status 1,5 s, availability → chờ assignment 7,5 s, job status, termination | `worker.py` 1.905 dòng cả file; phần giao thức khoảng 600 dòng | toàn bộ message trong `livekit-protocol` | **Dễ** (happy path đã chạy) |
| 1b | Edge case: reconnect + `MigrateJobRequest` báo lại job đang chạy, drain, timeout đăng ký, từ chối khi quá tải | 30 test trong `tests/test_worker.py`, dùng làm checklist | — | Trung bình |
| 1c | Tính năng mới: token mode (`CreateJobToken`, cần agent_protocol ≥ 2), AgentHttp qua QUIC | có | message có | Bỏ qua: chỉ cần khi agent do LiveKit Cloud host. Worker tự host dùng key/secret, kể cả khi kết nối tới Cloud |
| 2 | Chạy job | process pool `ipc/` ~4.000 dòng (cách ly, né GIL) | tokio task | **Dễ**. Panic trong một task bị tokio bắt thành `JoinError`, không làm sập job khác. Rủi ro thật là code chặn runtime (việc nặng CPU, phải dùng `spawn_blocking`) và OOM chung một process |
| 3 | Vào room bằng token được cấp | `job.py` | `Room::connect` | Dễ (đã chạy, M1) |
| 4 | Trạng thái agent `lk.agent.state` | `room_io.py:512` | `set_attributes` | Dễ |
| 5 | Transcript cho frontend: text stream topic `lk.transcription`, attribute `lk.segment_id`, `lk.transcribed_track_id`, `lk.transcription_final` | `_output.py` 1.045 dòng | `stream_text` | **Trung bình**: API có, cái khó là đồng bộ chữ với audio đang phát |
| 6 | Ngắt lời: xóa audio đang phát | `clear_queue()` | `NativeAudioSource::clear_buffer` | Trung bình. `queued_duration` bên Python tự tính bằng Python, Rust phải tự viết |
| 7 | Realtime model (Gemini Live / OpenAI Realtime) | plugin Gemini 3.215 dòng toàn edge case | WebSocket tự viết, hoặc lấy lớp model của adk-realtime | **Trung bình–khó** nếu muốn bền |
| 8 | Pipeline STT/LLM/TTS, VAD, turn detection, logic ngắt lời đầy đủ | `agent_activity` 6.514 + `agent_session` 2.718 + `audio_recognition` 2.672 + `generation` 1.615 dòng | — | **Khó**, nằm ngoài MVP |
| 9 | CLI dev/console, hot reload, telemetry, deploy lên LiveKit Cloud | có | — | Chưa khảo sát |

## Rủi ro

- **Giao thức thay đổi:** crate 0.11 thêm field mới (`instance_id`, `endpoints`...) mà server 1.8.3 vẫn nhận bình thường (proto3 bỏ qua field lạ). Rủi ro thấp.
- **Build WebRTC** (`libwebrtc` tải bản dựng sẵn) trên Linux và CI chưa kiểm chứng.
- **Hành vi không có trong tài liệu:** dựa vào `test_worker.py` và code Python làm đặc tả.
- **LiveKit tự làm bản Rust chính thức.** Nên hỏi trước ở kênh `#agents`.

## Ước lượng (đoán thô, chưa có dữ liệu thật)

MVP gồm 1–6, cộng 7 cho một model, cộng test với server local: khoảng **4–8 tuần** cho một người làm cùng Claude. Mục 8 tính bằng quý, không phải tuần.

## Bước tiếp theo đề xuất

**Spike 2:** dùng token được cấp để `Room::connect`, đặt `lk.agent.state`, phát một âm thanh thử. Sau đó kiểm tra bằng `lk room participants list` (kind = AGENT) và bằng client chính thức (`livekit-session` hoặc Agents Playground) xem agent có được nhận diện không. Spike này kiểm chứng luôn phần build WebRTC, rủi ro kỹ thuật lớn nhất còn lại.
