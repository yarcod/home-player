use crate::bridge::{profiles::GPU_PROFILES, GpuPicker};

/// Build the ordered choice labels for the picker; the current profile is
/// suffixed with " (current)" so the user sees what is persisted.
pub fn picker_choices(current: Option<&str>) -> Vec<String> {
    GPU_PROFILES
        .iter()
        .map(|p| {
            if Some(*p) == current {
                format!("{p} (current)")
            } else {
                p.to_string()
            }
        })
        .collect()
}

/// Strip any " (current)" suffix and validate the result is a real profile id.
pub fn parse_choice(label: &str) -> Option<String> {
    let id = label.strip_suffix(" (current)").unwrap_or(label);
    if GPU_PROFILES.contains(&id) {
        Some(id.to_string())
    } else {
        None
    }
}

pub struct DialogGpuPicker {
    app: std::sync::OnceLock<tauri::AppHandle>,
}

impl DialogGpuPicker {
    /// Build with the handle deferred; call set_handle in Tauri setup.
    pub fn new_deferred() -> Self {
        Self { app: std::sync::OnceLock::new() }
    }

    /// Build with the handle already known (tests / direct integration).
    pub fn new(app: tauri::AppHandle) -> Self {
        let cell = std::sync::OnceLock::new();
        let _ = cell.set(app);
        Self { app: cell }
    }

    /// Set the deferred handle once it exists (called from setup).
    pub fn set_handle(&self, app: tauri::AppHandle) {
        let _ = self.app.set(app);
    }
}

impl GpuPicker for DialogGpuPicker {
    fn pick(&self, game_id: &str, current: Option<&str>) -> Option<String> {
        use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

        let app = match self.app.get() {
            Some(app) => app,
            None => return None, // handle not yet set; cannot show a dialog
        };

        // WebKitGTK has no built-in radio-list dialog; present the three
        // profiles as buttons on a blocking message dialog.
        let choices = picker_choices(current);
        let _buttons = MessageDialogButtons::OkCancelCustom(
            choices.first().cloned().unwrap_or_default(),
            "Cancel".to_string(),
        );
        // For a 3-way choice we chain: ask Q-8C? then Q-12C? then Q-24C?.
        for choice in &choices {
            let picked = app
                .dialog()
                .message(format!("GPU profile for this game?\n{choice}"))
                .title(format!("GPU Profile — {game_id}"))
                .buttons(MessageDialogButtons::OkCancelCustom(
                    "Use".to_string(),
                    "Next".to_string(),
                ))
                .blocking_show();
            if picked {
                return parse_choice(choice);
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_the_three_profiles_in_order() {
        assert_eq!(picker_choices(None), vec!["Q-8C", "Q-12C", "Q-24C"]);
    }

    #[test]
    fn current_profile_is_marked() {
        assert_eq!(
            picker_choices(Some("Q-12C")),
            vec!["Q-8C", "Q-12C (current)", "Q-24C"]
        );
    }

    #[test]
    fn parse_choice_strips_current_suffix() {
        assert_eq!(parse_choice("Q-12C (current)"), Some("Q-12C".to_string()));
        assert_eq!(parse_choice("Q-8C"), Some("Q-8C".to_string()));
    }

    #[test]
    fn parse_choice_rejects_unknown() {
        assert_eq!(parse_choice("Cancel"), None);
        assert_eq!(parse_choice("garbage"), None);
    }
}
