import QtQuick 2.15
import "../../components" as Components

Item {
    id: root
    property var itemData: ({})
    property bool isCurrent: false
    property color accentColor: Qt.rgba(0.31, 0.66, 0.87, 1)

    // 16:9 with extra width for inset poster
    implicitWidth: 360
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
            source: root.itemData.image_url || ""
            sourceSize.width: 396   // 360 * 1.1
            sourceSize.height: 198  // 180 * 1.1
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            visible: status === Image.Ready
        }

        Rectangle {
            anchors.fill: parent
            color: "#2a2a2a"
            visible: backdropImage.status !== Image.Ready
        }

        // Dark overlay for text readability
        Rectangle {
            anchors.fill: parent
            color: Qt.rgba(0, 0, 0, 0.45)
        }

        // Poster inset on the left
        Rectangle {
            id: posterInset
            anchors.left: parent.left
            anchors.top: parent.top
            anchors.bottom: parent.bottom
            anchors.margins: 10
            width: (parent.height - 20) * 0.67  // 2:3 aspect
            radius: 6
            color: "#333"
            clip: true

            Image {
                anchors.fill: parent
                source: root.itemData.poster_url || ""
                sourceSize.width: 107   // poster inset width
                sourceSize.height: 160  // poster inset height
                fillMode: Image.PreserveAspectCrop
                asynchronous: true
            }
        }

        // Text content to the right of poster
        Column {
            anchors.left: posterInset.right
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            anchors.leftMargin: 12
            anchors.rightMargin: 12
            spacing: 4

            // Logo or title
            Components.MediaLogo {
                id: mediaLogo
                width: parent.width
                height: 32
                logoUrl: root.itemData.logo_url || ""
                fallbackText: root.itemData.title || ""
                textSize: 18
            }

            // Subtitle
            Text {
                width: parent.width
                text: root.itemData.subtitle || ""
                color: Qt.rgba(1, 1, 1, 0.7)
                font.pixelSize: 12
                elide: Text.ElideRight
                visible: text !== ""
            }

            // Metadata line (runtime, year, etc.)
            Text {
                width: parent.width
                text: {
                    var parts = [];
                    var meta = root.itemData.metadata || {};
                    if (meta.runtime_minutes) parts.push(meta.runtime_minutes + " min");
                    if (meta.year) parts.push(String(meta.year));
                    if (meta.air_date) parts.push(meta.air_date);
                    return parts.join(" · ");
                }
                color: Qt.rgba(1, 1, 1, 0.5)
                font.pixelSize: 11
                visible: root.isCurrent && text !== ""
                opacity: root.isCurrent ? 1.0 : 0.0

                Behavior on opacity {
                    NumberAnimation { duration: 200 }
                }
            }

            // Progress bar
            Components.ProgressBar {
                width: parent.width
                height: 4
                value: root.itemData.progress || 0
                barColor: root.accentColor
                visible: (root.itemData.progress || 0) > 0
            }
        }

        // Game state badge
        Rectangle {
            anchors.top: parent.top
            anchors.right: parent.right
            anchors.margins: 8
            visible: {
                var meta = root.itemData.metadata || {};
                return meta.state !== undefined;
            }
            width: stateBadgeText.implicitWidth + 12
            height: stateBadgeText.implicitHeight + 6
            radius: 4
            color: {
                var meta = root.itemData.metadata || {};
                if (meta.state === "installed") return Qt.rgba(0.2, 0.7, 0.3, 0.9);
                return Qt.rgba(0.5, 0.5, 0.5, 0.9);
            }

            Text {
                id: stateBadgeText
                anchors.centerIn: parent
                text: {
                    var meta = root.itemData.metadata || {};
                    if (meta.state === "installed") return "Installed";
                    if (meta.state === "not_installed") return "Not Installed";
                    return meta.state || "";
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
