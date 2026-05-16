import QtQuick 2.15
import org.kde.kirigami 2.20 as Kirigami
import "../../components" as Components

Item {
    id: root
    property var itemData: ({})
    property bool isCurrent: false
    property color accentColor: Qt.rgba(0.31, 0.66, 0.87, 1)

    // Resolve image URL — filter out unsupported protocols like icon://
    function resolveImage() {
        var url = itemData.poster_url || itemData.image_url || "";
        if (url && (url.charAt(0) === "/" || url.indexOf("http") === 0))
            return url;
        return "";
    }

    // 2:3 aspect ratio
    implicitWidth: 160
    implicitHeight: 240

    scale: isCurrent ? 1.1 : 1.0
    opacity: isCurrent ? 1.0 : 0.6
    z: isCurrent ? 10 : 0

    Behavior on scale {
        SpringAnimation { spring: 3; damping: 0.7 }
    }
    Behavior on opacity {
        NumberAnimation { duration: 200 }
    }

    // Card container
    Rectangle {
        id: card
        anchors.fill: parent
        radius: 8
        color: "#1a1a1a"
        clip: true

        // Poster image
        Image {
            id: posterImage
            anchors.fill: parent
            source: root.resolveImage()
            sourceSize.width: 176   // 160 * 1.1
            sourceSize.height: 264  // 240 * 1.1
            fillMode: Image.PreserveAspectCrop
            asynchronous: true
            visible: status === Image.Ready
        }

        // Placeholder when no image
        Rectangle {
            anchors.fill: parent
            color: "#2a2a2a"
            visible: posterImage.status !== Image.Ready

            // KDE icon for desktop apps (icon:// URLs)
            Kirigami.Icon {
                anchors.centerIn: parent
                width: Math.min(parent.width, parent.height) * 0.5
                height: width
                source: {
                    var url = root.itemData.poster_url || "";
                    if (url.indexOf("icon://") === 0) return url.substring(7);
                    return "";
                }
                visible: source !== ""
            }

            Text {
                anchors.bottom: parent.bottom
                anchors.bottomMargin: 10
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                text: root.itemData.title || ""
                color: "#999"
                font.pixelSize: 12
                wrapMode: Text.WordWrap
                horizontalAlignment: Text.AlignHCenter
                maximumLineCount: 2
                elide: Text.ElideRight
            }
        }

        // Bottom gradient overlay
        Rectangle {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            height: parent.height * 0.4
            gradient: Gradient {
                GradientStop { position: 0.0; color: "transparent" }
                GradientStop { position: 1.0; color: Qt.rgba(0, 0, 0, 0.85) }
            }
        }

        // Title text at bottom
        Text {
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: subtitleText.visible ? subtitleText.top : parent.bottom
            anchors.bottomMargin: subtitleText.visible ? 2 : 10
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            text: root.itemData.title || ""
            color: "white"
            font.pixelSize: 14
            font.weight: Font.DemiBold
            elide: Text.ElideRight
            maximumLineCount: 2
            wrapMode: Text.WordWrap
        }

        // Subtitle (shown on focus)
        Text {
            id: subtitleText
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.bottom: parent.bottom
            anchors.bottomMargin: 10
            anchors.leftMargin: 10
            anchors.rightMargin: 10
            text: root.itemData.subtitle || ""
            color: Qt.rgba(1, 1, 1, 0.7)
            font.pixelSize: 11
            elide: Text.ElideRight
            visible: root.isCurrent && text !== ""
            opacity: root.isCurrent ? 1.0 : 0.0

            Behavior on opacity {
                NumberAnimation { duration: 200 }
            }
        }
    }

    // Focus glow
    Components.FocusGlow {
        anchors.fill: card
        active: root.isCurrent
        glowColor: root.accentColor
    }
}
