"""Loopback-only UI adapter for the new hub's local control socket."""
import json
import socket
import subprocess
import threading
import time
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

SOCKET = Path.home() / ".local/state/tossfront-hub/runtime/tossfront-hub.sock"
ADDRESS = ("127.0.0.1", 47821)
state = {"event": "", "candidate": None}
lock = threading.Lock()

def wire():
    s = socket.socket(socket.AF_UNIX)
    s.connect(str(SOCKET))
    return s

def watch():
    while True:
        try:
            with wire() as s, s.makefile("rb") as stream:
                for line in stream:
                    event = json.loads(line)
                    kind = event.get("event")
                    with lock:
                        if kind == "pair_code":
                            state["candidate"] = {k:event.get(k) for k in ("name","code")}
                        elif kind in ("pair_done","pair_failed"):
                            state.update(event=kind,candidate=None)
        except (OSError, ValueError):
            pass
        with lock:
            state["candidate"] = None
        time.sleep(1)

def request(msg, expected):
    with wire() as s, s.makefile("rb") as stream:
        s.settimeout(2)
        s.sendall(json.dumps(msg).encode()+b"\n")
        if not expected:
            return {}
        for line in stream:
            value = json.loads(line)
            if value.get("event") in (expected,"error"):
                return value
    raise OSError("hub not responding")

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

    def do_GET(self):
        if not self.allowed() or self.path != "/state":
            return self.respond(403,{})
        try:
            value = request({"op":"list"},"paired")
            with lock:
                value.update(state)
            value["external_mouse"] = external_mouse()
            self.respond(200,value)
        except (OSError, ValueError):
            self.respond(503,{})

    def do_POST(self):
        if not self.allowed() or self.path not in ("/open","/close","/decide","/volume"):
            return self.respond(403,{})
        try:
            if self.path == "/open":
                with lock:
                    state.update(event="",candidate=None)
                result=request({"op":"pair_open","seconds":120},"pair_open")
            elif self.path == "/close":
                result=request({"op":"pair_close"},None)
                with lock:
                    state.update(event="",candidate=None)
            elif self.path == "/volume":
                size = int(self.headers.get("Content-Length","0"))
                if not 1 <= size <= 128:
                    return self.respond(400,{})
                step = json.loads(self.rfile.read(size)).get("step")
                if step not in ("up","down","mute"):
                    return self.respond(400,{})
                devices = request({"op":"list"},"paired").get("connected",[])
                if len(devices) != 1:
                    return self.respond(409,{})
                result = request({"op":"command","target":devices[0],"action":{"kind":"volume","step":step}},"sent")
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
    threading.Thread(target=watch,daemon=True).start()
    HTTPServer(ADDRESS,Handler).serve_forever()
