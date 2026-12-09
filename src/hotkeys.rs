use crate::preferences::{Preferences, Shortcut};
use global_hotkey::hotkey::{Code, HotKey, Modifiers};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotKeyAction {
    Toggle,
    ClearInk,
}

pub struct HotKeyController {
    manager: GlobalHotKeyManager,
    toggle_hotkey: Option<HotKey>,
    clear_hotkey: Option<HotKey>,
    toggle_id: Option<u32>,
    clear_id: Option<u32>,
    warnings: Vec<String>,
}

impl HotKeyController {
    pub fn new(prefs: &Preferences) -> Result<Self, String> {
        let manager =
            GlobalHotKeyManager::new().map_err(|e| format!("hotkey manager init failed: {e}"))?;
        let mut ctrl = Self {
            manager,
            toggle_hotkey: None,
            clear_hotkey: None,
            toggle_id: None,
            clear_id: None,
            warnings: Vec::new(),
        };
        ctrl.register_from_prefs(prefs);
        Ok(ctrl)
    }

    pub fn unregister_all(&mut self) {
        if let Some(hk) = self.toggle_hotkey.take() {
            if let Err(e) = self.manager.unregister(hk) {
                log::warn!("Failed to unregister toggle hotkey: {e}");
            }
        }
        if let Some(hk) = self.clear_hotkey.take() {
            if let Err(e) = self.manager.unregister(hk) {
                log::warn!("Failed to unregister clear hotkey: {e}");
            }
        }
        self.toggle_id = None;
        self.clear_id = None;
        // Drain any stale hotkey events that arrived prior to re-registration.
        while GlobalHotKeyEvent::receiver().try_recv().is_ok() {}
    }

    pub fn register_from_prefs(&mut self, prefs: &Preferences) {
        self.unregister_all();
        self.warnings.clear();

        let plan = plan_registrations(&prefs.toggle_shortcut, &prefs.clear_shortcut);
        for w in plan.warnings {
            log::warn!("{w}");
            self.warnings.push(w);
        }

        if let Some(hk) = plan.toggle {
            match self.manager.register(hk) {
                Ok(()) => {
                    self.toggle_id = Some(hk.id());
                    self.toggle_hotkey = Some(hk);
                }
                Err(e) => {
                    let msg = format!(
                        "Could not register toggle shortcut {} (may already be in use by another app): {e}",
                        prefs.toggle_shortcut.display()
                    );
                    log::warn!("{msg}");
                    self.warnings.push(msg);
                }
            }
        }

        if let Some(hk) = plan.clear {
            match self.manager.register(hk) {
                Ok(()) => {
                    self.clear_id = Some(hk.id());
                    self.clear_hotkey = Some(hk);
                }
                Err(e) => {
                    let msg = format!(
                        "Could not register clear shortcut {} (may already be in use by another app): {e}",
                        prefs.clear_shortcut.display()
                    );
                    log::warn!("{msg}");
                    self.warnings.push(msg);
                }
            }
        }
    }

    pub fn registration_warnings(&self) -> &[String] {
        &self.warnings
    }

    pub fn poll_actions(&self) -> Vec<HotKeyAction> {
        let mut out = Vec::new();
        while let Ok(ev) = GlobalHotKeyEvent::receiver().try_recv() {
            if ev.state != HotKeyState::Pressed {
                continue;
            }
            if Some(ev.id) == self.toggle_id {
                out.push(HotKeyAction::Toggle);
            } else if Some(ev.id) == self.clear_id {
                out.push(HotKeyAction::ClearInk);
            }
        }
        out
    }
}

impl Drop for HotKeyController {
    fn drop(&mut self) {
        self.unregister_all();
    }
}

struct RegistrationPlan {
    toggle: Option<HotKey>,
    clear: Option<HotKey>,
    warnings: Vec<String>,
}

fn plan_registrations(toggle_sc: &Shortcut, clear_sc: &Shortcut) -> RegistrationPlan {
    let mut warnings = Vec::new();
    let toggle = match shortcut_to_hotkey(toggle_sc) {
        Some(hk) => Some(hk),
        None => {
            warnings.push(format!(
                "Ignoring invalid toggle shortcut {:?}",
                toggle_sc.key
            ));
            None
        }
    };

    let clear = match shortcut_to_hotkey(clear_sc) {
        Some(hk) if toggle.is_some_and(|t| t.id() == hk.id()) => {
            warnings.push(format!(
                "Clear shortcut {} conflicts with toggle shortcut; skipping clear registration",
                clear_sc.display()
            ));
            None
        }
        Some(hk) => Some(hk),
        None => {
            warnings.push(format!(
                "Ignoring invalid clear shortcut {:?}",
                clear_sc.key
            ));
            None
        }
    };

    RegistrationPlan {
        toggle,
        clear,
        warnings,
    }
}

/// Returns `true` if `s` parses to a supported global hotkey code.
pub fn is_valid_shortcut(s: &Shortcut) -> bool {
    shortcut_to_hotkey(s).is_some()
}

/// Maps any supported key alias (e.g. `"return"`, `"Digit5"`, `"ArrowUp"`, `"esc"`) to its
/// canonical uppercase hotkey token name.
pub fn canonical_key_name(key: &str) -> Option<&'static str> {
    parse_key_entry(key).map(|(name, _)| name)
}

/// Returns a canonicalized copy of `s` if its key is supported, or `None` otherwise.
pub fn normalize_shortcut(s: &Shortcut) -> Option<Shortcut> {
    let key = canonical_key_name(&s.key)?;
    Some(Shortcut {
        ctrl: s.ctrl,
        alt: s.alt,
        shift: s.shift,
        meta: s.meta,
        key: key.to_string(),
    })
}

/// Returns `true` when two shortcuts resolve to the exact same OS hotkey (including key aliases
/// such as `Return` vs `Enter`, `Digit0` vs `0`, `ArrowUp` vs `Up`, or `Esc` vs `Escape`).
pub fn shortcuts_conflict(a: &Shortcut, b: &Shortcut) -> bool {
    match (shortcut_to_hotkey(a), shortcut_to_hotkey(b)) {
        (Some(ha), Some(hb)) => ha.id() == hb.id(),
        _ => {
            a.ctrl == b.ctrl
                && a.alt == b.alt
                && a.shift == b.shift
                && a.meta == b.meta
                && !a.key.trim().is_empty()
                && a.key.trim().eq_ignore_ascii_case(b.key.trim())
        }
    }
}

/// Parses a human-readable hotkey string such as `"Ctrl+Alt+H"`, `"Cmd+Shift+F9"`, or macOS
/// symbol notation `"⌃⌥H"` into a normalized `Shortcut`.
pub fn parse_shortcut_str(raw: &str) -> Option<Shortcut> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut meta = false;

    // Support macOS symbol prefix notation (e.g. "⌃⌥H", "⇧⌘F8", "⌥Space") without '+' delimiters.
    if !trimmed.contains('+') && trimmed.chars().any(|c| matches!(c, '⌃' | '⌥' | '⇧' | '⌘')) {
        let mut rest = String::new();
        for ch in trimmed.chars() {
            match ch {
                '⌃' => ctrl = true,
                '⌥' => alt = true,
                '⇧' => shift = true,
                '⌘' => meta = true,
                _ => rest.push(ch),
            }
        }
        let key = canonical_key_name(&rest)?;
        return Some(Shortcut {
            ctrl,
            alt,
            shift,
            meta,
            key: key.to_string(),
        });
    }

    let mut key: Option<&'static str> = None;

    for token in trimmed.split('+') {
        let part = token.trim();
        if part.is_empty() {
            return None;
        }
        match part.to_ascii_uppercase().as_str() {
            "CTRL" | "CONTROL" | "⌃" => ctrl = true,
            "ALT" | "OPTION" | "OPT" | "⌥" => alt = true,
            "SHIFT" | "⇧" => shift = true,
            "META" | "SUPER" | "CMD" | "COMMAND" | "WIN" | "WINDOWS" | "⌘" => meta = true,
            _ => {
                if key.is_some() {
                    return None;
                }
                key = Some(canonical_key_name(part)?);
            }
        }
    }

    let key = key?;
    Some(Shortcut {
        ctrl,
        alt,
        shift,
        meta,
        key: key.to_string(),
    })
}

fn shortcut_to_hotkey(s: &Shortcut) -> Option<HotKey> {
    let mut mods = Modifiers::empty();
    if s.ctrl {
        mods |= Modifiers::CONTROL;
    }
    if s.alt {
        mods |= Modifiers::ALT;
    }
    if s.shift {
        mods |= Modifiers::SHIFT;
    }
    if s.meta {
        mods |= Modifiers::SUPER;
    }
    let code = parse_key_code(&s.key)?;
    let mods_opt = if mods.is_empty() { None } else { Some(mods) };
    Some(HotKey::new(mods_opt, code))
}

fn parse_key_code(key: &str) -> Option<Code> {
    parse_key_entry(key).map(|(_, code)| code)
}

fn parse_key_entry(key: &str) -> Option<(&'static str, Code)> {
    match key.trim().to_ascii_uppercase().as_str() {
        "A" | "KEYA" => Some(("A", Code::KeyA)),
        "B" | "KEYB" => Some(("B", Code::KeyB)),
        "C" | "KEYC" => Some(("C", Code::KeyC)),
        "D" | "KEYD" => Some(("D", Code::KeyD)),
        "E" | "KEYE" => Some(("E", Code::KeyE)),
        "F" | "KEYF" => Some(("F", Code::KeyF)),
        "G" | "KEYG" => Some(("G", Code::KeyG)),
        "H" | "KEYH" => Some(("H", Code::KeyH)),
        "I" | "KEYI" => Some(("I", Code::KeyI)),
        "J" | "KEYJ" => Some(("J", Code::KeyJ)),
        "K" | "KEYK" => Some(("K", Code::KeyK)),
        "L" | "KEYL" => Some(("L", Code::KeyL)),
        "M" | "KEYM" => Some(("M", Code::KeyM)),
        "N" | "KEYN" => Some(("N", Code::KeyN)),
        "O" | "KEYO" => Some(("O", Code::KeyO)),
        "P" | "KEYP" => Some(("P", Code::KeyP)),
        "Q" | "KEYQ" => Some(("Q", Code::KeyQ)),
        "R" | "KEYR" => Some(("R", Code::KeyR)),
        "S" | "KEYS" => Some(("S", Code::KeyS)),
        "T" | "KEYT" => Some(("T", Code::KeyT)),
        "U" | "KEYU" => Some(("U", Code::KeyU)),
        "V" | "KEYV" => Some(("V", Code::KeyV)),
        "W" | "KEYW" => Some(("W", Code::KeyW)),
        "X" | "KEYX" => Some(("X", Code::KeyX)),
        "Y" | "KEYY" => Some(("Y", Code::KeyY)),
        "Z" | "KEYZ" => Some(("Z", Code::KeyZ)),
        "0" | "DIGIT0" => Some(("0", Code::Digit0)),
        "1" | "DIGIT1" => Some(("1", Code::Digit1)),
        "2" | "DIGIT2" => Some(("2", Code::Digit2)),
        "3" | "DIGIT3" => Some(("3", Code::Digit3)),
        "4" | "DIGIT4" => Some(("4", Code::Digit4)),
        "5" | "DIGIT5" => Some(("5", Code::Digit5)),
        "6" | "DIGIT6" => Some(("6", Code::Digit6)),
        "7" | "DIGIT7" => Some(("7", Code::Digit7)),
        "8" | "DIGIT8" => Some(("8", Code::Digit8)),
        "9" | "DIGIT9" => Some(("9", Code::Digit9)),
        "F1" => Some(("F1", Code::F1)),
        "F2" => Some(("F2", Code::F2)),
        "F3" => Some(("F3", Code::F3)),
        "F4" => Some(("F4", Code::F4)),
        "F5" => Some(("F5", Code::F5)),
        "F6" => Some(("F6", Code::F6)),
        "F7" => Some(("F7", Code::F7)),
        "F8" => Some(("F8", Code::F8)),
        "F9" => Some(("F9", Code::F9)),
        "F10" => Some(("F10", Code::F10)),
        "F11" => Some(("F11", Code::F11)),
        "F12" => Some(("F12", Code::F12)),
        "F13" => Some(("F13", Code::F13)),
        "F14" => Some(("F14", Code::F14)),
        "F15" => Some(("F15", Code::F15)),
        "F16" => Some(("F16", Code::F16)),
        "F17" => Some(("F17", Code::F17)),
        "F18" => Some(("F18", Code::F18)),
        "F19" => Some(("F19", Code::F19)),
        "F20" => Some(("F20", Code::F20)),
        "SPACE" | "SPACEBAR" => Some(("SPACE", Code::Space)),
        "ENTER" | "RETURN" => Some(("ENTER", Code::Enter)),
        "TAB" => Some(("TAB", Code::Tab)),
        "ESC" | "ESCAPE" => Some(("ESC", Code::Escape)),
        "BACKSPACE" | "BS" | "⌫" => Some(("BACKSPACE", Code::Backspace)),
        "DELETE" | "DEL" => Some(("DELETE", Code::Delete)),
        "INSERT" | "INS" => Some(("INSERT", Code::Insert)),
        "HOME" => Some(("HOME", Code::Home)),
        "END" => Some(("END", Code::End)),
        "PAGEUP" | "PGUP" => Some(("PAGEUP", Code::PageUp)),
        "PAGEDOWN" | "PGDN" => Some(("PAGEDOWN", Code::PageDown)),
        "UP" | "ARROWUP" => Some(("UP", Code::ArrowUp)),
        "DOWN" | "ARROWDOWN" => Some(("DOWN", Code::ArrowDown)),
        "LEFT" | "ARROWLEFT" => Some(("LEFT", Code::ArrowLeft)),
        "RIGHT" | "ARROWRIGHT" => Some(("RIGHT", Code::ArrowRight)),
        "-" | "MINUS" => Some(("-", Code::Minus)),
        "=" | "EQUAL" => Some(("=", Code::Equal)),
        "[" | "BRACKETLEFT" => Some(("[", Code::BracketLeft)),
        "]" | "BRACKETRIGHT" => Some(("]", Code::BracketRight)),
        "\\" | "BACKSLASH" => Some(("\\", Code::Backslash)),
        ";" | "SEMICOLON" => Some((";", Code::Semicolon)),
        "'" | "QUOTE" => Some(("'", Code::Quote)),
        "," | "COMMA" => Some((",", Code::Comma)),
        "." | "PERIOD" => Some((".", Code::Period)),
        "/" | "SLASH" => Some(("/", Code::Slash)),
        "`" | "BACKQUOTE" | "GRAVE" => Some(("`", Code::Backquote)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_key_codes_covers_letters_digits_function_and_special_keys() {
        assert_eq!(parse_key_code("h"), Some(Code::KeyH));
        assert_eq!(parse_key_code("KeyH"), Some(Code::KeyH));
        assert_eq!(parse_key_code("  X "), Some(Code::KeyX));
        assert_eq!(parse_key_code("0"), Some(Code::Digit0));
        assert_eq!(parse_key_code("9"), Some(Code::Digit9));
        assert_eq!(parse_key_code("f1"), Some(Code::F1));
        assert_eq!(parse_key_code("F12"), Some(Code::F12));
        assert_eq!(parse_key_code("F13"), Some(Code::F13));
        assert_eq!(parse_key_code("F20"), Some(Code::F20));
        assert_eq!(parse_key_code("space"), Some(Code::Space));
        assert_eq!(parse_key_code("Return"), Some(Code::Enter));
        assert_eq!(parse_key_code("Esc"), Some(Code::Escape));
        assert_eq!(parse_key_code("Home"), Some(Code::Home));
        assert_eq!(parse_key_code("PageUp"), Some(Code::PageUp));
        assert_eq!(parse_key_code("ArrowUp"), Some(Code::ArrowUp));
        assert_eq!(parse_key_code("["), Some(Code::BracketLeft));
        assert_eq!(parse_key_code(""), None);
        assert_eq!(parse_key_code("F99"), None);
        assert_eq!(parse_key_code("NotAKey"), None);
    }

    #[test]
    fn default_shortcuts_convert_to_distinct_valid_hotkeys() {
        let toggle = Shortcut::toggle_default();
        let clear = Shortcut::clear_default();
        assert!(is_valid_shortcut(&toggle));
        assert!(is_valid_shortcut(&clear));
        let hk_toggle = shortcut_to_hotkey(&toggle).unwrap();
        let hk_clear = shortcut_to_hotkey(&clear).unwrap();
        assert_ne!(hk_toggle.id(), hk_clear.id());
        assert!(!shortcuts_conflict(&toggle, &clear));
    }

    #[test]
    fn parse_shortcut_str_handles_modifiers_aliases_symbols_and_errors() {
        assert_eq!(
            parse_shortcut_str("Ctrl+Alt+H"),
            Some(Shortcut::toggle_default())
        );
        assert_eq!(
            parse_shortcut_str("⌃⌥H"),
            Some(Shortcut::toggle_default())
        );
        assert_eq!(
            parse_shortcut_str("⇧⌘F8"),
            Some(Shortcut {
                ctrl: false,
                alt: false,
                shift: true,
                meta: true,
                key: "F8".into(),
            })
        );
        assert_eq!(
            parse_shortcut_str(" cmd + shift + f8 "),
            Some(Shortcut {
                ctrl: false,
                alt: false,
                shift: true,
                meta: true,
                key: "F8".into(),
            })
        );
        assert_eq!(
            parse_shortcut_str("Option+Space"),
            Some(Shortcut {
                ctrl: false,
                alt: true,
                shift: false,
                meta: false,
                key: "SPACE".into(),
            })
        );
        // Key alias canonicalization
        assert_eq!(
            parse_shortcut_str("Ctrl+Return"),
            Some(Shortcut {
                ctrl: true,
                alt: false,
                shift: false,
                meta: false,
                key: "ENTER".into(),
            })
        );
        assert_eq!(
            parse_shortcut_str("Ctrl+Digit5"),
            Some(Shortcut {
                ctrl: true,
                alt: false,
                shift: false,
                meta: false,
                key: "5".into(),
            })
        );
        // Invalid inputs
        assert_eq!(parse_shortcut_str(""), None);
        assert_eq!(parse_shortcut_str("Ctrl+Alt"), None); // missing key
        assert_eq!(parse_shortcut_str("⌃⌥"), None); // symbols without key
        assert_eq!(parse_shortcut_str("Ctrl+A+B"), None); // two keys
        assert_eq!(parse_shortcut_str("Ctrl++H"), None); // empty segment
        assert_eq!(parse_shortcut_str("Ctrl+Bogus"), None); // unknown key
    }

    #[test]
    fn shortcuts_conflict_and_normalize_detect_key_aliases() {
        let a = Shortcut {
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
            key: "Return".into(),
        };
        let b = Shortcut {
            ctrl: true,
            alt: true,
            shift: false,
            meta: false,
            key: "enter".into(),
        };
        assert!(shortcuts_conflict(&a, &b));
        assert_eq!(normalize_shortcut(&a), normalize_shortcut(&b));
        assert_eq!(normalize_shortcut(&a).unwrap().key, "ENTER");

        let c = Shortcut {
            key: "Digit0".into(),
            ..a.clone()
        };
        let d = Shortcut {
            key: "0".into(),
            ..a.clone()
        };
        assert!(shortcuts_conflict(&c, &d));

        let e = Shortcut {
            key: "ArrowUp".into(),
            ..a.clone()
        };
        let f = Shortcut {
            key: "up".into(),
            ..a.clone()
        };
        assert!(shortcuts_conflict(&e, &f));
    }

    #[test]
    fn registration_plan_catches_invalid_keys_and_alias_conflicts() {
        let toggle = Shortcut::toggle_default();
        let clear = Shortcut::clear_default();
        let ok_plan = plan_registrations(&toggle, &clear);
        assert!(ok_plan.toggle.is_some());
        assert!(ok_plan.clear.is_some());
        assert!(ok_plan.warnings.is_empty());

        // Alias conflict (Return vs Enter) skips clear registration with warning.
        let t_ret = Shortcut {
            key: "Return".into(),
            ..toggle.clone()
        };
        let c_ent = Shortcut {
            key: "Enter".into(),
            ..toggle.clone()
        };
        let conflict_plan = plan_registrations(&t_ret, &c_ent);
        assert!(conflict_plan.toggle.is_some());
        assert!(conflict_plan.clear.is_none());
        assert_eq!(conflict_plan.warnings.len(), 1);
        assert!(conflict_plan.warnings[0].contains("conflicts"));

        // Invalid toggle key warns without skipping valid clear key.
        let bad = Shortcut {
            key: "BogusKey".into(),
            ..toggle.clone()
        };
        let bad_plan = plan_registrations(&bad, &clear);
        assert!(bad_plan.toggle.is_none());
        assert!(bad_plan.clear.is_some());
        assert_eq!(bad_plan.warnings.len(), 1);
        assert!(bad_plan.warnings[0].contains("invalid toggle"));
    }

    #[test]
    fn invalid_shortcut_returns_none() {
        let bad = Shortcut {
            ctrl: true,
            alt: false,
            shift: false,
            meta: false,
            key: "".into(),
        };
        assert!(!is_valid_shortcut(&bad));
        assert!(shortcut_to_hotkey(&bad).is_none());
        assert!(normalize_shortcut(&bad).is_none());
    }
}
