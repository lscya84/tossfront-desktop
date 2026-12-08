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
    component StatusIcon: Canvas {
        id: glyph
        property string kind
        property bool lit: false
        property string description
        width: 28; height: 28
        Accessible.name: description
        onLitChanged: requestPaint()
        onPaint: {
            const c = getContext("2d")
            c.clearRect(0,0,width,height)
            c.strokeStyle = lit ? "#3182f6" : "#8b95a1"
            c.fillStyle = c.strokeStyle
            c.lineWidth = 2
            c.lineCap = "round"
            c.lineJoin = "round"
            c.beginPath()
            if (kind === "pc") {
                c.rect(3,5,22,15)
                c.moveTo(14,20); c.lineTo(14,24)
                c.moveTo(9,24); c.lineTo(19,24)
            } else if (kind === "wifi") {
                for (let r = 6; r <= 14; r += 4) {
                    c.moveTo(14-r*0.7071,21-r*0.7071)
                    c.arc(14,21,r,Math.PI*1.25,Math.PI*1.75)
                }
            } else {
                c.moveTo(14,3); c.lineTo(14,25); c.lineTo(20,19)
                c.lineTo(7,8)
                c.moveTo(7,20); c.lineTo(20,9); c.lineTo(14,3)
            }
            c.stroke()
            if (kind === "wifi") { c.beginPath(); c.arc(14,22,1.5,0,Math.PI*2); c.fill() }
        }
    }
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
            Item {
                width: parent.width; height: 48
                Label { anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter; text: Qt.formatTime(root.clock, "hh:mm"); font.pixelSize: 26; font.bold: true }
                Row {
                    anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter
                    spacing: 20
                    StatusIcon { kind: "pc"; lit: !!connector.host; description: lit ? "PC 연결됨" : "PC 연결 대기" }
                    StatusIcon { kind: "wifi"; lit: !!(connector.connected && connector.sys.links && connector.sys.links.wlan); description: lit ? "Wi-Fi 연결됨" : "Wi-Fi 미연결" }
                    StatusIcon { kind: "bt"; lit: !!(connector.connected && connector.sys.net && connector.sys.net.bt_present); description: lit ? "블루투스 어댑터 감지" : "블루투스 어댑터 미감지" }
                }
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
        }
    }
}
