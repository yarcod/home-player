import QtQuick 2.15
import QtQuick.Layouts 1.15

Item {
    id: root
    width: 1920
    height: 1080

    // Attempt to read plasmoid config; fall back to defaults if not running in Plasma shell
    property string backendUrl: {
        try { return plasmoid.configuration.backendUrl || "http://localhost:9600"; }
        catch (e) { return "http://localhost:9600"; }
    }
    property color accentColor: {
        try {
            var c = plasmoid.configuration.accentColor;
            return c ? c : Qt.rgba(0.31, 0.66, 0.87, 1);
        } catch (e) { return Qt.rgba(0.31, 0.66, 0.87, 1); }
    }

    Rectangle {
        anchors.fill: parent
        color: "#000000"
    }

    HomeScreen {
        anchors.fill: parent
        backendUrl: root.backendUrl
        accentColor: root.accentColor
        focus: true
    }
}
