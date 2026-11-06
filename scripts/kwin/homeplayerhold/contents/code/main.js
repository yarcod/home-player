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
//
// Backing out does not stop what was opening: a cold Android app or a stream can
// still turn up many seconds later. So a release while armed dismisses such
// windows for the same while, minimizing them unseen as they open.

var SAFETY_MS = 35000;

var armed = false;
var dismissing = false;
var held = [];
var dismissed = [];

var safety = new QTimer();
safety.singleShot = true;
safety.interval = SAFETY_MS;

// The homescreen, not the overlay: both are the shell's, but only the overlay
// is kept above and off the taskbar.
function kiosk() {
    var shell = workspace.windowList().filter(function (w) {
        return w.resourceClass == "home-player-shell";
    });
    return shell.filter(function (w) { return !w.skipTaskbar && !w.keepAbove; })[0]
        || shell.filter(function (w) { return w.caption == "Home Player"; })[0];
}

function isTarget(w) {
    return /^waydroid\./.test(w.resourceClass) || /moonlight/i.test(w.resourceClass);
}

function backToKiosk() {
    var k = kiosk();
    if (k) workspace.activeWindow = k;
}

// Out of sight, minimizing included: a minimize animation of a visible window
// would show it. It becomes visible again only if someone brings it back.
function dismiss(w) {
    w.opacity = 0;
    w.minimized = true;
    dismissed.push(w);
    w.minimizedChanged.connect(function () {
        if (!w.minimized && !(dismissing && dismissed.indexOf(w) >= 0)) w.opacity = 1;
    });
}

function disarm() {
    armed = false;
    dismissing = false;
    dismissed = [];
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
    // Something may still be on its way while armed, and still is while already
    // dismissing (the way back releases twice). Nothing is after a reveal, so
    // the remote's Home alone does not start this.
    var pending = armed || dismissing;
    armed = false;
    // Whatever opened is being closed; keep it out of sight until it goes.
    var h = held;
    held = [];
    h.forEach(dismiss);
    if (pending) {
        dismissing = true;
        safety.start();
    }
    backToKiosk();
}

workspace.windowAdded.connect(function (w) {
    if (!isTarget(w)) return;
    if (armed) {
        w.opacity = 0;
        held.push(w);
        print("homeplayerhold: holding " + w.resourceClass);
    } else if (dismissing) {
        dismiss(w);
        print("homeplayerhold: dismissing " + w.resourceClass);
    } else {
        return;
    }
    backToKiosk();
});

workspace.windowActivated.connect(function (w) {
    if (!w) return;
    // The app activating itself as it opens would otherwise bring it back.
    if (dismissing && dismissed.indexOf(w) >= 0) {
        w.minimized = true;
        backToKiosk();
    } else if (held.indexOf(w) >= 0) {
        backToKiosk();
    }
});

workspace.windowRemoved.connect(function (w) {
    var i = held.indexOf(w);
    if (i >= 0) held.splice(i, 1);
    i = dismissed.indexOf(w);
    if (i >= 0) dismissed.splice(i, 1);
});

safety.timeout.connect(function () {
    if (dismissing) {
        dismissing = false;
        dismissed = [];
        return;
    }
    print("homeplayerhold: nothing revealed in time, revealing " + held.length);
    reveal();
});

// Registered on every load, so they survive a KWin restart.
registerShortcut("HomePlayerHold", "Home Player: hold launched windows", "", function () {
    armed = true;
    dismissing = false;
    dismissed = [];
    safety.start();
});
registerShortcut("HomePlayerReveal", "Home Player: reveal launched windows", "", reveal);
registerShortcut("HomePlayerRelease", "Home Player: stop holding launched windows", "", release);
