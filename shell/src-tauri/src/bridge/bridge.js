// Injected by the Home Player TV shell before the web UI loads.
// Defines window.__HOMEPLAYER_BRIDGE__ delegating to Tauri commands.
(function () {
  // Resolve invoke lazily so this IIFE never throws at definition time.
  // By the time the user triggers launch, Tauri's JS runtime
  // is fully initialised — __TAURI__.core.invoke is the public API when
  // withGlobalTauri is true; __TAURI_INTERNALS__.invoke is the always-present
  // internal fallback used by the Tauri JS packages themselves.
  function getInvoke() {
    return (
      (window.__TAURI__ &&
        window.__TAURI__.core &&
        window.__TAURI__.core.invoke) ||
      (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke)
    );
  }

  window.__HOMEPLAYER_BRIDGE__ = {
    capabilities: function () {
      // Synchronous contract; mirrors the Rust CAPABILITIES the
      // bridge_capabilities command (dyn Bridge::capabilities) returns.
      // "details" is universally supported and handled in-UI.
      return ["play_video", "exec", "dbus", "moonlight", "details"];
    },
    launch: function (action) {
      // action.type is the JSON field (r#type on the Rust Action).
      return getInvoke()("bridge_launch", { action: action });
    },
    showDesktop: function () {
      return getInvoke()("bridge_show_desktop");
    },
    hideOverlay: function () {
      return getInvoke()("bridge_hide_overlay");
    },
    askVolumeLimit: function () {
      return getInvoke()("bridge_ask_volume_limit");
    },
    goHome: function () {
      return getInvoke()("bridge_go_home");
    },
    // Bring the homescreen forward as it is, over a stream winding down.
    bringFront: function () {
      return getInvoke()("bridge_bring_front");
    },
    // From the in-game menu, after quitting the game: end its stream, then
    // have the homescreen open this store's library ("steam", "epic", "retro").
    openStore: function (source) {
      return getInvoke()("bridge_open_store", { source: source });
    },
    // The pads, keyboards and mice connected now ([{id: "pad:1", type: "xbox"}]).
    gamepads: function () {
      return getInvoke()("bridge_gamepads");
    },
    // true while the launch screen shows its controller test: only then is
    // what's done on the devices told to the page.
    watchPads: function (on) {
      return getInvoke()("bridge_watch_pads", { on: on });
    },
    // true: keep the homescreen in front while an app or stream opens;
    // false: stop holding without showing it (the way back).
    holdFront: function (hold) {
      return getInvoke()("bridge_hold_front", { hold: hold });
    },
    // Bring what opened behind the homescreen to the front.
    reveal: function () {
      return getInvoke()("bridge_reveal");
    },
    // Kill the game stream that is starting (the way back from a launch).
    stopStream: function () {
      return getInvoke()("bridge_stop_stream");
    },
    // End the stream on screen the way any stream ends, so the homescreen
    // hears it ended (the in-game menu's way home).
    endStream: function () {
      return getInvoke()("bridge_end_stream");
    },
    // Send an Android app back to Android's home and stop holding, without
    // sending the homescreen to its own home (where focus was stays).
    leaveApp: function () {
      return getInvoke()("bridge_leave_app");
    },
    // Match the TV's refresh rate to a film's frame rate; null for back to 60 Hz.
    setRefresh: function (fps) {
      return getInvoke()("bridge_set_refresh", { fps: fps == null ? null : fps });
    },
    // action: "suspend" | "reboot" | "poweroff"
    power: function (action) {
      return getInvoke()("bridge_power", { action: action });
    },
  };
})();
