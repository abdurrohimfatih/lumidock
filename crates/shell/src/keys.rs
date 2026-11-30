//! Keyboard shortcuts as text ("ctrl+shift+t"), and typing them.

use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// Virtual-key codes for a shortcut, modifiers first. `None` if a part is unknown.
pub fn parse(shortcut: &str) -> Option<Vec<u16>> {
    let keys: Option<Vec<u16>> = shortcut.split('+').map(|p| key(p.trim())).collect();
    keys.filter(|k| !k.is_empty())
}

fn key(name: &str) -> Option<u16> {
    let name = name.to_ascii_lowercase();
    let code = match name.as_str() {
        "ctrl" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" => VK_LWIN,
        "tab" => VK_TAB,
        "enter" => VK_RETURN,
        "esc" => VK_ESCAPE,
        "space" => VK_SPACE,
        "delete" => VK_DELETE,
        "backspace" => VK_BACK,
        "home" => VK_HOME,
        "end" => VK_END,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "plus" => VK_OEM_PLUS,
        "minus" => VK_OEM_MINUS,
        "comma" => VK_OEM_COMMA,
        "period" => VK_OEM_PERIOD,
        _ => {
            if let Some(number) = name.strip_prefix('f')
                && let Ok(number @ 1..=24) = number.parse::<u16>()
            {
                return Some(VK_F1.0 + number - 1);
            }
            // Letters and digits are their own codes.
            let mut chars = name.chars();
            let c = chars.next().filter(char::is_ascii_alphanumeric)?;
            return chars
                .next()
                .is_none()
                .then_some(c.to_ascii_uppercase() as u16);
        }
    };
    Some(code.0)
}

/// A shortcut split into modifier flags and one key, as `RegisterHotKey` wants it. At
/// least one modifier is required, so a plain letter cannot be swallowed system wide.
pub fn hotkey(shortcut: &str) -> Option<(HOT_KEY_MODIFIERS, u16)> {
    let keys = parse(shortcut)?;
    let mut modifiers = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for code in keys {
        match VIRTUAL_KEY(code) {
            VK_CONTROL => modifiers |= MOD_CONTROL,
            VK_SHIFT => modifiers |= MOD_SHIFT,
            VK_MENU => modifiers |= MOD_ALT,
            VK_LWIN => modifiers |= MOD_WIN,
            _ if key.is_none() => key = Some(code),
            _ => return None,
        }
    }
    (modifiers.0 != 0).then_some((modifiers, key?))
}

/// Presses the keys in order and releases them in reverse, into the focused window.
pub fn send(shortcut: &str) {
    let Some(keys) = parse(shortcut) else {
        log::warn!("unknown shortcut {shortcut}");
        return;
    };
    let input = |code: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(code),
                dwFlags: flags,
                ..Default::default()
            },
        },
    };
    let presses = keys.iter().map(|&k| input(k, KEYBD_EVENT_FLAGS(0)));
    let releases = keys.iter().rev().map(|&k| input(k, KEYEVENTF_KEYUP));
    let inputs: Vec<INPUT> = presses.chain(releases).collect();
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize != inputs.len() {
        // Windows refuses input into programs running as administrator.
        log::warn!("shortcut {shortcut} was not delivered");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_shortcuts() {
        assert_eq!(parse("ctrl+s"), Some(vec![VK_CONTROL.0, 'S' as u16]));
        assert_eq!(
            parse("Ctrl + Shift + T"),
            Some(vec![VK_CONTROL.0, VK_SHIFT.0, 'T' as u16])
        );
        assert_eq!(parse("alt+f4"), Some(vec![VK_MENU.0, VK_F4.0]));
        assert_eq!(parse("ctrl+0"), Some(vec![VK_CONTROL.0, '0' as u16]));
        assert_eq!(parse("f11"), Some(vec![VK_F11.0]));
    }

    #[test]
    fn rejects_unknown_parts() {
        for bad in ["", "ctrl+", "ctrl+foo", "f25", "hyper+a"] {
            assert_eq!(parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn hotkeys_need_a_modifier_and_exactly_one_key() {
        assert_eq!(
            hotkey("ctrl+alt+space"),
            Some((MOD_CONTROL | MOD_ALT, VK_SPACE.0))
        );
        assert_eq!(hotkey("win+f4"), Some((MOD_WIN, VK_F4.0)));
        for bad in ["a", "ctrl+alt", "ctrl+a+b", ""] {
            assert_eq!(hotkey(bad), None, "{bad}");
        }
    }
}
