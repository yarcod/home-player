import QtQuick 2.15

FocusScope {
    id: root
    property var item: null
    property color accentColor: Qt.rgba(0.31, 0.66, 0.87, 1)
    property bool showing: false
    property var profiles: ["Q-8C", "Q-12C", "Q-24C"]

    visible: opacity > 0
    opacity: showing ? 1.0 : 0.0
    focus: showing

    signal profileSelected(string profile, var item)
    signal closeRequested()

    Behavior on opacity {
        NumberAnimation { duration: 200; easing.type: Easing.OutCubic }
    }

    // Semi-transparent backdrop
    Rectangle {
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.5)

        MouseArea {
            anchors.fill: parent
            onClicked: root.closeRequested()
        }
    }

    // Picker popup
    Rectangle {
        id: popup
        anchors.centerIn: parent
        width: 280
        height: popupColumn.height + 40
        radius: 12
        color: Qt.rgba(0.1, 0.1, 0.1, 0.95)
        border.width: 1
        border.color: Qt.rgba(1, 1, 1, 0.1)

        Column {
            id: popupColumn
            anchors.top: parent.top
            anchors.left: parent.left
            anchors.right: parent.right
            anchors.margins: 20
            spacing: 8

            Text {
                text: "GPU Profile"
                color: "white"
                font.pixelSize: 18
                font.weight: Font.Bold
            }

            Text {
                width: parent.width
                text: (root.item && root.item.title) ? root.item.title : ""
                color: Qt.rgba(1, 1, 1, 0.6)
                font.pixelSize: 13
                elide: Text.ElideRight
            }

            Item { width: 1; height: 8 } // Spacer

            ListView {
                id: profileList
                width: parent.width
                height: contentHeight
                interactive: false
                focus: root.showing

                model: root.profiles

                delegate: Rectangle {
                    width: profileList.width
                    height: 40
                    radius: 6
                    color: {
                        if (profileList.currentIndex === index) {
                            return Qt.rgba(root.accentColor.r, root.accentColor.g, root.accentColor.b, 0.8);
                        }
                        var recommended = root.item && root.item.metadata && root.item.metadata.gpu_profile;
                        if (modelData === recommended) {
                            return Qt.rgba(root.accentColor.r, root.accentColor.g, root.accentColor.b, 0.2);
                        }
                        return Qt.rgba(1, 1, 1, 0.05);
                    }

                    Row {
                        anchors.fill: parent
                        anchors.leftMargin: 12
                        anchors.rightMargin: 12
                        spacing: 8

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: modelData
                            color: "white"
                            font.pixelSize: 14
                            font.weight: profileList.currentIndex === index ? Font.Bold : Font.Normal
                        }

                        Text {
                            anchors.verticalCenter: parent.verticalCenter
                            text: "(recommended)"
                            color: Qt.rgba(root.accentColor.r, root.accentColor.g, root.accentColor.b, 0.8)
                            font.pixelSize: 11
                            visible: {
                                var recommended = root.item && root.item.metadata && root.item.metadata.gpu_profile;
                                return modelData === recommended;
                            }
                        }
                    }
                }

                Keys.onUpPressed: {
                    if (currentIndex > 0) currentIndex--;
                    event.accepted = true;
                }
                Keys.onDownPressed: {
                    if (currentIndex < count - 1) currentIndex++;
                    event.accepted = true;
                }
                Keys.onReturnPressed: {
                    root.profileSelected(root.profiles[currentIndex], root.item);
                    event.accepted = true;
                }
                Keys.onEnterPressed: {
                    root.profileSelected(root.profiles[currentIndex], root.item);
                    event.accepted = true;
                }
            }
        }
    }

    // Close on Escape / Back
    Keys.onEscapePressed: {
        root.closeRequested();
        event.accepted = true;
    }
    Keys.onPressed: function(event) {
        if (event.key === Qt.Key_Back || event.key === Qt.Key_Backspace) {
            root.closeRequested();
            event.accepted = true;
        }
    }
}
