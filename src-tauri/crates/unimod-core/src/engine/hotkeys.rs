//! Hotkeys: parse FLiNG/TOML chords to virtual-key codes and inject them into
//! the hidden standalone trainer (execution mode 1, REA §6).
//!
//! The trainer is a GUI window we never show. It reacts to key state, so the
//! app's only job is to synthesize the exact chord the option advertises
//! (`Ctrl+Num 1`, `Alt+Num –`, `Num 1`, `F5`).

use crate::error::{CoreError, Result};

// Same bit values as Win32 MOD_* so a parsed value can go straight to either API.
pub const MOD_ALT: u32 = 0x0001;
pub const MOD_CTRL: u32 = 0x0002;
pub const MOD_SHIFT: u32 = 0x0004;
pub const MOD_WIN: u32 = 0x0008;

/// A parsed chord: modifier mask + Win32 virtual-key code.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hotkey {
    pub modifiers: u32,
    pub key: u32,
}

fn starts_with_ci(s: &str, prefix: &str) -> bool {
    s.get(..prefix.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

fn parse_numpad(key: &str) -> Option<u32> {
    let mut chars = key.chars();
    let c = chars.next()?;
    if chars.next().is_some() {
        return None;
    }
    match c {
        '0'..='9' => Some(0x60 + (c as u32 - '0' as u32)),
        '.' => Some(0x6E),
        '/' => Some(0x6F),
        '*' => Some(0x6A),
        // The subtract key is itself a dash on FLiNG pages: `Num –`.
        '-' | '–' | '—' => Some(0x6D),
        '+' => Some(0x6B),
        _ => None,
    }
}

fn parse_key(token: &str) -> Option<u32> {
    let t = token.trim();
    if t.is_empty() {
        return None;
    }
    if starts_with_ci(t, "NUM ") {
        return parse_numpad(t.get(4..)?.trim());
    }
    if starts_with_ci(t, "F") {
        let rest = t.get(1..)?;
        if !rest.is_empty() && rest.len() <= 2 && rest.chars().all(|c| c.is_ascii_digit()) {
            let n: u32 = rest.parse().ok()?;
            if (1..=24).contains(&n) {
                return Some(0x70 + n - 1);
            }
        }
        return None;
    }
    if let Some(hex) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u32::from_str_radix(hex, 16).ok().filter(|v| (1..=0xFF).contains(v));
    }
    if t.chars().count() == 1 {
        let c = t.chars().next()?;
        if c.is_ascii_alphabetic() {
            return Some(c.to_ascii_uppercase() as u32);
        }
        if c.is_ascii_digit() {
            return Some(c as u32);
        }
        return None;
    }
    match t.to_ascii_uppercase().as_str() {
        "SPACE" => Some(0x20),
        "TAB" => Some(0x09),
        "ENTER" | "RETURN" => Some(0x0D),
        "ESC" | "ESCAPE" => Some(0x1B),
        "BACKSPACE" | "BACK" => Some(0x08),
        "INSERT" | "INS" => Some(0x2D),
        "DELETE" | "DEL" => Some(0x2E),
        "HOME" => Some(0x24),
        "END" => Some(0x23),
        "PGUP" | "PAGEUP" => Some(0x21),
        "PGDN" | "PAGEDOWN" => Some(0x22),
        "LEFT" => Some(0x25),
        "UP" => Some(0x26),
        "RIGHT" => Some(0x27),
        "DOWN" => Some(0x28),
        "PAUSE" => Some(0x13),
        "CAPSLOCK" => Some(0x14),
        "NUMLOCK" => Some(0x90),
        "SCROLLLOCK" => Some(0x91),
        "PRINTSCREEN" => Some(0x2C),
        _ => None,
    }
}

/// Parse a chord such as `Num 1`, `Ctrl+Num 1`, `Alt+Num –`, `Ctrl+Shift+F5`.
pub fn parse_hotkey(raw: &str) -> Option<Hotkey> {
    let mut rest = raw.trim();
    let mut modifiers = 0u32;
    loop {
        let peeled = [
            ("CTRL+", MOD_CTRL),
            ("CONTROL+", MOD_CTRL),
            ("ALT+", MOD_ALT),
            ("SHIFT+", MOD_SHIFT),
            ("WIN+", MOD_WIN),
        ]
        .into_iter()
        .find_map(|(prefix, bit)| {
            if starts_with_ci(rest, prefix) {
                Some((prefix.len(), bit))
            } else {
                None
            }
        });
        match peeled {
            Some((len, bit)) => {
                modifiers |= bit;
                rest = rest.get(len..)?.trim_start();
            }
            None => break,
        }
    }
    if rest.is_empty() {
        return None;
    }
    let key = parse_key(rest)?;
    Some(Hotkey { modifiers, key })
}

/// Human display used in logs and the overlay: `Ctrl + Num 1`.
pub fn format_hotkey(hk: Hotkey) -> String {
    let mut parts: Vec<String> = Vec::new();
    if hk.modifiers & MOD_CTRL != 0 {
        parts.push("Ctrl".into());
    }
    if hk.modifiers & MOD_ALT != 0 {
        parts.push("Alt".into());
    }
    if hk.modifiers & MOD_SHIFT != 0 {
        parts.push("Shift".into());
    }
    if hk.modifiers & MOD_WIN != 0 {
        parts.push("Win".into());
    }
    let key = match hk.key {
        0x60..=0x69 => format!("Num {}", hk.key - 0x60),
        0x6A => "Num *".into(),
        0x6B => "Num +".into(),
        0x6D => "Num -".into(),
        0x6E => "Num .".into(),
        0x6F => "Num /".into(),
        0x70..=0x87 => format!("F{}", hk.key - 0x70 + 1),
        0x30..=0x39 | 0x41..=0x5A => char::from_u32(hk.key).map(String::from).unwrap_or_default(),
        other => format!("0x{other:02X}"),
    };
    parts.push(key);
    parts.join(" + ")
}

#[cfg(windows)]
fn modifier_vks(modifiers: u32) -> Vec<u16> {
    // Left-specific VKs so synthesized chords never depend on which side the
    // user's own keyboard reports.
    let mut vks = Vec::new();
    if modifiers & MOD_CTRL != 0 {
        vks.push(0xA2);
    }
    if modifiers & MOD_ALT != 0 {
        vks.push(0xA4);
    }
    if modifiers & MOD_SHIFT != 0 {
        vks.push(0xA0);
    }
    if modifiers & MOD_WIN != 0 {
        vks.push(0x5B);
    }
    vks
}

#[cfg(windows)]
fn key_input(vk: u16, key_up: bool) -> windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP,
    };
    // SAFETY: INPUT is a POD union; zeroed is the documented idle state and we
    // fully initialise the keyboard arm before returning.
    let mut input: INPUT = unsafe { std::mem::zeroed() };
    input.r#type = INPUT_KEYBOARD;
    input.Anonymous = INPUT_0 {
        ki: KEYBDINPUT {
            wVk: vk,
            wScan: 0,
            dwFlags: if key_up { KEYEVENTF_KEYUP } else { 0 },
            time: 0,
            dwExtraInfo: 0,
        },
    };
    input
}

/// Press and release the chord through `SendInput` — modifiers down, key down,
/// key up, modifiers up (reverse order). Returns when the input queue accepted
/// every event; a blocked desktop (UAC, lock screen) is `AccessDenied`.
#[cfg(windows)]
pub fn send_hotkey(hk: Hotkey) -> Result<()> {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::SendInput;

    let mods = modifier_vks(hk.modifiers);
    let key = hk.key as u16;
    let mut inputs = Vec::with_capacity(mods.len() * 2 + 2);
    for m in &mods {
        inputs.push(key_input(*m, false));
    }
    inputs.push(key_input(key, false));
    inputs.push(key_input(key, true));
    for m in mods.iter().rev() {
        inputs.push(key_input(*m, true));
    }

    // SAFETY: `inputs` is a contiguous array of valid INPUT structs and stays
    // alive for the duration of the call.
    let sent = unsafe {
        SendInput(
            inputs.len() as u32,
            inputs.as_ptr(),
            std::mem::size_of::<windows_sys::Win32::UI::Input::KeyboardAndMouse::INPUT>() as i32,
        )
    };
    if sent as usize != inputs.len() {
        return Err(CoreError::AccessDenied(format!(
            "SendInput sent {sent} of {} events (interactive desktop required)",
            inputs.len()
        )));
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn send_hotkey(_hk: Hotkey) -> Result<()> {
    Err(CoreError::Invalid("synthetic input is Windows-only".into()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hk(s: &str) -> Option<Hotkey> {
        parse_hotkey(s)
    }

    #[test]
    fn parses_fling_numpad_chords() {
        assert_eq!(
            hk("Num 1"),
            Some(Hotkey { modifiers: 0, key: 0x61 })
        );
        assert_eq!(
            hk("Ctrl+Num 1"),
            Some(Hotkey { modifiers: MOD_CTRL, key: 0x61 })
        );
        assert_eq!(
            hk("Alt+Num 1"),
            Some(Hotkey { modifiers: MOD_ALT, key: 0x61 })
        );
        // The two acid cases: the subtract key is an en dash and add is a plus.
        assert_eq!(
            hk("Num –"),
            Some(Hotkey { modifiers: 0, key: 0x6D })
        );
        assert_eq!(
            hk("Alt+Num –"),
            Some(Hotkey { modifiers: MOD_ALT, key: 0x6D })
        );
        assert_eq!(
            hk("Ctrl+Num +"),
            Some(Hotkey { modifiers: MOD_CTRL, key: 0x6B })
        );
        assert_eq!(
            hk("Num ."),
            Some(Hotkey { modifiers: 0, key: 0x6E })
        );
        assert_eq!(
            hk("Num /"),
            Some(Hotkey { modifiers: 0, key: 0x6F })
        );
        assert_eq!(
            hk("Num *"),
            Some(Hotkey { modifiers: 0, key: 0x6A })
        );
        assert_eq!(
            hk("Num 0"),
            Some(Hotkey { modifiers: 0, key: 0x60 })
        );
    }

    #[test]
    fn parses_function_letters_modifiers_and_displays() {
        assert_eq!(hk("F1"), Some(Hotkey { modifiers: 0, key: 0x70 }));
        assert_eq!(hk("F12"), Some(Hotkey { modifiers: 0, key: 0x7B }));
        assert_eq!(
            hk("Ctrl+Shift+F5"),
            Some(Hotkey { modifiers: MOD_CTRL | MOD_SHIFT, key: 0x74 })
        );
        assert_eq!(
            hk("ctrl + num 1"),
            None,
            "FLiNG never puts spaces around '+'; only the exact chord grammar parses"
        );
        assert_eq!(
            hk("Ctrl+Num 1"),
            Some(Hotkey { modifiers: MOD_CTRL, key: 0x61 })
        );
        assert_eq!(hk("Space"), Some(Hotkey { modifiers: 0, key: 0x20 }));
        assert_eq!(hk("Escape"), Some(Hotkey { modifiers: 0, key: 0x1B }));
        assert_eq!(hk("K"), Some(Hotkey { modifiers: 0, key: 0x4B }));
        assert_eq!(hk("5"), Some(Hotkey { modifiers: 0, key: 0x35 }));
        assert_eq!(hk("0x7B"), Some(Hotkey { modifiers: 0, key: 0x7B }));
    }

    #[test]
    fn rejects_labels_and_truncated_chords() {
        for bad in ["God Mode", "Num", "Num 12", "Ctrl+", "", "  ", "F25", "F", "0x", "Num ?"] {
            assert_eq!(hk(bad), None, "`{bad}` must not parse");
        }
        // Multi-byte leading char must not panic the prefix check.
        assert_eq!(hk("–"), None);
        assert_eq!(hk("– Num 1"), None);
    }

    #[test]
    fn formats_back_to_readable_chords() {
        let h = hk("Ctrl+Alt+Num 1").unwrap();
        assert_eq!(format_hotkey(h), "Ctrl + Alt + Num 1");
        assert_eq!(format_hotkey(hk("Alt+Num –").unwrap()), "Alt + Num -");
        assert_eq!(format_hotkey(hk("Num 1").unwrap()), "Num 1");
        assert_eq!(format_hotkey(hk("F5").unwrap()), "F5");
        assert_eq!(format_hotkey(hk("Ctrl+F12").unwrap()), "Ctrl + F12");
        assert_eq!(format_hotkey(hk("Ctrl+Num +").unwrap()), "Ctrl + Num +");
    }

    #[test]
    fn every_fling_option_shape_parses() {
        // The exact hotkey column vocabulary from the fixture page.
        let chords = [
            "Num 1", "Num 2", "Num .", "Num +", "Num –", "Ctrl+Num 1", "Ctrl+Num 2",
            "Alt+Num 1", "Alt+Num –",
        ];
        for c in chords {
            assert!(parse_hotkey(c).is_some(), "{c} must parse");
        }
    }
}
