import QtQuick 2.15
import QtQuick.Layouts 1.15
import org.kde.plasma.plasmoid 2.0

ContainmentItem {
    id: root
    width: 1920
    height: 1080

    property string backendUrl: Plasmoid.configuration.backendUrl || "http://localhost:9600"
    property color accentColor: {
        var c = Plasmoid.configuration.accentColor;
        return c ? c : Qt.rgba(0.31, 0.66, 0.87, 1);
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
