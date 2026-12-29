# Changelog

All notable changes to **GnomeASR** will be documented in this file.

## [1.4.1] — 2026-12-29

### Fixed
- Fixed high idle RSS/PSS (~400+ MB) after unloading local `TinyASR` models on Linux (`glibc`) caused by per-thread 64 MiB malloc arenas accumulated across rotating GLib `GThreadPool` workers and unreleased heap pages.
- Route all local `TinyASR` preload and transcription work through a single lazy dedicated worker thread (`gnome-asr-local`), drop model instances outside the mutex, drop PCM buffers promptly after `finish()`, and call `libc::malloc_trim(0)` on Linux/glibc after load, transcription, and unload so freed pages return immediately to the OS.

## [1.4.0] — 2026-12-28

### Added
- **100% Offline Local (`TinyASR`) provider**:
  - Quantized INT4 speech recognition with zero API keys required, powered by the vendored zero-dependency `tinyasr` crate (`vendor/tinyasr`, API v10).
  - On-demand model manager with **37 downloadable language packs covering 75 languages** (plus shared `silero_vad.onnx`, `tinylid.bin`, and `tinypar.tpar` core files) fetched from HuggingFace with GitHub mirror fallback and uncompressed **SHA-256 verification**.
  - **Smart local runtime**: `tinylid` spoken language auto-detection across all installed packs in `Auto` mode, Silero VAD filtering, `tinypar` automatic paragraph formatting, and `Custom Vocabulary` context biasing (`set_context_phrases`).
  - **Background preload & configurable RAM auto-unload**: preloads the model while recording so post-stop transcription starts immediately; choose `Immediately`, `After 1 min`, `After 5 min` (default), `After 15 min`, or `Never`, plus a live RAM status row with manual **Unload now**.
  - **Silent model update checks**: `models-manifest.json` checked silently once per day on startup (configurable) and on demand in Settings, showing subtle HUD/Settings badges without GNOME desktop notifications and distinguishing compatible weight updates from format upgrades requiring a newer `GnomeASR`.

### Changed
- **Redesigned `Providers & Prompt` Settings**:
  - Consolidated `Groq Whisper` and `Gemini Transcribe` into a compact collapsible **Cloud Providers** group with live configuration status subtitles (`Configured · …` / `API key not set`).
  - Converted `Custom Vocabulary` (with live shared term count) and `Style & Punctuation Prompt` (with `Default` / `Customized` status and conditional `Reset to default`) into clean collapsible Libadwaita cards.
  - Shortened `ComboRow` subtitles across `EN / RU / UK` so selected values never clip; fixed the pack manager ordering and dynamic expander pack count.
- Updated `README.md`, desktop metadata, `site/`, `pages.yml` (publishes `models-manifest.json` to GitHub Pages), `uninstall.sh` messages, and `EN / RU / UK` translations.
- Relicensed from MIT to **GPL-3.0-or-later** for compliance with `tinyasr`.

## [1.3.0] — 2026-12-20

### Added
- **Standalone Voice Editor (`--edit`, Tray menu & HUD hand-off)**:
  - Dedicated resizable Libadwaita window for iterative voice editing of any text (from clipboard, pasted notes/posts, fresh dictation, or one-click hand-off from the HUD `Success` screen) while keeping the classic 370×350 dictation HUD minimal and untouched.
  - Powered by **Gemini Transcribe 1 (`source_text`, `Smart` mode, up to 64 KiB UTF-8, `store: false`)** for spoken rewriting, structuring, formatting, translation, targeted edits, and appending dictation.
  - **Automatic RAM-only version history (`v0 · Original`, `v1`, `v2`, …)**: auto-snapshots before each voice edit and preserves manual edits & branched iterations without overwriting prior versions, with `← / vX / vY / →` navigation.
  - **Split Compare view**: toggleable side-by-side read-only comparison pane against `v0 · Original` or any prior version.
  - **Fail-safe RAM Retry & Gemini key guidance**: failed edits preserve the recorded instruction in RAM with inline **Retry** without losing text; missing Gemini API key shows an actionable Settings banner and disables voice actions cleanly.
  - Coordinated microphone lock and tray status synchronization across the main HUD and Voice Editor (global shortcut stops an active Voice Editor recording).

### Changed
- Updated app description and positioning to reflect both voice dictation and voice editing across `Cargo.toml`, desktop metadata, `README.md`, and `site/`.
- Added `Open Voice Editor` desktop launcher action (`gnome-asr --edit`) and refreshed EN / RU / UK translations.

## [1.2.4] — 2026-12-20

### Fixed
- Fixed in-process `libpulse-simple.so.0` audio capture never activating due to looking up the nonexistent `pa_simple_strerror` symbol instead of `pa_strerror` (which previously caused `GnomeASR` to always fall back to `pw-record` and fail on systems without `pipewire-utils`).
- Made `pa_strerror` lookup optional with a numeric error-code fallback so core capture only requires `pa_simple_new`, `pa_simple_read`, and `pa_simple_free`.

## [1.2.3] — 2026-12-18

### Fixed
- Fixed **Retry** after a failed one-shot **Re-run** (e.g., HTTP 503 from Gemini) silently falling back to the default footer model with `is_rerun = false` instead of retrying the model and mode that actually failed.
- Display the pending retry model caption on the Failure screen and update it automatically if the user explicitly switches models via the HUD footer or Settings while on the Failure screen.
- Fixed silent failure swallowing when background clipboard copy fails after a **Re-run** while the HUD window is unfocused (now falls back to presenting the window and copying via GTK clipboard, matching standard dictation).

## [1.2.2] — 2026-12-17

### Fixed
- Fixed dark-mode unreadable dark text inside the HUD transcript editor (`GtkTextView`) when the system switches from light to dark theme while the background instance has not yet shown the result view (use `alpha(currentColor, 0.0)` on `.asr-transcript-view` so GTK4 refreshes `GtkTextLayout` default text attributes on theme switches).

## [1.2.1] — 2026-12-14

### Changed
- Upgraded Gemini speech-to-text model to **Gemini Transcribe 1 (`gemini-transcribe-1`)** — official drop-in successor to `gemini-3.5-transcribe` with significantly higher rate limits, lower per-minute pricing, and support for up to 93 languages.
- Existing `config.toml` files referencing `gemini35_transcribe` migrate seamlessly to `gemini_transcribe1` via serde alias.

## [1.2.0] — 2026-12-13

### Added
- **Gemini 3.5 Transcribe (`gemini-3.5-transcribe`) provider**:
  - Native REST client built over `libsoup3` using the Gemini Interactions API (`store: false` for RAM-only privacy, inline base64 WAV, BCP-47 language hints, and native `custom_vocabulary` up to 1,000 terms).
  - Supports both **`Smart`** mode (disfluency removal, inline self-corrections, structured punctuation/lists) and **`Verbatim`** mode.
- **Multi-Provider Settings & Live HUD Switcher**:
  - Separate Groq and Gemini API keys stored in GNOME Keyring (with `0600` config file fallback), active provider selector, and default Gemini transcription mode in Settings.
  - Compact HUD footer dropdown to switch active provider/model/mode in one click — including live switching while recording is already in progress.
- **Editable HUD Result & One-Shot RAM Re-run**:
  - Replaced the static transcript label with an editable `TextView` and truthful clipboard status pill (`Copied to clipboard` → `Edited — not copied` with dynamic `Copy` / `Done` emphasis).
  - Added a **`Re-run`** dropdown on the result screen to re-transcribe the RAM WAV buffer through any other configured model without changing your Settings default.

### Fixed & Changed
- Removed the inner `GtkScrolledWindow` undershoot shadow line in the transcript card and clipped scrolled content cleanly to the rounded border.
- Updated `uninstall.sh --purge` to clear both `groq_api_key` and `gemini_api_key` from GNOME Keyring.
- Refreshed EN / RU / UK translations, desktop metadata, documentation, and the project website (`site/`).

## [1.1.0] — 2026-12-03

### Added
- **Optional GNOME Shell Helper (`gnome-asr@oleksiym.github.io`)**:
  - Focus-free clipboard (`St.Clipboard`) and silent `Clutter` virtual keyboard auto-paste without triggering GNOME's orange Remote Desktop indicator.
  - **Terminal-aware `Auto` paste shortcut**: automatically sends `Ctrl+Shift+V` in terminals (Ptyxis, GNOME Terminal, Console, kitty, alacritty, ghostty, wezterm, foot, konsole, etc.) and `Ctrl+V` elsewhere.
  - **Layout-independent pasting on non-Latin layouts**: silently toggles to a Latin input source for ~70 ms when pasting chords containing `V` on Russian, Ukrainian, and other non-Latin layouts, then restores the previous layout automatically.
- **Hybrid Clipboard & Paste Method setting**: choose between `Auto` (GNOME Helper → RemoteDesktop Portal fallback, with live status check in Settings) and `Portal only`.

### Fixed & Changed
- Immediately close active `RemoteDesktop` sessions when Auto-paste is turned off (or when switching to the active GNOME Helper) so the Remote Desktop indicator disappears right away.
- Package and manage the optional helper extension cleanly in `scripts/build-package.sh`, `install.sh`, and `uninstall.sh`.
- Streamlined GitHub Actions CI (`build.yml` with Cargo caching and leaner Fedora 44 container setup).

## [1.0.0] — 2026-12-03

### Added
- Native **Rust + GTK4 + Libadwaita + Cairo** desktop application (`gnome-asr`) for GNOME Wayland with **0% CPU idle footprint** and **zero GNOME Shell extensions**.
- **100% RAM-only audio pipeline**: captures 16 kHz mono 16-bit PCM directly into memory via `libpulse-simple.so.0` (with `pw-record` fallback) and packs standard 44-byte WAV buffers in RAM without touching the SSD.
- **Fail-safe RAM Rescue**: if Groq transcription fails (network drop, 429, missing key), the recorded audio stays in memory with one-click **Retry** and **Save `.wav`** rescue actions.
- **Groq Whisper API integration**: supports both `whisper-large-v3-turbo` (default) and `whisper-large-v3`, temperature tuning, editable Style & Punctuation Prompt (with *Reset to default*), and Custom Vocabulary glossary.
- **Wayland Smart Auto-Paste & Background Clipboard**: copies transcripts via `org.freedesktop.portal.Clipboard` (or `gdk::Clipboard` when focused) and emits paste keystrokes (`Ctrl+V`, `Shift+Insert`, `Ctrl+Shift+V`) through `org.freedesktop.portal.RemoteDesktop` with persistent `restore_token` — works even when the HUD window is hidden.
- **1-Click GNOME Shortcut integration**: registers/updates `/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/gnome-asr/` directly from Settings using layout-independent hardware keycodes (default `Super + Z`), plus custom key capture dialog.
- **Multi-state StatusNotifierItem Tray Icon**: distinct vector Cairo badges for *Idle*, *Recording*, *Auto-Stop Warning (< 30s)*, and *Transcribing*, plus middle-click recording toggle.
- **Neon Wave HUD & Custom About Dialog**: 9-bar Cairo audio visualizer, warm-orange 30-second auto-stop countdown, System/Dark/Light themes, live `EN / RU / UK` UI switching, and liquid-neon About card with live GitHub release check.
- **Automation & Website**: Fedora 44 `x86_64` / `aarch64` CI, reproducible release archives with SLSA provenance attestation, `install.sh` / `uninstall.sh`, and interactive landing page in `site/`.
