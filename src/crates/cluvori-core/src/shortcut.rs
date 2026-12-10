//! Recorded shortcut combos (spec 4.4; issue #4): parse, normalise, refuse the ones that break typing.

/// Combos that would break typing or Windows itself.
const BLOCKED: &[&str] = &[
    "Ctrl+C",
    "Ctrl+V",
    "Ctrl+X",
    "Ctrl+Z",
    "Ctrl+Y",
    "Ctrl+A",
    "Ctrl+S",
    "Alt+F4",
    "Alt+Tab",
    "Ctrl+Alt+Delete",
    "Ctrl+Shift+Escape",
    "Win+L",
];

#[derive(Debug, PartialEq, Eq)]
pub enum ComboError {
    /// Empty, unknown key, or more than one main key.
    Invalid,
    /// No Ctrl, Alt or Win: the bar would open while typing.
    NoModifier,
    Blocked,
}

/// `"shift + ctrl + f"` -> `Ok("Ctrl+Shift+F")`. Order: Ctrl, Alt, Shift, Win, then the key.
pub fn normalize(text: &str) -> Result<String, ComboError> {
    let (mut ctrl, mut alt, mut shift, mut win) = (false, false, false, false);
    let mut key: Option<String> = None;
    for part in text.split('+').map(str::trim) {
        match part.to_ascii_lowercase().as_str() {
            "" => return Err(ComboError::Invalid),
            "ctrl" | "control" => ctrl = true,
            "alt" => alt = true,
            "shift" => shift = true,
            "win" | "super" | "meta" => win = true,
            k => {
                if key.is_some() {
                    return Err(ComboError::Invalid);
                }
                key = Some(key_name(k).ok_or(ComboError::Invalid)?);
            }
        }
    }
    let key = key.ok_or(ComboError::Invalid)?;
    if !(ctrl || alt || win) {
        return Err(ComboError::NoModifier);
    }
    let mut parts = Vec::new();
    for (on, name) in [(ctrl, "Ctrl"), (alt, "Alt"), (shift, "Shift"), (win, "Win")] {
        if on {
            parts.push(name.to_string());
        }
    }
    parts.push(key);
    let combo = parts.join("+");
    if BLOCKED.iter().any(|b| b.eq_ignore_ascii_case(&combo)) {
        return Err(ComboError::Blocked);
    }
    Ok(combo)
}

/// The name the global-shortcut plugin understands (`Win` is `Super` there).
pub fn plugin_name(combo: &str) -> String {
    combo.replace("Win+", "Super+")
}

fn key_name(k: &str) -> Option<String> {
    let named = [
        "space",
        "enter",
        "tab",
        "escape",
        "backspace",
        "delete",
        "insert",
        "home",
        "end",
        "pageup",
        "pagedown",
        "up",
        "down",
        "left",
        "right",
    ];
    if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Some(k.to_ascii_uppercase());
    }
    if let Some(n) = k.strip_prefix('f').and_then(|n| n.parse::<u8>().ok()) {
        return (1..=24).contains(&n).then(|| format!("F{n}"));
    }
    named.contains(&k).then(|| {
        let mut c = k.chars();
        c.next()
            .map(|f| f.to_ascii_uppercase().to_string() + c.as_str())
            .unwrap_or_default()
            .replace("Pageup", "PageUp")
            .replace("Pagedown", "PageDown")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalises_order_and_case() {
        assert_eq!(normalize("shift + ctrl + f").as_deref(), Ok("Ctrl+Shift+F"));
        assert_eq!(normalize("Alt+space").as_deref(), Ok("Alt+Space"));
        assert_eq!(normalize("win+alt+f5").as_deref(), Ok("Alt+Win+F5"));
        assert_eq!(normalize("ctrl+pagedown").as_deref(), Ok("Ctrl+PageDown"));
    }

    #[test]
    fn refuses_typing_breakers_and_bad_input() {
        assert_eq!(normalize("ctrl+c"), Err(ComboError::Blocked));
        assert_eq!(normalize("Ctrl+Alt+Delete"), Err(ComboError::Blocked));
        assert_eq!(normalize("shift+f"), Err(ComboError::NoModifier));
        assert_eq!(normalize("f"), Err(ComboError::NoModifier));
        assert_eq!(normalize("ctrl+a+b"), Err(ComboError::Invalid));
        assert_eq!(normalize("ctrl+"), Err(ComboError::Invalid));
        assert_eq!(normalize("ctrl+f99"), Err(ComboError::Invalid));
        assert_eq!(normalize("ctrl"), Err(ComboError::Invalid));
    }

    #[test]
    fn plugin_name_maps_win() {
        assert_eq!(plugin_name("Alt+Win+F5"), "Alt+Super+F5");
    }
}
