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
    property var hub: ({connected: [], items: []})
    HoverHandler { cursorShape: root.hub.external_mouse ? Qt.ArrowCursor : Qt.BlankCursor }
    property string volumeNotice: ""
    Timer { id: volumeNoticeTimer; interval: 3000; onTriggered: root.volumeNotice = "" }
    property bool hubReady: false
    property double pairUntil: 0
    property bool pairing: Date.now() < pairUntil && clock.getTime() < pairUntil
    function hubCall(path, body) {
        if (path === "/volume") {
            root.volumeNotice = body.step === "up" ? "+ 볼륨" : body.step === "down" ? "− 볼륨" : "음소거 전환"
            volumeNoticeTimer.restart()
        }
        const req = new XMLHttpRequest()
        req.onreadystatechange = function() {
            if (req.readyState !== XMLHttpRequest.DONE) return
            if (path === "/state") {
                root.hubReady = req.status === 200
                root.hub = root.hubReady ? JSON.parse(req.responseText) : ({connected: [], items: []})
                if (root.hub.event === "pair_done" || root.hub.event === "pair_failed") root.pairUntil = 0
            } else if (path === "/volume" && req.status !== 200) {
                root.volumeNotice = "PC 연결을 확인해 주세요"
                volumeNoticeTimer.restart()
            } else if (path === "/open" && req.status === 200) {
                const reply = JSON.parse(req.responseText)
                if (reply.seconds) root.pairUntil = Date.now() + reply.seconds * 1000
            }
        }
        req.open(path === "/state" ? "GET" : "POST", "http://127.0.0.1:47821" + path)
        req.setRequestHeader("X-Toss-Launcher", "hub-ui")
        req.send(body ? JSON.stringify(body) : "")
    }
    Timer { interval: 1000; repeat: true; running: true; triggeredOnStart: true; onTriggered: root.hubCall("/state") }
    property string page: ""
    property int homePage: 0
    property bool powerSheet: false
    property int shutdownMinutes: 0
    property int saverDelayMs: 60000
    property bool saver: false
    property int clockSlot: 0
    readonly property bool pcConnected: hubReady && hub.connected.length > 0
    Timer {
        id: offlineDelay
        interval: root.saverDelayMs
        running: root.hubReady && !root.pcConnected && root.page === "" && !root.saver
        onTriggered: root.saver = true
    }
    onPcConnectedChanged: if (pcConnected) saver = false
    Timer { interval: 30000; repeat: true; running: root.saver; onTriggered: root.clockSlot = (root.clockSlot + 5) % 9 }

    function navigate(target) {
        if (page === "PC 연결" && target !== page && pairing) { hubCall("/close"); pairUntil = 0 }
        page = target
    }
    property int previewSize: 26
    FontLoader { id: face; source: "../toss-deck-pilot/pretendard_regular.ttf" }
    DaemonLink { id: connector }
    Shortcut { sequence: "Escape"; onActivated: root.page ? root.navigate("") : Qt.quit() }
    component StatusIcon: Canvas {
        id: glyph
        property string kind
        property bool lit: false
        property string description
        width: 52; height: 52
        signal activated()
        Accessible.role: Accessible.Button
        Accessible.onPressAction: activated()
        TapHandler { onTapped: glyph.activated() }
        Accessible.name: description
        onLitChanged: requestPaint()
        onPaint: {
            const c = getContext("2d")
            c.clearRect(0,0,width,height)
            c.save(); c.translate(12,12)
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
            } else if (kind === "settings") {
                c.arc(14,14,7,0,Math.PI*2)
                for (let i=0;i<8;i++) {
                    const a=i*Math.PI/4
                    c.moveTo(14+8*Math.cos(a),14+8*Math.sin(a))
                    c.lineTo(14+11*Math.cos(a),14+11*Math.sin(a))
                }
            } else {
                c.moveTo(14,3); c.lineTo(14,25); c.lineTo(20,19)
                c.lineTo(7,8)
                c.moveTo(7,20); c.lineTo(20,9); c.lineTo(14,3)
            }
            c.stroke()
            if (kind === "wifi") { c.beginPath(); c.arc(14,22,1.5,0,Math.PI*2); c.fill() }
            c.restore()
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
        anchors.bottomMargin: footer.visible ? 166 : 48
        contentHeight: content.height; clip: true
        Item {
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: parent.bottom; topMargin: 55 }
        visible: !root.page && !root.saver && !root.powerSheet
        DragHandler {
            id: pageSwipe
            target: null
            xAxis.enabled: true
            yAxis.enabled: false
            property bool switched: false
            onActiveChanged: if (active) switched = false
            onActiveTranslationChanged: {
                if (!active || switched || Math.abs(activeTranslation.x) < 70) return
                switched = true
                root.homePage = activeTranslation.x < 0 ? 1 : 0
            }
        }
    }
        Column {
            id: content
            width: parent.width; spacing: 14
            Item {
                width: parent.width; height: 48
                Label { anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter; text: Qt.formatTime(root.clock, "hh:mm"); font.pixelSize: 26; font.bold: true }
                Row {
                    anchors.right: parent.right; anchors.verticalCenter: parent.verticalCenter
                    spacing: 8
                    StatusIcon { kind: "pc"; lit: root.hub.connected.length > 0; description: lit ? "PC 연결됨" : "PC 연결 대기"; onActivated: root.navigate("PC 연결") }
                    StatusIcon { kind: "wifi"; lit: !!(connector.connected && connector.sys.links && connector.sys.links.wlan); description: lit ? "Wi-Fi 연결됨" : "Wi-Fi 미연결"; onActivated: root.navigate("네트워크") }
                    StatusIcon { kind: "bt"; lit: !!(connector.connected && connector.sys.net && connector.sys.net.bt_present); description: lit ? "블루투스 어댑터 감지" : "블루투스 어댑터 미감지"; onActivated: root.navigate("블루투스") }
                    StatusIcon { kind: "settings"; lit: root.page === "설정"; description: "설정"; onActivated: root.navigate("설정") }
                }
            }
            Rectangle {
                visible: root.page === ""
                width: parent.width; height: 112; radius: 26; color: "white"
                Label { x: 28; anchors.verticalCenter: parent.verticalCenter; text: root.homePage === 0 ? "스트림덱" : "스마트홈"; font.bold: true; font.pixelSize: 48 }
            }
            Label { visible: root.page !== ""; text: root.page; font.bold: true; font.pixelSize: 52; bottomPadding: 24 }

            RowButton { visible: root.page !== ""; label: "뒤로"; onActivated: root.navigate(root.page === "설정" ? "" : "설정") }
            Label {
                visible: root.page === "PC 연결"
                text: !root.hubReady ? "수신기에 연결할 수 없어요" : root.hub.connected.length ? "PC " + root.hub.connected.length + "대 연결됨" : "연결된 PC 없음"
                font.pixelSize: 26
            }
            RowButton {
                visible: root.page === "PC 연결" && root.hubReady
                label: root.pairing ? "페어링 중지" : "새 PC 연결"
                onActivated: { if (root.pairing) { root.hubCall("/close"); root.pairUntil = 0 } else root.hubCall("/open") }
            }
            Label {
                visible: root.page === "PC 연결" && root.pairing
                text: root.hub.candidate ? "PC 화면과 페어링 코드를 비교해 주세요" : "PC에서 커넥터의 페어링을 시작해 주세요."
                font.pixelSize: 24
            }
            Label {
                visible: root.page === "PC 연결" && !!root.hub.candidate
                text: root.hub.candidate ? String(root.hub.candidate.code) : ""
                font.pixelSize: 44
            }
            RowButton {
                visible: root.page === "PC 연결" && !!root.hub.candidate
                label: "코드가 같아요"
                onActivated: if (root.hub.candidate) root.hubCall("/decide", {accept: true, code: root.hub.candidate.code})
            }
            RowButton {
                visible: root.page === "PC 연결" && !!root.hub.candidate
                label: "거절"
                onActivated: root.hubCall("/decide", {accept: false, code: root.hub.candidate.code})
            }
            Repeater {
                model: root.page === "설정" ? [{n:"네트워크", d:"Wi-Fi · 이더넷"}, {n:"블루투스",d:"기기 연결"},{n:"디스플레이",d:"밝기 · 회전"},{n:"글꼴",d:"프리텐다드"},{n:"글자 크기",d:"미리보기"},{n:"사운드",d:"출력 · 입력"}] : []
                delegate: RowButton {
                    required property var modelData
                    label: modelData.n; detail: modelData.d
                    onActivated: root.page = label
                }
            }
            Label {
                visible: root.page !== "" && root.page !== "설정" && root.page !== "글자 크기" && root.page !== "PC 연결"
                text: root.page === "글꼴" ? "현재 런처 글꼴: 프리텐다드" : "이 설정의 제어 기능은 아직 연결되지 않았어요."
                font.pixelSize: 25; wrapMode: Text.WordWrap; width: parent.width
            }
            Label { visible: root.page === "글자 크기"; text: "글자 크기 미리보기"; font.pixelSize: root.previewSize }
            RowButton { visible: root.page === "글자 크기"; label: "글자 작게"; onActivated: root.previewSize = Math.max(18, root.previewSize - 2) }
            RowButton { visible: root.page === "글자 크기"; label: "글자 크게"; onActivated: root.previewSize = Math.min(42, root.previewSize + 2) }
        }
    }
    Item {
        id: footer
        visible: root.page === ""
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 48 }
        height: 90
        Rectangle {
            anchors { bottom: parent.top; bottomMargin: 18; horizontalCenter: parent.horizontalCenter }
            width: Math.min(parent.width, noticeText.implicitWidth + 48)
            height: 54; radius: 18
            color: "#191f28"
            visible: root.volumeNotice !== ""
            Accessible.role: Accessible.StaticText
            Accessible.name: root.volumeNotice
            Label { id: noticeText; anchors.centerIn: parent; text: root.volumeNotice; color: "white"; font.pixelSize: 22 }
        }
        Label {
            anchors.left: rail.left
            text: "마스터 볼륨"
            font.pixelSize: 22
            font.bold: true
        }
        Rectangle {
            id: muteKey
            y: 34; width: 56; height: 56; radius: 17
            color: "#e8edf3"
            Accessible.role: Accessible.Button
            Accessible.name: "음소거 전환"
            Accessible.onPressAction: root.hubCall("/volume", {step: "mute"})
            TapHandler { onTapped: root.hubCall("/volume", {step: "mute"}) }
            Canvas {
                anchors.centerIn: parent; width: 30; height: 30
                onPaint: {
                    const c = getContext("2d")
                    c.clearRect(0, 0, width, height)
                    c.strokeStyle = "#2575e7"
                    c.lineWidth = 2.3; c.lineCap = "round"; c.lineJoin = "round"
                    c.beginPath()
                    c.moveTo(3, 11); c.lineTo(8, 11); c.lineTo(15, 5)
                    c.lineTo(15, 25); c.lineTo(8, 19); c.lineTo(3, 19); c.closePath()
                    c.moveTo(21, 8); c.quadraticCurveTo(29, 15, 21, 22)
                    c.stroke()
                }
            }
        }
        Item {
            id: rail
            anchors { left: muteKey.right; leftMargin: 20; right: pageDot.left; rightMargin: 36 }
            y: 34; height: 56
            Repeater {
                model: ["down", "up"]
                delegate: Rectangle {
                    required property int index
                    required property string modelData
                    x: index * rail.width / 2 + index * 4
                    width: rail.width / 2 - 4; height: rail.height; radius: 17
                    color: "#e8edf3"
                    Accessible.role: Accessible.Button
                    Accessible.name: index ? "볼륨 높이기" : "볼륨 낮추기"
                    Accessible.onPressAction: root.hubCall("/volume", {step: modelData})
                    Label { anchors.centerIn: parent; text: parent.index ? "+" : "−"; color: "#2575e7"; font.pixelSize: 32 }
                    TapHandler { onTapped: root.hubCall("/volume", {step: modelData}) }
                }
            }
        }
        Row {
            id: pageDot
            anchors.right: powerKey.left
            y: 38; spacing: 0
            Repeater {
                model: ["스트림덱", "스마트홈"]
                delegate: Item {
                    required property int index
                    required property string modelData
                    width: 44; height: 48
                    Accessible.role: Accessible.Button
                    Accessible.name: modelData
                    Accessible.onPressAction: root.homePage = index
                    TapHandler { onTapped: root.homePage = index }
                    Rectangle { anchors.centerIn: parent; width: 10; height: 10; radius: 5; color: root.homePage === index ? "#3182f6" : "#b8c3d0" }
                }
            }
        }
        Rectangle {
            id: powerKey
            anchors.right: parent.right
            y: 34; width: 56; height: 56; radius: 17; color: "#e8edf3"
            Accessible.role: Accessible.Button
            Accessible.name: "PC 전원"
            Accessible.onPressAction: root.powerSheet = true
            TapHandler { onTapped: root.powerSheet = true }
            Canvas {
                anchors.centerIn: parent; width: 30; height: 30
                onPaint: {
                    const c = getContext("2d")
                    c.lineWidth = 2.3; c.lineCap = "round"; c.strokeStyle = "#42536a"
                    c.beginPath(); c.arc(15,16,10,-0.9,4.05); c.stroke()
                    c.beginPath(); c.moveTo(15,3); c.lineTo(15,14); c.stroke()
                }
            }
        }
    }
    Rectangle {
        anchors.fill: parent; z: 19; visible: root.powerSheet; color: "#65000000"
        MouseArea { anchors.fill: parent }
        Rectangle {
            anchors.centerIn: parent; width: 640; height: powerControls.height + 64; radius: 32; color: "white"
            Column {
                id: powerControls
                anchors.centerIn: parent; width: parent.width - 64; spacing: 14
                Label { text: "PC를 종료하시겠습니까?"; font.pixelSize: 36; font.bold: true }
                Label { text: "현재 PC 커넥터는 종료 명령을 지원하지 않아요."; width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 23 }
                Repeater {
                    model: [0, 15, 30, 60]
                    delegate: RowButton {
                        required property int modelData
                        label: modelData ? modelData + "분 뒤 종료" : "지금 종료"
                        detail: root.shutdownMinutes === modelData ? "선택됨" : ""
                        onActivated: root.shutdownMinutes = modelData
                    }
                }
                RowButton { label: "닫기"; onActivated: root.powerSheet = false }
            }
        }
    }
    Rectangle {
        anchors.fill: parent; z: 20; visible: root.saver; color: "#0a0a0b"
        Label {
            x: 48 + (root.clockSlot % 3) * (parent.width - width - 96) / 2
            y: 70 + Math.floor(root.clockSlot / 3) * (parent.height - height - 140) / 2
            text: Qt.formatTime(root.clock, "hh:mm"); font.pixelSize: 78; color: "#8b95a1"
        }
        TapHandler { onTapped: { root.saver = false; offlineDelay.restart() } }
    }
}
