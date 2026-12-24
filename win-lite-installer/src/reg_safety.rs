//! Cross-platform safety checks for HKCU `.reg` backups and Explorer command strings.

/// Decodes raw bytes from a Windows `.reg` file (`reg.exe export` writes UTF-16LE with BOM,
/// while older tools or manual edits may write UTF-16BE or UTF-8).
pub fn decode_reg_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| u16::from_be_bytes([c[0], c[1]]))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        let trimmed = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
        String::from_utf8_lossy(trimmed).into_owned()
    }
}

/// Returns `true` if a shell command string references Win-Lite's `rust-explorer` executable.
pub fn is_winlite_explorer_command(cmd: &str) -> bool {
    let lower = cmd.to_ascii_lowercase();
    lower.contains("rust-explorer.exe") || lower.contains("rust-explorer")
}

/// Returns `true` if a `.reg` backup contains Win-Lite's `rust-explorer` command OR an empty
/// `DelegateExecute` override under a `Folder\shell\open` section (which breaks virtual shell
/// folders such as Control Panel `::{26EE0668-A00A-44D7-9371-BEB064C98683}`).
pub fn reg_file_is_poisoned(bytes: &[u8]) -> bool {
    let text = decode_reg_bytes(bytes);
    let mut in_folder_open_section = false;

    for raw_line in text.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.contains("rust-explorer.exe") || lower.contains("rust-explorer") {
            return true;
        }
        if lower.starts_with('[') && lower.ends_with(']') {
            in_folder_open_section = lower.contains(r"\classes\folder\shell\open");
            continue;
        }
        if in_folder_open_section {
            let compact: String = lower.chars().filter(|c| !c.is_whitespace()).collect();
            if compact == r#""delegateexecute"="""# {
                return true;
            }
        }
    }
    false
}

/// Snapshot of one per-user shell open override (never HKLM).
#[derive(Debug, Default)]
pub struct OpenOverride<'a> {
    pub default_verb: Option<&'a str>,
    pub open_exists: bool,
    pub command_exists: bool,
    pub command: Option<&'a str>,
    pub delegate: Option<&'a str>,
    pub other_handler: bool,
    pub command_executable_missing: bool,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct OpenCleanup {
    pub remove_open: bool,
    pub remove_default_verb: bool,
}

/// The cleanup is deliberately limited to Win-Lite's command and incomplete
/// per-user open overrides. Other verbs and valid custom open handlers survive.
pub fn open_cleanup(state: &OpenOverride<'_>) -> OpenCleanup {
    let default_open = state
        .default_verb
        .is_some_and(|v| v.eq_ignore_ascii_case("open"));
    let has_command = state.command.is_some_and(|v| !v.trim().is_empty());
    let has_delegate = state.delegate.is_some_and(|v| !v.trim().is_empty());
    let incomplete = state.open_exists
        && !state.other_handler
        && !has_delegate
        && ((!has_command && (default_open || state.command_exists))
            || (state.delegate == Some("") && state.command_executable_missing));
    let remove_open = state.command.is_some_and(is_winlite_explorer_command) || incomplete;
    OpenCleanup {
        remove_open,
        remove_default_verb: default_open && (remove_open || !state.open_exists),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn encode_utf16le_with_bom(s: &str) -> Vec<u8> {
        let mut out = vec![0xFF, 0xFE];
        for unit in s.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    }

    #[test]
    fn cleans_orphaned_default_verb_even_when_open_key_is_gone() {
        let state = OpenOverride {
            default_verb: Some("OPEN"),
            ..Default::default()
        };
        assert_eq!(
            open_cleanup(&state),
            OpenCleanup {
                remove_open: false,
                remove_default_verb: true,
            }
        );
    }

    #[test]
    fn cleans_partially_removed_folder_open_tree() {
        let state = OpenOverride {
            open_exists: true,
            command_exists: true,
            ..Default::default()
        };
        assert_eq!(
            open_cleanup(&state),
            OpenCleanup {
                remove_open: true,
                remove_default_verb: false,
            }
        );
    }

    #[test]
    fn cleans_selected_open_tree_with_missing_command_key() {
        let state = OpenOverride {
            default_verb: Some("open"),
            open_exists: true,
            ..Default::default()
        };
        assert_eq!(
            open_cleanup(&state),
            OpenCleanup {
                remove_open: true,
                remove_default_verb: true,
            }
        );
    }

    #[test]
    fn leaves_unselected_metadata_only_open_key_alone() {
        let state = OpenOverride {
            open_exists: true,
            ..Default::default()
        };
        assert_eq!(open_cleanup(&state), OpenCleanup::default());
    }

    #[test]
    fn cleans_empty_delegate_with_missing_executable_and_default_verb() {
        let state = OpenOverride {
            default_verb: Some("open"),
            open_exists: true,
            command_exists: true,
            command: Some(r#""C:\OldApp\missing.exe" "%1""#),
            delegate: Some(""),
            command_executable_missing: true,
            ..Default::default()
        };
        assert_eq!(
            open_cleanup(&state),
            OpenCleanup {
                remove_open: true,
                remove_default_verb: true,
            }
        );
    }

    #[test]
    fn cleans_winlite_command_but_preserves_other_default_verb() {
        let state = OpenOverride {
            default_verb: Some("MyTool"),
            open_exists: true,
            command_exists: true,
            command: Some(r#""C:\Apps\rust-explorer.exe" "%1""#),
            ..Default::default()
        };
        assert_eq!(
            open_cleanup(&state),
            OpenCleanup {
                remove_open: true,
                remove_default_verb: false,
            }
        );
    }

    #[test]
    fn preserves_valid_custom_command_even_with_empty_delegate() {
        let state = OpenOverride {
            default_verb: Some("open"),
            open_exists: true,
            command_exists: true,
            command: Some(r#""C:\Apps\Other.exe" "%1""#),
            delegate: Some(""),
            ..Default::default()
        };
        assert_eq!(open_cleanup(&state), OpenCleanup::default());
    }

    #[test]
    fn preserves_com_and_other_alternative_handlers() {
        for state in [
            OpenOverride {
                default_verb: Some("open"),
                open_exists: true,
                command_exists: true,
                delegate: Some("{11dbb47c-a525-400b-9e80-a54615a090c0}"),
                ..Default::default()
            },
            OpenOverride {
                default_verb: Some("open"),
                open_exists: true,
                other_handler: true,
                ..Default::default()
            },
        ] {
            assert_eq!(open_cleanup(&state), OpenCleanup::default());
        }
    }

    #[test]
    fn no_cleanup_when_no_override_exists() {
        assert_eq!(
            open_cleanup(&OpenOverride::default()),
            OpenCleanup::default()
        );
    }

    #[test]
    fn decode_reg_bytes_handles_utf16le_utf16be_and_utf8() {
        let sample = "Windows Registry Editor Version 5.00\r\n";
        let le = encode_utf16le_with_bom(sample);
        assert_eq!(decode_reg_bytes(&le), sample);

        let mut be = vec![0xFE, 0xFF];
        for unit in sample.encode_utf16() {
            be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode_reg_bytes(&be), sample);

        let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
        utf8_bom.extend_from_slice(sample.as_bytes());
        assert_eq!(decode_reg_bytes(&utf8_bom), sample);
        assert_eq!(decode_reg_bytes(sample.as_bytes()), sample);
    }

    #[test]
    fn identifies_winlite_explorer_commands() {
        assert!(is_winlite_explorer_command(
            r#""C:\Users\alice\AppData\Local\WinLite\bin\rust-explorer.exe" "%1""#
        ));
        assert!(is_winlite_explorer_command(r"C:\Apps\RUST-EXPLORER.EXE %1"));
        assert!(!is_winlite_explorer_command(r#"%SystemRoot%\Explorer.exe"#));
        assert!(!is_winlite_explorer_command(
            r#""C:\Program Files\OtherFM\fm.exe" "%1""#
        ));
    }

    #[test]
    fn clean_third_party_reg_backup_is_not_poisoned() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\MyTool\\command]\r\n\
@=\"\\\"C:\\\\Tools\\\\mytool.exe\\\" \\\"%V\\\"\"\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Folder\\shell\\open\\command]\r\n\
\"DelegateExecute\"=\"{11dbb47c-a525-400b-9e80-a54615a090c0}\"\r\n";
        assert!(!reg_file_is_poisoned(reg.as_bytes()));
        assert!(!reg_file_is_poisoned(&encode_utf16le_with_bom(reg)));
    }

    #[test]
    fn poisoned_rust_explorer_utf16le_backup_is_detected() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\open\\command]\r\n\
@=\"\\\"C:\\\\Users\\\\alice\\\\AppData\\\\Local\\\\WinLite\\\\bin\\\\rust-explorer.exe\\\" \\\"%1\\\"\"\r\n\
\"DelegateExecute\"=\"\"\r\n";
        assert!(reg_file_is_poisoned(&encode_utf16le_with_bom(reg)));
        assert!(reg_file_is_poisoned(reg.as_bytes()));
    }

    #[test]
    fn poisoned_empty_delegate_execute_under_folder_open_is_detected() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Folder\\shell\\open\\command]\r\n\
@=\"\\\"C:\\\\Some\\\\Missing.exe\\\" \\\"%1\\\"\"\r\n\
\"DelegateExecute\" = \"\"\r\n";
        assert!(reg_file_is_poisoned(reg.as_bytes()));
        assert!(reg_file_is_poisoned(&encode_utf16le_with_bom(reg)));
    }

    #[test]
    fn empty_delegate_execute_under_other_section_is_not_flagged_by_folder_rule() {
        let reg = "Windows Registry Editor Version 5.00\r\n\
\r\n\
[HKEY_CURRENT_USER\\Software\\Classes\\Directory\\shell\\open\\command]\r\n\
@=\"\\\"C:\\\\Program Files\\\\TotalCmd\\\\TOTALCMD64.EXE\\\" \\\"%1\\\"\"\r\n\
\"DelegateExecute\"=\"\"\r\n";
        assert!(!reg_file_is_poisoned(reg.as_bytes()));
    }
}
