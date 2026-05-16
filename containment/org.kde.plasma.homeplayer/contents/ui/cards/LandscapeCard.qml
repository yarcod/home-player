import QtQuick 2.15
import "../../components" as Components

Item {
    id: root
    property var itemData: ({})
    property bool isCurrent: false
    property color accentColor: Qt.rgba(0.31, 0.66, 0.87, 1)

    // 16:9 aspect ratio
    implicitWidth: 320
    implicitHeight: 180

    scale: isCurrent ? 1.1 : 1.0
    opacity: isCurrent ? 1.0 : 0.6
    z: isCurrent ? 10 : 0

    Behavior on scale {
        SpringAnimation { spring: 3; damping: 0.7 }
    }
    Behavior on opacity {
        NumberAnimation { duration: 200 }
    }

    Rectangle {
        id: card
        anchors.fill: parent
        radius: 8
        color: "#1a1a1a"
        clip: true

        // Backdrop image
        Image {
            id: backdropImage
            anchors.fill: parent
            source: root.itemData.image_url || root.itemData.poster_url || ""
            sourceSize.width: 352   // 320 * 1.1
            sourceSize.height: 198  // 180 * 1.1
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            visible: status === Image.Ready
        }

        Rectangle {
            anchors.fill: parent
            color: "#2a2a2a"
            visible: backdropImage.status !== Image.Ready

            Text {
                anchors.centerIn: parent
                text: root.itemData.title || ""
                color: "#666"
                font.pixelSize: 16
                width: parent.width - 20
                wrapMode: Text.WordWrap
                horizontalAlignment: Text.AlignHCenter
            }
        }

        // Bottom gradient
        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: parent.height * 0.5
            gradient: Gradient {
                GradientStop { position: 0.0; color: "transparent" }
                GradientStop { position: 1.0; color: Qt.rgba(0, 0, 0, 0.85) }
            }
        }

        // Title
        Text {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: subtitleText.visible ? subtitleText.top : parent.bottom
            anchors.bottomMargin: subtitleText.visible ? 2 : 12
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            text: root.itemData.title || ""
            color: "white"
            font.pixelSize: 16
            font.weight: Font.DemiBold
            elide: Text.ElideRight
        }

        // Subtitle
        Text {
            id: subtitleText
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 12
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            text: root.itemData.subtitle || ""
            color: Qt.rgba(1, 1, 1, 0.7)
            font.pixelSize: 12
            elide: Text.ElideRight
            visible: text !== ""
        }

        // Status badge (for upcoming items)
        Rectangle {
            anchors.top: parent.top
            anchors.right: parent.right
            anchors.margins: 8
            visible: root.itemData.metadata !== undefined &&
                     root.itemData.metadata.status !== undefined
            width: badgeText.implicitWidth + 12
            height: badgeText.implicitHeight + 6
            radius: 4
            color: {
                var status = root.itemData.metadata ? root.itemData.metadata.status : "";
                if (status === "downloaded") return Qt.rgba(0.2, 0.7, 0.3, 0.9);
                return Qt.rgba(0.8, 0.6, 0.1, 0.9);
            }

            Text {
                id: badgeText
                anchors.centerIn: parent
                text: {
                    var status = (root.itemData.metadata && root.itemData.metadata.status) ? root.itemData.metadata.status : "";
                    if (status === "downloaded") return "Downloaded";
                    if (status === "pending") return "Pending";
                    return status || "";
                }
                color: "white"
                font.pixelSize: 10
                font.weight: Font.Bold
            }
        }
    }

    Components.FocusGlow {
        anchors.fill: card
        active: root.isCurrent
        glowColor: root.accentColor
    }
}
