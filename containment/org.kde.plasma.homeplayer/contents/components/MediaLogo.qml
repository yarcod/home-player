import QtQuick 2.15

Item {
    id: root
    property string logoUrl: ""
    property string fallbackText: ""
    property int textSize: 28

    implicitWidth: logoImage.status === Image.Ready ? logoImage.implicitWidth : fallbackLabel.implicitWidth
    implicitHeight: logoImage.status === Image.Ready ? logoImage.implicitHeight : fallbackLabel.implicitHeight

    Image {
        id: logoImage
        anchors.fill: parent
        source: root.logoUrl || ""
        sourceSize.width: root.width
        sourceSize.height: root.height
        fillMode: Image.PreserveAspectFit
        visible: status === Image.Ready
        asynchronous: true
    }

    Text {
        id: fallbackLabel
        anchors.fill: parent
        text: root.fallbackText
        color: "white"
        font.pixelSize: root.textSize
        font.weight: Font.Bold
        elide: Text.ElideRight
        verticalAlignment: Text.AlignVCenter
        visible: logoImage.status !== Image.Ready
    }
}
