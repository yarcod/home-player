import QtQuick 2.15
import "../components" as Components

FocusScope {
    id: root
    property var heroItem: null
    property color accentColor: Qt.rgba(0.31, 0.66, 0.87, 1)
    property bool isFocused: false

    signal playPressed(var item)
    signal infoPressed(var item)

    implicitHeight: parent ? parent.height * 0.4 : 432

    // Backdrop image
    Image {
        id: backdrop
        anchors.fill: parent
        source: (root.heroItem && root.heroItem.image_url) ? root.heroItem.image_url : ""
        sourceSize.width: 1920
        sourceSize.height: 432
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
    }

    // Left gradient (art bleeds through)
    Rectangle {
        anchors.fill: parent
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0.0; color: Qt.rgba(0, 0, 0, 0.85) }
            GradientStop { position: 0.3; color: Qt.rgba(0, 0, 0, 0.55) }
            GradientStop { position: 0.6; color: Qt.rgba(0, 0, 0, 0.15) }
            GradientStop { position: 1.0; color: "transparent" }
        }
    }

    // Bottom gradient
    Rectangle {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.bottom: parent.bottom
        height: parent.height * 0.4
        gradient: Gradient {
            GradientStop { position: 0.0; color: "transparent" }
            GradientStop { position: 1.0; color: "#000000" }
        }
    }

    // Content overlay (left side)
    Column {
        anchors.left: parent.left
        anchors.bottom: parent.bottom
        anchors.leftMargin: 60
        anchors.bottomMargin: 40
        spacing: 8
        width: parent.width * 0.4

        // Logo / Title
        Components.MediaLogo {
            width: parent.width
            height: 48
            logoUrl: (root.heroItem && root.heroItem.logo_url) ? root.heroItem.logo_url : ""
            fallbackText: (root.heroItem && root.heroItem.title) ? root.heroItem.title : ""
            textSize: 36
        }

        // Subtitle
        Text {
            width: parent.width
            text: (root.heroItem && root.heroItem.subtitle) ? root.heroItem.subtitle : ""
            color: Qt.rgba(1, 1, 1, 0.8)
            font.pixelSize: 16
            elide: Text.ElideRight
            visible: text !== ""
        }

        // Progress bar (if resuming)
        Components.ProgressBar {
            width: parent.width * 0.5
            height: 4
            value: (root.heroItem && root.heroItem.progress) ? root.heroItem.progress : 0
            barColor: root.accentColor
            visible: value > 0
        }

        // Action buttons
        Row {
            spacing: 12

            opacity: root.isFocused ? 1.0 : 0.5
            Behavior on opacity {
                NumberAnimation { duration: 200 }
            }

            // Play/Resume button
            Rectangle {
                id: playButton
                width: playLabel.implicitWidth + 32
                height: 40
                radius: 6
                color: activeFocus ? root.accentColor : Qt.rgba(1, 1, 1, 0.2)
                focus: root.isFocused
                activeFocusOnTab: true

                Text {
                    id: playLabel
                    anchors.centerIn: parent
                    text: {
                        var hasProgress = root.heroItem && root.heroItem.progress && root.heroItem.progress > 0;
                        return hasProgress ? "\u25B6 Resume" : "\u25B6 Play";
                    }
                    color: "white"
                    font.pixelSize: 14
                    font.weight: Font.DemiBold
                }

                Keys.onReturnPressed: { if (root.heroItem) root.playPressed(root.heroItem); event.accepted = true; }
                Keys.onEnterPressed: { if (root.heroItem) root.playPressed(root.heroItem); event.accepted = true; }
                Keys.onRightPressed: { infoButton.forceActiveFocus(); event.accepted = true; }
                Keys.onDownPressed: { event.accepted = false; }
            }

            // Info button
            Rectangle {
                id: infoButton
                width: infoLabel.implicitWidth + 32
                height: 40
                radius: 6
                color: activeFocus ? root.accentColor : Qt.rgba(1, 1, 1, 0.2)
                activeFocusOnTab: true

                Text {
                    id: infoLabel
                    anchors.centerIn: parent
                    text: "\u24D8 Details"
                    color: "white"
                    font.pixelSize: 14
                    font.weight: Font.DemiBold
                }

                Keys.onReturnPressed: { if (root.heroItem) root.infoPressed(root.heroItem); event.accepted = true; }
                Keys.onEnterPressed: { if (root.heroItem) root.infoPressed(root.heroItem); event.accepted = true; }
                Keys.onLeftPressed: { playButton.forceActiveFocus(); event.accepted = true; }
                Keys.onDownPressed: { event.accepted = false; }
            }
        }
    }

    Behavior on opacity {
        NumberAnimation { duration: 600 }
    }
}
