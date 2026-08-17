import QtQuick 2.15

FocusScope {
    id: homeScreen
    property string backendUrl: ""
    property color accentColor: Qt.rgba(0.31, 0.66, 0.87, 1)

    // Internal state
    property var rowsData: []
    property var heroItem: null
    property var overlayItem: null
    property bool heroFocused: true
    property int _currentRowIndex: 0

    focus: true

    // --- Backend Client ---

    // Resolve relative /proxy/... URLs to absolute backend URLs
    function resolveImageUrls(data) {
        for (var i = 0; i < data.length; i++) {
            var row = data[i];
            if (!row.items) continue;
            for (var j = 0; j < row.items.length; j++) {
                var item = row.items[j];
                if (item.image_url && item.image_url.charAt(0) === "/")
                    item.image_url = backendUrl + item.image_url;
                if (item.poster_url && item.poster_url.charAt(0) === "/")
                    item.poster_url = backendUrl + item.poster_url;
                if (item.logo_url && item.logo_url.charAt(0) === "/")
                    item.logo_url = backendUrl + item.logo_url;
            }
        }
        return data;
    }

    function fetchRows() {
        var xhr = new XMLHttpRequest();
        xhr.onreadystatechange = function() {
            if (xhr.readyState === XMLHttpRequest.DONE) {
                if (xhr.status === 200) {
                    try {
                        var data = JSON.parse(xhr.responseText);
                        homeScreen.rowsData = resolveImageUrls(data);
                        pickHero();
                    } catch (e) {
                        console.warn("Failed to parse rows:", e);
                    }
                } else {
                    console.warn("Backend unreachable, status:", xhr.status);
                }
            }
        };
        xhr.open("GET", backendUrl + "/rows");
        xhr.send();
    }

    function pickHero() {
        // Prefer an item with a backdrop image for the hero
        for (var i = 0; i < rowsData.length; i++) {
            var items = rowsData[i].items;
            if (!items) continue;
            for (var j = 0; j < items.length; j++) {
                if (items[j].image_url) {
                    heroItem = items[j];
                    return;
                }
            }
        }
        // Fall back to first available item
        if (rowsData.length > 0 && rowsData[0].items && rowsData[0].items.length > 0) {
            heroItem = rowsData[0].items[0];
        } else {
            heroItem = null;
        }
    }

    // WebSocket for live updates
    Timer {
        id: wsReconnectTimer
        interval: 3000
        repeat: true
        running: false
        onTriggered: {
            if (!wsConnection.active && !wsConnection.connecting) {
                wsConnection.connect();
            }
        }
    }

    QtObject {
        id: wsConnection
        property bool active: false
        property bool connecting: false
        property var socket: null

        function connect() {
            // Destroy previous socket to prevent leaks
            if (socket) {
                socket.destroy();
                socket = null;
            }
            active = false;
            connecting = true;

            var wsUrl = backendUrl.replace("http://", "ws://").replace("https://", "wss://") + "/ws";
            try {
                socket = Qt.createQmlObject(
                    'import QtWebSockets 1.1; WebSocket { url: "' + wsUrl + '"; active: true }',
                    homeScreen, "wsSocket"
                );
                socket.onStatusChanged.connect(function() {
                    // Check socket.status property directly (enum-safe)
                    if (socket.status === 1) { // WebSocket.Open
                        active = true;
                        connecting = false;
                        wsReconnectTimer.stop();
                    } else if (socket.status === 3 || socket.status === 4) { // Closed/Error
                        active = false;
                        connecting = false;
                        wsReconnectTimer.start();
                    }
                });
                socket.onTextMessageReceived.connect(function(msg) {
                    try {
                        var data = JSON.parse(msg);
                        if (data.type === "rows_updated" && data.rows) {
                            homeScreen.rowsData = resolveImageUrls(data.rows);
                            pickHero();
                        }
                    } catch (e) {
                        console.warn("WebSocket parse error:", e);
                    }
                });
            } catch (e) {
                // QtWebSockets not available — fall back to polling
                console.warn("WebSocket not available, falling back to polling");
                connecting = false;
                wsReconnectTimer.stop();
                pollTimer.start();
            }
        }
    }

    // Fallback polling timer
    Timer {
        id: pollTimer
        interval: 5000
        repeat: true
        running: false
        onTriggered: fetchRows()
    }

    // Initial fetch
    Component.onCompleted: {
        fetchRows();
        wsConnection.connect();
        wsReconnectTimer.start();
    }

    // --- Action Execution ---

    function executeAction(item) {
        if (!item || !item.action) return;
        var action = item.action;

        if (action.type === "url") {
            Qt.openUrlExternally(action.value);
        } else if (action.type === "exec") {
            // Launch via KDE's kioclient which is available on Plasma systems
            var cmd = action.value;
            console.log("Launching:", cmd);
            try {
                var proc = Qt.createQmlObject(
                    'import QtQuick 2.15; import org.kde.plasma.core 2.0 as PlasmaCore; ' +
                    'PlasmaCore.DataSource { id: ds; engine: "executable"; ' +
                    'connectedSources: []; Component.onCompleted: { connectedSources.push("' +
                    cmd.replace(/\\/g, '\\\\').replace(/"/g, '\\"') + '"); } }',
                    homeScreen, "execHelper"
                );
            } catch (e) {
                // Fallback: try kioclient5/kioclient6
                console.warn("PlasmaCore.DataSource unavailable, trying kioclient:", e);
                Qt.openUrlExternally("file:///usr/bin/" + cmd.split(" ")[0]);
            }
        }
        // dbus: future — will use Qt.createQmlObject with DBusInterface
    }

    // --- Layout ---

    // Content wrapper for blur source (children are visual content)
    Item {
        id: homeScreenContent
        anchors.fill: parent

        // Black background to prevent Plasma wallpaper bleed-through
        Rectangle {
            anchors.fill: parent
            color: "#000000"
        }

        // Scrollable content: hero + rows
        Flickable {
            id: mainScroll
            anchors.fill: parent
            contentWidth: width
            contentHeight: contentColumn.height
            clip: true
            flickDeceleration: 1500
            maximumFlickVelocity: 5000
            boundsBehavior: Flickable.DragAndOvershootBounds

            Column {
                id: contentColumn
                width: mainScroll.width
                spacing: 16

                HeroBanner {
                    id: heroBanner
                    width: parent.width
                    height: homeScreen.height * 0.4
                    heroItem: homeScreen.heroItem
                    accentColor: homeScreen.accentColor
                    isFocused: homeScreen.heroFocused && !focusOverlay.showing && !gpuPicker.showing

                    onPlayPressed: function(item) { homeScreen.executeAction(item); }
                    onInfoPressed: function(item) {
                        homeScreen.overlayItem = item;
                        focusOverlay.showing = true;
                    }
                }

                Repeater {
                    id: rowsRepeater
                    model: homeScreen.rowsData

                    ContentRow {
                        required property var modelData
                        required property int index
                        width: contentColumn.width
                        rowData: modelData
                        accentColor: homeScreen.accentColor
                        isCurrentRow: homeScreen._currentRowIndex === index && !homeScreen.heroFocused

                        onItemActivated: function(item) { homeScreen.executeAction(item); }
                        onItemHeld: function(item) {
                            homeScreen.overlayItem = item;
                            focusOverlay.showing = true;
                        }
                    }
                }
            }
        }

        // Empty state indicator
        Text {
            anchors.centerIn: parent
            text: "Connecting to backend..."
            color: Qt.rgba(1, 1, 1, 0.4)
            font.pixelSize: 20
            visible: homeScreen.rowsData.length === 0
        }
    }

    // Focus Overlay (outside homeScreenContent so it's not blurred)
    FocusOverlay {
        id: focusOverlay
        anchors.fill: parent
        z: 100
        item: homeScreen.overlayItem
        accentColor: homeScreen.accentColor
        sourceItem: homeScreenContent

        onCloseRequested: {
            showing = false;
            if (homeScreen.heroFocused) {
                heroBanner.forceActiveFocus();
            } else {
                var row = rowsRepeater.itemAt(homeScreen._currentRowIndex);
                if (row) row.forceActiveFocus();
            }
        }
        onActionTriggered: function(item) {
            showing = false;
            homeScreen.executeAction(item);
        }
    }

    // GPU Profile Picker
    GpuProfilePicker {
        id: gpuPicker
        anchors.fill: parent
        z: 101
        accentColor: homeScreen.accentColor
        item: null

        onProfileSelected: function(profile, item) {
            console.log("GPU profile selected:", profile, "for", item ? item.title : "unknown");
            showing = false;
            mainScroll.forceActiveFocus();
        }
        onCloseRequested: {
            showing = false;
            mainScroll.forceActiveFocus();
        }
    }

    // --- Global Navigation ---

    Keys.onUpPressed: {
        if (focusOverlay.showing || gpuPicker.showing) return;

        if (!homeScreen.heroFocused && homeScreen._currentRowIndex === 0) {
            homeScreen.heroFocused = true;
            heroBanner.forceActiveFocus();
            mainScroll.contentY = 0;
            event.accepted = true;
        } else if (!homeScreen.heroFocused && homeScreen._currentRowIndex > 0) {
            homeScreen._currentRowIndex--;
            homeScreen.scrollToRow(homeScreen._currentRowIndex);
            event.accepted = true;
        }
    }

    Keys.onDownPressed: {
        if (focusOverlay.showing || gpuPicker.showing) return;

        if (homeScreen.heroFocused) {
            homeScreen.heroFocused = false;
            homeScreen._currentRowIndex = 0;
            homeScreen.scrollToRow(0);
            event.accepted = true;
        } else if (homeScreen._currentRowIndex < rowsRepeater.count - 1) {
            homeScreen._currentRowIndex++;
            homeScreen.scrollToRow(homeScreen._currentRowIndex);
            event.accepted = true;
        }
    }

    // Page Up/Down (L1/R1 on gamepad), info key, escape, GPU picker
    Keys.onPressed: function(event) {
        if (focusOverlay.showing || gpuPicker.showing) return;

        if (event.key === Qt.Key_PageUp) {
            if (homeScreen.heroFocused) return;
            homeScreen._currentRowIndex = Math.max(0, homeScreen._currentRowIndex - 3);
            homeScreen.scrollToRow(homeScreen._currentRowIndex);
            event.accepted = true;
        } else if (event.key === Qt.Key_PageDown) {
            if (homeScreen.heroFocused) {
                homeScreen.heroFocused = false;
                homeScreen._currentRowIndex = 0;
                homeScreen.scrollToRow(0);
            } else {
                homeScreen._currentRowIndex = Math.min(rowsRepeater.count - 1, homeScreen._currentRowIndex + 3);
                homeScreen.scrollToRow(homeScreen._currentRowIndex);
            }
            event.accepted = true;
        }
        // Triangle/Y — GPU profile picker for games
        else if (event.key === Qt.Key_Menu || event.key === Qt.Key_Context1) {
            var currentItem = getCurrentFocusedItem();
            if (currentItem && currentItem.type === "game") {
                gpuPicker.item = currentItem;
                gpuPicker.showing = true;
                event.accepted = true;
            }
        }
        // Info key
        else if (event.key === Qt.Key_I || event.key === Qt.Key_Info) {
            var focusedItem = getCurrentFocusedItem();
            if (focusedItem) {
                homeScreen.overlayItem = focusedItem;
                focusOverlay.showing = true;
                event.accepted = true;
            }
        }
        // Escape / Back
        else if (event.key === Qt.Key_Escape || event.key === Qt.Key_Back) {
            if (focusOverlay.showing) {
                focusOverlay.showing = false;
                event.accepted = true;
            } else if (gpuPicker.showing) {
                gpuPicker.showing = false;
                event.accepted = true;
            }
        }
    }

    function scrollToRow(idx) {
        var row = rowsRepeater.itemAt(idx);
        if (row) {
            row.forceActiveFocus();
            mainScroll.contentY = Math.max(0, row.y - 20);
        }
    }

    function getCurrentFocusedItem() {
        if (homeScreen.heroFocused) return heroItem;
        var rowIdx = homeScreen._currentRowIndex;
        if (rowIdx < 0 || rowIdx >= rowsData.length) return null;
        var contentRow = rowsRepeater.itemAt(rowIdx);
        if (contentRow && contentRow.currentItem) {
            return contentRow.currentItem;
        }
        var row = rowsData[rowIdx];
        if (!row.items || row.items.length === 0) return null;
        return row.items[0];
    }
}
