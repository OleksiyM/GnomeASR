# Security Policy

## Scope & Privacy Model

- **Zero disk audio cache**: Voice recordings are held exclusively in process memory (`Vec<i16>` / `Vec<u8>`) and dropped immediately once transcription succeeds or the user discards a failed attempt.
- **API Key storage**: Groq API keys are stored in GNOME Keyring via `secret-tool` (`application=io.github.OleksiyM.GnomeASR`, `key=groq_api_key`), falling back to a `0600` file inside `$XDG_CONFIG_HOME/gnome-asr/` when no keyring daemon is available.
- **Transport**: All Groq API requests and GitHub update checks use HTTPS (`libsoup3` / `curl --proto =https`).

## Reporting a Vulnerability

Please open a private security advisory on GitHub (`OleksiyM/GnomeASR`) or contact the maintainer directly rather than disclosing unpatched vulnerabilities in public issues.
