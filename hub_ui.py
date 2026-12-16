"""Loopback-only UI adapter for the new hub's local control socket."""
import array
from collections import deque
import base64
import json
import math
import tempfile
import os
import socket
import subprocess
import threading
import re
import urllib.request
import urllib.parse
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path

SOCKET = Path.home() / ".local/state/tossfront-hub/runtime/tossfront-hub.sock"
DECK_FILE = Path.home() / ".local/state/toss-debian-launcher/deck.json"
UI_VERSION = "@TOSSFRONT_UI_VERSION@"
ADDRESS = ("127.0.0.1", 47821)
state = {"event": "", "candidate": None}
hub_deck = {"ha": {"ok": False, "states": {}}}
images = {}
lock = threading.Lock()
volumes = {}
power = {}
metric_history = {}
minimap_frames = {}
peer_versions = {}
updater = {"current": None, "latest": None, "status": "idle"}

def wire():
    s = socket.socket(socket.AF_UNIX)
    s.connect(str(SOCKET))
    return s

def watch():
    while True:
        try:
            info = request({"op":"info"}, "info")
            with lock:
                version = info.get("version")
                if version != updater["current"]:
                    updater.update(current=version, latest=None, status="current" if updater["latest"] == version else "idle", deadline=None)
            with wire() as s, s.makefile("rb") as stream:
                for line in stream:
                    event = json.loads(line)
                    kind = event.get("event")
                    with lock:
                        if kind == "peer_version":
                            peer_versions[event["fingerprint"]] = event["version"]
                        if kind == "pair_code":
                            state["candidate"] = {k:event.get(k) for k in ("name","code")}
                        elif kind == "update_available":
                            if updater["status"] != "installing":
                                updater.update(current=event.get("current"), latest=event.get("latest"), status="available")
                        elif kind == "updating":
                            updater.update(latest=event.get("version"), status="installing", deadline=time.monotonic() + 300)
                        elif kind == "update_failed":
                            updater.update(status="install_error", deadline=None)
                        elif kind == "power":
                            at = event.get("shutdown_at")
                            power[event["fingerprint"]] = at if type(at) is int else None
                        elif kind == "volume":
                            level, muted = event.get("level"), event.get("muted")
                            if type(level) is int and 0 <= level <= 100 and type(muted) is bool:
                                volumes[event["fingerprint"]] = {"level": level, "muted": muted}
                        elif kind == "minimap":
                            png = event.get("png")
                            if isinstance(png, str) and len(png) <= 420000 and re.fullmatch(r"[A-Za-z0-9+/=]+", png):
                                minimap_frames[event["fingerprint"]] = (time.monotonic(), png, True, event.get("fps"))
                            elif png is None:
                                minimap_frames.pop(event["fingerprint"], None)
                        elif kind == "metrics":
                            m = event.get("metrics", {})
                            def percent(value):
                                return min(100, max(0, value)) if type(value) in (int, float) else None
                            used, total = m.get("ram_used"), m.get("ram_total")
                            ram = percent(100 * used / total) if type(used) is int and type(total) is int and total > 0 else None
                            samples = metric_history.setdefault(event["fingerprint"], [])
                            fps = m.get("fps")
                            foreground = m.get("foreground")
                            png = m.get("minimap_png")
                            frame = png or m.get("minimap_bmp")
                            if isinstance(foreground, str) and foreground.lower() == "wow.exe" and isinstance(frame, str) and len(frame) <= (420000 if png else 66000) and re.fullmatch(r"[A-Za-z0-9+/=]+", frame):
                                minimap_frames[event["fingerprint"]] = (time.monotonic(), frame, bool(png), None)
                            elif not isinstance(foreground, str) or foreground.lower() != "wow.exe":
                                minimap_frames.pop(event["fingerprint"], None)
                            running = m.get("running_profiles")
                            if samples and samples[-1].get("foreground") != foreground:
                                for sample in samples:
                                    sample["fps"] = None
                            samples.append({"cpu": percent(m.get("cpu")), "gpu": percent(m.get("gpu")), "ram": ram,
                                            "fps": fps if type(fps) in (int, float) and 0 < fps < float("inf") else None,
                                            "foreground": foreground if isinstance(foreground, str) else None,
                                            "running_profiles": [x for x in running if isinstance(x, str)] if isinstance(running, list) else None})
                            del samples[:-30]
                        elif kind == "disconnected":
                            minimap_frames.pop(event.get("fingerprint"), None)
                            peer_versions.pop(event.get("fingerprint"), None)
                            volumes.pop(event.get("fingerprint"), None)
                            power.pop(event.get("fingerprint"), None)
                            metric_history.pop(event.get("fingerprint"), None)
                        elif kind in ("pair_done","pair_failed"):
                            state.update(event=kind,candidate=None)
                        elif kind == "ha_states":
                            hub_deck["ha"] = {"ok": event.get("ok") is True, "states": event.get("states") or {}}
        except (OSError, ValueError):
            pass
        with lock:
            state["candidate"] = None
            volumes.clear()
            power.clear()
            metric_history.clear()
            minimap_frames.clear()
            peer_versions.clear()
        time.sleep(1)

def request(msg, expected, timeout=2):
    with wire() as s, s.makefile("rb") as stream:
        s.settimeout(timeout)
        s.sendall(json.dumps(msg).encode()+b"\n")
        if not expected:
            return {}
        for line in stream:
            value = json.loads(line)
            events = (expected,) if isinstance(expected, str) else expected
            if value.get("event") in (*events, "error"):
                return value
    raise OSError("hub not responding")

def check_update(install=False):
    ready_to_install = False
    try:
        result = request({"op":"update_check"}, "update", timeout=20)
        if result.get("event") != "update":
            raise OSError("Release check failed")
        with lock:
            if updater["status"] != "installing":
                updater.update(current=result["current"], latest=result.get("latest"),
                               status="available" if result["available"] else "current")
                ready_to_install = install and result["available"]
    except (OSError, ValueError, KeyError):
        with lock:
            if updater["status"] != "installing":
                updater["status"] = "error"
    if ready_to_install:
        try:
            start_update_install()
        except OSError:
            pass

def start_update_check(install=False):
    with lock:
        if updater["status"] in ("checking", "installing"):
            return False
        updater["status"] = "checking"
    threading.Thread(target=check_update,args=(install,),daemon=True).start()
    return True

def expire_update_install():
    with lock:
        if (updater["status"] == "installing"
                and updater.get("deadline") is not None
                and time.monotonic() >= updater["deadline"]):
            updater.update(status="install_error", deadline=None)


def start_update_install():
    with lock:
        if updater["status"] not in ("available", "install_error") or not updater["latest"]:
            return False
        updater.update(status="installing", deadline=time.monotonic() + 420)
    try:
        reply = request({"op":"update_apply"}, ("updating", "update_failed"), timeout=135)
        if reply.get("event") != "updating":
            raise OSError("Receiver did not start installation")
        return True
    except OSError:
        with lock:
            if updater["status"] == "installing":
                updater.update(status="install_error", deadline=None)
        raise


def clean_deck(data):
    if not isinstance(data, list) or len(data) != 15:
        raise ValueError("Expected 15 slots")
    for slot in data:
        if slot is None:
            continue
        if not isinstance(slot, dict) or set(slot) != {"label", "command", "icon"}:
            raise ValueError("Invalid slot")
        if any(not isinstance(slot[k], str) or not 1 <= len(slot[k].strip()) <= 48
               or any(ord(c) < 32 for c in slot[k]) for k in ("label", "command")):
            raise ValueError("Invalid text")
        if slot["icon"] not in ("app", "game", "work", "web"):
            raise ValueError("Invalid icon")
    return data

def load_deck():
    try:
        return clean_deck(json.loads(DECK_FILE.read_text()))
    except FileNotFoundError:
        return [None] * 15

def save_deck(data):
    data = clean_deck(data)
    DECK_FILE.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    pending = DECK_FILE.with_suffix(".pending")
    pending.write_text(json.dumps(data, ensure_ascii=False))
    pending.replace(DECK_FILE)

def run_named(target, name):
    return command_result(target, {"kind":"run", "name":name})

def command_result(target, action):
    # 명령을 보내고 PC의 실행 결과까지 기다린다 / Send a command and wait for the PC's result
    with wire() as s, s.makefile("rb") as stream:
        s.settimeout(6)
        s.sendall(json.dumps({"op":"command", "target":target, "action":action}).encode() + b"\n")
        command_id = None
        for line in stream:
            event = json.loads(line)
            if event.get("event") == "sent":
                command_id = event["id"]
            elif event.get("event") == "error":
                return False
            elif event.get("event") == "result" and event.get("id") == command_id:
                return event.get("ok") is True
    return False

def hub_layout():
    # Fetch the current layout even if the event stream missed a deck_changed notification.
    try:
        return request({"op":"get_deck"},"deck").get("layout")
    except (OSError, ValueError):
        return None

def hub_layout_saved():
    if "TOSSFRONT_HUB_HOME" in os.environ:
        config_home = Path(os.environ["TOSSFRONT_HUB_HOME"])
    else:
        xdg = Path(os.environ.get("XDG_CONFIG_HOME", ""))
        config_home = (xdg if xdg.is_absolute() else Path.home() / ".config") / "tossfront-hub"
    return (config_home / "deck/layout.json").is_file()

def external_mouse():
    for entry in Path("/sys/class/input").glob("event*"):
        try:
            props = subprocess.check_output(["udevadm","info","-q","property","-p",str(entry)], timeout=1, stderr=subprocess.DEVNULL).decode().splitlines()
            path = str(entry.resolve())
            if "ID_INPUT_MOUSE=1" in props and "ID_INPUT_TOUCHSCREEN=1" not in props and (
                "ID_BUS=usb" in props or "ID_BUS=bluetooth" in props or "/bluetooth/" in path or "/0005:" in path
            ):
                return True
        except (OSError, subprocess.SubprocessError):
            continue
    return False

class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None

def config_directory():
    return Path(os.environ.get("TOSSFRONT_HUB_HOME") or
                (Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "tossfront-hub"))

def device_name():
    try:
        return json.loads((config_directory() / "hub.json").read_text()).get("name") or "토스프론트"
    except (OSError, ValueError, AttributeError):
        return "토스프론트"


def save_device_name(name):
    if not isinstance(name, str) or not 1 <= len(name.strip()) <= 32 or not name.strip().isprintable():
        raise ValueError("invalid device name")
    path = config_directory() / "hub.json"
    settings = json.loads(path.read_text()) if path.exists() else {}
    settings["name"] = name.strip()
    with tempfile.NamedTemporaryFile(mode="w", dir=path.parent, delete=False) as temp:
        json.dump(settings, temp, ensure_ascii=False)
    os.replace(temp.name, path)
    return settings["name"]


def current_broadcast_subtitle():
    path = Path.home() / ".local/state/tossfront-desktop/broadcast-subtitle"
    try:
        value = json.loads(path.read_text(encoding="utf-8"))
        if value["expires"] > time.time():
            return {"text": value["text"][:300], "status": value["status"]}
    except (OSError, ValueError, KeyError, TypeError):
        pass
    return {}



def broadcast_volume():
    try:
        level = int((config_directory() / "broadcast-volume").read_text())
        return level if 0 <= level <= 100 else 50
    except (OSError, ValueError):
        return 50


def save_broadcast_volume(level):
    if type(level) is not int or not 0 <= level <= 100:
        raise ValueError("invalid broadcast volume")
    directory = config_directory()
    with tempfile.NamedTemporaryFile(mode="w", dir=directory, delete=False) as temp:
        temp.write(str(level))
    os.replace(temp.name, directory / "broadcast-volume")
    return level


def ask_home_assistant(message, conversation_id):
    directory = config_directory()
    origin = json.loads((directory / "ha.json").read_text())["url"].rstrip("/")
    parsed = urllib.parse.urlsplit(origin)
    if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password or parsed.path or parsed.query or parsed.fragment:
        raise ValueError("HTTPS Home Assistant origin required")
    token = (directory / "ha-token").read_text().strip()
    data = {"agent_id": "conversation.deongdari_gpt", "language": "ko", "text": message}
    if conversation_id:
        data["conversation_id"] = conversation_id
    request = urllib.request.Request(origin + "/api/conversation/process", data=json.dumps(data).encode(),
                                     headers={"Authorization": "Bearer " + token, "Content-Type": "application/json"})
    with urllib.request.build_opener(NoRedirect).open(request, timeout=90) as response:
        result = json.loads(response.read(65537))
    if result["response"].get("response_type") == "error":
        raise ValueError("assistant returned an error")
    answer = result["response"]["speech"]["plain"]["speech"]
    spoken = " ".join(answer.split())
    speech_queued = False
    if spoken:
        if len(spoken) > 300:
            spoken = spoken[:299].rstrip() + "…"
        payload = {"target": "2", "message": spoken}
        speech = urllib.request.Request(origin + "/api/services/script/tossfront_announce",
                                         data=json.dumps(payload).encode(), headers=dict(request.header_items()))
        try:
            with urllib.request.build_opener(NoRedirect).open(speech, timeout=8):
                speech_queued = True
        except OSError:
            pass  # Preserve the displayed answer when speech is unavailable.
    return {"answer": answer, "conversation_id": result.get("conversation_id"), "speech_queued": speech_queued}


class NoVoiceDetected(ValueError):
    pass


class VoiceCancelled(ValueError):
    pass


class VoiceRecognitionFailed(ValueError):
    pass


def capture_until_silence(source, chunk_size=1920, max_frames=300, cancelled=None, meter=None,
                          wait_frames=1250, detector=None, frame_ms=20):
    pre_roll = deque(maxlen=math.ceil(240 / frame_ms))
    calibration = []
    chunks = []
    loud = quiet = 0
    noise = 60.0
    for index in range(wait_frames + max_frames):
        if cancelled is not None and cancelled.is_set():
            raise VoiceCancelled()
        chunk = source.read(chunk_size)
        if len(chunk) != chunk_size:
            break
        samples = array.array("h", chunk)
        rms = math.sqrt(sum(x * x for x in samples) / len(samples))
        if meter is not None:
            level = min(100, int(100 * math.sqrt(rms / 2500)))
            meter["level"] = max(level, int(meter["level"] * 0.88))
        probability = detector(chunk) if detector is not None else None
        if not chunks:
            pre_roll.append(chunk)
            if probability is not None:
                loud = loud + 1 if probability >= 0.55 else 0
                if loud >= 3:
                    chunks.extend(pre_roll)
                if not chunks and index + 1 >= wait_frames:
                    break
                continue
            if index < 8:  # Calibrate from the quietest half of the first 160 ms.
                calibration.append(rms)
                ranked = sorted(calibration)
                noise = max(35, ranked[(len(ranked) - 1) // 2])
            else:
                if rms >= max(120, noise * 1.9 + 25):
                    loud += 1
                    if loud >= 5:
                        chunks.extend(pre_roll)
                else:
                    loud = 0
                    noise = noise * 0.92 + rms * 0.08
            if not chunks and index + 1 >= wait_frames:
                break
            continue
        chunks.append(chunk)
        silent = probability < 0.35 if probability is not None else rms < max(85, noise * 1.45 + 15)
        quiet = quiet + 1 if silent else 0
        if len(chunks) >= max_frames or quiet >= math.ceil(660 / frame_ms):
            break
    if not chunks:
        raise NoVoiceDetected("no speech detected")
    return b"".join(chunks)


def record_voice(device, cancelled=None, meter=None, vad="level"):
    options = {}
    if vad == "silero":
        import audioop
        from pysilero_vad import SileroVoiceActivityDetector

        model = SileroVoiceActivityDetector()
        resample_state = None

        def speech_probability(raw):
            nonlocal resample_state
            pcm, resample_state = audioop.ratecv(raw, 2, 1, 48000, 16000, resample_state)
            return model(pcm)

        # Silero takes 512 mono samples at 16 kHz (32 ms).
        options = dict(chunk_size=3072, max_frames=187, wait_frames=781,
                       detector=speech_probability, frame_ms=32)
    with subprocess.Popen(
        ["arecord", "-q", "-D", device, "-t", "raw", "-f", "S16_LE", "-c", "1",
         "-r", "48000", "-d", "32", "-B", "80000", "-F", "20000"],
        stdout=subprocess.PIPE, stderr=subprocess.DEVNULL
    ) as capture:
        watchdog = threading.Timer(34, capture.kill)
        watchdog.start()
        try:
            return capture_until_silence(capture.stdout, cancelled=cancelled, meter=meter, **options)
        finally:
            watchdog.cancel()
            if capture.poll() is None:
                capture.terminate()
            try:
                capture.wait(timeout=2)
            except subprocess.TimeoutExpired:
                capture.kill()
                capture.wait()


def ask_voice_assistant(conversation_id, cancelled, meter):
    import websocket

    directory = config_directory()
    config = json.loads((directory / "ha.json").read_text())
    origin = config["url"].rstrip("/")
    parsed = urllib.parse.urlsplit(origin)
    if parsed.scheme != "https" or not parsed.hostname or parsed.username or parsed.password or parsed.path or parsed.query or parsed.fragment:
        raise ValueError("HTTPS Home Assistant origin required")
    token = (directory / "ha-token").read_text().strip()
    capture_card = config.get("assist_capture_card")
    capture_gain = config.get("assist_capture_gain")
    if capture_card and type(capture_gain) is int and 0 <= capture_gain <= 100:
        subprocess.run(["amixer", "-c", capture_card, "sset", "Mic", f"{capture_gain}%", "cap"],
                       timeout=3, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    meter["phase"] = "listening"
    pcm = record_voice(config["assist_capture_device"], cancelled, meter, config.get("assist_vad", "level"))
    meter.update(phase="processing", level=0)
    pcm = subprocess.run(
        ["ffmpeg", "-nostdin", "-v", "error", "-f", "s16le", "-ar", "48000", "-ac", "1",
         "-i", "pipe:0", "-ar", "16000", "-f", "s16le", "pipe:1"],
        input=pcm, capture_output=True, timeout=5, check=True).stdout
    request = {"id": 1, "type": "assist_pipeline/run", "pipeline": config["assist_pipeline"],
               "start_stage": "stt", "end_stage": "tts", "input": {"sample_rate": 16000}, "timeout": 75}
    if conversation_id:
        request["conversation_id"] = conversation_id
    if cancelled.is_set():
        raise VoiceCancelled()
    try:
        result = run_voice_pipeline(websocket, origin, token, request, pcm)
    except websocket.WebSocketException as exc:
        raise ValueError("HA voice connection failed") from exc
    if cancelled.is_set():
        raise VoiceCancelled()
    audio_path = result.pop("audio_path", None)
    result["speech_queued"] = False
    if audio_path and re.fullmatch(r"/api/tts_proxy/[A-Za-z0-9_.-]+", audio_path):
        try:
            with urllib.request.build_opener(NoRedirect).open(origin + audio_path, timeout=12) as response:
                audio = response.read(2_000_001)
            if not 0 < len(audio) <= 2_000_000:
                raise ValueError("invalid TTS audio length")
            meter["phase"] = "speaking"
            subprocess.run([str(Path.home() / ".local/bin/front2-announce")],
                           env={**os.environ, "SSH_ORIGINAL_COMMAND": "announce"},
                           input=audio, timeout=50, check=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
            result["speech_queued"] = True
        except (OSError, ValueError, subprocess.SubprocessError):
            pass  # Keep the on-screen reply if speaker playback is unavailable.
    return result


def run_voice_pipeline(websocket, origin, token, request, pcm):
    ws = websocket.create_connection("wss://" + urllib.parse.urlsplit(origin).netloc + "/api/websocket",
                                     timeout=80, redirect_limit=0)
    try:
        def receive():
            return json.loads(ws.recv())

        if receive()["type"] != "auth_required":
            raise ValueError("unexpected HA greeting")
        ws.send(json.dumps({"type": "auth", "access_token": token}))
        if receive()["type"] != "auth_ok":
            raise ValueError("HA authentication failed")
        ws.send(json.dumps(request))
        result = {}
        while True:
            msg = receive()
            if msg.get("type") == "result" and not msg.get("success"):
                raise ValueError("HA did not start Assist")
            if msg.get("type") != "event":
                continue
            event = msg["event"]
            kind = event["type"]
            data = event.get("data") or {}
            if kind == "run-start":
                handler = bytes([data["runner_data"]["stt_binary_handler_id"]])
                for offset in range(0, len(pcm), 3200):
                    ws.send_binary(handler + pcm[offset:offset + 3200])
                ws.send_binary(handler)
            elif kind == "stt-end":
                result["question"] = data["stt_output"]["text"]
            elif kind == "intent-end":
                output = data["intent_output"]
                result["answer"] = output["response"]["speech"]["plain"]["speech"]
                result["conversation_id"] = output.get("conversation_id")
            elif kind == "tts-end":
                result["audio_path"] = data["tts_output"]["url"]
            elif kind == "error":
                if data.get("code") == "stt-no-text-recognized":
                    raise NoVoiceDetected("no text recognized")
                if str(data.get("code", "")).startswith("stt-"):
                    raise VoiceRecognitionFailed()
                raise ValueError("HA Assist failed")
            elif kind == "run-end":
                if not result.get("question"):
                    raise NoVoiceDetected()
                if not result.get("answer"):
                    raise ValueError("HA returned no answer")
                return result
    finally:
        ws.close()



voice_lock = threading.Lock()
active_voice = {}

BACKLIGHT = Path("/sys/class/backlight/backlight")
auto_lock = threading.Lock()
auto_wake = threading.Event()
auto_state = {"entity": "", "sensors": [], "lux": None, "status": "off"}

def lux_sensors(states):
    return sorted(({"id": item["entity_id"],
                    "name": item["attributes"].get("friendly_name") or item["entity_id"],
                    "state": item["state"]}
                   for item in states if item["entity_id"].startswith("sensor.")
                   and str(item["attributes"].get("unit_of_measurement") or "").lower() in ("lx", "lux")),
                  key=lambda item: (item["name"], item["id"]))

def brightness_target(lux, maximum):
    if not math.isfinite(lux) or lux < 0 or maximum < 1:
        raise ValueError("invalid brightness input")
    ratio = 0.18 + 0.62 * min(1, math.log1p(lux / 8) / math.log1p(500 / 8))
    return max(1, round(maximum * ratio))

def auto_refresh():
    directory = config_directory()
    while True:
        auto_wake.clear()
        try:
            settings = json.loads((directory / "ha.json").read_text())
            url = settings["url"].rstrip("/")
            if urllib.parse.urlsplit(url).scheme not in ("http", "https"):
                raise ValueError("invalid HA URL")
            token = (directory / "ha-token").read_text().strip()
            req = urllib.request.Request(url + "/api/states", headers={"Authorization": "Bearer " + token})
            with urllib.request.build_opener(NoRedirect).open(req, timeout=5) as response:
                sensors = lux_sensors(json.load(response))
        except (OSError, ValueError, KeyError, TypeError, AttributeError):
            sensors = None
        with auto_lock:
            selected = auto_state["entity"] if auto_state.get("enabled") else ""
            if sensors is not None:
                auto_state["sensors"] = [{"id": item["id"], "name": item["name"]} for item in sensors]
            auto_state.update(lux=None, status="off" if not selected else "waiting")
            if selected and sensors is not None:
                reading = next((item["state"] for item in sensors if item["id"] == selected), None)
                try:
                    lux = float(reading)
                    maximum = int((BACKLIGHT / "max_brightness").read_text())
                    target = brightness_target(lux, maximum)
                except (OSError, ValueError, TypeError):
                    pass  # Leave physical brightness unchanged on stale or invalid readings.
                else:
                    try:
                        path = BACKLIGHT / "brightness"
                        if not os.access(path, os.W_OK):
                            raise PermissionError()
                        if abs(int(path.read_text()) - target) >= max(1, round(maximum * 0.03)):
                            path.write_text(str(target))
                        auto_state.update(lux=lux, status="active")
                    except (OSError, ValueError):
                        auto_state.update(lux=lux, status="permission")
        auto_wake.wait(45)

def brightness_settings(data):
    with auto_lock:
        if not isinstance(data, dict):
            return False
        if set(data) == {"level"}:
            level = data["level"]
            if auto_state.get("enabled") or type(level) is not int or not 0 <= level <= 100:
                return False
            maximum = int((BACKLIGHT / "max_brightness").read_text())
            (BACKLIGHT / "brightness").write_text(str(max(1, round(maximum * (0.10 + 0.90 * level / 100)))))
            return True
        if set(data) != {"enabled"} or type(data["enabled"]) is not bool:
            return False
        entity = auto_state["entity"]
        enabled = data["enabled"]
        if enabled and not entity:
            return False
        directory = config_directory()
        with tempfile.NamedTemporaryFile(mode="w", dir=directory, delete=False) as temp:
            json.dump({"entity": entity, "enabled": enabled}, temp)
        os.replace(temp.name, directory / "auto-brightness.json")
        auto_state.update(enabled=enabled, lux=None, status="waiting" if enabled else "off")
    auto_wake.set()
    return True

def current_brightness():
    try:
        maximum = int((BACKLIGHT / "max_brightness").read_text())
        level = int((BACKLIGHT / "brightness").read_text())
        return min(100, max(0, round((level / maximum - 0.10) / 0.90 * 100)))
    except (OSError, ValueError, ZeroDivisionError):
        return None

immich_cache = {}
immich_lock = threading.Lock()
album_id = re.compile(r"[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}")

def immich_photo(album):
    directory = Path(os.environ.get("TOSSFRONT_HUB_HOME") or
                     (Path(os.environ.get("XDG_CONFIG_HOME") or Path.home() / ".config") / "tossfront-hub"))
    settings = directory / "immich.json"
    stamp = settings.stat().st_mtime_ns
    with immich_lock:
        cached = immich_cache.get(album)
        if cached and cached[0] == stamp and time.monotonic() - cached[1] < 30:
            return cached[2:]
        config = json.loads(settings.read_text())
        origin = urllib.parse.urlsplit(config["url"])
        if origin.scheme != "https" or not origin.hostname or origin.username or origin.password or origin.path or origin.query or origin.fragment:
            raise ValueError("invalid Immich origin")
        opener = urllib.request.build_opener(NoRedirect)
        def get(path, limit):
            req = urllib.request.Request(config["url"] + path, headers={"x-api-key":config["api_key"]})
            with opener.open(req, timeout=5) as response:
                data = response.read(limit + 1)
                if len(data) > limit:
                    raise ValueError("Immich response too large")
                return response.headers.get_content_type(), data
        _, raw = get("/api/albums/" + album, 12 * 1024 * 1024)
        assets = json.loads(raw).get("assets", [])
        photos = [a for a in assets if a.get("type") == "IMAGE" and album_id.fullmatch(a.get("id", ""))]
        if not photos:
            raise ValueError("album contains no images")
        newest = max(photos, key=lambda a: a.get("fileCreatedAt", ""))
        mime, photo = get("/api/assets/" + newest["id"] + "/thumbnail?size=preview", 5 * 1024 * 1024)
        if mime not in ("image/jpeg", "image/png", "image/webp"):
            raise ValueError("unsupported image")
        if len(immich_cache) >= 8:
            immich_cache.clear()
        immich_cache[album] = (stamp, time.monotonic(), mime, photo)
        return mime, photo

class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def respond(self, code, value):
        self.send_response(code)
        self.send_header("Content-Type","application/json")
        self.send_header("Cache-Control","no-store")
        self.end_headers()
        self.wfile.write(json.dumps(value).encode())

    def allowed(self):
        return self.headers.get("Host") == "127.0.0.1:47821" and self.headers.get("X-Toss-Launcher") == "hub-ui"

    def image(self, sha):
        # QML Image는 헤더를 못 붙여 Host만 확인. 이미지는 비밀 정보가 아님
        # QML Image cannot send headers, so only Host is checked; key images are not secret
        if self.headers.get("Host") != "127.0.0.1:47821" or len(sha) != 64 or any(c not in "0123456789abcdef" for c in sha):
            return self.respond(403,{})
        try:
            data = images.get(sha)
            if data is None:
                reply = request({"op":"get_image","sha":sha},"image")
                if reply.get("event") != "image":
                    return self.respond(404,{})
                data = base64.b64decode(reply["data"])
                if len(images) > 200:
                    images.clear()
                images[sha] = data
            self.send_response(200)
            self.send_header("Content-Type","image/png")
            self.send_header("Cache-Control","max-age=31536000, immutable")
            self.end_headers()
            self.wfile.write(data)
        except (OSError, ValueError, KeyError):
            self.respond(503,{})

    def matching_version(self):
        version = request({"op": "info"}, "info").get("version")
        return UI_VERSION.startswith("@") or version == UI_VERSION

    def do_GET(self):
        if self.path.startswith("/immich/"):
            album = urllib.parse.urlsplit(self.path).path.removeprefix("/immich/")
            if self.headers.get("Host") != "127.0.0.1:47821" or not album_id.fullmatch(album):
                return self.respond(403, {})
            try:
                mime, photo = immich_photo(album)
                self.send_response(200)
                self.send_header("Content-Type", mime)
                self.send_header("Cache-Control", "no-store")
                self.end_headers()
                self.wfile.write(photo)
            except (OSError, ValueError, KeyError):
                return self.respond(503, {})
            return
        if self.path.startswith("/img/"):
            return self.image(self.path[5:])
        if self.allowed() and self.path == "/assistant-voice-level":
            active = next(iter(tuple(active_voice.values())), None)
            return self.respond(200, dict(active[1]) if active else {"phase": "idle", "level": 0})
        if self.allowed() and self.path == "/health":
            try:
                healthy = self.matching_version() and request({"op": "list"}, "paired").get("event") == "paired"
            except (OSError, ValueError):
                healthy = False
            return self.respond(200 if healthy else 503, {"ok": healthy})
        if self.allowed() and self.path == "/minimap":
            try:
                devices = request({"op": "list"}, "paired").get("connected", [])
                with lock:
                    frame = minimap_frames.get(devices[0]) if len(devices) == 1 else None
                return self.respond(200, {"png": frame[1] if frame and frame[2] and time.monotonic() - frame[0] < 4 else None, "fps": frame[3] if frame else None})
            except (OSError, ValueError):
                return self.respond(503, {})
        if not self.allowed() or self.path != "/state":
            return self.respond(403,{})
        try:
            if not self.matching_version():
                return self.respond(409, {"error": "업데이트 적용 중"})
            expire_update_install()
            value = request({"op":"list"},"paired")
            with lock:
                value.update(state)
                value["update"] = {k: updater[k] for k in ("current", "latest", "status")}
                devices = value.get("connected", [])
                value["update_notice"] = "수신기 또는 PC 커넥터 업데이트가 필요해요" if any(peer_versions.get(peer) not in (None, updater["current"]) for peer in devices) else ""
                value["volume"] = volumes.get(devices[0]) if len(devices) == 1 else None
                value["shutdown_at"] = power.get(devices[0]) if len(devices) == 1 else None
                value["metrics"] = list(metric_history.get(devices[0], ())) if len(devices) == 1 else []
                frame = minimap_frames.get(devices[0]) if len(devices) == 1 else None
                value["minimap_bmp"] = frame[1] if frame and not frame[2] and time.monotonic() - frame[0] < 4 else None
                value["minimap_png"] = frame[1] if frame and frame[2] and time.monotonic() - frame[0] < 4 else None
            value["device_name"] = device_name()
            value["deck"] = load_deck()
            value["layout"] = hub_layout()
            value["layout_saved"] = hub_layout_saved()
            with lock:
                value["ha"] = hub_deck["ha"]
            value["wifi"] = any((d / "carrier").read_text().strip() == "1" for d in Path("/sys/class/net").glob("wl*") if (d / "operstate").read_text().strip() == "up")
            value["bluetooth"] = any(Path("/sys/class/bluetooth").glob("hci*"))
            value["external_mouse"] = external_mouse()
            with auto_lock:
                value["broadcast_volume"] = broadcast_volume()
                value["broadcast_subtitle"] = current_broadcast_subtitle()
                value["auto_brightness"] = {**auto_state, "level": current_brightness()}
            self.respond(200,value)
            if self.headers.get("X-Toss-Screen") == "qml" and not self.server.screen_seen.is_set():
                self.server.screen_seen.set()
                print("QML GET /state HTTP 200", flush=True)
        except (OSError, ValueError):
            self.respond(503,{})

    def do_POST(self):
        if not self.allowed() or self.path not in ("/open","/close","/decide","/volume","/deck","/deck-run","/update-check","/update-install","/press","/power","/auto-brightness","/move-key","/assistant","/assistant-voice","/assistant-voice-stop","/assistant-keyboard","/broadcast-volume","/device-name"):
            return self.respond(403,{})
        try:
            if not self.matching_version():
                return self.respond(409, {"error": "업데이트 적용 중"})
            if self.path == "/device-name":
                size = int(self.headers.get("Content-Length", "0"))
                if not 1 <= size <= 512:
                    return self.respond(400, {})
                payload = json.loads(self.rfile.read(size))
                if not isinstance(payload, dict):
                    return self.respond(400, {})
                try:
                    name = save_device_name(payload.get("name"))
                except ValueError:
                    return self.respond(400, {})
                return self.respond(200, {"name": name})
            if self.path == "/broadcast-volume":
                size = int(self.headers.get("Content-Length", "0"))
                if not 1 <= size <= 128:
                    return self.respond(400, {})
                payload = json.loads(self.rfile.read(size))
                if not isinstance(payload, dict):
                    return self.respond(400, {})
                try:
                    level = save_broadcast_volume(payload.get("level"))
                except ValueError:
                    return self.respond(400, {})
                return self.respond(200, {"level": level})
            if self.path == "/assistant-keyboard":
                subprocess.Popen(["onboard"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                return self.respond(202, {})
            if self.path in ("/assistant-voice", "/assistant-voice-stop"):
                size = int(self.headers.get("Content-Length", "0"))
                if not 1 <= size <= 512:
                    return self.respond(400, {})
                payload = json.loads(self.rfile.read(size))
                session = payload.get("conversation_id", "") if isinstance(payload, dict) else None
                key = payload.get("capture_id") if isinstance(payload, dict) else None
                if not isinstance(session, str) or len(session) > 128 or not isinstance(key, str) or not re.fullmatch(r"[0-9-]{1,36}", key):
                    return self.respond(400, {})
                if self.path == "/assistant-voice-stop":
                    stop = active_voice.get(key)
                    if stop is not None:
                        stop[0].set()
                    return self.respond(200, {})
                if not voice_lock.acquire(blocking=False):
                    return self.respond(409, {})
                cancelled = threading.Event()
                meter = {"phase": "idle", "level": 0}
                active_voice[key] = (cancelled, meter)
                try:
                    result = ask_voice_assistant(session, cancelled, meter)
                except VoiceCancelled:
                    return self.respond(204, {})
                except NoVoiceDetected:
                    return self.respond(422, {"error": "말소리가 들리지 않았어요. 마이크 가까이에서 다시 말해 주세요."})
                except VoiceRecognitionFailed:
                    return self.respond(502, {"error": "음성 인식에 오류가 났어요. 중앙 마이크를 눌러 다시 말해 주세요."})
                except (OSError, ValueError, KeyError, TypeError, ImportError, subprocess.SubprocessError):
                    return self.respond(502, {"error": "마이크 또는 음성 비서 연결을 확인해 주세요."})
                finally:
                    active_voice.pop(key, None)
                    voice_lock.release()
                return self.respond(200, result)
            if self.path == "/assistant":
                size = int(self.headers.get("Content-Length", "0"))
                if not 1 <= size <= 8192:
                    return self.respond(400, {})
                payload = json.loads(self.rfile.read(size))
                if not isinstance(payload, dict):
                    return self.respond(400, {})
                message = payload.get("message")
                session = payload.get("conversation_id", "")
                if not isinstance(message, str) or not 1 <= len(message.strip()) <= 1000 or not isinstance(session, str) or len(session) > 128:
                    return self.respond(400, {})
                try:
                    result = ask_home_assistant(message.strip(), session)
                except (OSError, ValueError, KeyError, TypeError):
                    return self.respond(502, {"error": "덩다리 GPT에 연결하지 못했어요."})
                return self.respond(200, result)
            if self.path == "/move-key":
                size = int(self.headers.get("Content-Length", "0"))
                if not 1 <= size <= 512:
                    return self.respond(400, {})
                data = json.loads(self.rfile.read(size))
                if not isinstance(data, dict) or not all(isinstance(data.get(k), str) for k in ("page", "key")) or type(data.get("slot")) is not int or not 0 <= data["slot"] <= 65535:
                    return self.respond(400, {})
                moved = request({"op": "move_key", "page": data["page"], "key": data["key"], "slot": data["slot"]}, "key_moved")
                return self.respond(200 if moved.get("event") == "key_moved" else 409, {})
            if self.path == "/auto-brightness":
                size = int(self.headers.get("Content-Length", "0"))
                if not 1 <= size <= 256:
                    return self.respond(400, {})
                data = json.loads(self.rfile.read(size))
                ok = brightness_settings(data)
                return self.respond(200 if ok else 400, {"ok": ok})
            if self.path == "/power":
                size = int(self.headers.get("Content-Length","0"))
                if not 1 <= size <= 64:
                    return self.respond(400,{})
                data = json.loads(self.rfile.read(size))
                minutes = data.get("minutes") if isinstance(data, dict) else None
                if isinstance(data, dict) and set(data) == {"cancel"} and data["cancel"] is True:
                    action = {"kind":"cancel_shutdown"}
                elif isinstance(data, dict) and set(data) == {"minutes"} and type(minutes) is int and 0 <= minutes <= 1440:
                    action = {"kind":"shutdown","minutes":minutes}
                else:
                    return self.respond(400,{})
                devices = request({"op":"list"},"paired").get("connected",[])
                if len(devices) != 1:
                    return self.respond(409,{})
                ok = command_result(devices[0], action)
                return self.respond(200 if ok else 422,{"ok":ok})
            if self.path == "/press":
                size = int(self.headers.get("Content-Length","0"))
                if not 1 <= size <= 256:
                    return self.respond(400,{})
                data = json.loads(self.rfile.read(size))
                page, key = data.get("page"), data.get("key")
                if not isinstance(page,str) or not isinstance(key,str):
                    return self.respond(400,{})
                result = request({"op":"press","page":page,"key":key},"pressed",timeout=12)
                return self.respond(200 if result.get("ok") else 502,result)
            if self.path == "/update-install":
                return self.respond(202 if start_update_check(install=True) else 409, {})
            if self.path == "/update-check":
                start_update_check()
                return self.respond(202, {})
            if self.path == "/open":
                with lock:
                    state.update(event="",candidate=None)
                result=request({"op":"pair_open","seconds":120},"pair_open")
            elif self.path == "/close":
                result=request({"op":"pair_close"},None)
                with lock:
                    state.update(event="",candidate=None)
            elif self.path in ("/deck", "/deck-run"):
                size = int(self.headers.get("Content-Length","0"))
                if not 1 <= size <= 32768:
                    return self.respond(400,{})
                data = json.loads(self.rfile.read(size))
                if self.path == "/deck":
                    try:
                        save_deck(data)
                    except ValueError:
                        return self.respond(400,{})
                    return self.respond(200,{"deck":data})
                if not isinstance(data, dict) or type(data.get("index")) is not int or not 0 <= data["index"] < 15:
                    return self.respond(400,{})
                slot = load_deck()[data["index"]]
                devices = request({"op":"list"},"paired").get("connected",[])
                if slot is None or len(devices) != 1:
                    return self.respond(409,{})
                ok = run_named(devices[0], slot["command"])
                return self.respond(200 if ok else 422,{"ok":ok})
            elif self.path == "/volume":
                size = int(self.headers.get("Content-Length","0"))
                if not 1 <= size <= 128:
                    return self.respond(400,{})
                data = json.loads(self.rfile.read(size))
                if not isinstance(data, dict):
                    return self.respond(400,{})
                level, muted = data.get("level"), data.get("muted")
                if set(data) == {"level"} and type(level) is int and 0 <= level <= 100:
                    action = {"kind":"set_volume","level":level}
                elif set(data) == {"muted"} and type(muted) is bool:
                    action = {"kind":"set_mute","muted":muted}
                else:
                    return self.respond(400,{})
                devices = request({"op":"list"},"paired").get("connected",[])
                if len(devices) != 1:
                    return self.respond(409,{})
                result = request({"op":"command","target":devices[0],"action":action},"sent")
                return self.respond(200 if result.get("event")=="sent" else 503,result)
            else:
                size=int(self.headers.get("Content-Length","0"))
                if not 1<=size<=256:
                    return self.respond(400,{})
                data=json.loads(self.rfile.read(size))
                with lock:
                    candidate=state["candidate"]
                    if not candidate or not isinstance(data.get("accept"),bool) or candidate["code"] != data.get("code"):
                        return self.respond(409,{})
                    result=request({"op":"pair_decide","accept":data["accept"]},"pair_decided")
                    if result.get("delivered"):
                        state["candidate"]=None
            self.respond(200,result)
        except (OSError, ValueError, AttributeError):
            self.respond(503,{})

if __name__ == "__main__":
    try:
        settings = json.loads((config_directory() / "auto-brightness.json").read_text())
        entity = settings.get("entity", "")
        if isinstance(entity, str):
            auto_state.update(entity=entity, enabled=bool(entity) and settings.get("enabled", True) is True)
    except (OSError, ValueError, AttributeError):
        pass
    threading.Thread(target=auto_refresh, daemon=True).start()
    threading.Thread(target=watch,daemon=True).start()
    # 버튼 이미지 여러 장을 동시에 받도록 스레드 서버 / Threaded so several key images load at once
    with ThreadingHTTPServer(ADDRESS, Handler) as server:
        server.screen_seen = threading.Event()
        server.serve_forever()
