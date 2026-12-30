use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
#[cfg(windows)]
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    pub modifiers: u32,
    pub key: u16,
}

// Stable shortcut codes used by the Settings UI on every platform.
const CONTROL: u32 = 2;
const SHIFT: u32 = 4;
const ALT: u32 = 1;
impl Shortcut {
    pub fn dictate() -> Self {
        Self {
            modifiers: CONTROL,
            key: 32,
        }
    }

    pub fn cleanup() -> Self {
        Self {
            modifiers: CONTROL | SHIFT,
            key: 32,
        }
    }

    pub fn selection() -> Self {
        Self {
            modifiers: CONTROL | ALT,
            key: 32,
        }
    }

    pub fn cancel() -> Self {
        Self {
            modifiers: 0,
            key: 27,
        }
    }

    #[cfg(windows)]
    pub fn label(&self) -> String {
        let mut parts = Vec::new();
        for (flag, label) in [
            (MOD_CONTROL.0, "Ctrl"),
            (MOD_ALT.0, "Alt"),
            (MOD_SHIFT.0, "Shift"),
            (MOD_WIN.0, "Win"),
        ] {
            if self.modifiers & flag != 0 {
                parts.push(label.to_owned());
            }
        }
        parts.push(match self.key {
            0x20 => "Space".into(),
            0x1b => "Escape".into(),
            0x09 => "Tab".into(),
            0x0d => "Enter".into(),
            0x08 => "Backspace".into(),
            0x2e => "Delete".into(),
            0x70..=0x87 => format!("F{}", self.key - 0x70 + 1),
            key => {
                let scan = unsafe { MapVirtualKeyW(u32::from(key), MAPVK_VK_TO_VSC) };
                let extended = matches!(key, 0x21..=0x28 | 0x2d..=0x2e | 0x6f);
                let mut name = [0u16; 64];
                let length = unsafe {
                    GetKeyNameTextW(
                        ((scan << 16) | if extended { 1 << 24 } else { 0 }) as i32,
                        &mut name,
                    )
                };
                if length > 0 {
                    String::from_utf16_lossy(&name[..length as usize])
                } else {
                    format!("Key {key}")
                }
            }
        });
        parts.join(" + ")
    }

    #[cfg(windows)]
    pub fn contains_key(&self, key: u16) -> bool {
        let modifier = match VIRTUAL_KEY(key) {
            VK_CONTROL | VK_LCONTROL | VK_RCONTROL => MOD_CONTROL.0,
            VK_MENU | VK_LMENU | VK_RMENU => MOD_ALT.0,
            VK_SHIFT | VK_LSHIFT | VK_RSHIFT => MOD_SHIFT.0,
            VK_LWIN | VK_RWIN => MOD_WIN.0,
            _ => 0,
        };
        self.key == key || self.modifiers & modifier != 0
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            self.key > 0 && self.key <= 0xfe,
            "Choose a valid shortcut key."
        );
        ensure!(
            !matches!(self.key, 0x10..=0x12 | 0x5b..=0x5c | 0xa0..=0xa5),
            "A shortcut needs a key as well as modifiers."
        );
        ensure!(self.modifiers & !15 == 0, "Unsupported shortcut modifiers.");
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ShortcutBehavior {
    #[default]
    Auto,
    Hold,
    Toggle,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OverlayMode {
    #[default]
    Live,
    Status,
    Hidden,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OverlayPosition {
    #[default]
    Top,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PasteMethod {
    #[default]
    Direct,
    Clipboard,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ClipboardHandling {
    Keep,
    #[default]
    Restore,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AutoSubmit {
    #[default]
    Off,
    Enter,
    ControlEnter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AppTheme {
    #[default]
    Dark,
    Light,
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CleanupMode {
    #[default]
    Auto,
    Cpu,
    Gpu,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PerformanceProfile {
    Efficiency,
    #[default]
    Balanced,
    Performance,
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelPolicy {
    pub speech_seconds: u64,
    pub cleanup_seconds: u64,
    pub preload_speech: bool,
    pub preload_cleanup: bool,
}

impl Preferences {
    pub fn model_policy(&self) -> ModelPolicy {
        let custom = u64::from(self.unload_minutes) * 60;
        let (speech_seconds, cleanup_seconds, preload_speech, preload_cleanup) =
            match self.performance_profile {
                PerformanceProfile::Efficiency => (60, 30, false, false),
                PerformanceProfile::Balanced => (600, 180, true, false),
                PerformanceProfile::Performance => (0, 0, true, true),
                PerformanceProfile::Custom => (custom, custom, true, custom == 0),
            };
        ModelPolicy {
            speech_seconds,
            cleanup_seconds,
            preload_speech,
            preload_cleanup,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    pub transcribe_shortcut: Shortcut,
    pub cleanup_shortcut: Shortcut,
    pub selection_cleanup_shortcut: Shortcut,
    pub cancel_shortcut: Shortcut,
    pub cleanup_mode: CleanupMode,
    pub shortcut_behavior: ShortcutBehavior,
    pub preferred_languages: Vec<String>,
    pub microphone: String,
    pub input_channel: usize,
    pub mute_while_recording: bool,
    pub audio_feedback: bool,
    pub output_device: String,
    pub volume: u32,
    pub start_hidden: bool,
    pub launch_on_startup: bool,
    pub show_tray_icon: bool,
    pub overlay: OverlayMode,
    pub notch_transparency: u8,
    pub overlay_position: OverlayPosition,
    pub performance_profile: PerformanceProfile,
    pub unload_minutes: u32,
    pub paste_method: PasteMethod,
    pub clipboard_handling: ClipboardHandling,
    pub auto_submit: AutoSubmit,
    pub voice_activity_detection: bool,
    pub long_audio_chunking: bool,
    pub learn_corrections: bool,
    pub auto_corrections: bool,
    pub voice_commands: crate::voice_commands::Options,
    pub snippets: Vec<crate::snippets::Snippet>,
    pub custom_words: Vec<String>,
    pub append_trailing_space: bool,
    pub history_limit: usize,
    pub app_theme: AppTheme,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            transcribe_shortcut: Shortcut::dictate(),
            cleanup_shortcut: Shortcut::cleanup(),
            selection_cleanup_shortcut: Shortcut::selection(),
            cancel_shortcut: Shortcut::cancel(),
            cleanup_mode: CleanupMode::Auto,
            shortcut_behavior: ShortcutBehavior::Auto,
            preferred_languages: Vec::new(),
            microphone: String::new(),
            input_channel: 0,
            mute_while_recording: false,
            audio_feedback: false,
            output_device: String::new(),
            volume: 70,
            start_hidden: true,
            launch_on_startup: true,
            show_tray_icon: true,
            overlay: OverlayMode::Live,
            notch_transparency: 0,
            overlay_position: OverlayPosition::Top,
            performance_profile: PerformanceProfile::Balanced,
            unload_minutes: 5,
            paste_method: PasteMethod::Direct,
            clipboard_handling: ClipboardHandling::Restore,
            auto_submit: AutoSubmit::Off,
            voice_activity_detection: true,
            long_audio_chunking: true,
            learn_corrections: false,
            auto_corrections: false,
            voice_commands: Default::default(),
            snippets: Vec::new(),
            custom_words: Vec::new(),
            append_trailing_space: false,
            history_limit: if cfg!(windows) { 5 } else { 0 },
            app_theme: AppTheme::Dark,
        }
    }
}

impl Preferences {
    pub fn migrate_selection_shortcut(&mut self) {
        for candidate in [
            Shortcut::selection(),
            Shortcut {
                key: 32,
                modifiers: 7,
            },
            Shortcut {
                key: 67,
                modifiers: 7,
            },
            Shortcut {
                key: 123,
                modifiers: 7,
            },
        ] {
            if [
                &self.transcribe_shortcut,
                &self.cleanup_shortcut,
                &self.cancel_shortcut,
            ]
            .iter()
            .all(|shortcut| **shortcut != candidate)
            {
                self.selection_cleanup_shortcut = candidate;
                return;
            }
        }
    }

    pub fn validate(&self) -> Result<()> {
        let shortcuts = [
            &self.transcribe_shortcut,
            &self.cleanup_shortcut,
            #[cfg(windows)]
            &self.selection_cleanup_shortcut,
            #[cfg(windows)]
            &self.cancel_shortcut,
        ];
        for shortcut in shortcuts {
            shortcut.validate()?;
            #[cfg(unix)]
            crate::platform::hotkey(shortcut)?;
        }
        for (index, shortcut) in shortcuts.iter().enumerate() {
            ensure!(
                shortcuts[index + 1..].iter().all(|other| shortcut != other),
                "Choose a different shortcut for each action."
            );
        }
        ensure!(
            self.notch_transparency <= 100,
            "Notch transparency must be between 0 and 100."
        );
        ensure!(self.volume <= 100, "Volume must be between 0 and 100.");
        ensure!(
            self.history_limit <= 1000,
            "History limit must be between 0 and 1000."
        );
        ensure!(
            self.unload_minutes <= 1440,
            "Model unload timeout must be at most 1440 minutes."
        );
        ensure!(
            self.preferred_languages
                .iter()
                .all(|language| language.len() <= 8
                    && language
                        .chars()
                        .all(|c| c.is_ascii_alphabetic() || c == '-')),
            "Use language codes such as en, hi, or fr."
        );
        Ok(())
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn old_settings_receive_working_defaults() {
        let prefs: Preferences = serde_json::from_str("{}").unwrap();
        prefs.validate().unwrap();
        assert_eq!(prefs.transcribe_shortcut.label(), "Ctrl + Space");
        assert_eq!(prefs.history_limit, 5);
        assert_eq!(
            prefs.selection_cleanup_shortcut.label(),
            "Ctrl + Alt + Space"
        );
    }

    #[test]
    fn shortcut_release_recognizes_both_sides_of_required_modifiers() {
        let shortcut = Shortcut::cleanup();
        for key in [
            VK_SPACE,
            VK_CONTROL,
            VK_LCONTROL,
            VK_RCONTROL,
            VK_SHIFT,
            VK_LSHIFT,
            VK_RSHIFT,
        ] {
            assert!(shortcut.contains_key(key.0));
        }
        for key in [VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN, VK_ESCAPE] {
            assert!(!shortcut.contains_key(key.0));
        }
        let shortcut = Shortcut {
            key: VK_F24.0,
            modifiers: MOD_ALT.0 | MOD_WIN.0,
        };
        for key in [VK_F24, VK_MENU, VK_LMENU, VK_RMENU, VK_LWIN, VK_RWIN] {
            assert!(shortcut.contains_key(key.0));
        }
        assert!(!shortcut.contains_key(VK_SPACE.0));
    }

    #[test]
    fn conflicting_shortcuts_are_rejected() {
        let prefs = Preferences {
            cleanup_shortcut: Shortcut::dictate(),
            ..Preferences::default()
        };
        assert!(prefs.validate().is_err());
    }

    #[test]
    fn migrating_custom_shortcuts_keeps_existing_actions_and_chooses_a_free_chord() {
        let mut preferences = Preferences {
            transcribe_shortcut: Shortcut::selection(),
            ..Preferences::default()
        };
        let old = preferences.transcribe_shortcut.clone();
        preferences.migrate_selection_shortcut();
        assert_eq!(preferences.transcribe_shortcut, old);
        assert_eq!(
            preferences.selection_cleanup_shortcut,
            Shortcut {
                key: 32,
                modifiers: 7
            }
        );
        preferences.validate().unwrap();
    }

    #[test]
    fn selection_shortcut_cannot_conflict_with_any_other_action() {
        for shortcut in [Shortcut::dictate(), Shortcut::cleanup(), Shortcut::cancel()] {
            let preferences = Preferences {
                selection_cleanup_shortcut: shortcut,
                ..Preferences::default()
            };
            assert!(preferences.validate().is_err());
        }
    }

    #[test]
    fn preferences_round_trip_without_losing_custom_choices() {
        let preferences = Preferences {
            microphone: "selected microphone".into(),
            preferred_languages: vec!["en".into(), "hi".into()],
            history_limit: 25,
            app_theme: AppTheme::Light,
            cleanup_mode: CleanupMode::Gpu,
            shortcut_behavior: ShortcutBehavior::Toggle,
            ..Preferences::default()
        };
        let saved = serde_json::to_string(&preferences).unwrap();
        assert_eq!(
            serde_json::from_str::<Preferences>(&saved).unwrap(),
            preferences
        );
    }
}

#[cfg(test)]
mod performance_tests {
    use super::*;
    #[test]
    fn policies_balance_first_use_and_idle_memory() {
        use PerformanceProfile::*;
        let mut prefs = Preferences::default();
        assert_eq!(prefs.performance_profile, Balanced);
        for (profile, speech, cleanup, warm_speech, warm_cleanup) in [
            (Efficiency, 60, 30, false, false),
            (Balanced, 600, 180, true, false),
            (Performance, 0, 0, true, true),
            (Custom, 300, 300, true, false),
        ] {
            prefs.performance_profile = profile;
            assert_eq!(
                prefs.model_policy(),
                ModelPolicy {
                    speech_seconds: speech,
                    cleanup_seconds: cleanup,
                    preload_speech: warm_speech,
                    preload_cleanup: warm_cleanup
                }
            );
        }
        prefs.unload_minutes = 0;
        assert!(prefs.model_policy().preload_cleanup);
    }
}
