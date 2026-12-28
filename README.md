# GnomeASR

<p align="center">
  <img src="assets/gnome-asr.svg" width="96" height="96" alt="GnomeASR Icon">
</p>

**GnomeASR** is a lightweight native **Rust + GTK4 + Libadwaita** voice dictation & voice editing app for **GNOME on Wayland**, powered by **Groq Whisper**, **Gemini Transcribe 1** & **Local TinyASR (100% offline)**.

Press your global shortcut anywhere on the desktop to dictate naturally in English, Russian, Ukrainian, or mixed speech — or open the standalone **Voice Editor** to rewrite, structure, translate, and refine any text by voice — with **zero temporary files on disk** and **0% CPU when idle**.

---

## Key Features

- **100% RAM Audio Pipeline (Zero SSD Writes)**: Captures `16 kHz mono s16le` PCM directly into memory (`libpulse-simple.so.0` with `pw-record` fallback) and packs a 44-byte WAV header in RAM — no `ffmpeg`, no `/tmp` clutter.
- **Fail-Safe RAM Rescue & One-Shot Re-run**: If a transcription fails, your recording stays safely in RAM with **Retry** and **Save `.wav`** rescue options. When inspecting results in the HUD, you can edit the transcript inline (with a truthful clipboard status badge) or click **Re-run** to re-transcribe the same RAM buffer with another model without changing your Settings default.
- **Standalone Voice Editor (`source_text`)**: Launch from the tray menu, `gnome-asr --edit`, or one click from the HUD result view to edit any clipboard text, note, post, or fresh dictation by voice via **Gemini Transcribe 1 (`Smart` mode, up to 64 KiB, `store: false`)**. Supports multi-turn rewriting, structuring, translation, and appending dictation with **automatic RAM-only version history** (`v0 · Original`, `v1`, `v2`, …) and a toggleable side-by-side **Compare** pane.
- **Three Providers (Groq Whisper, Gemini Transcribe 1 & Local TinyASR)**:
  - **Groq Whisper**: `whisper-large-v3-turbo` (~216× real-time) and `whisper-large-v3`, temperature tuning, and an **editable Style & Punctuation Prompt** (with *Reset to default*).
  - **Gemini Transcribe 1**: `gemini-transcribe-1` with **`Smart`** mode (filler removal, self-corrections, natural punctuation/formatting) and **`Verbatim`** mode, sent with `store: false` for RAM-only privacy.
  - **Local TinyASR (100% Offline)**: Quantized INT4 models covering 75 languages (37 downloadable packs, ~30–38 MiB each, no API key required) with `tinylid` auto-detection, Silero VAD, `tinypar` paragraph formatting, SHA-256 verification, HuggingFace/GitHub mirrors, subtle update badges, background preload during recording, and configurable RAM auto-unload.
  - **Shared Custom Vocabulary & Live HUD Switcher**: One glossary works across all providers (appended to Whisper prompt, sent natively up to 1,000 terms to Gemini, and used for TinyASR context biasing), plus a compact HUD footer dropdown to switch models/providers on the fly — even while recording.
- **Native GNOME Wayland Integration**:
  - **Layout-Independent Global Shortcut (`Super + Z`)**: Registers a dedicated slot in GNOME's `custom-keybindings` (`gnome-asr --toggle`) directly from Settings using hardware keycodes so it fires identically across EN / RU / UK layouts — plus a custom key-capture dialog.
  - **Optional GNOME Shell Helper (`gnome-asr@oleksiym.github.io`)**: Installed automatically by `install.sh` — provides focus-free clipboard (`St.Clipboard`), silent auto-paste with **no Remote Desktop indicator**, **automatic terminal detection** (`Ctrl+Shift+V` in terminals like Ptyxis, GNOME Terminal, kitty, alacritty, ghostty; `Ctrl+V` elsewhere), and layout-independent pasting even on non-Latin (RU/UA) layouts.
  - **Pure Wayland Portal Fallback**: Works out of the box without enabling any extension via `org.freedesktop.portal.Clipboard` + `org.freedesktop.portal.RemoteDesktop` (or choose *Portal only* in Settings).
- **Multi-State Tray Icon (`StatusNotifierItem`)**:
  - Distinct vector badges for **Idle**, **Recording**, **Auto-Stop Warning (< 30s)**, and **Transcribing**.
  - Left-click toggles the HUD window; middle-click toggles recording.
- **Neon Wave HUD & Custom About Dialog**: 9-bar Cairo equalizer, warm-orange 30-second countdown warning, editable result view with live clipboard status, System/Dark/Light themes, and live `EN / RU / UK` UI language switching.

---

## First-Run Setup

1. Open **Settings** (gear icon or tray menu) and either paste your API key from [console.groq.com](https://console.groq.com) (Groq) / [aistudio.google.com](https://aistudio.google.com) (Gemini), **or** download a **Local (TinyASR)** language pack (~38 MB including shared VAD/LID/paragraph models, zero API keys required).
   The compact collapsible **Providers & Prompt** page shows live configuration status for each provider, your shared **Custom Vocabulary** term count, and **Style & Punctuation Prompt** status.
2. Dictate with **`Super + Z`** (or customize the shortcut in **Settings → Shortcuts**).
3. *(Recommended)* Enable the optional **GNOME Shell Helper** (`gnome-extensions enable gnome-asr@oleksiym.github.io` after logging out/in once) for silent paste without the Remote Desktop indicator and automatic terminal detection — or authorize the GNOME **RemoteDesktop** portal once on first paste if you prefer running without extensions.

---

## Quick Install (Fedora / GNOME Wayland)

```bash
curl -fsSL https://raw.githubusercontent.com/OleksiyM/GnomeASR/main/install.sh | bash
```

Downloads the signed release tarball for `x86_64` or `aarch64`, verifies `SHA256SUMS` (and SLSA provenance when `gh` is available), installs to `~/Applications/GnomeASR`, copies the optional GNOME Shell Helper extension, and configures your desktop launcher.

To uninstall (cleans up its GNOME shortcut automatically; add `--purge` to delete config & keyring secret):

```bash
~/Applications/GnomeASR/uninstall.sh
```

---

## CLI Usage

```text
gnome-asr [OPTIONS]
  --toggle               Toggle voice recording in the running instance
  --show                 Show and focus the GnomeASR HUD window
  --edit                 Open the Voice Editor window
  --background           Start quietly in the top-bar tray
  --quit                 Quit the running instance
  -V, --version          Print version and exit
  -h, --help             Print help and exit
```

---

## Build from Source

```bash
sudo dnf install -y git cargo rust gtk4-devel libadwaita-devel libsoup3-devel cairo-devel
git clone https://github.com/OleksiyM/GnomeASR.git
cd GnomeASR
cargo build --release --locked
```

Runtime requirements: `gtk4`, `libadwaita`, `libsoup3`, `xdg-desktop-portal-gnome`, PipeWire/PulseAudio (`libpulse-simple.so.0` or `pw-record`), and `libsecret` (`secret-tool`) for GNOME Keyring storage.

Set `GNOME_ASR_DEBUG=1` if you want verbose Wayland portal clipboard/paste diagnostics in stderr.

---

## Authors & License

* **Alex (OleksiyM)** — Product vision, architecture & QA
* **Eva** — Engineering & visual craft

Licensed under the [GNU General Public License v3.0 or later](LICENSE).

Includes vendored [`tinyasr`](vendor/tinyasr/UPSTREAM.md) (GPL-3.0-or-later) and downloads [Silero VAD](https://github.com/snakers4/silero-vad) (MIT) and quantized TinyASR models on demand from HuggingFace / GitHub.
