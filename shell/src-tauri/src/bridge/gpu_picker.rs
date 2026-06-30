use std::sync::OnceLock;

use crate::bridge::GpuPicker;

/// Deferred-handle GPU picker: holds a `tauri::AppHandle` set during Tauri's
/// `setup` hook so that `select_bridge()` can remain parameterless (spec R2).
///
/// Task 9 will wire the real dialog (native file picker / GPU selector).
/// Until then this is a no-op placeholder that always returns `None` (user cancels).
/// Task 9 replaces `DialogGpuPicker::pick` with real dialog logic.
pub struct DialogGpuPicker {
    /// Populated via `DialogGpuPicker::init()` inside `tauri::Builder::setup`.
    /// Task 9 will use this handle to open a Tauri-managed native dialog.
    _handle: OnceLock<tauri::AppHandle>,
}

impl DialogGpuPicker {
    /// Create a picker with a deferred (not-yet-set) AppHandle.
    /// Call `init(handle)` inside Tauri's `setup` to arm it before any
    /// commands are dispatched.
    pub fn new_deferred() -> Self {
        Self { _handle: OnceLock::new() }
    }

    /// Set the AppHandle. Must be called once from `tauri::Builder::setup`.
    /// Ignored if already set (idempotent after the first call).
    #[allow(dead_code)]
    pub fn init(&self, handle: tauri::AppHandle) {
        // OnceLock::set silently drops the value if already set, which is
        // fine — setup is only called once.
        let _ = self._handle.set(handle);
    }
}

/// Task 9 placeholder: always returns None (GPU picker dialog not yet implemented).
impl GpuPicker for DialogGpuPicker {
    fn pick(&self, _game_id: &str, _current: Option<&str>) -> Option<String> {
        // TODO(Task 9): open the real GPU-profile selection dialog via self._handle.
        None
    }
}
