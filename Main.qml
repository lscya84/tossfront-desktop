import QtQuick
import QtQuick.Window
import "../toss-deck-pilot/ui/shell"
Window {
    id: root
    title: "Toss Debian Launcher"
    width: 800; height: 1280; visible: true; visibility: Window.FullScreen
    color: "#111216"
    Rectangle {
        anchors.fill: parent
        anchors.margins: 4
        radius: 36
        color: "#f2f4f6"
        antialiasing: true
    }
    property date clock: new Date()
    Timer { interval: 1000; repeat: true; running: true; onTriggered: root.clock = new Date() }
    property string page: ""
    property int previewSize: 26
    FontLoader { id: face; source: "../toss-deck-pilot/pretendard_regular.ttf" }
    DaemonLink { id: connector }
    Shortcut { sequence: "Escape"; onActivated: root.page ? root.page = "" : Qt.quit() }
    component Label: Text {
        font.family: face.name
        color: "#191f28"
    }
    component RowButton: Rectangle {
        property string label
        property string detail: ""
        signal activated()
        width: parent.width; height: 92; radius: 20
        color: finger.pressed ? "#e9edf2" : "white"
        Label { x: 26; anchors.verticalCenter: parent.verticalCenter; text: parent.label; font.pixelSize: 27 }
        Label { anchors.right: parent.right; anchors.rightMargin: 26; anchors.verticalCenter: parent.verticalCenter; text: parent.detail + "  ›"; color: "#596579"; font.pixelSize: 22 }
        TapHandler { id: finger; onTapped: parent.activated() }
    }
    Flickable {
        anchors.fill: parent; anchors.margins: 48
        contentHeight: content.height; clip: true
        Column {
            id: content
            width: parent.width; spacing: 14
            Row {
                width: parent.width; height: 48; spacing: 16
                Label { text: Qt.formatTime(root.clock, "hh:mm"); font.pixelSize: 26; font.bold: true }
                Label { text: "PC " + (connector.host ? "연결" : "대기"); font.pixelSize: 20 }
                Label { text: "Wi-Fi " + (connector.connected ? (connector.sys.links && connector.sys.links.wlan ? "연결" : "미연결") : "—"); font.pixelSize: 20 }
                Label { text: "BT " + (connector.connected ? (connector.sys.net && connector.sys.net.bt_present ? "감지" : "미감지") : "—"); font.pixelSize: 20 }
            }
            Label { text: root.page || "내 토스프론트"; font.bold: true; font.pixelSize: 52; bottomPadding: 24 }
            RowButton { visible: root.page !== ""; label: "뒤로"; onActivated: root.page = root.page === "설정" ? "" : "설정" }
            RowButton { visible: !root.page; label: "설정"; detail: "기기"; onActivated: root.page = "설정" }
            Repeater {
                model: root.page === "설정" ? [{n:"네트워크", d:"Wi-Fi · 이더넷"}, {n:"블루투스",d:"기기 연결"},{n:"디스플레이",d:"밝기 · 회전"},{n:"글꼴",d:"프리텐다드"},{n:"글자 크기",d:"미리보기"},{n:"사운드",d:"출력 · 입력"}] : []
                delegate: RowButton {
                    required property var modelData
                    label: modelData.n; detail: modelData.d
                    onActivated: root.page = label
                }
            }
            Label {
                visible: root.page !== "" && root.page !== "설정" && root.page !== "글자 크기"
                text: root.page === "글꼴" ? "현재 런처 글꼴: 프리텐다드" : "이 설정의 제어 기능은 아직 연결되지 않았어요."
                font.pixelSize: 25; wrapMode: Text.WordWrap; width: parent.width
            }
            Label { visible: root.page === "글자 크기"; text: "글자 크기 미리보기"; font.pixelSize: root.previewSize }
            RowButton { visible: root.page === "글자 크기"; label: "글자 작게"; onActivated: root.previewSize = Math.max(18, root.previewSize - 2) }
            RowButton { visible: root.page === "글자 크기"; label: "글자 크게"; onActivated: root.previewSize = Math.min(42, root.previewSize + 2) }
            RowButton { visible: !root.page; label: "기존 화면으로"; onActivated: Qt.quit() }
        }
    }
}
