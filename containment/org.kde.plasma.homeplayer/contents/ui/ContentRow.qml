import QtQuick 2.15
import "cards" as Cards

FocusScope {
    id: root
    property var rowData: ({})
    property color accentColor: Qt.rgba(0.31, 0.66, 0.87, 1)
    property bool isCurrentRow: false

    // Expose current card index and item for HomeScreen navigation
    readonly property int currentItemIndex: cardList.currentIndex
    readonly property var currentItem: {
        var items = rowData.items || [];
        return (currentItemIndex >= 0 && currentItemIndex < items.length)
            ? items[currentItemIndex] : null;
    }

    signal itemActivated(var item)
    signal itemHeld(var item)

    implicitHeight: rowTitle.height + cardList.height + 16

    // Row title
    Text {
        id: rowTitle
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.leftMargin: 40
        text: root.rowData.title || ""
        color: root.isCurrentRow ? root.accentColor : Qt.rgba(1, 1, 1, 0.6)
        font.pixelSize: 20
        font.weight: Font.DemiBold

        Behavior on color {
            ColorAnimation { duration: 200 }
        }
    }

    // Horizontal card list
    ListView {
        id: cardList
        anchors.top: rowTitle.bottom
        anchors.topMargin: 8
        anchors.left: parent.left
        anchors.right: parent.right
        height: {
            var style = root.rowData.card_style || "poster";
            if (style === "poster") return 240 + 20;
            if (style === "landscape-inset") return 180 + 20;
            return 180 + 20;
        }
        leftMargin: 40
        rightMargin: 40
        spacing: 16
        cacheBuffer: 640

        orientation: ListView.Horizontal
        clip: false
        focus: root.isCurrentRow

        model: root.rowData.items || []

        delegate: Loader {
            id: cardLoader
            property var cardItem: modelData
            property bool isCurrentCard: cardList.currentIndex === index

            sourceComponent: {
                var style = root.rowData.card_style || "poster";
                if (style === "poster") return posterComponent;
                if (style === "landscape-inset") return landscapeInsetComponent;
                return landscapeComponent;
            }

            onLoaded: {
                item.itemData = Qt.binding(function() { return cardItem; });
                item.isCurrent = Qt.binding(function() { return isCurrentCard && root.isCurrentRow; });
                item.accentColor = Qt.binding(function() { return root.accentColor; });
            }
        }

        // Keyboard navigation
        Keys.onLeftPressed: {
            if (currentIndex > 0) { currentIndex--; event.accepted = true; }
        }
        Keys.onRightPressed: {
            if (currentIndex < count - 1) { currentIndex++; event.accepted = true; }
        }

        // Hold detection for long-press -> info overlay
        Timer {
            id: holdTimer
            interval: 600
            onTriggered: {
                var items = root.rowData.items || [];
                if (cardList.currentIndex >= 0 && cardList.currentIndex < items.length)
                    root.itemHeld(items[cardList.currentIndex]);
            }
        }

        Keys.onPressed: function(event) {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                holdTimer.start();
                event.accepted = true;
            }
        }
        Keys.onReleased: function(event) {
            if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
                if (holdTimer.running) {
                    holdTimer.stop();
                    // Short press — activate
                    var items = root.rowData.items || [];
                    if (cardList.currentIndex >= 0 && cardList.currentIndex < items.length)
                        root.itemActivated(items[cardList.currentIndex]);
                }
                event.accepted = true;
            }
        }

        // Smooth scrolling
        highlightMoveDuration: 300
        preferredHighlightBegin: 40
        preferredHighlightEnd: width - 40
        highlightRangeMode: ListView.ApplyRange
    }

    // Card type components
    Component {
        id: posterComponent
        Cards.PosterCard {}
    }

    Component {
        id: landscapeComponent
        Cards.LandscapeCard {}
    }

    Component {
        id: landscapeInsetComponent
        Cards.LandscapeInsetCard {}
    }
}
