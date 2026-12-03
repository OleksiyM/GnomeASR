# Changelog

All notable changes to **GnomeASR** will be documented in this file.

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
