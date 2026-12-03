// Optional GNOME Shell Helper for GnomeASR
// Provides focus-free clipboard and silent virtual keyboard paste without the Remote Desktop indicator.

import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import { Extension } from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Keyboard from 'resource:///org/gnome/shell/ui/status/keyboard.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

const HELPER_PATH = '/io/github/OleksiyM/GnomeASR/Helper';
const HELPER_IFACE_XML = `
<node>
  <interface name="io.github.OleksiyM.GnomeASR.Helper">
    <method name="Ping">
      <arg type="s" name="version" direction="out"/>
    </method>
    <method name="Copy">
      <arg type="s" name="text" direction="in"/>
      <arg type="b" name="ok" direction="out"/>
    </method>
    <method name="Paste">
      <arg type="s" name="text" direction="in"/>
      <arg type="s" name="mode" direction="in"/>
      <arg type="b" name="ok" direction="out"/>
    </method>
  </interface>
</node>
`;

const TERMINAL_RE =
    /terminal|console|ptyxis|kitty|alacritty|wezterm|ghostty|foot|konsole|tilix|terminator|warp|urxvt|xterm/i;

const NON_LATIN_LAYOUT_RE =
    /^(ru|ua|uk|by|bg|rs|mk|kz|kg|mn|tj|uz|ge|am|gr|il|he|ara|ar|fa|ur|ps|th|kh|la|mm|in|bd|lk|np|pk|bt|cn|tw|hk|jp|kr|et|mv)\b/i;

// Linux evdev keycodes (physical keys).
const KEY_LEFTCTRL = 29;
const KEY_LEFTSHIFT = 42;
const KEY_V = 47;
const KEY_INSERT = 110;

export default class GnomeAsrHelperExtension extends Extension {
    enable() {
        this._alive = true;
        this._clipboard = St.Clipboard.get_default();
        this._keyboard = null;
        this._pasteTimeoutId = 0;
        this._layoutTimeoutId = 0;
        this._restoreTimeoutId = 0;
        this._savedSource = null;

        this._dbusImpl = Gio.DBusExportedObject.wrapJSObject(HELPER_IFACE_XML, this);
        this._dbusImpl.export(Gio.DBus.session, HELPER_PATH);
    }

    disable() {
        this._alive = false;
        this._clearTimer('_pasteTimeoutId');
        this._clearTimer('_layoutTimeoutId');
        this._clearTimer('_restoreTimeoutId');
        this._restoreSavedSource();
        if (this._dbusImpl) {
            this._dbusImpl.unexport();
            this._dbusImpl = null;
        }
        this._keyboard = null;
        this._clipboard = null;
    }

    _clearTimer(prop) {
        if (this[prop]) {
            GLib.source_remove(this[prop]);
            this[prop] = 0;
        }
    }

    _restoreSavedSource() {
        if (this._savedSource) {
            try {
                this._savedSource.activate(false);
            } catch {
                // Ignore if input source is no longer registered.
            }
            this._savedSource = null;
        }
    }

    _restoreLayoutSoon() {
        this._clearTimer('_restoreTimeoutId');
        if (!this._savedSource) {
            return;
        }
        this._restoreTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 40, () => {
            this._restoreTimeoutId = 0;
            this._restoreSavedSource();
            return GLib.SOURCE_REMOVE;
        });
    }

    _findLatinSource(manager) {
        const sources = Object.values(manager?.inputSources ?? {});
        return (
            sources.find(s => s?.id === 'us' || s?.id?.startsWith('us+')) ??
            sources.find(s => s?.id && !NON_LATIN_LAYOUT_RE.test(s.id)) ??
            null
        );
    }

    Ping() {
        return this.metadata['version-name'] ?? '1.1.0';
    }

    Copy(text) {
        if (!this._alive || Main.sessionMode.isLocked || typeof text !== 'string') {
            return false;
        }
        this._clipboard.set_text(St.ClipboardType.CLIPBOARD, text);
        return true;
    }

    Paste(text, mode) {
        if (!this.Copy(text)) {
            return false;
        }
        const targetWindow = global.display.focus_window;
        this._clearTimer('_pasteTimeoutId');
        this._pasteTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 50, () => {
            this._pasteTimeoutId = 0;
            this._waitAndPaste(targetWindow, mode, 0);
            return GLib.SOURCE_REMOVE;
        });
        return true;
    }

    _waitAndPaste(targetWindow, mode, attempt) {
        if (!this._alive || Main.sessionMode.isLocked) {
            return;
        }
        if (targetWindow && global.display.focus_window !== targetWindow) {
            return;
        }
        const modifiers = global.get_pointer()[2];
        const held = Clutter.ModifierType.SHIFT_MASK |
            Clutter.ModifierType.CONTROL_MASK |
            Clutter.ModifierType.MOD1_MASK |
            Clutter.ModifierType.SUPER_MASK;
        if ((modifiers & held) && attempt < 20) {
            this._pasteTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 25, () => {
                this._pasteTimeoutId = 0;
                this._waitAndPaste(targetWindow, mode, attempt + 1);
                return GLib.SOURCE_REMOVE;
            });
            return;
        }
        if (!(modifiers & held)) {
            this._pasteWithLatinLayout(targetWindow, mode);
        }
    }

    _resolveKeycodes(targetWindow, mode) {
        switch (mode) {
        case 'shift_insert':
            return [KEY_LEFTSHIFT, KEY_INSERT];
        case 'ctrl_shift_v':
            return [KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_V];
        case 'ctrl_v':
            return [KEY_LEFTCTRL, KEY_V];
        case 'auto':
        default: {
            const win = targetWindow ?? global.display.focus_window;
            if (!win) {
                return [KEY_LEFTCTRL, KEY_V];
            }
            const app = Shell.WindowTracker.get_default().get_window_app(win);
            const haystack = `${app?.get_id() ?? ''} ${app?.get_name() ?? ''} ${win.get_wm_class() ?? ''}`;
            return TERMINAL_RE.test(haystack)
                ? [KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_V]
                : [KEY_LEFTCTRL, KEY_V];
        }
        }
    }

    _pasteWithLatinLayout(targetWindow, mode) {
        const keycodes = this._resolveKeycodes(targetWindow, mode);
        if (!keycodes.includes(KEY_V)) {
            this._sendKeycodes(keycodes);
            return;
        }

        const manager = Keyboard.getInputSourceManager();
        const current = manager?.currentSource ?? null;
        if (current && NON_LATIN_LAYOUT_RE.test(current.id ?? '')) {
            const latin = this._findLatinSource(manager);
            if (latin && latin !== current) {
                this._clearTimer('_layoutTimeoutId');
                this._clearTimer('_restoreTimeoutId');
                if (!this._savedSource) {
                    this._savedSource = current;
                }
                latin.activate(false);
                this._layoutTimeoutId = GLib.timeout_add(GLib.PRIORITY_DEFAULT, 30, () => {
                    this._layoutTimeoutId = 0;
                    if (!this._alive || Main.sessionMode.isLocked ||
                        (targetWindow && global.display.focus_window !== targetWindow)) {
                        this._restoreSavedSource();
                        return GLib.SOURCE_REMOVE;
                    }
                    this._sendKeycodes(keycodes);
                    this._restoreLayoutSoon();
                    return GLib.SOURCE_REMOVE;
                });
                return;
            }
        }

        this._sendKeycodes(keycodes);
        if (this._savedSource) {
            this._restoreLayoutSoon();
        }
    }

    _sendKeycodes(keycodes) {
        let keyboard = null;
        const pressed = [];
        try {
            keyboard = this._keyboard ??= Clutter.get_default_backend()
                .get_default_seat()
                .create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
            for (const code of keycodes) {
                pressed.push(code);
                keyboard.notify_key(GLib.get_monotonic_time(), code, Clutter.KeyState.PRESSED);
            }
        } catch (error) {
            console.warn(`GnomeASR Helper paste failed: ${error.message}`);
        } finally {
            if (keyboard) {
                for (const code of pressed.reverse()) {
                    try {
                        keyboard.notify_key(GLib.get_monotonic_time(), code, Clutter.KeyState.RELEASED);
                    } catch (error) {
                        console.warn(`GnomeASR Helper key release failed: ${error.message}`);
                    }
                }
            }
        }
    }
}
