import QtQuick
import QtQuick.Window
Window {
    id: root
    title: "Toss Debian Launcher"
    width: 800; height: 1280; visible: true; visibility: previewMode ? Window.Windowed : Window.FullScreen
    color: "#111216"
    Rectangle {
        anchors.fill: parent
        anchors.margins: 4
        radius: 36
        color: root.deckSurface
        antialiasing: true
    }
    readonly property color deckSurface: "#f2f4f6"
    property bool previewMode: false
    property var previewDeckPage: null
    property date clock: new Date()
    Timer { interval: 1000; repeat: true; running: true; onTriggered: root.clock = new Date() }
    readonly property int broadcastVolume: root.hub.broadcast_volume ?? 50
    property bool broadcastVolumeBusy: false
    function adjustBroadcastVolume(delta) {
        if (broadcastVolumeBusy || !hubReady || previewMode) return
        broadcastVolumeBusy = true
        hubCall("/broadcast-volume", {level: Math.max(0, Math.min(100, broadcastVolume + delta))})
    }
    property bool assistantBusy: false
    property bool assistantVoiceBusy: false
    property bool assistantAutoListen: false
    property int assistantMicLevel: 0
    property string assistantMicPhase: "idle"
    Timer {
        interval: 130; repeat: true; running: root.assistantMicArmed && root.assistantVoiceBusy
        onTriggered: root.hubCall("/assistant-voice-level")
    }
    property string assistantCaptureId: ""
    property int assistantCaptureSeq: 0
    property double assistantVoiceResumeAt: 0
    readonly property bool assistantMicArmed: assistantAutoListen && page === "덩다리 GPT"
        && !assistantKeyboard && !saver && !previewMode
    onAssistantMicArmedChanged: {
        if (assistantMicArmed) assistantListenTimer.restart()
        else {
            assistantMicLevel = 0
            if (assistantCaptureId) hubCall("/assistant-voice-stop", {capture_id: assistantCaptureId})
        }
    }
    Timer {
        id: assistantListenTimer
        interval: 450; repeat: true; running: root.assistantMicArmed
        onTriggered: root.startAssistantVoice()
    }
    function startAssistantVoice() {
        if (!assistantMicArmed || !hubReady || assistantBusy || Date.now() < assistantVoiceResumeAt) return
        assistantCaptureId = String(Date.now()) + "-" + (++assistantCaptureSeq)
        assistantBusy = true
        assistantVoiceBusy = true
        hubCall("/assistant-voice", {capture_id: assistantCaptureId, conversation_id: assistantSession})
    }

    ListModel { id: assistantHistory }
    property string assistantSession: ""
    property bool assistantKeyboard: false
    property bool assistantKorean: true
    property bool assistantShift: false
    readonly property string hangulInitial: "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ"
    readonly property string hangulVowel: "ㅏㅐㅑㅒㅓㅔㅕㅖㅗㅘㅙㅚㅛㅜㅝㅞㅟㅠㅡㅢㅣ"
    readonly property string hangulFinal: " ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ"
    function composeHangul(value, key) {
        const last = value.slice(-1), stem = value.slice(0, -1), vowel = hangulVowel.indexOf(key)
        const syllable = (c, v, f) => String.fromCharCode(0xac00 + (c * 21 + v) * 28 + f)
        const code = last.charCodeAt(0) - 0xac00
        const compoundVowels = {"ㅗㅏ":"ㅘ","ㅗㅐ":"ㅙ","ㅗㅣ":"ㅚ","ㅜㅓ":"ㅝ","ㅜㅔ":"ㅞ","ㅜㅣ":"ㅟ","ㅡㅣ":"ㅢ"}
        const compoundFinals = {"ㄱㅅ":"ㄳ","ㄴㅈ":"ㄵ","ㄴㅎ":"ㄶ","ㄹㄱ":"ㄺ","ㄹㅁ":"ㄻ","ㄹㅂ":"ㄼ","ㄹㅅ":"ㄽ","ㄹㅌ":"ㄾ","ㄹㅍ":"ㄿ","ㄹㅎ":"ㅀ","ㅂㅅ":"ㅄ"}
        const initial = hangulInitial.indexOf(last)
        if (last && initial >= 0 && vowel >= 0) return stem + syllable(initial, vowel, 0)
        if (!(code >= 0 && code < 11172)) return value + key
        const c = Math.floor(code / 588), v = Math.floor(code / 28) % 21, f = code % 28
        if (vowel >= 0 && f === 0) {
            const combined = compoundVowels[hangulVowel[v] + key]
            return combined ? stem + syllable(c, hangulVowel.indexOf(combined), 0) : value + key
        }
        if (vowel >= 0 && f !== 0) {
            const pair = Object.keys(compoundFinals).find(k => compoundFinals[k] === hangulFinal[f])
            const next = hangulInitial.indexOf(pair ? pair[1] : hangulFinal[f])
            return next < 0 ? value + key : stem + syllable(c, v, pair ? hangulFinal.indexOf(pair[0]) : 0) + syllable(next, vowel, 0)
        }
        const end = hangulFinal.indexOf(key)
        if (f === 0 && end > 0) return stem + syllable(c, v, end)
        const combined = compoundFinals[hangulFinal[f] + key]
        return combined ? stem + syllable(c, v, hangulFinal.indexOf(combined)) : value + key
    }
    function assistantKey(key) {
        const text = assistantInput.text
        if (key === "⌫") assistantInput.text = Array.from(text).slice(0, -1).join("")
        else if (key === "공백") assistantInput.text = text + " "
        else if (key === "⇧") { assistantShift = !assistantShift; return }
        else if (key === "한/영") { assistantKorean = !assistantKorean; assistantShift = false; return }
        else assistantInput.text = assistantKorean ? composeHangul(text, key) : text + key
        assistantShift = false
    }
    function askAssistant() {
        const question = assistantInput.text.trim()
        if (assistantBusy || !question || previewMode) return
        assistantHistory.append({mine: true, message: question})
        assistantMessages.positionViewAtEnd()
        assistantInput.text = ""
        assistantBusy = true
        hubCall("/assistant", {message: question, conversation_id: assistantSession})
    }
    property var hub: ({connected: [], items: []})
    readonly property var receiverUpdate: hub.update || ({})
    readonly property bool updateBadge: !!receiverUpdate.latest && receiverUpdate.latest !== receiverUpdate.current
    property bool installRequestPending: false
    property bool installRequestFailed: false
    function updateLabel() {
        const version = receiverUpdate.current ? "v" + receiverUpdate.current : "—"
        if (installRequestPending || receiverUpdate.status === "checking") return version + " · 확인 중"
        if (receiverUpdate.status === "installing") return version + " · 설치 중"
        if (installRequestFailed || receiverUpdate.status === "install_error") return version + " · 설치 실패"
        if (receiverUpdate.status === "error") return version + " · 확인 실패"
        if (updateBadge) return version + " → v" + receiverUpdate.latest
        return receiverUpdate.status === "current" ? version + " · 최신 버전" : version
    }
    // Keep a cursor shape on the entire launcher, even before the first hover event.
    MouseArea {
        anchors.fill: parent
        z: 1100
        acceptedButtons: Qt.NoButton
        hoverEnabled: true
        cursorShape: root.hub.external_mouse === true ? Qt.ArrowCursor : Qt.BlankCursor
    }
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
    readonly property var autoBrightness: hub.auto_brightness || ({entity: "", sensors: [], status: "off"})
    property string liveMinimap: ""
    property bool minimapRequest: false
    property int minimapPollFps: 15
    readonly property bool wantsMinimap: page === "" && homePage === 0 && !saver && !!hubDeckPage
        && hubDeckPage.keys.some(k => k.action && k.action.metric === "minimap")
    onWantsMinimapChanged: if (!wantsMinimap) liveMinimap = ""
    Timer {
        interval: Math.max(16, Math.floor(1000 / root.minimapPollFps)); repeat: true
        running: root.wantsMinimap && !root.previewMode
        onTriggered: {
            if (root.minimapRequest) return
            root.minimapRequest = true
            const req = new XMLHttpRequest()
            req.onreadystatechange = function() {
                if (req.readyState !== XMLHttpRequest.DONE) return
                root.minimapRequest = false
                if (req.status === 200 && root.wantsMinimap) {
                    const frame = JSON.parse(req.responseText)
                    root.liveMinimap = frame.png || ""
                    root.minimapPollFps = frame.png && frame.fps >= 1 && frame.fps <= 60 ? frame.fps : 15
                }
            }
            req.open("GET", "http://127.0.0.1:47821/minimap")
            req.setRequestHeader("X-Toss-Launcher", "hub-ui")
            req.send()
        }
    }
    property bool hubReady: false
    property bool updateApplying: false
    readonly property string footerNotice: volumeNotice || (updateApplying ? "업데이트 적용 중" : hub.update_notice || "")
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
            if (path === "/update-install") {
                installRequestPending = false
                installRequestFailed = req.status !== 202 && req.status !== 409
                hubCall("/state")
            } else if (path === "/deck" || path === "/deck-run") {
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
                updateApplying = req.status === 409
                const ok = req.status === 200
                applyHubState(ok ? JSON.parse(req.responseText) : ({connected: [], items: []}), ok)
            } else if (path === "/device-name") {
                root.notify(req.status === 200 ? "이름 저장됨 · 수신기 재시작 후 PC에 반영" : "기기 이름을 저장하지 못했어요")
                root.hubCall("/state")
            } else if (path === "/broadcast-volume") {
                root.broadcastVolumeBusy = false
                if (req.status === 200) {
                    const update = Object.assign({}, root.hub)
                    update.broadcast_volume = JSON.parse(req.responseText).level
                    root.hub = update
                } else root.notify("방송 볼륨을 변경하지 못했어요")
                root.hubCall("/state")
            } else if (path === "/assistant-voice-level") {
                if (req.status === 200 && root.assistantMicArmed && root.assistantVoiceBusy) {
                    const state = JSON.parse(req.responseText)
                    root.assistantMicPhase = state.phase
                    root.assistantMicLevel = state.phase === "listening" ? state.level : 0
                }
            } else if (path === "/assistant" || path === "/assistant-voice") {
                root.assistantBusy = false
                root.assistantVoiceBusy = false
                if (path === "/assistant-voice") {
                    root.assistantCaptureId = ""
                    root.assistantMicPhase = "idle"
                    root.assistantMicLevel = 0
                    if (req.status === 422) { root.assistantAutoListen = false; return }
                    if ([204, 409].includes(req.status)) return
                    if (req.status === 200) root.assistantVoiceResumeAt = Date.now() + 700
                    else root.assistantAutoListen = false
                }
                const reply = req.status === 200 ? JSON.parse(req.responseText) : null
                if (reply && reply.question) assistantHistory.append({mine: true, message: reply.question})
                let failure = "덩다리 GPT에 연결하지 못했어요."
                if (path === "/assistant-voice" && req.status === 502) {
                    try { failure = JSON.parse(req.responseText).error || failure } catch (error) {}
                }
                assistantHistory.append({mine: false, message: reply ? reply.answer : failure})
                assistantMessages.positionViewAtEnd()
                if (reply && !reply.speech_queued) root.notify("답변은 받았지만 음성 재생을 요청하지 못했어요")
                if (reply && reply.conversation_id) root.assistantSession = reply.conversation_id
            } else if (path === "/move-key") {
                if (req.status !== 200) root.notify("이 위치에는 놓을 수 없어요")
                hubCall("/state")
            } else if (path === "/auto-brightness") {
                if (req.status !== 200) root.notify("화면 밝기를 변경하지 못했어요")
                hubCall("/state")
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
        if (path === "/state") req.setRequestHeader("X-Toss-Screen", "qml")
        req.setRequestHeader("X-Toss-Launcher", "hub-ui")
        req.send(body ? JSON.stringify(body) : "")
    }
    Timer { interval: 1000; repeat: true; running: true; triggeredOnStart: true; onTriggered: if (!root.previewMode) root.hubCall("/state") }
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

    // PC 커넥터 '덱 편집'에서 만든 배치(수신기에 저장). 스트림덱에 버튼이 있으면 이걸 쓰고, 없으면 위의 기기 로컬 버튼을 쓴다.
    // The connector's saved layout takes precedence, including empty pages.
    readonly property var hubLayout: hub.layout || null
    function hubPage(id) {
        if (!hubLayout || !hubLayout.pages) return null
        for (let i = 0; i < hubLayout.pages.length; i++) if (hubLayout.pages[i].id === id) return hubLayout.pages[i]
        return null
    }
    readonly property var appDeckPage: {
        const metrics = hub.metrics || []
        const latest = metrics.length ? metrics[metrics.length - 1] : null
        if (!pcConnected || !latest || !hubLayout || !hubLayout.pages) return null
        const wow = "wow.exe"
        if ((latest.running_profiles || []).some(exe => exe.toLowerCase() === wow)) {
            const page = hubLayout.pages.find(p => p.program && p.program.toLowerCase() === wow)
            if (page) return page
        }
        const exe = latest.foreground
        return exe ? hubLayout.pages.find(p => p.program && p.program.toLowerCase() === exe.toLowerCase()) || null : null
    }
    readonly property var appProfiles: {
        const metrics = hub.metrics || []
        const latest = pcConnected && metrics.length ? metrics[metrics.length - 1] : null
        if (!latest || !hubLayout || !hubLayout.pages) return []
        const running = (latest.running_profiles || []).concat(latest.foreground || []).map(exe => exe.toLowerCase())
        return hubLayout.pages.filter(p => p.program && running.includes(p.program.toLowerCase()))
    }
    property string selectedDeckTab: "deck"
    readonly property string foregroundDeckTab: appDeckPage ? appDeckPage.id : "deck"
    onForegroundDeckTabChanged: selectedDeckTab = foregroundDeckTab
    onAppProfilesChanged: {
        if (selectedDeckTab !== "deck" && !appProfiles.some(p => p.id === selectedDeckTab))
            selectedDeckTab = foregroundDeckTab
    }
    function profileTabName(profile) {
        const title = (profile.name || "").trim()
        if (title && title !== "앱 프로필") return title
        const name = profile.program.replace(/\.exe$/i, "")
        return /^wow(?:classic|t)?$/i.test(name) ? name.toUpperCase() : name
    }
    readonly property var hubDeckPage: previewDeckPage || hubPage(selectedDeckTab) || hubPage("deck")
    readonly property var manualPages: hubLayout && hubLayout.pages ? hubLayout.pages.filter(p => !p.program && p.id.startsWith("page-")) : []
    readonly property var screenNames: ["스트림덱", "스마트홈"].concat(manualPages.map(p => p.name))
    onScreenNamesChanged: if (homePage >= screenNames.length) homePage = 0
    readonly property var hubHomePage: homePage <= 1 ? hubPage("home") : (manualPages[homePage - 2] || null)
    readonly property bool useHubDeck: selectedDeckTab !== "deck" && !!hubDeckPage || (!!hubDeckPage && (hub.layout_saved || hubDeckPage.keys.length > 0))
    readonly property bool useHubHome: !!hubHomePage && (hub.layout_saved || hubHomePage.keys.length > 0)
    property string pressedKey: ""
    Timer { id: pressedReset; interval: 180; onTriggered: root.pressedKey = "" }
    function notify(text) { volumeNotice = text; volumeNoticeTimer.restart() }
    function haOn(state) { return ["on", "open", "playing", "unlocked", "heat", "cool", "heat_cool", "auto", "cleaning"].indexOf(state) >= 0 }
    function pressHubKey(pageId, key) {
        if (key.action && ["sensor", "weather", "metric", "photo", "immich"].includes(key.action.type)) return
        const ha = key.action && key.action.type === "ha"
        const hotkey = key.action && key.action.type === "hotkey"
        if (key.action && (["pc", "hotkey", "web", "text_input"].includes(key.action.type)) && !pcConnected) { notify("PC 연결을 확인해 주세요"); return }
        pressedKey = key.id
        pressedReset.restart()
        const req = new XMLHttpRequest()
        req.onreadystatechange = function() {
            if (req.readyState === XMLHttpRequest.DONE && req.status !== 200)
                root.notify(ha ? "스마트홈 기기를 확인해 주세요" : hotkey ? "지정 앱의 활성 창과 단축키를 확인해 주세요" : "실행하지 못했어요")
        }
        req.open("POST", "http://127.0.0.1:47821/press")
        req.setRequestHeader("X-Toss-Launcher", "hub-ui")
        req.send(JSON.stringify({page: pageId, key: key.id}))
    }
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
    // PC 종료 예약 시각(밀리초, 커넥터가 알려줌) / Scheduled PC shutdown time reported by the connector
    readonly property double shutdownAt: pcConnected && typeof hub.shutdown_at === "number" ? hub.shutdown_at : 0
    property bool powerBusy: false
    function powerCall(body) {
        powerBusy = true
        const req = new XMLHttpRequest()
        req.onreadystatechange = function() {
            if (req.readyState !== XMLHttpRequest.DONE) return
            root.powerBusy = false
            if (req.status !== 200) { root.notify(body.cancel ? "종료 예약을 취소하지 못했어요" : "PC를 종료하지 못했어요"); return }
            root.powerSheet = false
            root.notify(body.cancel ? "종료 예약을 취소했어요" : body.minutes ? body.minutes + "분 뒤 PC가 꺼져요" : "PC를 종료하고 있어요")
        }
        req.open("POST", "http://127.0.0.1:47821/power")
        req.setRequestHeader("X-Toss-Launcher", "hub-ui")
        req.send(JSON.stringify(body))
    }
    property int saverDelayMs: 60000
    property bool saver: false
    property int clockSlot: 4
    onSaverChanged: if (saver) clockSlot = 4
    function weatherIcon(state) {
        const icons = {sunny:"☀", cloudy:"☁", partlycloudy:"⛅", rainy:"☂", pouring:"☂", snowy:"❄", "snowy-rainy":"❄", lightning:"ϟ", "lightning-rainy":"ϟ", "clear-night":"☾", fog:"≋", windy:"≋", "windy-variant":"≋"}
        return icons[state] || "◇"
    }
    function weatherName(state) {
        const names = {sunny:"맑음", cloudy:"흐림", rainy:"비", snowy:"눈", partlycloudy:"구름 조금", "clear-night":"맑은 밤", fog:"안개", pouring:"폭우", lightning:"번개", "lightning-rainy":"천둥번개와 비", "snowy-rainy":"진눈깨비", windy:"바람", "windy-variant":"강한 바람", hail:"우박", exceptional:"특이 기상"}
        return names[state] || "날씨 정보 없음"
    }
    readonly property string saverWeather: {
        if (!hub.ha || !hub.ha.ok || !hub.ha.states || !hubLayout || !hubLayout.pages) return ""
        const pages = hubLayout.pages
        for (const page of pages) {
            for (const key of page.keys) {
                if (!key.action || key.action.type !== "weather") continue
                const current = hub.ha.states[key.action.entity_id]
                if (!current || !current.state || ["unknown","unavailable"].includes(current.state)) continue
                const temp = typeof current.temperature === "number" && current.unit ? " · " + Math.round(current.temperature) + current.unit : ""
                return weatherIcon(current.state) + "  " + weatherName(current.state) + temp
            }
        }
        return ""
    }
    readonly property bool pcConnected: hubReady && hub.connected.length > 0
    Item {
        anchors.fill: parent
        z: 20
        PointHandler {
            id: activity
            enabled: !root.saver
            acceptedButtons: Qt.AllButtons
        }
    }
    Timer {
        id: idleDelay
        interval: root.saverDelayMs
        running: !root.previewMode && !root.pcConnected && !root.saver && !activity.active
        onTriggered: if (!root.pcConnected) root.saver = true
    }
    onPcConnectedChanged: {
        if (pcConnected) {
            pcOfflineSwitch.stop()
            root.saver = false
        } else {
            pcOfflineSwitch.restart()
        }
    }
    Timer {
        id: pcOfflineSwitch
        interval: 3000
        running: !root.previewMode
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
        if (page !== target) {
            assistantKeyboard = false
            assistantAutoListen = target === "덩다리 GPT"
        }
        page = target
        if (target === "설정" && hubReady) hubCall("/update-check")
    }
    property int previewSize: 26
    Shortcut { sequence: "Escape"; enabled: !root.saver; onActivated: { if (root.editSlot >= 0) root.editSlot = -1; else if (root.page) root.navigate("") } }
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
            } else if (kind === "microphone") {
                c.roundedRect(10, 2, 8, 15, 4, 4)
                c.moveTo(7, 12); c.lineTo(7, 13); c.arc(14, 13, 7, Math.PI, 0, true)
                c.moveTo(14, 20); c.lineTo(14, 25)
                c.moveTo(10, 25); c.lineTo(18, 25)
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
        font.family: "Pretendard"
        color: "#191f28"
    }
    // 수신기 배치의 버튼 하나. 이미지는 PC에서 모양(마스킹)까지 적용돼 온다.
    // One hub-layout key; images arrive already masked by the PC editor.
    component HubKey: Item {
        id: hk
        property color cardSurface: root.deckSurface
        property bool uniformBackground: false
        property var key: null
        property string pageId: ""
        property real side: 100
        property real capH: 30
        property bool held: false
        property bool moving: false
        property bool selected: false
        signal chooseDestination()
        signal startMove()
        signal movePointer(real px, real py)
        signal releasePointer(real px, real py)
        property point dragOffset: Qt.point(0, 0)
        z: selected ? 10 : 0
        transform: Translate { x: hk.dragOffset.x; y: hk.dragOffset.y }
        property int spanX: key && key.width ? key.width : 1
        property int spanY: key && key.height ? key.height : 1
        property real gap: 0
        readonly property var appearance: key && key.appearance ? key.appearance : null
        readonly property string captionFont: !appearance || appearance.font === "pretendard" ? "Pretendard" : ({mono:"monospace", noto_sans_kr:"Noto Sans CJK KR", noto_serif_kr:"Noto Serif CJK KR", noto_mono_kr:"Noto Sans Mono CJK KR", jua:"Jua", gaegu:"Gaegu", dongle:"Dongle"})[appearance.font] || "sans-serif"
        readonly property bool expanded: spanX > 1 || spanY > 1
        readonly property bool isSensor: !!(key && key.action && ["sensor", "weather", "metric"].includes(key.action.type))
        readonly property bool isPhoto: !!(key && key.action && ["photo", "immich"].includes(key.action.type))
        readonly property bool isWeather: !!(key && key.action && key.action.type === "weather")
        readonly property string weatherCondition: {
            const ha = root.hub.ha
            if (!isWeather || !ha || !ha.ok || !haState) return ""
            const sun = ha.states && ha.states["sun.sun"]
            return haState.state === "sunny" && sun && sun.state === "below_horizon" ? "clear-night" : haState.state
        }
        readonly property bool weatherAtNight: weatherCondition === "clear-night"
            || !!(root.hub.ha && root.hub.ha.ok && root.hub.ha.states
                && root.hub.ha.states["sun.sun"] && root.hub.ha.states["sun.sun"].state === "below_horizon")
        readonly property bool isMinimap: !!(key && key.action && key.action.type === "metric" && key.action.metric === "minimap")
        readonly property bool isSystem: !!(key && key.action && key.action.type === "metric" && key.action.metric === "system")
        readonly property var metricPoints: key && key.action.type === "metric" ? (root.hub.metrics || []) : []
        readonly property string widgetSymbol: {
            if (!isSensor) return ""
            if (key.action.type === "sensor") return "◉"
            if (key.action.metric === "clock") return "◷"
            if (key.action.metric === "date") return "▦"
            if (key.action.type !== "weather") return ""
            return root.hub.ha && root.hub.ha.ok && haState ? root.weatherIcon(haState.state) : "◇"
        }
        readonly property bool hasTrend: isSensor && expanded && key.action.type === "metric" && ["cpu","gpu","ram","fps"].includes(key.action.metric)
        readonly property string sensorValue: {
            if (key && key.action.type === "metric") {
                const metric = key.action.metric
                if (metric === "minimap") return "와우 활성화 대기"
                if (metric === "calendar") return Qt.formatTime(root.clock, "HH:mm") + "\n" + root.clock.toLocaleDateString(Qt.locale("ko_KR"), expanded ? "M월 d일 dddd" : "M월 d일")
                if (metric === "clock") return Qt.formatTime(root.clock, "HH:mm")
                if (metric === "date") return Qt.formatDate(root.clock, expanded ? "yyyy.MM.dd ddd" : "MM.dd")
                const latest = root.pcConnected && metricPoints.length ? metricPoints[metricPoints.length - 1] : {}
                let value = latest[metric]
                return root.pcConnected && typeof value === "number" ? Math.round(value) + (key.action.metric === "fps" ? " FPS" : "%") : "—"
            }
            if (!(root.hub.ha && root.hub.ha.ok && haState) || ["unknown", "unavailable", ""].includes(haState.state)) return "—"
            if (key.action.type === "weather") {
                const condition = root.weatherName(haState.state)
                const temperature = haState.temperature == null || !haState.unit ? "" : haState.temperature + " " + haState.unit
                return temperature ? temperature + "\n" + condition : condition
            }
            return haState.state + (haState.unit ? " " + haState.unit : "")
        }
        readonly property bool isHa: !!(key && key.action && key.action.type === "ha")
        readonly property var haState: (isHa || isSensor) && root.hub.ha && root.hub.ha.states ? root.hub.ha.states[key.action.entity_id] : null
        readonly property bool lit: !!haState && root.haOn(haState.state)
        readonly property bool darkInk: !uniformBackground && (lit || ["#191F28", "#3182F6", "#F04452", "#8B5CF6", "#15C47E"].indexOf(key && key.bg ? key.bg : "") >= 0)
        width: spanX * side + (spanX - 1) * gap; height: spanY * (side + capH) + (spanY - 1) * gap
        Item {
            width: (hk.isWeather || hk.isMinimap) ? Math.floor(hk.width) - 1 : hk.width
            height: hk.height - hk.capH
            clip: hk.isWeather || hk.isMinimap
            Rectangle {
                id: tileFace
                width: parent.width; height: parent.height
                radius: hk.isMinimap ? 21 : hk.appearance ? (hk.appearance.shape === "circle" ? Math.min(width, height) / 2 : hk.appearance.shape === "none" ? 0 : 21) : hk.key && hk.key.image ? 0 : 21
                border.width: hk.selected ? 3 : (hk.appearance && hk.appearance.border ? 1 : 0)
                border.color: hk.selected ? "#3182f6" : "#d0d5dc"
                color: hk.uniformBackground && hk.key ? "white" : hk.appearance ? (hk.appearance.transparent ? "transparent" : hk.key.bg || "white") : hk.isWeather ? (hk.haState && hk.haState.state === "clear-night" ? "#e9e2fc" : hk.haState && ["rainy", "pouring"].includes(hk.haState.state) ? "#dcecff" : "#fff1cc") : hk.isSystem ? "#e9f1ff" : !hk.key ? "#e8edf3" : hk.key.image ? "transparent" : hk.lit ? "#3182f6" : (hk.key.bg || "white")
                scale: hk.key && root.pressedKey === hk.key.id ? 0.92 : 1
                Behavior on scale { NumberAnimation { duration: 90 } }
                opacity: hk.isHa && (!(root.hub.ha && root.hub.ha.ok) || (hk.key.image && !hk.lit)) ? 0.45 : 1
                Accessible.role: hk.isSensor ? Accessible.StaticText : Accessible.Button
                Accessible.ignored: !hk.key
                Accessible.name: hk.key ? hk.key.label : ""
                Accessible.onPressAction: if (hk.key) root.pressHubKey(hk.pageId, hk.key)
                Item {
                    anchors.fill: parent
                    clip: true
                    // Crop slightly past the visible edge so scaled GIF frames cannot leave a seam.
                    AnimatedImage {
                        id: weatherFilm
                        anchors.fill: parent
                        anchors.margins: -2
                        readonly property string condition: hk.weatherCondition
                        source: {
                            if (!hk.isWeather) return ""
                            if (condition === "sunny") return "sunny.gif"
                            if (condition === "clear-night") return "clear-night.gif"
                            if (["cloudy", "partlycloudy", "fog"].includes(condition)) return "cloudy.gif"
                            if (["rainy", "pouring", "lightning-rainy", "lightning"].includes(condition)) return "rain.gif"
                            if (["snowy", "snowy-rainy", "hail"].includes(condition)) return "snow.gif"
                            return ""
                        }
                        visible: status === AnimatedImage.Ready
                        playing: visible && hk.visible && !root.saver
                        asynchronous: true
                        cache: false
                        fillMode: Image.PreserveAspectCrop
                    }
                }
                Rectangle {
                    anchors.fill: parent
                    visible: weatherFilm.visible
                    gradient: Gradient {
                        orientation: Gradient.Horizontal
                        GradientStop { position: 0; color: hk.weatherAtNight ? "#ce101928" : "#a0101928" }
                        GradientStop { position: 1; color: hk.weatherAtNight ? "#55101928" : "#00101928" }
                    }
                }
                Item {
                    id: minimapImage
                    anchors.fill: parent
                    clip: true
                    property int front: -1
                    readonly property bool ready: front >= 0
                    readonly property string frame: !hk.isMinimap ? "" : (root.liveMinimap || root.hub.minimap_png)
                        ? "data:image/png;base64," + (root.liveMinimap || root.hub.minimap_png)
                        : root.hub.minimap_bmp ? "data:image/bmp;base64," + root.hub.minimap_bmp : ""
                    function queueFrame() {
                        if (frame === "") {
                            front = -1
                            first.source = ""
                            second.source = ""
                        } else {
                            const next = front === 0 ? second : first
                            next.source = frame
                            if (next.status === Image.Ready) front = next === first ? 0 : 1
                        }
                    }
                    onFrameChanged: queueFrame()
                    Component.onCompleted: queueFrame()
                    Image {
                        id: first
                        anchors.fill: parent
                        visible: minimapImage.front === 0
                        asynchronous: true
                        fillMode: Image.Stretch
                        cache: false
                        onStatusChanged: if (status === Image.Ready && String(source) === minimapImage.frame) minimapImage.front = 0
                    }
                    Image {
                        id: second
                        anchors.fill: parent
                        visible: minimapImage.front === 1
                        asynchronous: true
                        fillMode: Image.Stretch
                        cache: false
                        onStatusChanged: if (status === Image.Ready && String(source) === minimapImage.frame) minimapImage.front = 1
                    }
                }
                // Paint only the corner cutouts; never composite over the straight edges.
                Repeater {
                    model: (weatherFilm.visible || minimapImage.ready) && tileFace.radius > 0 ? 4 : 0
                    delegate: Canvas {
                        required property int index
                        width: Math.min(tileFace.radius, tileFace.width / 2, tileFace.height / 2)
                        height: width
                        x: index % 2 ? tileFace.width - width : 0
                        y: index >= 2 ? tileFace.height - height : 0
                        onWidthChanged: requestPaint()
                        onPaint: {
                            const c = getContext("2d")
                            const r = width
                            c.reset()
                            c.clearRect(0, 0, r, r)
                            c.translate(index % 2 ? r : 0, index >= 2 ? r : 0)
                            c.scale(index % 2 ? -1 : 1, index >= 2 ? -1 : 1)
                            c.fillStyle = hk.cardSurface
                            c.beginPath()
                            c.moveTo(0, 0); c.lineTo(r, 0)
                            c.arc(r, r, r, -Math.PI / 2, -Math.PI, true)
                            c.closePath(); c.fill()
                        }
                    }
                }
                Image {
                    anchors.fill: parent
                    visible: !hk.isSensor && !!(hk.key && (hk.key.image || hk.key.action.type === "immich"))
                    cache: !hk.isPhoto
                    source: hk.key && hk.key.action.type === "immich" && hk.key.action.album ? "http://127.0.0.1:47821/immich/" + hk.key.action.album + "?t=" + Math.floor(root.clock.getTime()/30000) : hk.key && hk.key.image ? "http://127.0.0.1:47821/img/" + hk.key.image : ""
                    asynchronous: true; smooth: true; mipmap: true
                    fillMode: hk.isPhoto ? Image.PreserveAspectCrop : Image.PreserveAspectFit
                    clip: hk.isPhoto
                }
                Column {
                    visible: hk.isWeather
                    anchors.left: parent.left
                    anchors.leftMargin: Math.max(8, parent.width * 0.065)
                    anchors.verticalCenter: parent.verticalCenter
                    width: parent.width * 0.56
                    spacing: 2
                    Label {
                        width: parent.width
                        text: hk.haState && root.hub.ha && root.hub.ha.ok && typeof hk.haState.temperature === "number" ? Math.round(hk.haState.temperature) + "°" : "—"
                        color: weatherFilm.visible ? "white" : "#191f28"
                        font.pixelSize: Math.max(14, Math.min(parent.parent.height * .40, width * .33))
                        font.weight: Font.DemiBold
                        elide: Text.ElideRight
                    }
                    Label {
                        width: parent.width
                        text: root.weatherName(hk.weatherCondition)
                        color: weatherFilm.visible ? "#eef3fb" : "#4e5968"
                        font.pixelSize: Math.max(10, Math.min(23, parent.parent.height * .16))
                        elide: Text.ElideRight
                    }
                }
                Label {
                    anchors.centerIn: parent
                    width: parent.width - 14
                    visible: !hk.isWeather && !hk.isSystem && !(hk.isMinimap && minimapImage.ready) && !!(hk.key && (hk.isSensor || (!hk.key.image && !hk.appearance)))
                    text: hk.isSensor ? ((hk.widgetSymbol && !hk.isWeather ? hk.widgetSymbol + " " : "") + (hk.expanded && !hk.appearance ? hk.key.label + "\n" + hk.sensorValue + (hk.spanY > 1 && hk.sensorValue === "—" ? "\n값 없음" : "") : hk.sensorValue)) : hk.key ? hk.key.label : ""
                    horizontalAlignment: Text.AlignHCenter; wrapMode: Text.WordWrap; maximumLineCount: hk.isSensor && (hk.spanY > 1 || (hk.expanded && hk.key.action.metric === "system")) ? 3 : 2; elide: Text.ElideRight
                    font.pixelSize: Math.max(17, hk.side * (hk.isSensor && hk.expanded ? 0.20 : 0.15)); font.bold: true
                    color: weatherFilm.visible || hk.darkInk ? "white" : "#191f28"
                }
                Canvas {
                    id: widgetTrend
                    visible: hk.hasTrend
                    anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 8 }
                    height: Math.min(24, parent.height / 4)
                    Connections { target: hk; function onMetricPointsChanged() { widgetTrend.requestPaint() } }
                    onVisibleChanged: if (visible) requestPaint()
                    onPaint: {
                        const ctx = getContext("2d")
                        ctx.clearRect(0, 0, width, height)
                        if (!hk.hasTrend || !root.pcConnected) return
                        const kind = hk.key.action.metric
                        const points = hk.metricPoints.slice(-30)
                        const maxValue = kind === "fps" ? Math.max(1, ...points.map(p => p.fps || 0)) : 100
                        ctx.strokeStyle = hk.darkInk ? "#d2e4ff" : "#3182f6"
                        ctx.lineWidth = 2
                        ctx.beginPath()
                        let previous = false
                        points.forEach((point, index) => {
                            const value = point[kind]
                            if (typeof value !== "number") { previous = false; return }
                            const x = width * index / Math.max(1, points.length - 1)
                            const y = height - 2 - (height - 4) * Math.min(1, Math.max(0, value / maxValue))
                            if (previous) ctx.lineTo(x, y)
                            else ctx.moveTo(x, y)
                            previous = true
                        })
                        ctx.stroke()
                    }
                }
                Grid {
                    id: systemGrid
                    visible: hk.isSystem
                    anchors.centerIn: parent
                    width: parent.width - 12
                    columns: hk.spanX >= 4 ? 4 : hk.spanX === 1 && hk.spanY >= 4 ? 1 : 2
                    spacing: 4
                    Repeater {
                        model: hk.isSystem ? ["cpu", "gpu", "ram", "fps"] : []
                        delegate: Column {
                            id: metricCell
                            required property string modelData
                            readonly property string ink: ({cpu:"#3182f6", gpu:"#15876b", ram:"#8252d4", fps:"#c45d15"})[modelData]
                            readonly property bool wide: hk.spanX >= 4
                            width: (systemGrid.width - (systemGrid.columns - 1) * systemGrid.spacing) / systemGrid.columns
                            spacing: 3
                            Label {
                                width: parent.width
                                horizontalAlignment: Text.AlignHCenter
                                text: {
                                    const latest = root.pcConnected && hk.metricPoints.length ? hk.metricPoints[hk.metricPoints.length - 1][metricCell.modelData] : null
                                    const value = typeof latest === "number" ? Math.round(latest) + (metricCell.modelData === "fps" ? "" : "%") : "—"
                                    return metricCell.modelData.toUpperCase() + (metricCell.wide ? "\n" : " ") + value
                                }
                                color: hk.darkInk ? "white" : metricCell.ink
                                font.pixelSize: Math.max(10, Math.min(hk.side * 0.16, tileFace.height * 0.19))
                                font.bold: true
                                elide: Text.ElideRight
                            }
                            Canvas {
                                id: metricSpark
                                visible: metricCell.wide
                                width: parent.width * 0.78
                                anchors.horizontalCenter: parent.horizontalCenter
                                height: Math.max(8, Math.min(30, tileFace.height * 0.25))
                                Connections {
                                    target: hk
                                    function onMetricPointsChanged() { metricSpark.requestPaint() }
                                }
                                Connections {
                                    target: root
                                    function onPcConnectedChanged() { metricSpark.requestPaint() }
                                }
                                onPaint: {
                                    const ctx = getContext("2d")
                                    ctx.clearRect(0, 0, width, height)
                                    if (!root.pcConnected) return
                                    const kind = metricCell.modelData
                                    const points = hk.metricPoints.slice(-30)
                                    const maxValue = kind === "fps" ? Math.max(1, ...points.map(p => p.fps || 0)) : 100
                                    ctx.strokeStyle = metricCell.ink
                                    ctx.lineWidth = 2
                                    ctx.beginPath()
                                    let previous = false
                                    points.forEach((point, index) => {
                                        const value = point[kind]
                                        if (typeof value !== "number") { previous = false; return }
                                        const x = 1 + (width - 2) * index / Math.max(1, points.length - 1)
                                        const y = height - 1 - (height - 2) * Math.min(1, Math.max(0, value / maxValue))
                                        if (previous) ctx.lineTo(x, y)
                                        else ctx.moveTo(x, y)
                                        previous = true
                                    })
                                    ctx.stroke()
                                }
                            }
                        }
                    }
                }
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    anchors.bottom: parent.bottom
                    anchors.bottomMargin: 6
                    width: Math.min(parent.width - 12, insideCaption.implicitWidth + 16)
                    height: insideCaption.implicitHeight + 8
                    visible: !!hk.appearance && hk.appearance.caption === "inside" && insideCaption.text.length > 0
                    radius: !hk.appearance || hk.appearance.caption_shape === "rounded" || !hk.appearance.caption_shape ? 6 : hk.appearance.caption_shape === "circle" ? height / 2 : 0
                    property color insideCaptionBackground: hk.appearance && hk.appearance.caption_background || "#191f28"
                    color: {
                        const base = insideCaptionBackground
                        return Qt.rgba(base.r, base.g, base.b, (hk.appearance && hk.appearance.caption_opacity || 0) / 100)
                    }
                    Label {
                        id: insideCaption
                        anchors.centerIn: parent
                        width: Math.max(0, parent.width - 12)
                        text: hk.key ? hk.key.label : ""
                        horizontalAlignment: Text.AlignHCenter
                        elide: Text.ElideRight
                        font.family: hk.captionFont
                        font.pixelSize: hk.appearance ? hk.appearance.size : 14
                        font.bold: hk.appearance ? hk.appearance.bold : false
                        color: hk.appearance ? hk.appearance.color : "#191f28"
                    }
                }
                // 스마트홈 페이지에서는 위의 스와이프 영역이 탭을 넘겨준다 / On the smart home page the swipe area forwards taps
                MouseArea {
                    anchors.fill: parent
                    enabled: !!hk.key || hk.moving
                    preventStealing: hk.held
                    onPositionChanged: mouse => { if (hk.held) { const p = mapToItem(hk.parent, mouse.x, mouse.y); hk.movePointer(p.x, p.y) } }
                    onReleased: mouse => { if (hk.held) { const p = mapToItem(hk.parent, mouse.x, mouse.y); hk.releasePointer(p.x, p.y) } }
                    onPressed: hk.held = false
                    onPressAndHold: { if (hk.key) { hk.held = true; hk.startMove() } }
                    onClicked: {
                        if (hk.held) { hk.held = false; return }
                        if (hk.moving) hk.chooseDestination()
                        else if (hk.key) root.pressHubKey(hk.pageId, hk.key)
                    }
                }
            }
        }
        Label {
            y: hk.height - hk.capH + 4
            width: hk.width
            visible: hk.appearance ? hk.appearance.caption === "below" : !hk.isSensor && !!(hk.key && hk.key.image && hk.key.show_label)
            text: hk.key ? hk.key.label : ""
            horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
            font.family: hk.captionFont
            font.pixelSize: hk.appearance ? hk.appearance.size : 14
            font.bold: hk.appearance ? hk.appearance.bold : false
            color: hk.appearance ? hk.appearance.color : "#4e5968"
        }
    }
    component HubGrid: Item {
        id: hg
        property color cardSurface: root.deckSurface
        property var page: null
        property string moveKey: ""
        property int originSlot: -1
        property point dragDelta: Qt.point(0, 0)
        function dragTo(px, py) {
            if (!moveKey) return
            const col = originSlot % cols
            const row = Math.floor(originSlot / cols)
            dragDelta = Qt.point(px - (col + .5) * (side + gap), py - row * (side + capH + gap) - side / 2)
        }
        function dropAt(px, py) {
            if (!moveKey || Math.hypot(dragDelta.x, dragDelta.y) < 25) return
            const col = Math.floor(px / (side + gap))
            const row = Math.floor(py / (side + capH + gap))
            const slot = row * cols + col
            const id = moveKey
            moveKey = ""
            dragDelta = Qt.point(0, 0)
            if (px >= 0 && py >= 0 && col < cols && row < rows && slot !== originSlot)
                root.hubCall("/move-key", {page: pageId, key: id, slot: slot})
        }
        function trackOverlay(item, x, y, release) {
            const p = gridSurface.mapFromItem(item, x, y)
            dragTo(p.x, p.y)
            if (release) dropAt(p.x, p.y)
        }
        readonly property string pageId: page ? page.id : ""
        onPageIdChanged: moveKey = ""
        onVisibleChanged: if (!visible) moveKey = ""
        property real maxHeight: 400
        readonly property int cols: page ? page.columns : 4
        readonly property int rows: page ? page.rows : 3
        readonly property real gap: root.deckGap
        readonly property real capH: 30
        readonly property real side: Math.max(48, Math.min((width - gap * (cols - 1)) / cols, (maxHeight - rows * capH - gap * (rows - 1)) / rows))
        height: rows * (side + capH) + gap * (rows - 1)
        function keyAt(slot) {
            if (!page) return null
            for (let i = 0; i < page.keys.length; i++) if (page.keys[i].slot === slot) return page.keys[i]
            return null
        }
        function covered(slot) {
            if (!page) return false
            let col = slot % cols
            let row = Math.floor(slot / cols)
            return page.keys.some(k => k.slot !== slot && col >= k.slot % cols && col < k.slot % cols + (k.width || 1)
                && row >= Math.floor(k.slot / cols) && row < Math.floor(k.slot / cols) + (k.height || 1))
        }
        Item {
            id: gridSurface
            anchors.horizontalCenter: parent.horizontalCenter
            width: hg.cols * hg.side + (hg.cols - 1) * hg.gap
            height: hg.height
            Repeater {
                model: hg.cols * hg.rows
                delegate: HubKey {
                    required property int index
                    x: index % hg.cols * (hg.side + hg.gap)
                    y: Math.floor(index / hg.cols) * (hg.side + hg.capH + hg.gap)
                    visible: !hg.covered(index)
                    key: hg.keyAt(index)
                    pageId: hg.page ? hg.page.id : ""
                    cardSurface: hg.cardSurface
                    uniformBackground: hg.page && /^wow(?:classic|t)?\.exe$/i.test(hg.page.program || "") ? true : false
                    moving: hg.moveKey !== ""
                    selected: !!key && hg.moveKey === key.id
                    dragOffset: selected ? hg.dragDelta : Qt.point(0, 0)
                    onMovePointer: (px, py) => hg.dragTo(px, py)
                    onReleasePointer: (px, py) => hg.dropAt(px, py)
                    onStartMove: {
                        hg.originSlot = index
                        hg.dragDelta = Qt.point(0, 0)
                        hg.moveKey = key.id
                        root.notify("끌어서 옮기세요")
                    }
                    onChooseDestination: {
                        const id = hg.moveKey
                        hg.moveKey = ""
                        if (!key || key.id !== id)
                            root.hubCall("/move-key", {page: pageId, key: id, slot: index})
                    }
                    side: hg.side; capH: hg.capH; gap: hg.gap
                }
            }
        }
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
                            model: root.screenNames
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
                        visible: root.page === "" || root.page === "덩다리 GPT"
                        anchors.verticalCenter: parent.verticalCenter
                        kind: "microphone"; lit: root.page === "덩다리 GPT"
                        description: "덩다리 GPT"
                        onActivated: {
                            root.navigate("덩다리 GPT")
                        }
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
            Item {
                id: deckGridSection
                visible: root.page === "" && root.homePage === 0
                width: parent.width
                readonly property real tileGap: root.deckGap
                readonly property real tileSide: (width - 4 * tileGap) / 5
                readonly property real tabSpace: profileTabs.visible ? profileTabs.height + tileGap : 0
                readonly property real gridHeight: (root.useHubDeck ? hubDeckGrid.height : 3 * tileSide + 2 * tileGap) + (deckHint.visible ? 38 : 0)
                height: gridHeight + tabSpace
                Flickable {
                    id: profileTabs
                    visible: root.appProfiles.length > 0
                    y: deckGridSection.gridHeight + deckGridSection.tileGap
                    z: 2
                    width: parent.width; height: 54
                    clip: true; contentWidth: tabStrip.width; contentHeight: height
                    flickableDirection: Flickable.HorizontalFlick
                    boundsBehavior: Flickable.StopAtBounds
                    Row {
                        id: tabStrip
                        spacing: 10
                        Repeater {
                            model: [{id: "deck", title: "기본"}].concat(root.appProfiles.map(p => ({id: p.id, title: root.profileTabName(p)})))
                            delegate: Rectangle {
                                id: profileTab
                                required property var modelData
                                readonly property bool active: root.selectedDeckTab === modelData.id
                                width: Math.max(84, Math.min(235, tabLabel.implicitWidth + 34))
                                height: 54; radius: 17
                                color: "transparent"
                                border.width: active ? 2 : 1
                                border.color: active ? "#3182f6" : "#c6cdd6"
                                Accessible.role: Accessible.Button
                                Accessible.name: modelData.title
                                Accessible.onPressAction: root.selectedDeckTab = modelData.id
                                onActiveChanged: {
                                    if (active && (x < profileTabs.contentX || x + width > profileTabs.contentX + profileTabs.width))
                                        profileTabs.contentX = Math.max(0, Math.min(x, profileTabs.contentWidth - profileTabs.width))
                                }
                                Label {
                                    id: tabLabel
                                    anchors.centerIn: parent
                                    width: parent.width - 24
                                    horizontalAlignment: Text.AlignHCenter; elide: Text.ElideRight
                                    text: profileTab.modelData.title
                                    color: profileTab.active ? "#1769d1" : "#4e5968"
                                    font.pixelSize: 22; font.weight: Font.DemiBold
                                }
                                TapHandler { onTapped: root.selectedDeckTab = profileTab.modelData.id }
                            }
                        }
                    }
                }
                HubGrid {
                    id: hubDeckGrid
                    visible: root.useHubDeck
                    width: parent.width
                    page: root.hubDeckPage
                    maxHeight: homeGrid.maxHeight - deckGridSection.tabSpace
                }
                Label {
                    id: deckHint
                    visible: root.moveSlot >= 0 || root.deckNotice !== ""
                    text: root.moveSlot >= 0 ? "옮길 위치를 선택하세요" : root.deckNotice
                    font.pixelSize: 22; color: "#4e5968"
                }
                Grid {
                    y: deckHint.visible ? 38 : 0
                    visible: !root.useHubDeck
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
            Item {
                id: homeSection
                visible: root.page === "" && root.homePage >= 1
                width: parent.width
                height: root.useHubHome ? homeGrid.height : 240
                HubGrid {
                    id: homeGrid
                    visible: root.useHubHome
                    width: parent.width
                    page: root.hubHomePage
                    maxHeight: root.height - 48 - 166 - 90 - root.deckGap - 8
                }
                Label {
                    visible: !root.useHubHome
                    anchors.centerIn: parent
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter; wrapMode: Text.WordWrap
                    text: "PC 커넥터 '덱 편집'의 스마트홈 탭에서 버튼을 추가해 주세요"
                    color: "#8b95a1"; font.pixelSize: 23
                }
            }
            Label { visible: root.page !== "" && root.page !== "설정" && root.page !== "덩다리 GPT"; text: root.page; font.bold: true; font.pixelSize: 52; bottomPadding: 24 }

            RowButton { visible: root.page !== "" && root.page !== "덩다리 GPT"; label: "뒤로"; onActivated: root.navigate(["설정", "덩다리 GPT"].includes(root.page) ? "" : "설정") }
            Column {
                visible: root.page === "덩다리 GPT"
                width: parent.width
                spacing: 12
                Label {
                    width: parent.width; horizontalAlignment: Text.AlignHCenter
                    text: "덩다리 GPT"; font.bold: true; font.pixelSize: 42
                    Label {
                        anchors.left: parent.left; anchors.verticalCenter: parent.verticalCenter
                        width: 52; height: 52; text: "‹"; font.pixelSize: 42
                        horizontalAlignment: Text.AlignHCenter; verticalAlignment: Text.AlignVCenter
                        Accessible.role: Accessible.Button; Accessible.name: "뒤로"
                        Accessible.onPressAction: root.navigate("")
                        TapHandler { onTapped: root.navigate("") }
                    }
                }
                Label {
                    width: parent.width; horizontalAlignment: Text.AlignHCenter
                    text: {
                        if (!root.assistantMicArmed && root.assistantVoiceBusy) return "마이크 꺼짐"
                        if (root.assistantVoiceBusy) {
                            if (root.assistantMicPhase === "speaking") return "말하는 중"
                            if (root.assistantMicPhase === "processing") return "답변 준비 중"
                            return "듣는 중"
                        }
                        return root.assistantBusy ? "생각하는 중…" : root.assistantMicArmed ? "듣기 준비" : "대기 중"
                    }
                    color: "#1769d1"; font.bold: true; font.pixelSize: 29
                }
                Label {
                    width: parent.width
                    horizontalAlignment: Text.AlignHCenter
                    text: Qt.formatDate(root.clock, "yyyy년 M월 d일")
                    color: "#596579"; font.pixelSize: 19
                }
                ListView {
                    id: assistantMessages
                    width: parent.width; height: root.assistantKeyboard ? 248 : 290; clip: true; spacing: 14
                    model: assistantHistory
                    delegate: Item {
                        required property bool mine
                        required property string message
                        width: assistantMessages.width; height: bubble.height
                        Rectangle {
                            id: bubble
                            x: mine ? parent.width - width : 0
                            width: Math.min(parent.width * 0.82, bubbleText.implicitWidth + 36)
                            height: bubbleText.height + 28
                            radius: 20; color: mine ? "#dceaff" : "white"
                            Label {
                                id: bubbleText
                                x: 18; y: 14; width: parent.width - 36
                                wrapMode: Text.Wrap; text: message; textFormat: Text.PlainText
                                font.pixelSize: 24
                            }
                        }
                    }
                }
                Rectangle {
                    anchors.horizontalCenter: parent.horizontalCenter
                    width: 68; height: 68; radius: 34
                    color: root.assistantMicArmed ? "#dceaff" : "white"
                    Rectangle {
                        anchors.centerIn: parent
                        width: parent.width + 14 + root.assistantMicLevel * 0.75
                        height: width; radius: width / 2
                        visible: root.assistantMicArmed && root.assistantMicPhase === "listening"
                        color: "transparent"; border.color: "#3182f6"; border.width: 3
                        opacity: 0.14 + root.assistantMicLevel / 140
                        Behavior on width { NumberAnimation { duration: 120 } }
                        Behavior on opacity { NumberAnimation { duration: 120 } }
                    }
                    StatusIcon {
                        anchors.centerIn: parent
                        kind: "microphone"; lit: root.assistantMicArmed
                        description: root.assistantMicArmed ? "자동 듣기 끄기" : "자동 듣기 켜기"
                        onActivated: {
                            const wasArmed = root.assistantMicArmed
                            root.assistantKeyboard = false
                            root.assistantAutoListen = !wasArmed
                        }
                    }
                }
                Item { width: parent.width; height: root.assistantKeyboard ? 100 : 323 }
                Rectangle {
                    width: parent.width; height: 64; radius: 18; color: "white"
                    TextInput {
                        id: assistantInput
                        anchors.fill: parent; anchors.margins: 15
                        maximumLength: 1000; clip: true
                        font.pixelSize: 25; selectByMouse: true
                        onAccepted: root.askAssistant()
                    }
                }
                Row {
                    width: parent.width; spacing: 8
                    RowButton {
                        width: (parent.width - parent.spacing) / 2; height: 56
                        label: root.assistantKeyboard ? "키보드 숨기기" : "키보드"; onActivated: root.assistantKeyboard = !root.assistantKeyboard
                    }
                    RowButton {
                        width: (parent.width - parent.spacing) / 2; height: 56
                        label: "보내기"; enabled: !root.assistantBusy; onActivated: root.askAssistant()
                    }
                }
                Column {
                    visible: root.assistantKeyboard
                    width: parent.width; spacing: 6
                    Repeater {
                        model: [
                            "1 2 3 4 5 6 7 8 9 0",
                            root.assistantKorean ? (root.assistantShift ? "ㅃ ㅉ ㄸ ㄲ ㅆ ㅛ ㅕ ㅑ ㅒ ㅖ" : "ㅂ ㅈ ㄷ ㄱ ㅅ ㅛ ㅕ ㅑ ㅐ ㅔ") : (root.assistantShift ? "Q W E R T Y U I O P" : "q w e r t y u i o p"),
                            root.assistantKorean ? "ㅁ ㄴ ㅇ ㄹ ㅎ ㅗ ㅓ ㅏ ㅣ" : (root.assistantShift ? "A S D F G H J K L" : "a s d f g h j k l"),
                            root.assistantKorean ? "⇧ ㅋ ㅌ ㅊ ㅍ ㅠ ㅜ ㅡ ⌫" : (root.assistantShift ? "⇧ Z X C V B N M ⌫" : "⇧ z x c v b n m ⌫"),
                            "한/영 , 공백 . ? !"
                        ]
                        delegate: Row {
                            required property string modelData
                            property var keys: modelData.split(" ")
                            width: parent.width; spacing: 6
                            Repeater {
                                model: keys
                                delegate: Rectangle {
                                    required property string modelData
                                    width: (parent.width - parent.spacing * (parent.keys.length - 1)) / parent.keys.length
                                    height: 48; radius: 12; color: "white"
                                    Label { anchors.centerIn: parent; text: parent.modelData; font.pixelSize: 22 }
                                    TapHandler { onTapped: root.assistantKey(parent.modelData) }
                                }
                            }
                        }
                    }
                }
            }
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
                label: "업데이트 확인"
                detail: root.updateLabel()
                enabled: !root.installRequestPending && root.receiverUpdate.status !== "installing"
                    && root.receiverUpdate.status !== "checking"
                onActivated: {
                    root.installRequestFailed = false
                    root.installRequestPending = true
                    root.hubCall("/update-install")
                }
                Rectangle {
                    x: 215; anchors.verticalCenter: parent.verticalCenter
                    width: 11; height: 11; radius: 6; color: "#f04452"
                    visible: root.updateBadge
                }
            }
            Repeater {
                model: root.page === "설정" ? [{n:"기기 이름", d:root.hub.device_name || "토스프론트"},{n:"PC 연결", d:root.pcConnected ? "연결됨" : "연결 대기"}, {n:"네트워크", d:"Wi-Fi · 이더넷"}, {n:"블루투스",d:"기기 연결"},{n:"디스플레이",d:"자동 밝기"},{n:"글꼴",d:"프리텐다드"},{n:"글자 크기",d:"미리보기"},{n:"사운드",d:"출력 · 입력"}] : []
                delegate: RowButton {
                    required property var modelData
                    label: modelData.n; detail: modelData.d
                    onActivated: root.page = label
                }
            }
            Rectangle {
                visible: root.page === "디스플레이"
                width: parent.width; height: 88; radius: 24; color: "white"
                Item {
                    id: brightnessBar
                    anchors {fill: parent; leftMargin: 30; rightMargin: 30}
                    property real draft: 0
                    readonly property real fraction: brightnessTouch.pressed ? draft : (root.autoBrightness.level ?? 0) / 100
                    enabled: !root.autoBrightness.enabled && typeof root.autoBrightness.level === "number"
                    opacity: enabled ? 1 : 0.52
                    Accessible.role: Accessible.Slider
                    Accessible.name: "화면 밝기"
                    Rectangle {
                        anchors.verticalCenter: parent.verticalCenter
                        width: parent.width; height: 12; radius: 6; color: "#e5eaf0"
                        Rectangle { width: parent.width * brightnessBar.fraction; height: parent.height; radius: 6; color: "#3182f6" }
                    }
                    Rectangle {
                        x: (parent.width - width) * brightnessBar.fraction
                        anchors.verticalCenter: parent.verticalCenter
                        width: 32; height: 32; radius: 16; color: "#3182f6"
                    }
                    MouseArea {
                        id: brightnessTouch
                        anchors.fill: parent
                        preventStealing: true
                        function sample(x) { brightnessBar.draft = Math.max(0, Math.min(1, x / width)) }
                        onPressed: mouse => sample(mouse.x)
                        onPositionChanged: mouse => sample(mouse.x)
                        onReleased: mouse => {
                            sample(mouse.x)
                            root.hubCall("/auto-brightness", {level: Math.round(brightnessBar.draft * 100)})
                        }
                    }
                }
            }
            RowButton {
                id: autoBrightnessToggle
                visible: root.page === "디스플레이"
                label: "자동 밝기"
                enabled: !!root.autoBrightness.entity
                onActivated: root.hubCall("/auto-brightness", {enabled: !root.autoBrightness.enabled})
                Rectangle {
                    anchors { right: parent.right; rightMargin: 26; verticalCenter: parent.verticalCenter }
                    width: 72; height: 40; radius: 20
                    color: root.autoBrightness.enabled ? "#3182f6" : "#b8c3d0"
                    Rectangle {
                        x: root.autoBrightness.enabled ? 36 : 4; y: 4
                        width: 32; height: 32; radius: 16; color: "white"
                    }
                }
            }
            Column {
                visible: root.page === "기기 이름"
                width: parent.width; spacing: 12
                onVisibleChanged: if (visible) nameInput.text = root.hub.device_name || "토스프론트"
                Rectangle {
                    width: parent.width; height: 64; radius: 18; color: "white"
                    TextInput {
                        id: nameInput
                        anchors.fill: parent; anchors.margins: 15
                        maximumLength: 32; font.pixelSize: 25; clip: true
                        TapHandler { onTapped: if (!root.previewMode) root.hubCall("/assistant-keyboard") }
                        onAccepted: root.hubCall("/device-name", {name: text})
                    }
                }
                RowButton { label: "이름 저장"; onActivated: root.hubCall("/device-name", {name: nameInput.text}) }
            }
            Column {
                visible: root.page === "사운드"
                width: parent.width
                spacing: 12
                Label { text: "스피커 볼륨 · " + root.broadcastVolume + "%"; font.pixelSize: 28; font.bold: true }
                RowButton {
                    label: "−  볼륨 낮추기"
                    enabled: !root.broadcastVolumeBusy && root.broadcastVolume > 0
                    onActivated: root.adjustBroadcastVolume(-10)
                }
                RowButton {
                    label: "+  볼륨 높이기"
                    enabled: !root.broadcastVolumeBusy && root.broadcastVolume < 100
                    onActivated: root.adjustBroadcastVolume(10)
                }
            }
            Label {
                visible: root.page !== "" && root.page !== "덩다리 GPT" && root.page !== "설정" && root.page !== "글자 크기" && root.page !== "PC 연결" && root.page !== "디스플레이" && root.page !== "사운드" && root.page !== "기기 이름"
                text: root.page === "글꼴" ? "현재 런처 글꼴: 프리텐다드" : "이 설정의 제어 기능은 아직 연결되지 않았어요."
                font.pixelSize: 25; wrapMode: Text.WordWrap; width: parent.width
            }
            Label { visible: root.page === "글자 크기"; text: "글자 크기 미리보기"; font.pixelSize: root.previewSize }
            RowButton { visible: root.page === "글자 크기"; label: "글자 작게"; onActivated: root.previewSize = Math.max(18, root.previewSize - 2) }
            RowButton { visible: root.page === "글자 크기"; label: "글자 크게"; onActivated: root.previewSize = Math.min(42, root.previewSize + 2) }
        }
    }
    MouseArea {
        id: pageSwipeArea
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: footer.top; topMargin: root.homePage === 0 ? 790 : 150 }
        enabled: root.page === "" && !root.saver && !root.powerSheet
        // 스와이프가 아닌 탭·길게 누름은 아래 스마트홈 버튼으로 넘긴다
        // Taps and long presses that are not swipes pass through to smart home keys below
        propagateComposedEvents: true
        property real startX: 0
        property real startY: 0
        property bool swiped: false
        onPressed: (mouse) => {
            if (root.homePage === 0 && profileTabs.visible) {
                const point = profileTabs.mapFromItem(pageSwipeArea, mouse.x, mouse.y)
                if (profileTabs.contains(point)) { mouse.accepted = false; return }
            }
            startX = mouse.x; startY = mouse.y; swiped = false
        }
        onPositionChanged: mouse => {
            const grid = root.homePage === 0 ? hubDeckGrid : homeGrid
            if (grid.moveKey && Math.hypot(mouse.x - startX, mouse.y - startY) >= 25)
                grid.trackOverlay(pageSwipeArea, mouse.x, mouse.y, false)
        }
        onReleased: (mouse) => {
            const grid = root.homePage === 0 ? hubDeckGrid : homeGrid
            if (grid.moveKey && Math.hypot(mouse.x - startX, mouse.y - startY) >= 25) {
                grid.trackOverlay(pageSwipeArea, mouse.x, mouse.y, true)
                swiped = true
                return
            }
            const dx = mouse.x - startX
            const dy = mouse.y - startY
            if (Math.abs(dx) >= 70 && Math.abs(dx) > Math.abs(dy)) {
                swiped = true
                root.homePage = Math.max(0, Math.min(root.screenNames.length - 1, root.homePage + (dx < 0 ? 1 : -1)))
            } else if (Math.abs(dx) > 24 || Math.abs(dy) > 24) swiped = true
        }
        onClicked: (mouse) => { mouse.accepted = swiped }
        onPressAndHold: (mouse) => { mouse.accepted = false }
    }
    Rectangle {
        anchors { bottom: footer.top; bottomMargin: 18; horizontalCenter: parent.horizontalCenter }
        width: Math.min(parent.width, noticeText.implicitWidth + 48)
        z: 19
        height: 54; radius: 18
        color: "#191f28"
        visible: root.footerNotice !== ""
        Accessible.role: Accessible.StaticText
        Accessible.name: root.footerNotice
        Label { id: noticeText; anchors.centerIn: parent; text: root.footerNotice; color: "white"; font.pixelSize: 22 }
    }
    Rectangle {
        z: 1200
        visible: speechCaption.text !== ""
        anchors.fill: parent
        color: root.deckSurface
        MouseArea { anchors.fill: parent }
        Column {
            anchors.centerIn: parent
            width: parent.width - 96
            spacing: 18
            Label {
                width: parent.width; horizontalAlignment: Text.AlignHCenter
                text: "덩다리 GPT"; font.bold: true; font.pixelSize: 42
            }
            Label {
                width: parent.width; horizontalAlignment: Text.AlignHCenter
                text: (root.hub.broadcast_subtitle || {}).status || ""
                color: "#1769d1"; font.bold: true; font.pixelSize: 29
            }
            Label {
                id: speechCaption
                width: parent.width; horizontalAlignment: Text.AlignHCenter
                text: (root.hub.broadcast_subtitle || {}).text || ""
                textFormat: Text.PlainText; wrapMode: Text.Wrap
                color: "#4e5968"; font.pixelSize: 26
            }
        }
    }
    Item {
        id: footer
        visible: root.page === ""
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 48 }
        height: 90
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
                model: root.screenNames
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
                Label {
                    width: parent.width; wrapMode: Text.WordWrap; font.pixelSize: 23
                    color: root.shutdownAt ? "#3182f6" : "#4e5968"
                    text: !root.pcConnected ? "PC 연결을 확인해 주세요"
                        : root.shutdownAt ? Qt.formatTime(new Date(root.shutdownAt), "h:mm AP") + "에 종료 예약됨 · " + Math.max(0, Math.ceil((root.shutdownAt - root.clock.getTime()) / 60000)) + "분 남음"
                        : "종료 시점을 고른 뒤 아래에서 실행해 주세요"
                }
                Repeater {
                    model: [0, 15, 30, 60]
                    delegate: RowButton {
                        required property int modelData
                        label: modelData ? modelData + "분 뒤 종료" : "지금 종료"
                        detail: root.shutdownMinutes === modelData ? "선택됨" : ""
                        onActivated: root.shutdownMinutes = modelData
                    }
                }
                RowButton {
                    label: root.shutdownMinutes ? root.shutdownMinutes + "분 뒤 종료 예약" : "지금 종료"
                    enabled: root.pcConnected && !root.powerBusy
                    opacity: enabled ? 1 : 0.45
                    color: "#e8f3ff"
                    onActivated: root.powerCall({minutes: root.shutdownMinutes})
                }
                RowButton {
                    visible: root.shutdownAt > 0
                    label: "종료 예약 취소"
                    enabled: !root.powerBusy
                    onActivated: root.powerCall({cancel: true})
                }
                RowButton { label: "닫기"; onActivated: root.powerSheet = false }
            }
        }
    }
    Rectangle {
        anchors.fill: parent; z: 21; visible: root.saver; color: "#000000"
        Column {
            id: saverContent
            width: Math.min(parent.width - 64, 480)
            spacing: 8
            x: 32 + (root.clockSlot % 3) * (parent.width - width - 64) / 2
            y: 72 + Math.floor(root.clockSlot / 3) * (parent.height - height - 144) / 2
            Behavior on x { enabled: root.saver; NumberAnimation { duration: 650; easing.type: Easing.InOutCubic } }
            Behavior on y { enabled: root.saver; NumberAnimation { duration: 650; easing.type: Easing.InOutCubic } }
            Label {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: Qt.formatTime(root.clock, "HH:mm")
                font.pixelSize: Math.min(116, width / 4)
                font.family: "Noto Sans CJK KR"
                font.weight: Font.DemiBold
                font.letterSpacing: -2
                color: "#f2f4f6"
            }
            Label {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                text: root.clock.toLocaleDateString(Qt.locale("ko_KR"), "M월 d일 dddd")
                font.family: "Noto Sans CJK KR"
                font.pixelSize: 30
                color: "#d1d6de"
            }
            Label {
                width: parent.width
                horizontalAlignment: Text.AlignHCenter
                visible: text.length > 0
                text: root.saverWeather
                font.family: "Noto Sans CJK KR"
                font.pixelSize: 24
                color: "#b0b8c1"
            }
        }
        TapHandler {
            acceptedButtons: Qt.AllButtons
            gesturePolicy: TapHandler.ReleaseWithinBounds
            onTapped: root.saver = false
        }
    }
}
