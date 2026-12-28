#!/usr/bin/env bash
# GnomeASR removal. Usage: bash uninstall.sh [--purge]
# Settings (~/.config/gnome-asr), local models (~/.local/share/gnome-asr), and API keys in GNOME Keyring are kept unless --purge is given.
asr_uninstall() (
    set -euo pipefail
    fail() { printf 'Uninstall failed: %s\n' "$*" >&2; exit 1; }
    app_id=io.github.OleksiyM.GnomeASR
    uuid=gnome-asr@oleksiym.github.io
    app_dir=${GNOME_ASR_APP_DIR:-"$HOME/Applications/GnomeASR"}
    data_dir=${XDG_DATA_HOME:-"$HOME/.local/share"}
    config_dir=${XDG_CONFIG_HOME:-"$HOME/.config"}
    slot='/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/gnome-asr/'
    purge=no
    for arg in "$@"; do
        case "$arg" in
            --purge) purge=yes ;;
            -h|--help)
                printf '%s\n' 'Uninstall: bash uninstall.sh [--purge]' \
                    'Stops GnomeASR, removes desktop launchers and its GNOME custom shortcut.' \
                    'Settings, downloaded local models, and API keys are kept unless --purge is supplied.'
                exit 0 ;;
            *) fail "Unknown option: $arg" ;;
        esac
    done

    printf '%s\n' '' '📦 GnomeASR · uninstall' ''
    [[ $EUID -ne 0 ]] || fail 'Run as your desktop user, not with sudo.'
    for directory in "$app_dir" "$data_dir" "$config_dir"; do
        [[ $directory == /* && $directory != / ]] || fail 'Installation and XDG paths must be absolute, non-root paths.'
    done

    printf '🛑 Stopping running GnomeASR instances…\n'
    pkill -x 'gnome-asr' 2>/dev/null || true

    printf '⌨️  Removing GnomeASR GNOME custom shortcut (preserving other shortcuts)…\n'
    if command -v gsettings >/dev/null; then
        current_list=$(gsettings get org.gnome.settings-daemon.plugins.media-keys custom-keybindings 2>/dev/null || echo '[]')
        if [[ "$current_list" == *"$slot"* ]] && command -v python3 >/dev/null; then
            updated_list=$(python3 -c '
import ast, sys
slot = sys.argv[1]
raw = sys.argv[2].strip()
if raw.startswith("@as "):
    raw = raw[4:]
items = [x for x in ast.literal_eval(raw) if x != slot]
print("@as []" if not items else repr(items))
' "$slot" "$current_list" 2>/dev/null || echo '')
            if [[ -n "$updated_list" ]]; then
                gsettings set org.gnome.settings-daemon.plugins.media-keys custom-keybindings "$updated_list" 2>/dev/null || true
            fi
        fi
        gsettings reset-recursively "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding:$slot" 2>/dev/null || true
    fi

    printf '🗑️  Removing application files and desktop integration…\n'
    if command -v gnome-extensions >/dev/null; then
        gnome-extensions disable "$uuid" 2>/dev/null || true
    fi
    rm -f -- "$data_dir/applications/$app_id.desktop" \
        "$config_dir/autostart/$app_id.desktop" \
        "$data_dir/icons/hicolor/scalable/apps/$app_id.svg" \
        "$app_dir/gnome-asr" "$app_dir/uninstall.sh" \
        "$app_dir/README.md" "$app_dir/LICENSE" "$app_dir/CHANGELOG.md"
    rm -rf -- "$app_dir/data" "$app_dir/assets" "$app_dir/extension" \
        "$data_dir/gnome-shell/extensions/$uuid" 2>/dev/null || true
    rmdir -- "$app_dir" 2>/dev/null || true

    if [[ $purge == yes ]]; then
        printf '%s\n' '⚠️  Purging settings, downloaded local models, and API keys.'
        rm -rf -- "$config_dir/gnome-asr" "$data_dir/gnome-asr" "$HOME/.cache/gnome-asr"
        if command -v secret-tool >/dev/null; then
            secret-tool clear application "$app_id" key groq_api_key 2>/dev/null || true
            secret-tool clear application "$app_id" key gemini_api_key 2>/dev/null || true
        fi
    else
        printf '%s\n' '📝 Settings, downloaded local models, and API keys were kept (use --purge to remove them).'
    fi

    if command -v update-desktop-database >/dev/null; then
        update-desktop-database "$data_dir/applications" 2>/dev/null || true
    fi
    if command -v gtk-update-icon-cache >/dev/null; then
        gtk-update-icon-cache -q -t "$data_dir/icons/hicolor" 2>/dev/null || true
    fi
    printf '%s\n' '' '✅ GnomeASR uninstalled successfully.'
)
asr_uninstall "$@"
