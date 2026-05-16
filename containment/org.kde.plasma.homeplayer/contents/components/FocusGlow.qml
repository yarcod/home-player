import QtQuick 2.15

Rectangle {
    id: root
    property bool active: false
    property color glowColor: Qt.rgba(0.31, 0.66, 0.87, 1)

    color: "transparent"
    border.width: active ? 3 : 0
    border.color: active ? glowColor : "transparent"
    radius: 8
    opacity: active ? 1.0 : 0.0

    Behavior on opacity {
        SpringAnimation { spring: 3; damping: 0.5 }
    }

    Behavior on border.width {
        NumberAnimation { duration: 150 }
    }

    // Outer glow effect via layered rectangle
    Rectangle {
        anchors.fill: parent
        anchors.margins: -4
        color: "transparent"
        border.width: active ? 2 : 0
        border.color: active ? Qt.rgba(root.glowColor.r, root.glowColor.g, root.glowColor.b, 0.4) : "transparent"
        radius: parent.radius + 4
        opacity: active ? 1.0 : 0.0

        Behavior on opacity {
            SpringAnimation { spring: 3; damping: 0.5 }
        }
    }
}
