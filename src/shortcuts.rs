use gio::prelude::*;
use gtk::gdk;
use gtk::gdk::prelude::DisplayExtManual;
use std::path::Path;

const MEDIA_KEYS_SCHEMA: &str = "org.gnome.settings-daemon.plugins.media-keys";
const CUSTOM_KEYBINDING_SCHEMA: &str =
    "org.gnome.settings-daemon.plugins.media-keys.custom-keybinding";
pub const GNOME_ASR_SLOT_PATH: &str =
    "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/gnome-asr/";
const SHORTCUT_NAME: &str = "GnomeASR Dictation";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutSyncState {
    Registered,
    RegisteredWithConflict,
    Disabled,
    UnsupportedDesktop,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ModFlags {
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub super_key: bool,
}

impl ModFlags {
    pub fn as_canonical_prefix(self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push_str("<Control>");
        }
        if self.shift {
            out.push_str("<Shift>");
        }
        if self.alt {
            out.push_str("<Alt>");
        }
        if self.super_key {
            out.push_str("<Super>");
        }
        out
    }

    pub fn from_gdk(mods: gdk::ModifierType) -> Self {
        Self {
            ctrl: mods.contains(gdk::ModifierType::CONTROL_MASK),
            shift: mods.contains(gdk::ModifierType::SHIFT_MASK),
            alt: mods.contains(gdk::ModifierType::ALT_MASK),
            super_key: mods.contains(gdk::ModifierType::SUPER_MASK),
        }
    }

    pub fn any(self) -> bool {
        self.ctrl || self.shift || self.alt || self.super_key
    }
}

pub fn preset_shortcuts() -> &'static [(&'static str, &'static str)] {
    &[
        ("<Super>z", "Super + Z"),
        ("<Alt>z", "Alt + Z"),
        ("<Super><Shift>space", "Super + Shift + Space"),
        ("<Control><Shift>k", "Ctrl + Shift + K"),
    ]
}

pub fn is_preset_binding(binding: &str) -> bool {
    let trimmed = binding.trim();
    preset_shortcuts()
        .iter()
        .any(|&(raw, _)| raw.eq_ignore_ascii_case(trimmed))
}

pub fn parse_accelerator_parts(binding: &str) -> (ModFlags, &str) {
    let mut rest = binding.trim();
    let mut mods = ModFlags::default();

    while let Some(after_open) = rest.strip_prefix('<') {
        let Some(end_idx) = after_open.find('>') else {
            break;
        };
        let token = &after_open[..end_idx];
        match token.to_ascii_lowercase().as_str() {
            "control" | "primary" | "ctrl" => mods.ctrl = true,
            "shift" => mods.shift = true,
            "alt" | "mod1" => mods.alt = true,
            "super" | "mod4" => mods.super_key = true,
            _ => {}
        }
        rest = &after_open[end_idx + 1..];
    }

    (mods, rest.trim())
}

fn is_ascii_base_char(ch: char) -> bool {
    ch.is_ascii_lowercase()
        || ch.is_ascii_digit()
        || matches!(
            ch,
            '-' | '=' | '[' | ']' | '\\' | ';' | '\'' | ',' | '.' | '/' | '`'
        )
}

fn is_layout_invariant_key(key_name: &str) -> bool {
    if key_name.starts_with("0x") || key_name.starts_with("0X") {
        return true;
    }
    if matches!(
        key_name,
        "space"
            | "Tab"
            | "ISO_Left_Tab"
            | "Return"
            | "KP_Enter"
            | "Escape"
            | "BackSpace"
            | "Delete"
            | "Insert"
            | "Home"
            | "End"
            | "Page_Up"
            | "Page_Down"
            | "Prior"
            | "Next"
            | "Up"
            | "Down"
            | "Left"
            | "Right"
            | "Pause"
            | "Print"
            | "Break"
    ) {
        return true;
    }
    if let Some(num) = key_name.strip_prefix('F')
        && let Ok(n) = num.parse::<u8>()
        && (1..=24).contains(&n)
    {
        return true;
    }
    false
}

fn resolve_latin_key_from_keycode(display: &gdk::Display, keycode: u32) -> Option<gdk::Key> {
    let entries = display.map_keycode(keycode)?;
    let pick = |require_group_zero: bool| -> Option<gdk::Key> {
        entries.iter().find_map(|(km, k)| {
            if km.level() != 0 || (require_group_zero && km.group() != 0) {
                return None;
            }
            let lower = k.to_lower();
            let ch = lower.to_unicode()?;
            is_ascii_base_char(ch).then_some(lower)
        })
    };
    pick(true).or_else(|| pick(false))
}

/// Normalizes a captured key press into a layout-independent canonical accelerator
/// (e.g. pressing physical `Super + я` on RU produces `"<Super>z"`).
pub fn normalize_captured_shortcut(
    display: Option<&gdk::Display>,
    keyval: gdk::Key,
    keycode: u32,
    mods: gdk::ModifierType,
) -> Option<String> {
    if matches!(
        keyval,
        gdk::Key::Control_L
            | gdk::Key::Control_R
            | gdk::Key::Alt_L
            | gdk::Key::Alt_R
            | gdk::Key::Shift_L
            | gdk::Key::Shift_R
            | gdk::Key::Super_L
            | gdk::Key::Super_R
            | gdk::Key::Meta_L
            | gdk::Key::Meta_R
            | gdk::Key::ISO_Next_Group
            | gdk::Key::ISO_Prev_Group
            | gdk::Key::ISO_Level3_Shift
    ) {
        return None;
    }

    let flag_mods = ModFlags::from_gdk(mods);
    if !flag_mods.any() {
        return None;
    }

    let canonical_key = display
        .and_then(|d| resolve_latin_key_from_keycode(d, keycode))
        .unwrap_or_else(|| keyval.to_lower());

    let suffix = if let Some(name) = canonical_key.name() {
        let s = name.as_str();
        if s.chars().count() == 1 {
            s.to_ascii_lowercase()
        } else {
            s.to_string()
        }
    } else if keycode >= 8 {
        format!("0x{keycode:02x}")
    } else {
        return None;
    };

    Some(format!("{}{}", flag_mods.as_canonical_prefix(), suffix))
}

/// Converts a canonical accelerator (e.g. `"<Super>z"`) into Mutter's hardware-keycode
/// accelerator (`"<Super>0x34"`) so GNOME triggers the shortcut identically across US/RU/UA layouts.
pub fn resolve_mutter_binding(binding: &str) -> String {
    let trimmed = binding.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let (mods, key_part) = parse_accelerator_parts(trimmed);
    if key_part.is_empty() {
        return String::new();
    }

    let prefix = mods.as_canonical_prefix();
    if is_layout_invariant_key(key_part) {
        return format!("{prefix}{key_part}");
    }

    if let Some(display) = gdk::Display::default() {
        let parsed_key = gdk::Key::from_name(key_part)
            .or_else(|| gdk::Key::from_name(key_part.to_ascii_lowercase()));
        if let Some(key) = parsed_key
            && let Some(entries) = display
                .map_keyval(key)
                .or_else(|| display.map_keyval(key.to_lower()))
        {
            let best = entries
                .iter()
                .find(|km| km.level() == 0 && km.group() == 0 && km.keycode() >= 8)
                .or_else(|| {
                    entries
                        .iter()
                        .find(|km| km.level() == 0 && km.keycode() >= 8)
                })
                .or_else(|| entries.iter().find(|km| km.keycode() >= 8));

            if let Some(km) = best {
                return format!("{prefix}0x{:02x}", km.keycode());
            }
        }
    }

    format!("{prefix}{key_part}")
}

pub fn format_binding_display(binding: &str) -> String {
    let trimmed = binding.trim();
    if trimmed.is_empty() {
        return "Disabled".to_string();
    }
    for &(raw, label) in preset_shortcuts() {
        if raw.eq_ignore_ascii_case(trimmed) {
            return label.to_string();
        }
    }

    let (mods, key_part) = parse_accelerator_parts(trimmed);
    let mut parts = Vec::new();
    if mods.ctrl {
        parts.push("Ctrl".to_string());
    }
    if mods.shift {
        parts.push("Shift".to_string());
    }
    if mods.alt {
        parts.push("Alt".to_string());
    }
    if mods.super_key {
        parts.push("Super".to_string());
    }

    let resolved_name = if let Some(hex) = key_part
        .strip_prefix("0x")
        .or_else(|| key_part.strip_prefix("0X"))
        && let Ok(code) = u32::from_str_radix(hex, 16)
        && let Some(display) = gdk::Display::default()
        && let Some(key) = resolve_latin_key_from_keycode(&display, code)
        && let Some(name) = key.name()
    {
        name.to_string()
    } else {
        key_part.to_string()
    };

    let key_display = if resolved_name.eq_ignore_ascii_case("space") {
        "Space".to_string()
    } else if resolved_name.chars().count() == 1 {
        resolved_name.to_uppercase()
    } else {
        resolved_name
    };
    if !key_display.is_empty() {
        parts.push(key_display);
    }

    parts.join(" + ")
}

pub fn ensure_slot_in_list(existing: &[String], slot: &str) -> Vec<String> {
    let mut result = Vec::with_capacity(existing.len() + 1);
    let mut seen = false;
    for item in existing {
        if item == slot {
            if !seen {
                result.push(item.clone());
                seen = true;
            }
        } else if !item.trim().is_empty() {
            result.push(item.clone());
        }
    }
    if !seen {
        result.push(slot.to_string());
    }
    result
}

pub fn remove_slot_from_list(existing: &[String], slot: &str) -> Vec<String> {
    existing
        .iter()
        .filter(|item| item.as_str() != slot)
        .cloned()
        .collect()
}

pub fn shell_quote_exe(exe_path: &Path) -> String {
    let raw = exe_path.to_string_lossy();
    if raw
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '-' | '_' | '.'))
    {
        raw.into_owned()
    } else {
        format!("'{}'", raw.replace('\'', "'\"'\"'"))
    }
}

pub fn sync_gnome_shortcut(binding: &str, exe_path: &Path) -> Result<ShortcutSyncState, String> {
    let Some(source) = gio::SettingsSchemaSource::default() else {
        return Ok(ShortcutSyncState::UnsupportedDesktop);
    };
    if source.lookup(MEDIA_KEYS_SCHEMA, true).is_none()
        || source.lookup(CUSTOM_KEYBINDING_SCHEMA, true).is_none()
    {
        return Ok(ShortcutSyncState::UnsupportedDesktop);
    }

    let media_keys = gio::Settings::new(MEDIA_KEYS_SCHEMA);
    let current_slots: Vec<String> = media_keys
        .strv("custom-keybindings")
        .into_iter()
        .map(|s| s.to_string())
        .collect();

    let trimmed = binding.trim();
    if trimmed.is_empty() {
        let slot_settings = gio::Settings::with_path(CUSTOM_KEYBINDING_SCHEMA, GNOME_ASR_SLOT_PATH);
        let _ = slot_settings.set_string("binding", "");
        let _ = slot_settings.set_string("command", "");
        let _ = slot_settings.set_string("name", "");

        let updated = remove_slot_from_list(&current_slots, GNOME_ASR_SLOT_PATH);
        let refs: Vec<&str> = updated.iter().map(String::as_str).collect();
        media_keys
            .set_strv("custom-keybindings", refs)
            .map_err(|e| format!("Failed to update GNOME custom-keybindings: {e}"))?;
        gio::Settings::sync();
        return Ok(ShortcutSyncState::Disabled);
    }

    let mutter_binding = resolve_mutter_binding(trimmed);

    let mut conflict = false;
    for slot in &current_slots {
        if slot == GNOME_ASR_SLOT_PATH || slot.trim().is_empty() {
            continue;
        }
        let other = gio::Settings::with_path(CUSTOM_KEYBINDING_SCHEMA, slot);
        let other_val = other.string("binding");
        if other_val.as_str().eq_ignore_ascii_case(trimmed)
            || other_val.as_str().eq_ignore_ascii_case(&mutter_binding)
        {
            conflict = true;
            break;
        }
    }

    let slot_settings = gio::Settings::with_path(CUSTOM_KEYBINDING_SCHEMA, GNOME_ASR_SLOT_PATH);
    let command = format!("{} --toggle", shell_quote_exe(exe_path));
    slot_settings
        .set_string("name", SHORTCUT_NAME)
        .map_err(|e| format!("Failed to write shortcut name: {e}"))?;
    slot_settings
        .set_string("command", &command)
        .map_err(|e| format!("Failed to write shortcut command: {e}"))?;
    slot_settings
        .set_string("binding", &mutter_binding)
        .map_err(|e| format!("Failed to write shortcut binding: {e}"))?;

    let updated = ensure_slot_in_list(&current_slots, GNOME_ASR_SLOT_PATH);
    let refs: Vec<&str> = updated.iter().map(String::as_str).collect();
    media_keys
        .set_strv("custom-keybindings", refs)
        .map_err(|e| format!("Failed to update GNOME custom-keybindings: {e}"))?;
    gio::Settings::sync();

    if conflict {
        Ok(ShortcutSyncState::RegisteredWithConflict)
    } else {
        Ok(ShortcutSyncState::Registered)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_keybinding_list_preserves_foreign_slots_and_removes_only_ours() {
        let gcal = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/gnome-gcal/";
        let other = "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/custom0/";

        let added = ensure_slot_in_list(&[gcal.to_string()], GNOME_ASR_SLOT_PATH);
        assert_eq!(added, vec![gcal, GNOME_ASR_SLOT_PATH]);

        // Idempotent when called repeatedly.
        let added_again = ensure_slot_in_list(&added, GNOME_ASR_SLOT_PATH);
        assert_eq!(added_again, vec![gcal, GNOME_ASR_SLOT_PATH]);

        let with_other = vec![
            gcal.to_string(),
            GNOME_ASR_SLOT_PATH.to_string(),
            other.to_string(),
        ];
        let removed = remove_slot_from_list(&with_other, GNOME_ASR_SLOT_PATH);
        assert_eq!(removed, vec![gcal, other]);
    }

    #[test]
    fn shell_quote_handles_spaces_and_safe_paths() {
        assert_eq!(
            shell_quote_exe(Path::new("/home/user/Applications/GnomeASR/gnome-asr")),
            "/home/user/Applications/GnomeASR/gnome-asr"
        );
        assert_eq!(
            shell_quote_exe(Path::new("/home/user/My Apps/gnome-asr")),
            "'/home/user/My Apps/gnome-asr'"
        );
    }

    #[test]
    fn accelerator_parser_presets_and_display_formatter_handle_variants() {
        let (mods, key) = parse_accelerator_parts("<Primary><Shift>d");
        assert_eq!(
            mods,
            ModFlags {
                ctrl: true,
                shift: true,
                alt: false,
                super_key: false,
            }
        );
        assert_eq!(key, "d");
        assert_eq!(mods.as_canonical_prefix(), "<Control><Shift>");

        assert_eq!(format_binding_display("<Super>z"), "Super + Z");
        assert_eq!(format_binding_display("<Super>d"), "Super + D");
        assert_eq!(
            format_binding_display("<Primary><Shift>space"),
            "Ctrl + Shift + Space"
        );
        assert_eq!(format_binding_display(""), "Disabled");

        assert!(is_preset_binding("<Super>z"));
        assert!(is_preset_binding("<Alt>z"));
        assert!(!is_preset_binding("<Alt>space"));
        assert!(!is_preset_binding("<Control>space"));
        assert!(!is_preset_binding("<Super>d"));
    }
}
