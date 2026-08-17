#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    PlayVideo,
    Exec,
    Dbus,
    Moonlight,
    /// Universally supported (spec R5): opens the in-UI detail overlay. No native capability needed.
    Details,
}

impl Capability {
    pub fn as_str(self) -> &'static str {
        match self {
            Capability::PlayVideo => "play_video",
            Capability::Exec => "exec",
            Capability::Dbus => "dbus",
            Capability::Moonlight => "moonlight",
            Capability::Details => "details",
        }
    }

    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "play_video" => Some(Capability::PlayVideo),
            "exec" => Some(Capability::Exec),
            "dbus" => Some(Capability::Dbus),
            "moonlight" => Some(Capability::Moonlight),
            "details" => Some(Capability::Details),
            _ => None,
        }
    }
}

/// Value for the `X-Client-Capabilities` HTTP header.
pub fn capabilities_header(caps: &[Capability]) -> String {
    caps.iter().map(|c| c.as_str()).collect::<Vec<_>>().join(",")
}

const DEFAULT_BACKEND: &str = "http://127.0.0.1:9600";

/// Reads `window.__HOMEPLAYER_BACKEND__`, falling back to the loopback default.
pub fn backend_base_url() -> String {
    let win = match web_sys::window() {
        Some(w) => w,
        None => return DEFAULT_BACKEND.to_string(),
    };
    let val = js_sys::Reflect::get(&win, &wasm_bindgen::JsValue::from_str("__HOMEPLAYER_BACKEND__"));
    match val {
        Ok(v) => v.as_string().filter(|s| !s.is_empty()).unwrap_or_else(|| DEFAULT_BACKEND.to_string()),
        Err(_) => DEFAULT_BACKEND.to_string(),
    }
}

/// Prepend the backend base to relative `/proxy/...` paths; leave absolute URLs intact.
/// `icon://<name>` (desktop provider) resolves via the backend's `/icon/{name}` endpoint,
/// since a browser cannot read the system icon theme.
pub fn resolve_image_url(base: &str, raw: &str) -> String {
    if raw.starts_with("http://") || raw.starts_with("https://") {
        raw.to_string()
    } else if let Some(name) = raw.strip_prefix("icon://") {
        format!("{}/icon/{}", base.trim_end_matches('/'), name)
    } else {
        format!("{}{}", base.trim_end_matches('/'), raw)
    }
}
