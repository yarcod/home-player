// Injected by the Home Player TV shell before the web UI loads.
// Defines window.__HOMEPLAYER_BRIDGE__ delegating to Tauri commands.
(function () {
  const invoke = window.__TAURI__.core.invoke;
  window.__HOMEPLAYER_BRIDGE__ = {
    capabilities: function () {
      // Synchronous contract; mirrors the Rust CAPABILITIES the
      // bridge_capabilities command (dyn Bridge::capabilities) returns.
      // "details" is universally supported and handled in-UI.
      return ["play_video", "exec", "dbus", "moonlight", "details"];
    },
    launch: function (action) {
      // action.type is the JSON field (r#type on the Rust Action).
      return invoke("bridge_launch", { action: action });
    },
    pickGpuProfile: function (gameId) {
      return invoke("bridge_pick_gpu_profile", { gameId: gameId });
    },
  };
})();
