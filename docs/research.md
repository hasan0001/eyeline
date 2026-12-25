# Eyeline research: model inputs, capture APIs, Rust crates

Checked 2026-12-21 against official docs, crates.io and crate source. Anything not confirmed is marked **unconfirmed**.

## 1. What each model API accepts

**Corrected 2026-12-22.** Two services take a live video track over WebRTC. Every other "live video" API takes a sequence of still frames, at 1 to 2 fps.

- OpenAI `gpt-live-1.2`: H.264 is required, video only over WebRTC, $0.07 a minute with video. Actions are delegated to a second model, which gets sampled frames and not the track. https://developers.openai.com/api/docs/guides/voice-webrtc and https://developers.openai.com/api/docs/guides/live-delegation
- Google `gemini-live-1`: a WebRTC track, looked at once a second, with a free tier. https://ai.google.dev/gemini-api/docs/live-api/live-interactions

Eyeline uses neither, because it connects to no AI service.

The table and notes below are from 2026-12-21 and describe the still-image routes.

| Provider | Live transport | Frame format | Max rate | Resolution guidance | Tokens per frame |
|---|---|---|---|---|---|
| Gemini Live API | WebSocket (`BidiGenerateContent`); WebRTC or WebSocket on the Live Interactions API | JPEG or PNG still frames (`image/jpeg`) | 1 fps | set by `mediaResolution`, no pixel size given | video frame: 70 (low, medium, default), 280 (high) on Gemini 4/3 |
| OpenAI Realtime | WebRTC (browser), WebSocket (server) | `input_image` content part, base64 data URL, PNG or JPEG | n/a, still images only | unconfirmed for realtime | billed as image tokens; per-image count for realtime unconfirmed |
| Anthropic Claude | HTTPS Messages API (no live session) | JPEG, PNG, GIF, WebP | n/a | see Claude block below | `ceil(w/28) * ceil(h/28)` |
| Qwen-Omni-Realtime | WebSocket, WebRTC, AOQ | base64 JPG/JPEG, max 256 KB encoded | 1 fps recommended, 2 per second max | 480p or 720p recommended, 1080p max | unconfirmed |
| xAI Grok | Voice realtime: WebSocket, audio only. Vision: HTTPS | JPEG, PNG, WebP, ICO, max 25 MiB | n/a | min 8 px per side | unconfirmed |
| Ollama | HTTP `/api/chat` | base64 in `images` array | n/a | model dependent | model dependent |
| llama.cpp `llama-server` | HTTP OpenAI-compatible `/chat/completions` via libmtmd | images; video only on SmolVLM2 video variants | n/a | model dependent | model dependent |
| LM Studio | HTTP OpenAI-compatible `/v1/chat/completions` | `image_url` parts | n/a | model dependent | model dependent |

### Gemini Live
- "Video frames are sent as individual images (e.g., JPEG or PNG)", max 1 frame per second. https://aistudio.google.com/docs/live-api/capabilities
- Audio plus video sessions are limited to 2 minutes; audio only to 15 minutes. Session management (resumption, context compression) extends them. Same page.
- Context window 128k tokens for native audio models, 32k for other Live models. Same page.
- Model names on the page: `gemini-live-1`, `gemini-4-live`, Gemini Live Duplex 1 (recommends WebRTC). Same page.
- Per-frame tokens: video frame 70 at low, medium and unspecified, 280 at high; image 280 / 560 / 1120 / 2240 for low / medium / high / ultra_high. Approximate, Gemini 4 and 3 only. https://aistudio.google.com/docs/media-resolution
- Whether the Live API bills frames at exactly these counts: **unconfirmed** (the Live page gives no numbers).

### OpenAI Realtime
- Current model in the guide: `gpt-realtime-2.1`. Transports: WebRTC in the browser, WebSocket on the server. https://developers.openai.com/api/docs/guides/realtime
- "`gpt-realtime-2` and `gpt-realtime` also support image input" as an `input_image` part with a `data:image/{format};base64,...` URL. No video. https://developers.openai.com/api/docs/guides/realtime-conversations
- Image input price: $5.00 per 1M tokens for gpt-realtime-2.1, $0.80 per 1M for gpt-realtime-2.1-mini. https://developers.openai.com/api/docs/pricing
- General image token formula (GPT-5.x/6, not stated for realtime): `ceil(w/32) * ceil(h/32)` patches, times 1.2; `high` detail caps at 2,500 patches; 1024x1024 = 1,229 tokens. https://developers.openai.com/api/docs/guides/images-vision
- Which formula the realtime models use: **unconfirmed**.

### Anthropic Claude
- Token cost: `ceil(width/28) * ceil(height/28)` visual tokens. The old `w*h/750` rule is no longer the documented formula. https://platform.claude.com/docs/en/build-with-claude/vision
- High-resolution tier (Claude 4.7 and later): 2,576 px long edge, 4,784 tokens max. Standard tier (all others): 1,568 px, 1,568 tokens. 1920x1080 costs 2,691 tokens on the high tier, 1,560 on standard after downsizing to 1456x819. Same page.
- Formats JPEG, PNG, GIF, WebP. Max 8000x8000 px, 10 MB base64 per image, 128 MB per request, 100 or 600 images per request by context size. Same page.
- More than 20 images in one request: a stricter per-image cap applies; keep each side at or under 3,000 px. Screenshots inside `tool_result` count. Same page.
- Computer use: current toolset `computer_toolset_20260801` (no beta header, 17 member tools including `zoom`). Opus 5.5 accepts only this version. https://platform.claude.com/docs/en/agents-and-tools/tool-use/computer-use-tool
- Recommended display: 1024x768 or 1280x720 for desktop, 1280x800 or 1366x768 for web; avoid above 1920x1080. Same page.
- The API **rejects** an oversized `tool_result` image instead of downscaling it, so the client must resize and map coordinates back by the scale factor. On Retina, halve or downscale by 2. Same page.

### Qwen-Omni-Realtime
- Recommended model `qwen3.8-omni-flash-realtime`. JPG/JPEG only, base64, 256 KB max after encoding (190 KB raw suggested), 480p/720p recommended, 1080p max, 1 image per second recommended, at least one audio frame before any image. https://www.alibabacloud.com/help/en/model-studio/realtime
- Client event `input_image_buffer.append`, max 2 images per second; on WebRTC frames go over the video track instead. https://help.aliyun.com/en/model-studio/client-events
- Image billing: **unconfirmed**.

### xAI
- Voice realtime `wss://api.x.ai/v1/realtime` streams audio and text. https://docs.x.ai/developers/model-capabilities/audio/voice-agent
- Image or video input on the voice endpoint: not documented. A third-party client reports images are accepted and ignored (https://pydantic.dev/docs/ai/realtime/xai/). Treat as **unconfirmed / not supported**.
- Vision via REST: JPEG, PNG, WebP, ICO, 25 MiB per image, model `grok-4.7` in examples, token cost not stated. https://docs.grok.com/docs/guides/image-understanding

### Local runtimes
- Ollama: base64 images in a message's `images` array on `/api/chat`; formats not listed, video not mentioned. https://docs.ollama.com/capabilities/vision
- llama.cpp: vision through libmtmd in `llama-server` (needs `--mmproj` or `-hf`); models include Gemma 3/4, Qwen2/2.5-VL, Pixtral, InternVL, Llama 4 Scout, Qwen2.5/3-Omni; video only for SmolVLM2 video variants. https://github.com/ggml-org/llama.cpp/blob/master/docs/multimodal.md
- LM Studio: OpenAI-compatible Chat Completions "text and images" at `http://localhost:1234/v1`. https://lmstudio.ai/docs/developer/openai-api
- LM Studio base64 `image_url` over REST failed in a 0.3.24 bug report; whether fixed is **unconfirmed**. https://github.com/lmstudio-ai/lmstudio-bug-tracker/issues/968

## 2. Low-CPU capture APIs and change detection

| OS | API | Change signal | Frame only on change | Scaling in capture |
|---|---|---|---|---|
| macOS 12.3+ | ScreenCaptureKit `SCStream` | `SCStreamFrameInfo.dirtyRects` per frame | yes: `SCFrameStatus.idle` when display unchanged | yes: `width`, `height`, `scalesToFit`, `sourceRect` |
| Windows 10 1803+ | Windows.Graphics.Capture | `Direct3D11CaptureFrame.DirtyRegions` + session `DirtyRegionMode` (SDK 26100+) | `MinUpdateInterval` caps rate (SDK 26100+); change-only delivery **unconfirmed** | no output-size setting found; resize on GPU yourself |
| Windows 8+ | DXGI Desktop Duplication | `GetFrameDirtyRects`, `GetFrameMoveRects` | yes: `AcquireNextFrame` times out (`DXGI_ERROR_WAIT_TIMEOUT`) with no update | no |
| Linux Wayland | xdg-desktop-portal ScreenCast + PipeWire | `SPA_META_VideoDamage` buffer meta | compositor dependent, **unconfirmed** | compositor dependent |
| Linux X11 | XShm + XDamage | DamageNotify rectangles | yes, events only on damage | no |

### macOS ScreenCaptureKit
- `SCFrameStatus`: complete, idle ("didn't generate a new frame because the display didn't change"), blank, started, suspended, stopped. Process only `.complete`. https://developer.apple.com/documentation/screencapturekit/scframestatus
- `SCStreamFrameInfo` keys: status, displayTime, scaleFactor, contentScale, contentRect, boundingRect, screenRect, dirtyRects ("areas of a video frame that contain changes"). https://developer.apple.com/documentation/screencapturekit/scstreamframeinfo
- `SCStreamConfiguration`: `width`, `height`, `scalesToFit`, `sourceRect`, `destinationRect`, `preservesAspectRatio`, `pixelFormat`, `minimumFrameInterval`, `queueDepth`, `captureResolution`, `showsCursor`. https://developer.apple.com/documentation/screencapturekit/scstreamconfiguration
- WWDC22 shows reading dirtyRects and encoding only changed areas. https://developer.apple.com/videos/play/wwdc2022/10155/
- That the `width`/`height` downscale runs on the GPU: **unconfirmed** (Apple docs do not say where it runs).

### Windows
- `GraphicsCaptureSession` has `DirtyRegionMode`, `MinUpdateInterval` (get and set), `IsBorderRequired`, `IsCursorCaptureEnabled` (2004+), `IncludeSecondaryWindows`. Base API from Windows 10 1803. https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession
- `MinUpdateInterval` and `GraphicsCaptureDirtyRegionMode` (`ReportOnly` = 0, `ReportAndRender` = 1, UniversalApiContract v19) are documented only for the winrt-26100 SDK and later, i.e. Windows 11 24H2 (build mapping inferred). https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturesession.minupdateinterval , https://learn.microsoft.com/en-us/uwp/api/windows.graphics.capture.graphicscapturedirtyregionmode
- Microsoft gives no description of the two modes. Reading of `ReportOnly` as "report regions without re-rendering unchanged frames": **unconfirmed**.
- DXGI: `AcquireNextFrame` returns a frame "when the operating system either updates the desktop bitmap image or changes the shape or position of a hardware pointer", else times out. `DXGI_ERROR_ACCESS_LOST` on desktop switch or mode change needs a re-create. https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-acquirenextframe
- DXGI dirty rects: "process all move RECTs before it processes dirty RECTs". https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_2/nf-dxgi1_2-idxgioutputduplication-getframedirtyrects

### Linux
- Portal ScreenCast v6: CreateSession, SelectSources, Start, OpenPipeWireRemote. `cursor_mode` 1 hidden, 2 embedded, 4 metadata. `persist_mode` 2 plus single-use `restore_token` skips the picker on later runs. No damage semantics in the portal spec. https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.ScreenCast.html
- `SPA_META_VideoDamage`: array of `spa_meta_region`, ended by an invalid entry. https://docs.pipewire.org/structspa__meta__region.html
- WebRTC only recently began reading this damage meta. https://webrtc.googlesource.com/src/+/f5db32f02a4d4787e746a7d611f3637c55e6d627
- KWin: buffers dropped when `process()` runs slow lose damage events and can corrupt the image. https://bugs.kde.org/show_bug.cgi?id=510561
- X11 DAMAGE: report levels RawRectangles, DeltaRectangles, BoundingBox, NonEmpty; `DamageSubtract` clears repaired areas. https://xorg.freedesktop.org/archive/current/doc/damageproto/damageproto.txt

## 3. Rust crates (crates.io, 2026-12-21)

| Crate | Latest | Released | Dirty rects | Notes |
|---|---|---|---|---|
| `screencapturekit` | 12.0.2 | 2026-12-10 | **yes**: `frame_status()` and dirty rects from `SCStreamFrameInfo` | builds a Swift bridge, so a Swift toolchain is needed at build; macOS 12.3+; 2.6M recent downloads |
| `objc2-screen-capture-kit` | 0.3.2 | 2025-10-04 | yes, raw: `SCStreamFrameInfoDirtyRects`, `SCFrameStatus` | generated bindings, unsafe, no Swift; last release 14 months ago |
| `xcap` | 0.10.2 | 2026-12-19 | **no** (source has no dirty handling) | macOS via objc2-screen-capture-kit, Windows WGC + DXGI, Linux xcb + PipeWire/ashpd; sets `MinUpdateInterval` |
| `scap` | 0.1.0-beta.1 | 2025-08-04 | no: passes `DirtyRegionSettings::Default` | wraps `cidre` (mac), `windows-capture`, `pipewire`; beta, 16 months since release |
| `windows-capture` | 2.0.1 | 2026-08-08 | **yes** on WGC: `Frame::dirty_regions()`, `DirtyRegionSettings`, errors `DirtyRegionUnsupported` on old builds | also ships a DXGI Desktop Duplication API; DXGI dirty-rect exposure **unconfirmed** |
| `enigo` | 0.6.1 | 2025-08-28 | n/a | Windows, macOS, X11 default; Wayland and libei input marked Experimental |
| `rdev` | 0.5.3 | 2023-06-26 | n/a | no release in 3.5 years; treat as stale |
| `jpeg-encoder` | 0.7.1 | 2026-07-27 | n/a | pure Rust, no unsafe by default; `simd` feature is AVX2 only |
| `turbojpeg` | 1.6.0 | 2026-12-13 | n/a | libjpeg-turbo bindings; default build needs CMake, a C compiler and NASM, or `pkg-config` |
| `zune-jpeg` | 0.5.17 | 2026-12-16 | n/a | **decoder only**, cannot encode |
| `fast_image_resize` | 6.2.0 | 2026-11-20 | n/a | SIMD on SSE4.1, AVX2, Neon, Wasm32 SIMD128 |
| `ashpd` | 0.14.3 | 2026-11-21 | n/a | portal wrapper over zbus, for ScreenCast session setup |
| `pipewire` | 0.10.1 | 2026-08-19 | via `libspa` meta | official freedesktop bindings |

Sources: https://crates.io/crates/<name> for versions and dates. Feature and API claims come from each crate's published source (`src/`, `Cargo.toml`, `README.md`) read on 2026-12-21: https://github.com/doom-fish/screencapturekit-rs , https://github.com/madsmtm/objc2 , https://github.com/nashaofu/xcap , https://github.com/helmerapp/scap , https://github.com/NiiightmareXD/windows-capture , https://github.com/enigo-rs/enigo , https://github.com/Narsil/rdev , https://github.com/vstroebel/jpeg-encoder , https://github.com/honzasp/rust-turbojpeg , https://github.com/etemesi254/zune-image , https://github.com/cykooz/fast_image_resize , https://github.com/bilelmoussaoui/ashpd , https://gitlab.freedesktop.org/pipewire/pipewire-rs

## Unconfirmed list
- Gemini Live per-frame billing equals the media-resolution table.
- OpenAI Realtime image token formula and resolution guidance.
- Qwen-Omni and Grok per-image token cost.
- Whether LM Studio's base64 REST bug is fixed.
- WGC `ReportOnly` semantics and change-only frame delivery.
- Whether SCK downscaling runs on the GPU.
- Mutter's damage-meta behavior; whether any compositor sends frames only on change.
- `windows-capture` exposing DXGI dirty and move rects.
