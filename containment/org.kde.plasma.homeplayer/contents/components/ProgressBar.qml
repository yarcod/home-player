import QtQuick 2.15

Item {
    id: root
    property real value: 0  // 0.0 to 1.0
    property color barColor: Qt.rgba(0.31, 0.66, 0.87, 1)
    property color trackColor: Qt.rgba(1, 1, 1, 0.2)

    implicitHeight: 4
    implicitWidth: 200

    Rectangle {
        anchors.fill: parent
        radius: height / 2
        color: root.trackColor
    }

    Rectangle {
        width: parent.width * Math.max(0, Math.min(1, root.value))
        height: parent.height
        radius: height / 2
        color: root.barColor

        Behavior on width {
            NumberAnimation { duration: 300; easing.type: Easing.OutCubic }
        }
    }
}
