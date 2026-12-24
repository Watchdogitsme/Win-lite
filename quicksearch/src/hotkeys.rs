#[derive(Debug, Default, Clone, Copy)]
pub struct ShortcutModifiers {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub enum WinShortcutAction {
    ShowSearch,
    OpenExplorer,
}

/// Decide whether to consume a Windows-key chord. The caller has already
/// confirmed that Windows is held and tracked this as a combination.
pub fn win_shortcut_action(
    key: u32,
    modifiers: ShortcutModifiers,
    intercept_win_s: bool,
    intercept_win_e: bool,
) -> Option<WinShortcutAction> {
    // Preserve native modified Windows shortcuts, including Win+Shift+S.
    if modifiers.shift || modifiers.ctrl || modifiers.alt {
        return None;
    }
    match key {
        key if key == b'S' as u32 && intercept_win_s => Some(WinShortcutAction::ShowSearch),
        key if key == b'E' as u32 && intercept_win_e => Some(WinShortcutAction::OpenExplorer),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intercepts_plain_win_s_and_win_e_when_enabled() {
        let plain = ShortcutModifiers::default();
        assert_eq!(
            win_shortcut_action(b'S' as u32, plain, true, true),
            Some(WinShortcutAction::ShowSearch)
        );
        assert_eq!(
            win_shortcut_action(b'E' as u32, plain, true, true),
            Some(WinShortcutAction::OpenExplorer)
        );
    }

    #[test]
    fn leaves_disabled_and_unrelated_shortcuts_alone() {
        let plain = ShortcutModifiers::default();
        assert_eq!(win_shortcut_action(b'S' as u32, plain, false, true), None);
        assert_eq!(win_shortcut_action(b'E' as u32, plain, true, false), None);
        assert_eq!(win_shortcut_action(b'D' as u32, plain, true, true), None);
    }

    #[test]
    fn leaves_win_shift_s_screenshot_shortcut_to_windows() {
        let shift = ShortcutModifiers {
            shift: true,
            ..Default::default()
        };
        assert_eq!(win_shortcut_action(b'S' as u32, shift, true, true), None);
    }

    #[test]
    fn leaves_all_additionally_modified_win_s_and_win_e_to_windows() {
        // All seven nonempty subsets of Shift/Ctrl/Alt.
        for bits in 1..8 {
            let modifiers = ShortcutModifiers {
                shift: bits & 1 != 0,
                ctrl: bits & 2 != 0,
                alt: bits & 4 != 0,
            };
            for key in [b'S', b'E'] {
                assert_eq!(
                    win_shortcut_action(key as u32, modifiers, true, true),
                    None,
                    "{key} with {modifiers:?}"
                );
            }
        }
    }
}
