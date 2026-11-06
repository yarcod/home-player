// Keeps an Android app or game stream that Home Player opens out of sight until
// Home Player says it is ready, so its own transition plays over the kiosk.
//
// Keeping the kiosk above the new window does not work: the window rules make it
// fullscreen and let it take focus, and KWin puts an active fullscreen window
// over keep-above ones. So instead, while armed, each new Android or Moonlight
// window is made invisible and the kiosk keeps focus, and with it the remote.
//
// Home Player drives this through global shortcuts, which it invokes over D-Bus:
//   HomePlayerHold     arm: hold every such window that opens from now on
//   HomePlayerReveal   show what is held, bring it forward, and disarm
//   HomePlayerRelease  disarm without showing anything: the way back
// It stays armed until one of the last two, as Moonlight can open more than one
// window. If neither comes, it reveals by itself, so nothing stays invisible.

var SAFETY_MS = 35000;

var armed = false;
var held = [];

var safety = new QTimer();
safety.singleShot = true;
safety.interval = SAFETY_MS;

function kiosk() {
    return workspace.windowList().filter(function (w) {
        return w.resourceClass == "home-player-shell" && w.caption == "Home Player";
    })[0];
}

function isTarget(w) {
    return /^waydroid\./.test(w.resourceClass) || /moonlight/i.test(w.resourceClass);
}

function backToKiosk() {
    var k = kiosk();
    if (k) workspace.activeWindow = k;
}

function disarm() {
    armed = false;
    safety.stop();
    var h = held;
    held = [];
    return h;
}

function reveal() {
    // Visible and active in the same pass, so it comes forward in one frame.
    disarm().forEach(function (w) {
        w.opacity = 1;
        workspace.activeWindow = w;
    });
}

function release() {
    // Whatever opened is being closed; keep it out of sight until it goes.
    disarm().forEach(function (w) {
        w.minimized = true;
        w.opacity = 1;
    });
    backToKiosk();
}

workspace.windowAdded.connect(function (w) {
    if (!armed || !isTarget(w)) return;
    w.opacity = 0;
    held.push(w);
    print("homeplayerhold: holding " + w.resourceClass);
    backToKiosk();
});

workspace.windowActivated.connect(function (w) {
    if (w && held.indexOf(w) >= 0) backToKiosk();
});

workspace.windowRemoved.connect(function (w) {
    var i = held.indexOf(w);
    if (i >= 0) held.splice(i, 1);
});

safety.timeout.connect(function () {
    print("homeplayerhold: nothing revealed in time, revealing " + held.length);
    reveal();
});

// Registered on every load, so they survive a KWin restart.
registerShortcut("HomePlayerHold", "Home Player: hold launched windows", "", function () {
    armed = true;
    safety.start();
});
registerShortcut("HomePlayerReveal", "Home Player: reveal launched windows", "", reveal);
registerShortcut("HomePlayerRelease", "Home Player: stop holding launched windows", "", release);
