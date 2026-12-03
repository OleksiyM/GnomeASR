# GnomeASR

<p align="center">
  <img src="assets/gnome-asr.svg" width="96" height="96" alt="GnomeASR Icon">
</p>

**GnomeASR** is a lightweight, zero-extension native **Rust + GTK4 + Libadwaita** voice dictation app for **GNOME on Wayland**, powered by the **Groq Whisper API**.

Press your global shortcut anywhere on the desktop, dictate naturally in English, Russian, Ukrainian, or mixed speech, and let GnomeASR transcribe and paste directly into your active window — with **zero temporary files on disk** and **0% CPU when idle**.

---

## Key Features

- **100% RAM Audio Pipeline (Zero SSD Writes)**: Captures `16 kHz mono s16le` PCM directly into memory (`libpulse-simple.so.0` with `pw-record` fallback) and packs a 44-byte WAV header in RAM — no `ffmpeg`, no `/tmp` clutter.
- **Fail-Safe RAM Rescue**: If Groq is unreachable or your key is missing, your recording remains safely in RAM with **Retry** and **Save `.wav`** options.
- **Groq Whisper V3 Turbo & Large V3**: Defaults to `whisper-large-v3-turbo` (~216× real-time) with one-click switching to `whisper-large-v3`, temperature control, an **editable Style & Punctuation Prompt** (with *Reset to default*), and a **Custom Vocabulary** list.
- **Zero GNOME Extensions**:
  - **Layout-Independent Global Shortcut (`Super + Z`)**: Registers a dedicated slot in GNOME's `custom-keybindings` (`gnome-asr --toggle`) directly from Settings using hardware keycodes so it fires identically across EN / RU / UK layouts — plus a custom key-capture dialog.
  - **Focus-Free Wayland Clipboard & Auto-Paste**: Copies via `org.freedesktop.portal.Clipboard` (and `gdk::Clipboard` when focused) and emits `Ctrl+V`, `Shift+Insert`, or `Ctrl+Shift+V` (terminal-friendly!) via `org.freedesktop.portal.RemoteDesktop`. Works reliably even when the HUD window is hidden (`--background`) without stealing focus from your editor.
- **Multi-State Tray Icon (`StatusNotifierItem`)**:
  - Distinct vector badges for **Idle**, **Recording**, **Auto-Stop Warning (< 30s)**, and **Transcribing**.
  - Left-click toggles the HUD window; middle-click toggles recording.
- **Neon Wave HUD & Custom About Dialog**: 9-bar Cairo equalizer, warm-orange 30-second countdown warning, System/Dark/Light themes, and live `EN / RU / UK` UI language switching.

---

## First-Run Setup

1. Open **Settings** (gear icon or tray menu) and paste your free Groq API key from [console.groq.com](https://console.groq.com).
2. Dictate with **`Super + Z`** (or customize the shortcut in **Settings → Shortcuts**).
3. On the first dictation into the clipboard/active window, GNOME prompts once to authorize **RemoteDesktop** keyboard & clipboard access; GnomeASR saves the `restore_token` so subsequent dictations paste silently.

---

## Quick Install (Fedora / GNOME Wayland)

```bash
curl -fsSL https://raw.githubusercontent.com/OleksiyM/GnomeASR/main/install.sh | bash
```

Downloads the signed release tarball for `x86_64` or `aarch64`, verifies `SHA256SUMS` (and SLSA provenance when `gh` is available), installs to `~/Applications/GnomeASR`, and configures your desktop launcher.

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

Licensed under the [MIT License](LICENSE).
