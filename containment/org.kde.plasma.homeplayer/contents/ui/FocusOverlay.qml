import QtQuick 2.15
import "../components" as Components

FocusScope {
    id: root
    property var item: null
    property var sourceItem: null  // The homescreen content to blur
    property bool showing: false

    visible: opacity > 0
    opacity: showing ? 1.0 : 0.0
    focus: showing

    signal closeRequested()
    signal actionTriggered(var item)

    Behavior on opacity {
        NumberAnimation { duration: 300; easing.type: Easing.OutCubic }
    }

    // Frosted glass background — uses layer.effect for Qt5/Qt6 compatibility
    // (avoids QtGraphicalEffects which was moved to Qt5Compat in Qt6)
    ShaderEffectSource {
        id: effectSource
        anchors.fill: parent
        sourceItem: root.sourceItem
        visible: false
    }

    // Blur approximation via recursive ShaderEffectSource sampling
    // Works on both Qt5 and Qt6 without QtGraphicalEffects
    ShaderEffect {
        id: blurEffect
        anchors.fill: parent
        visible: root.showing
        property variant source: effectSource
        property real blurAmount: 0.003

        fragmentShader: "
            varying highp vec2 qt_TexCoord0;
            uniform sampler2D source;
            uniform lowp float qt_Opacity;
            uniform highp float blurAmount;
            void main() {
                highp vec2 uv = qt_TexCoord0;
                lowp vec4 color = vec4(0.0);
                // Simple 9-tap box blur
                for (int x = -1; x <= 1; x++) {
                    for (int y = -1; y <= 1; y++) {
                        color += texture2D(source, uv + vec2(float(x), float(y)) * blurAmount);
                    }
                }
                gl_FragColor = (color / 9.0) * qt_Opacity;
            }
        "
    }

    // Dark tint over blur
    Rectangle {
        anchors.fill: parent
        color: Qt.rgba(0, 0, 0, 0.7)
    }

    // Backdrop image on right half
    Image {
        id: overlayBackdrop
        anchors.right: parent.right
        anchors.top: parent.top
        anchors.bottom: parent.bottom
        width: parent.width * 0.55
        source: (root.item && root.item.image_url) ? root.item.image_url : ""
        sourceSize.width: 1056  // 1920 * 0.55
        sourceSize.height: 1080
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        opacity: 0.6
    }

    // Gradient over backdrop for text readability
    Rectangle {
        anchors.fill: overlayBackdrop
        gradient: Gradient {
            orientation: Gradient.Horizontal
            GradientStop { position: 0.0; color: Qt.rgba(0, 0, 0, 0.95) }
            GradientStop { position: 0.4; color: Qt.rgba(0, 0, 0, 0.3) }
            GradientStop { position: 1.0; color: "transparent" }
        }
    }

    // Left detail panel
    Column {
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: 80
        width: parent.width * 0.4
        spacing: 16

        // Logo / title
        Components.MediaLogo {
            width: parent.width
            height: 56
            logoUrl: (root.item && root.item.logo_url) ? root.item.logo_url : ""
            fallbackText: (root.item && root.item.title) ? root.item.title : ""
            textSize: 40
        }

        // Subtitle
        Text {
            width: parent.width
            text: (root.item && root.item.subtitle) ? root.item.subtitle : ""
            color: Qt.rgba(1, 1, 1, 0.8)
            font.pixelSize: 18
            elide: Text.ElideRight
            visible: text !== ""
        }

        // Metadata grid
        Column {
            width: parent.width
            spacing: 6

            Repeater {
                model: {
                    var entries = [];
                    var meta = (root.item && root.item.metadata) ? root.item.metadata : {};
                    if (meta.year) entries.push({ label: "Year", value: String(meta.year) });
                    if (meta.runtime_minutes) entries.push({ label: "Runtime", value: meta.runtime_minutes + " min" });
                    if (meta.air_date) entries.push({ label: "Air Date", value: meta.air_date });
                    if (meta.status) entries.push({ label: "Status", value: meta.status.charAt(0).toUpperCase() + meta.status.slice(1) });
                    if (meta.state) entries.push({ label: "State", value: meta.state === "installed" ? "Installed" : "Not Installed" });
                    if (meta.gpu_profile) entries.push({ label: "GPU Profile", value: meta.gpu_profile });
                    if (meta.source) entries.push({ label: "Source", value: meta.source.charAt(0).toUpperCase() + meta.source.slice(1) });
                    return entries;
                }

                Row {
                    spacing: 8
                    Text {
                        text: modelData.label + ":"
                        color: Qt.rgba(1, 1, 1, 0.5)
                        font.pixelSize: 14
                        width: 100
                    }
                    Text {
                        text: modelData.value
                        color: Qt.rgba(1, 1, 1, 0.9)
                        font.pixelSize: 14
                        font.weight: Font.DemiBold
                    }
                }
            }
        }

        // Progress bar
        Components.ProgressBar {
            width: parent.width * 0.6
            height: 6
            value: (root.item && root.item.progress) ? root.item.progress : 0
            visible: value > 0
        }

        // Action buttons
        Row {
            spacing: 12

            Rectangle {
                id: overlayPlayButton
                width: overlayPlayLabel.implicitWidth + 32
                height: 44
                radius: 6
                color: activeFocus ? Qt.rgba(0.31, 0.66, 0.87, 1) : Qt.rgba(1, 1, 1, 0.2)
                focus: root.showing
                activeFocusOnTab: true

                Text {
                    id: overlayPlayLabel
                    anchors.centerIn: parent
                    text: {
                        var hasProgress = root.item && root.item.progress && root.item.progress > 0;
                        return hasProgress ? "\u25B6 Resume" : "\u25B6 Play";
                    }
                    color: "white"
                    font.pixelSize: 15
                    font.weight: Font.DemiBold
                }

                Keys.onReturnPressed: { if (root.item) root.actionTriggered(root.item); event.accepted = true; }
                Keys.onEnterPressed: { if (root.item) root.actionTriggered(root.item); event.accepted = true; }
                Keys.onRightPressed: { overlayCloseButton.forceActiveFocus(); event.accepted = true; }
            }

            Rectangle {
                id: overlayCloseButton
                width: overlayCloseLabel.implicitWidth + 32
                height: 44
                radius: 6
                color: activeFocus ? Qt.rgba(0.31, 0.66, 0.87, 1) : Qt.rgba(1, 1, 1, 0.2)
                activeFocusOnTab: true

                Text {
                    id: overlayCloseLabel
                    anchors.centerIn: parent
                    text: "Close"
                    color: "white"
                    font.pixelSize: 15
                    font.weight: Font.DemiBold
                }

                Keys.onReturnPressed: { root.closeRequested(); event.accepted = true; }
                Keys.onEnterPressed: { root.closeRequested(); event.accepted = true; }
                Keys.onLeftPressed: { overlayPlayButton.forceActiveFocus(); event.accepted = true; }
            }
        }
    }

    // Back key / Escape closes overlay
    Keys.onEscapePressed: { root.closeRequested(); event.accepted = true; }
    Keys.onPressed: function(event) {
        if (event.key === Qt.Key_Back || event.key === Qt.Key_Backspace) {
            root.closeRequested();
            event.accepted = true;
        }
    }
}
