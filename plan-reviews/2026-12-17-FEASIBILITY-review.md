# Review: `docs/FEASIBILITY.md`

- Ngày review: 2026-12-17
- Tài liệu được review: `docs/FEASIBILITY.md` (khảo sát khả thi agent LiveKit "chuẩn" bằng Rust)
- Đối chiếu với:
  - `livekit/agents` @ `5435692ec` (bản clone ở `~/personal_code/agents`)
  - Spike: `../livekit-agents-rs-survey/rust-worker-spike/src/main.rs` và `../livekit-agents-rs-survey/spike-run.log`
  - Mã nguồn crate `livekit` 0.13.0, `libwebrtc` 0.5.0 (tải từ crates.io), `livekit-token` 0.6.1

## Đánh giá chung

Plan gọn và có bằng chứng thật (spike chạy được, có log). Các số liệu đã kiểm lại đều đúng:

- Hằng số trong `worker.py:61-67`: ping 1 s, chờ pong 2 s, báo trạng thái 1,5 s, chờ assignment 7,5 s.
- `room_io.py:512` đặt `lk.agent.state`. Các khóa `lk.segment_id`, `lk.transcribed_track_id`, `lk.transcription_final` và topic `lk.transcription` nằm ở `types.py`.
- Số dòng: `_output.py` 1.045, `agent_activity.py` 6.514, `agent_session.py` 2.718, `audio_recognition.py` 2.672, `generation.py` 1.615, Gemini `realtime_api.py` 3.215. `tests/test_worker.py` có 30 test.
- Các API Rust được nhắc tới đều có thật:
  - `NativeAudioSource::clear_buffer` (`libwebrtc` `src/native/audio_source.rs:88`)
  - `LocalParticipant::set_attributes` (`livekit` `src/room/participant/local_participant.rs:627`)
  - `LocalParticipant::stream_text` (cùng file, dòng 1123)
- Python đúng là tự tính `queued_duration` (`_q_size - time.monotonic() + _last_capture` trong `livekit/rtc/audio_source.py:86`). Rust không có hàm tương ứng.

Hai chỗ lệch nhẹ:

- `worker.py` dài 1.905 dòng. Ghi "~600 dòng phần lõi" dễ bị hiểu là cả file.
- `ipc/` khoảng 4.000 dòng, không phải ~3.000.

## Nên sửa trước khi chốt

### 1. Lý do làm dự án đang yếu

Plan nói danh tính agent là "thứ adk-realtime thiếu, vì nó tự ký token và vào room như người dùng thường". Nhưng `livekit-token` 0.6.1 đã có `AccessToken::with_kind("agent")` (`src/access_token.rs:503`), kèm test `test_agent_grant_and_kind`. Tức là adk-realtime chỉ cần sửa một dòng để tự ký token có `kind: agent` và `video.agent: true`.

- Nên thử ngay, khoảng 5 phút: ký token như vậy, vào room, kiểm tra bằng `lk room participants list`.
- Nếu thử thành công, lý do để bỏ ra 4–8 tuần phải là dispatch (agent tự vào room theo yêu cầu, cân tải, drain khi deploy) hoặc tương thích với frontend chuẩn, chứ không phải danh tính.
- Nên thêm mục **"Mục tiêu và tiêu chí đạt"** để định nghĩa "chuẩn" là gì. Ví dụ:
  - hiện là AGENT trong `lk room participants list`;
  - Playground hoặc `livekit-session` hiện được trạng thái agent và transcript;
  - dispatch được qua `RoomConfiguration.agents` trong token của frontend;
  - chạy được trên server prod.

### 2. Spike 2 chưa xử lý đúng rủi ro nó nhắm tới

Phần Rủi ro ghi "build WebRTC (`libwebrtc` tải bản dựng sẵn) trên Linux và CI chưa kiểm chứng", nhưng Spike 2 như đang mô tả sẽ chạy trên Mac.

- Nên build và chạy Spike 2 trong đúng Docker image Linux sẽ deploy (amd64 hoặc arm64).
- Ghi lại thời gian build, kích thước binary và phiên bản glibc.
- `livekit` 0.13.0 và `libwebrtc` 0.5.0 mới phát hành ngày 2026-12-07 và vẫn ở 0.x, nên pin chính xác version.

### 3. Chưa nói server dùng cho prod là gì

Mọi thứ mới thử trên `livekit-server` 1.8.3 dev, với `agent_protocol=1`.

- Nếu host agent trên LiveKit Cloud thì worker dùng worker token, tức là token mode (`CreateJobToken`, cần `agent_protocol ≥ 2`, xem `worker.py:73-76`). Đây đúng là phần plan đang ghi "bỏ qua cho MVP".
- Trên Cloud, `worker.py:631-641` còn bỏ qua `load_fnc` và `load_threshold` tự cấu hình.
- Bỏ qua token mode chỉ đúng khi tự host worker bằng API key/secret. Nên ghi rõ prod chạy ở đâu và chạy lại spike 1 trên server đó.

### 4. Bảng độ khó còn thiếu vài thứ MVP cần

- **Health check HTTP:** trả 503 trước khi register xong, hoặc khi mất kết nối quá 30 s (`HEALTH_RECONNECT_GRACE_PERIOD`, `worker.py:70`). K8s probe cần cái này. `test_worker.py` có 3 test riêng cho nó (`test_health_*`).
- **Báo load:** spike luôn gửi `load: 0.0` kèm `WS_AVAILABLE` (`main.rs:94-99`). Python đo CPU và chuyển sang `WS_FULL` khi vượt `load_threshold` (mặc định prod 0,7, `worker.py:160`). Thiếu cái này thì server vẫn đẩy job vào worker đã quá tải.
- **Phía audio vào:**
  - Chọn participant để nghe: mặc định CONNECTOR, SIP, STANDARD (`job.py:184`). Sau đó subscribe track của họ.
  - Resample: Gemini Live nhận 16 kHz và trả 24 kHz. `libwebrtc` có sẵn `audio_resampler`.
  - Đóng session khi user rời (`close_on_disconnect`).
  - Nhận tin nhắn chữ qua topic `lk.chat`.
- **Pre-connect audio** (`room_io/_pre_connect_audio.py`): nếu frontend bật tính năng này mà agent không xử lý thì câu nói đầu tiên của user sẽ bị mất.
- **Noise cancellation:** crate `livekit` 0.13 có `src/plugin.rs` (`AudioFilterPlugin`, nạp dylib), nhưng thư viện lọc ồn BVC đi kèm gói Python và LiveKit Cloud. Cần xác định có bắt buộc không, nhất là với cuộc gọi điện thoại.
- **Log và trace theo room/job:** mục 9 đang ghi "chưa khảo sát". Nhưng nếu thay agent Python đang chạy thật thì vẫn phải trace được cuộc gọi như bây giờ.

### 5. Mục 5, 6, 7 dính với nhau qua vị trí phát audio

Khi user ngắt lời, agent phải biết đã thực sự phát được bao nhiêu ms để:

- cắt transcript gửi lên frontend;
- cắt lịch sử hội thoại của model. OpenAI Realtime có `conversation.item.truncate`. Plugin Gemini thì chỉ log "truncate is not supported by the Google Realtime API" (`realtime_api.py:1701-1710`).

Rust không có `queued_duration`, nên module theo dõi vị trí phát (playout position) là phần lõi chung của cả ba mục.

- Nên tách nó thành một dòng riêng trong bảng độ khó.
- Muốn MVP nhỏ hơn thì gửi transcript ngay khi có, chưa đồng bộ với audio. Phần đồng bộ để sau.

### 6. Mục 2 nêu chưa đúng rủi ro

Panic trong `tokio::spawn` được bắt lại thành `JoinError`, nên không làm sập job khác (trừ khi bật `panic = "abort"`). Rủi ro thật là:

- code chặn hoặc nặng CPU làm nghẹt runtime, khiến audio của mọi job đều bị giật;
- rò bộ nhớ hoặc OOM làm sập cả worker;
- không giới hạn được bộ nhớ cho từng job như `job_memory_limit_mb` bên Python.

Hướng giảm nhẹ: dùng `spawn_blocking` cho việc nặng CPU, về sau có thể chạy mỗi job trong một process riêng (re-exec chính binary).

### 7. Ước lượng 4–8 tuần chưa được chia nhỏ

- Khoảng một nửa trong 30 test của `test_worker.py` là về token mode, hot reload và `CreateJobToken`, tức phần đã để ngoài MVP. Checklist thật cho mục 1b chỉ khoảng 12–15 test.
- Các test Python chạy với fake server (`_fake_livekit`, websocket aiohttp, `test_worker.py:39`). Nên làm tương tự trong Rust bằng `tokio-tungstenite`, để CI không cần `livekit-server`.
- Muốn mục 7 "bền" với Gemini thì phải xử lý goAway, session resumption, nén context và tool call. Đây là lý do `realtime_api.py` dài 3.215 dòng. Nên ghi rõ cái nào thuộc MVP.
- Ước lượng chưa tính phần deploy (mục 9).
- Nên chia theo milestone, mỗi milestone có tiêu chí hoàn thành, và ước lượng lại sau Spike 2.

## Vài ý nhỏ

- Doc trỏ tới `rust-worker-spike/` và `spike-run.log`, nhưng hai thứ này nằm ở `../livekit-agents-rs-survey/`, không có trong repo này. Nên copy vào repo (ví dụ `examples/worker_spike.rs` cùng file log) hoặc sửa lại đường dẫn.
- Spike 2 nên thử thêm hai trường hợp:
  - dispatch qua token của frontend (`RoomConfiguration.agents`), là cách frontend hay dùng nhất;
  - job kết thúc bằng `JS_SUCCESS` khi room đóng hoặc user rời.

## Việc nên làm tiếp, theo thứ tự

1. Thử `with_kind("agent")` cho adk-realtime (ý 1). Kết quả quyết định dự án này có cần làm không.
2. Ghi rõ môi trường prod (ý 3) và thêm mục "Mục tiêu và tiêu chí đạt" (ý 1).
3. Làm Spike 2 trong Docker Linux (ý 2), thêm hai trường hợp dispatch ở phần "Vài ý nhỏ".
4. Bổ sung bảng độ khó (ý 4, 5, 6) và chia lại ước lượng theo milestone (ý 7).
