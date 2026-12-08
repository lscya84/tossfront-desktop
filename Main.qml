import QtQuick
import QtQuick.Window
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
    readonly property var receiverUpdate: hub.update || ({})
    readonly property bool updateBadge: !!receiverUpdate.latest && receiverUpdate.latest !== receiverUpdate.current
    function updateLabel() {
        const version = receiverUpdate.current ? "v" + receiverUpdate.current : "—"
        if (receiverUpdate.status === "checking") return version + " · 확인 중"
        if (receiverUpdate.status === "installing") return version + " · 설치 중"
        if (receiverUpdate.status === "error") return version + " · 확인 실패"
        if (updateBadge) return version + " → v" + receiverUpdate.latest
        return receiverUpdate.status === "current" ? version + " · 최신 버전" : version
    }
    HoverHandler { cursorShape: root.hub.external_mouse ? Qt.ArrowCursor : Qt.BlankCursor }
    readonly property bool volumeAvailable: pcConnected && !!hub.volume
    readonly property int pcVolume: volumeAvailable ? hub.volume.level : 0
    readonly property bool pcMuted: volumeAvailable && hub.volume.muted
    property int pendingVolume: -1
    property int volumeCommandSeq: 0
    property int stateRequestSeq: 0
    property int stateAppliedSeq: 0
    function submitVolume(level) {
        pendingVolume = level
        volumeConfirm.restart()
        hubCall("/volume", {level: level})
    }
    function finishVolume() {
        volumeConfirm.stop()
        pendingVolume = -1
    }
    function rejectVolume() {
        finishVolume()
        volumeNotice = "PC 볼륨을 변경하지 못했어요"
        volumeNoticeTimer.restart()
    }
    function applyHubState(next, ready) {
        const oldLevel = pcVolume
        const oldMuted = pcMuted
        const wasAvailable = volumeAvailable
        hubReady = ready
        hub = next
        if (!volumeAvailable || (pendingVolume >= 0 && pcVolume === pendingVolume))
            finishVolume()
        if (wasAvailable && volumeAvailable && (oldLevel !== pcVolume || oldMuted !== pcMuted)) {
            volumeNotice = pcMuted ? "음소거" : pcVolume + "%"
            volumeNoticeTimer.restart()
        }
        if (hub.event === "pair_done" || hub.event === "pair_failed") pairUntil = 0
    }
    Timer { id: volumeConfirm; interval: 4000; onTriggered: root.rejectVolume() }
    property string volumeNotice: ""
    Timer { id: volumeNoticeTimer; interval: 3000; onTriggered: root.volumeNotice = "" }
    property bool hubReady: false
    property double pairUntil: 0
    property bool pairing: Date.now() < pairUntil && clock.getTime() < pairUntil
    function hubCall(path, body) {
        if (path === "/deck" || path === "/deck-run") deckBusy = true
        const levelCommand = path === "/volume" && body && typeof body.level === "number"
        const commandSeq = levelCommand ? ++volumeCommandSeq : 0
        const stateSeq = path === "/state" ? ++stateRequestSeq : 0
        const req = new XMLHttpRequest()
        req.onreadystatechange = function() {
            if (req.readyState !== XMLHttpRequest.DONE) return
            if (path === "/deck" || path === "/deck-run") {
                deckBusy = false
                if (req.status === 200 && path === "/deck") {
                    root.hub = Object.assign({}, root.hub, {deck: JSON.parse(req.responseText).deck})
                    editSlot = -1
                } else if (req.status !== 200) {
                    showDeckMessage(path === "/deck" ? "버튼을 저장하지 못했어요" : "PC 연결 또는 허용 명령을 확인해 주세요")
                }
            } else if (path === "/state") {
                if (stateSeq < stateAppliedSeq) return
                stateAppliedSeq = stateSeq
                const ok = req.status === 200
                applyHubState(ok ? JSON.parse(req.responseText) : ({connected: [], items: []}), ok)
            } else if (path === "/volume" && req.status !== 200) {
                if (levelCommand) {
                    if (commandSeq === volumeCommandSeq && pendingVolume >= 0) rejectVolume()
                } else {
                    volumeNotice = "PC 볼륨을 변경하지 못했어요"
                    volumeNoticeTimer.restart()
                }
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
    readonly property real deckGap: 24
    property int homePage: 0
    property int editSlot: -1
    property int moveSlot: -1
    property string iconChoice: "app"
    property bool deckBusy: false
    property string deckNotice: ""
    readonly property var deckItems: hub.deck || Array(15).fill(null)
    readonly property var glyphs: ({app:"▦", game:"✦", work:"▣", web:"◎"})
    Timer { id: deckMessage; interval: 3200; onTriggered: root.deckNotice = "" }
    function showDeckMessage(text) { deckNotice = text; deckMessage.restart() }
    function slotTap(i, edit) {
        if (deckBusy) return
        const item = deckItems[i]
        if (moveSlot >= 0) {
            if (moveSlot === i) { moveSlot = -1; return }
            const slots = deckItems.slice()
            slots[i] = slots[moveSlot]
            slots[moveSlot] = item
            moveSlot = -1
            hubCall("/deck", slots)
        } else if (edit || !item) {
            titleInput.text = item ? item.label : ""
            commandInput.text = item ? item.command : ""
            iconChoice = item ? item.icon : "app"
            editSlot = i
        } else hubCall("/deck-run", {index: i})
    }
    function saveSlot(item) {
        const slots = deckItems.slice()
        slots[editSlot] = item
        hubCall("/deck", slots)
    }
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
    onPcConnectedChanged: {
        if (pcConnected) { saver = false; pcOfflineSwitch.stop() }
        else pcOfflineSwitch.restart()
    }
    Timer {
        id: pcOfflineSwitch
        interval: 3000
        running: true
        onTriggered: if (!root.pcConnected) {
            root.homePage = 1
            if (root.page === "") {
                root.editSlot = -1
                root.moveSlot = -1
            }
        }
    }
    Timer { interval: 30000; repeat: true; running: root.saver; onTriggered: root.clockSlot = (root.clockSlot + 5) % 9 }

    function navigate(target) {
        if (page === "PC 연결" && target !== page && pairing) { hubCall("/close"); pairUntil = 0 }
        page = target
        if (target === "설정" && hubReady) hubCall("/update-check")
    }
    property int previewSize: 26
    FontLoader { id: face; source: "pretendard_regular.ttf" }
    Shortcut { sequence: "Escape"; onActivated: { if (root.editSlot >= 0) root.editSlot = -1; else if (root.page) root.navigate("") } }
    component StatusIcon: Canvas {
        id: glyph
        property string kind
        property bool lit: false
        property bool interactive: true
        property string description
        width: 52; height: 52
        signal activated()
        Accessible.role: Accessible.Button
        Accessible.ignored: !interactive
        Accessible.onPressAction: if (interactive) activated()
        MouseArea {
            anchors.fill: parent
            enabled: glyph.interactive
            preventStealing: true
            onClicked: glyph.activated()
        }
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
        MouseArea { id: finger; anchors.fill: parent; onClicked: parent.activated() }
    }
    Flickable {
        anchors.fill: parent; anchors.margins: 48
        anchors.bottomMargin: footer.visible ? 166 : 48
        contentHeight: content.height; clip: true
        Column {
            id: content
            width: parent.width; spacing: root.page === "" ? root.deckGap : 14
            Item {
                id: header
                width: parent.width; height: 90
                Item {
                    id: homeViewport
                    visible: root.page === ""
                    anchors { left: parent.left; right: systemStatus.left; rightMargin: 16; verticalCenter: parent.verticalCenter }
                    height: 80; clip: true
                    Row {
                        x: -root.homePage * homeViewport.width
                        Behavior on x { NumberAnimation { duration: 240; easing.type: Easing.OutCubic } }
                        Repeater {
                            model: ["스트림덱", "스마트홈"]
                            delegate: Item {
                                required property string modelData
                                width: homeViewport.width; height: homeViewport.height
                                readonly property bool smartHome: modelData === "스마트홈"
                                Rectangle {
                                    x: 0; anchors.verticalCenter: parent.verticalCenter
                                    width: 64; height: 64; radius: 22
                                    color: parent.smartHome ? "#e6f7ef" : "#e9f1ff"
                                    Canvas {
                                        anchors.centerIn: parent; width: 42; height: 42
                                        onPaint: {
                                            const c = getContext("2d")
                                            c.clearRect(0, 0, width, height)
                                            if (parent.parent.smartHome) {
                                                c.fillStyle = "#24a779"
                                                c.beginPath()
                                                c.moveTo(4, 19); c.lineTo(19, 6); c.quadraticCurveTo(21, 4, 23, 6)
                                                c.lineTo(38, 19); c.lineTo(34, 23); c.lineTo(34, 35)
                                                c.quadraticCurveTo(34, 38, 31, 38); c.lineTo(11, 38)
                                                c.quadraticCurveTo(8, 38, 8, 35); c.lineTo(8, 23); c.closePath(); c.fill()
                                                c.fillStyle = "white"
                                                c.beginPath(); c.arc(18, 25, 3.4, 0, Math.PI * 2); c.arc(24, 25, 3.4, 0, Math.PI * 2); c.fill()
                                                c.beginPath(); c.moveTo(15, 26); c.lineTo(27, 26); c.lineTo(21, 33); c.closePath(); c.fill()
                                            } else {
                                                c.fillStyle = "#3182f6"
                                                for (let i = 0; i < 4; i++) {
                                                    const x = 6 + i % 2 * 17
                                                    const y = 6 + Math.floor(i / 2) * 17
                                                    c.beginPath(); c.rect(x, y, 13, 13); c.fill()
                                                }
                                                c.fillStyle = "#a9c9ff"
                                                c.beginPath(); c.arc(29.5, 12.5, 2.5, 0, Math.PI * 2); c.fill()
                                            }
                                        }
                                    }
                                }
                                Label { x: 80; anchors.verticalCenter: parent.verticalCenter; text: parent.modelData; font.bold: true; font.pixelSize: 42 }
                            }
                        }
                    }
                }
                Item {
                    visible: root.page === "설정"
                    anchors { left: parent.left; right: systemStatus.left; rightMargin: 16; verticalCenter: parent.verticalCenter }
                    height: 80
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: 64; height: 64; radius: 22; color: "#e9f1ff"
                        StatusIcon {
                            anchors.centerIn: parent
                            kind: "settings"; lit: true; interactive: false
                            scale: 1.32
                        }
                    }
                    Label {
                        x: 80; anchors.verticalCenter: parent.verticalCenter
                        text: "설정"; font.bold: true; font.pixelSize: 42
                    }
                }
                Row {
                    id: systemStatus
                    anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                    spacing: 12
                    Label {
                        anchors.verticalCenter: parent.verticalCenter
                        text: Qt.formatTime(root.clock, "h:mm AP")
                        font.bold: true; font.pixelSize: 34
                    }
                    StatusIcon {
                        anchors.verticalCenter: parent.verticalCenter
                        kind: "settings"; lit: root.page === "설정"
                        description: root.updateBadge ? "설정 · 수신기 업데이트 있음" : "설정"
                        onActivated: root.navigate("설정")
                        Rectangle {
                            anchors { top: parent.top; right: parent.right; topMargin: 7; rightMargin: 5 }
                            width: 12; height: 12; radius: 6; color: "#f04452"
                            visible: root.updateBadge
                        }
                    }
                }
            }
            Rectangle {
                visible: root.page === "" && root.homePage === 0
                width: parent.width; height: 128; radius: 26; color: "white"
                Column {
                    anchors { fill: parent; margins: 24 }
                    spacing: 14
                    Row {
                        width: parent.width; spacing: 12
                        Repeater {
                            model: [{key:"cpu",title:"CPU",ink:"#3182f6"},{key:"gpu",title:"GPU",ink:"#26a97d"},{key:"ram",title:"RAM",ink:"#8863e9"},{key:"fps",title:"FPS",ink:"#e89232"}]
                            delegate: Item {
                                id: metric
                                required property var modelData
                                readonly property var points: root.hub.metrics || []
                                readonly property var latest: points.length ? (points[points.length - 1][modelData.key] ?? null) : null
                                width: (parent.width - 36) / 4; height: 82
                                Label { text: metric.modelData.title; color: "#4e5968"; font.bold: true; font.pixelSize: 19 }
                                Label { anchors.right: parent.right; text: metric.latest === null ? "—" : Math.round(metric.latest) + "%"; color: metric.modelData.ink; font.bold: true; font.pixelSize: 19 }
                                Rectangle {
                                    anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
                                    height: 50; radius: 10; color: "#f6f8fb"
                                    Canvas {
                                        id: graph
                                        anchors { fill: parent; margins: 6 }
                                        Connections { target: metric; function onPointsChanged() { graph.requestPaint() } }
                                        onPaint: {
                                            const c = getContext("2d")
                                            c.clearRect(0, 0, width, height)
                                            c.strokeStyle = metric.modelData.ink
                                            c.lineWidth = 2; c.lineCap = "round"; c.lineJoin = "round"
                                            let connected = false
                                            c.beginPath()
                                            for (let i = 0; i < metric.points.length; i++) {
                                                const n = metric.points[i][metric.modelData.key]
                                                if (n === null || n === undefined) { connected = false; continue }
                                                const x = width * (30 - metric.points.length + i) / 29
                                                const y = height * (1 - n / 100)
                                                if (connected) c.lineTo(x, y)
                                                else c.moveTo(x, y)
                                                connected = true
                                            }
                                            c.stroke()
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
            Item {
                id: deckGridSection
                visible: root.page === "" && root.homePage === 0
                width: parent.width
                readonly property real tileGap: root.deckGap
                readonly property real tileSide: (width - 4 * tileGap) / 5
                height: 3 * tileSide + 2 * tileGap + (deckHint.visible ? 38 : 0)
                Label {
                    id: deckHint
                    visible: root.moveSlot >= 0 || root.deckNotice !== ""
                    text: root.moveSlot >= 0 ? "옮길 위치를 선택하세요" : root.deckNotice
                    font.pixelSize: 22; color: "#4e5968"
                }
                Grid {
                    y: deckHint.visible ? 38 : 0
                    width: parent.width; columns: 5; spacing: deckGridSection.tileGap
                    Repeater {
                        model: 15
                        delegate: Rectangle {
                            required property int index
                            readonly property var slot: root.deckItems[index] || null
                            width: deckGridSection.tileSide; height: width; radius: 21
                            color: root.moveSlot === index ? "#e1edff" : "white"
                            border.width: root.moveSlot >= 0 ? 1 : 0; border.color: "#b8d3fa"
                            Accessible.role: Accessible.Button
                            Accessible.name: slot ? slot.label : "빈 버튼 " + (index + 1)
                            Accessible.onPressAction: root.slotTap(index, false)
                            Column {
                                anchors.centerIn: parent; width: parent.width - 12; spacing: 2
                                Label { width: parent.width; horizontalAlignment: Text.AlignHCenter; text: slot ? root.glyphs[slot.icon] : "+"; font.pixelSize: 31; color: slot ? "#3182f6" : "#aab9ca" }
                                Label { width: parent.width; horizontalAlignment: Text.AlignHCenter; text: slot ? slot.label : ""; visible: !!slot; font.pixelSize: 17; elide: Text.ElideRight }
                            }
                            TapHandler {
                                property bool held: false
                                onPressedChanged: if (pressed) held = false
                                onLongPressed: { held = true; root.slotTap(index, true) }
                                onTapped: if (!held) root.slotTap(index, false)
                            }
                        }
                    }
                }
            }
            Label { visible: root.page !== "" && root.page !== "설정"; text: root.page; font.bold: true; font.pixelSize: 52; bottomPadding: 24 }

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
            RowButton {
                id: receiverRow
                visible: root.page === "설정"
                label: "수신기 업데이트"
                detail: root.updateLabel()
                onActivated: root.hubCall("/update-check")
                Rectangle {
                    x: 215; anchors.verticalCenter: parent.verticalCenter
                    width: 11; height: 11; radius: 6; color: "#f04452"
                    visible: root.updateBadge
                }
            }
            Repeater {
                model: root.page === "설정" ? [{n:"PC 연결", d:root.pcConnected ? "연결됨" : "연결 대기"}, {n:"네트워크", d:"Wi-Fi · 이더넷"}, {n:"블루투스",d:"기기 연결"},{n:"디스플레이",d:"밝기 · 회전"},{n:"글꼴",d:"프리텐다드"},{n:"글자 크기",d:"미리보기"},{n:"사운드",d:"출력 · 입력"}] : []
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
    MouseArea {
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.top; topMargin: root.homePage === 0 ? 790 : 150 }
        enabled: root.page === "" && !root.saver && !root.powerSheet
        property real startX: 0
        property real startY: 0
        onPressed: (mouse) => { startX = mouse.x; startY = mouse.y }
        onReleased: (mouse) => {
            const dx = mouse.x - startX
            if (Math.abs(dx) >= 70 && Math.abs(dx) > Math.abs(mouse.y - startY))
                root.homePage = dx < 0 ? 1 : 0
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
        Rectangle {
            id: muteKey
            y: 34; width: 56; height: 56; radius: 17
            color: root.pcMuted ? "#e3edff" : "#e8edf3"
            enabled: root.volumeAvailable
            opacity: enabled ? 1 : 0.45
            Accessible.role: Accessible.Button
            Accessible.name: root.pcMuted ? "음소거 해제" : "음소거"
            Accessible.onPressAction: root.hubCall("/volume", {muted: !root.pcMuted})
            TapHandler { onTapped: root.hubCall("/volume", {muted: !root.pcMuted}) }
            Canvas {
                id: speakerIcon
                anchors.centerIn: parent; width: 30; height: 30
                Connections { target: root; function onPcMutedChanged() { speakerIcon.requestPaint() } }
                onPaint: {
                    const c = getContext("2d")
                    c.clearRect(0, 0, width, height)
                    c.strokeStyle = "#2575e7"
                    c.lineWidth = 2.3; c.lineCap = "round"; c.lineJoin = "round"
                    c.beginPath()
                    c.moveTo(3, 11); c.lineTo(8, 11); c.lineTo(15, 5)
                    c.lineTo(15, 25); c.lineTo(8, 19); c.lineTo(3, 19); c.closePath()
                    if (root.pcMuted) {
                        c.moveTo(20, 11); c.lineTo(28, 19)
                        c.moveTo(28, 11); c.lineTo(20, 19)
                    } else {
                        c.moveTo(21, 8); c.quadraticCurveTo(29, 15, 21, 22)
                    }
                    c.stroke()
                }
            }
        }
        Item {
            id: rail
            anchors { left: muteKey.right; leftMargin: 20; right: pageDot.left; rightMargin: 36 }
            y: 34; height: 56
            readonly property int shown: sliderInput.pressed ? sliderInput.level : (root.pendingVolume >= 0 ? root.pendingVolume : root.pcVolume)
            enabled: root.volumeAvailable
            Accessible.role: Accessible.Slider
            Accessible.name: "PC 볼륨"
            Rectangle {
                id: track
                anchors { left: parent.left; right: percent.left; rightMargin: 14; verticalCenter: parent.verticalCenter }
                height: 8; radius: 4; color: "#d8dfe8"
                opacity: root.volumeAvailable ? 1 : 0.55
                Rectangle { width: parent.width * rail.shown / 100; height: parent.height; radius: 4; color: "#3182f6" }
                Rectangle {
                    x: parent.width * rail.shown / 100 - width / 2
                    anchors.verticalCenter: parent.verticalCenter
                    width: 22; height: 22; radius: 11
                    color: root.volumeAvailable ? "#3182f6" : "#aeb8c5"
                }
            }
            Label {
                id: percent
                anchors { right: parent.right; verticalCenter: parent.verticalCenter }
                width: 65; horizontalAlignment: Text.AlignRight
                text: root.volumeAvailable ? rail.shown + "%" : "—"
                color: "#4e5968"; font.pixelSize: 21
            }
            MouseArea {
                id: sliderInput
                property int level: 0
                anchors { left: track.left; right: track.right; top: parent.top; bottom: parent.bottom }
                function levelAt(x) { return Math.round(100 * Math.max(0, Math.min(1, x / Math.max(1, width)))) }
                onPressed: mouse => level = levelAt(mouse.x)
                onPositionChanged: mouse => { if (pressed) level = levelAt(mouse.x) }
                onReleased: mouse => root.submitVolume(levelAt(mouse.x))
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
        anchors.fill: parent; z: 18; visible: root.editSlot >= 0; color: "#65000000"
        MouseArea { anchors.fill: parent }
        Rectangle {
            anchors.centerIn: parent; width: 610; height: editor.height + 56; radius: 28; color: "white"
            Column {
                id: editor
                anchors.centerIn: parent; width: parent.width - 56; spacing: 10
                Label { text: "버튼 설정"; font.pixelSize: 30; font.bold: true }
                Label { text: "버튼 이름"; font.pixelSize: 19 }
                Rectangle {
                    width: parent.width; height: 52; color: "#f2f4f6"; radius: 12
                    TextInput { id: titleInput; anchors.fill: parent; anchors.margins: 12; maximumLength: 48; font.pixelSize: 24; clip: true; selectByMouse: true }
                }
                Label { text: "PC에 등록한 허용 명령 이름"; font.pixelSize: 19 }
                Rectangle {
                    width: parent.width; height: 52; color: "#f2f4f6"; radius: 12
                    TextInput { id: commandInput; anchors.fill: parent; anchors.margins: 12; maximumLength: 48; font.pixelSize: 24; clip: true; selectByMouse: true }
                }
                Row {
                    spacing: 12
                    Repeater {
                        model: ["app", "game", "work", "web"]
                        delegate: Rectangle {
                            required property string modelData
                            width: 64; height: 52; radius: 12
                            color: root.iconChoice === modelData ? "#e1edff" : "#f2f4f6"
                            Label { anchors.centerIn: parent; text: root.glyphs[parent.modelData]; font.pixelSize: 26 }
                            TapHandler { onTapped: root.iconChoice = parent.modelData }
                        }
                    }
                }
                Label { text: root.deckNotice; visible: text !== ""; color: "#d94849"; font.pixelSize: 18 }
                RowButton {
                    height: 52; label: "저장"; enabled: !root.deckBusy
                    onActivated: {
                        if (!titleInput.text.trim() || !commandInput.text.trim()) { root.showDeckMessage("이름과 허용 명령을 입력해 주세요"); return }
                        root.saveSlot({label:titleInput.text.trim(), command:commandInput.text.trim(), icon:root.iconChoice})
                    }
                }
                RowButton { height: 52; visible: !!root.deckItems[root.editSlot]; label: "위치 변경"; onActivated: { root.moveSlot = root.editSlot; root.editSlot = -1 } }
                RowButton { height: 52; visible: !!root.deckItems[root.editSlot]; label: "버튼 비우기"; onActivated: root.saveSlot(null) }
                RowButton { height: 52; label: "닫기"; onActivated: root.editSlot = -1 }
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
