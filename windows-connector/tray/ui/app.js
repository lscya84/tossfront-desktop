// 토스 커넥터 상태 창 / Toss connector status window
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let view = null;

function go(name) {
  if (name === "home") { window.location.assign("editor.html"); return; }
  for (const v of document.querySelectorAll(".view")) v.hidden = v.id !== name;
  if (name === "pair") showStep("pair-addr");
  if (name === "settings") { renderSettings(); loadHa(); }
}

function showStep(id) {
  for (const s of document.querySelectorAll("#pair .step")) s.hidden = s.id !== id;
  if (id === "pair-addr") setTimeout(() => $("addr").focus(), 0);
}

const pct = (v) => (v == null ? "—" : `${Math.round(v)}%`);
const gb = (b) => (b / 1024 ** 3).toFixed(b >= 100 * 1024 ** 3 ? 0 : 1);

function withTemp(el, usage, temp) {
  el.textContent = pct(usage);
  if (temp != null) {
    const t = document.createElement("span");
    t.className = "t" + (temp >= 85 ? " hot" : temp >= 75 ? " warn" : "");
    t.textContent = ` · ${Math.round(temp)}°C`;
    el.append(t);
  }
}

const STATE = {
  unpaired: ["기기 없음", ""],
  connecting: ["연결 중", ""],
  connected: ["● 연결됨", "on"],
  disconnected: ["연결 끊김", "bad"],
  paused: ["멈춤", ""],
};

function renderStatus(s) {
  const [label, cls] = STATE[s.state] || ["—", ""];
  $("state").textContent = label;
  $("state").className = "state " + cls;
  $("hub").textContent = [s.hub_name || "—", s.update_notice].filter(Boolean).join(" · ");
  $("latency").textContent = s.state === "connected" && s.latency_ms != null ? `${s.latency_ms}ms` : "—";
  $("enc").textContent = s.encrypted ? "사용 중" : "—";
  const m = s.state === "connected" && s.active ? s.metrics : null;
  withTemp($("cpu"), m?.cpu, m?.cpu_temp);
  withTemp($("gpu"), m?.gpu, m?.gpu_temp);
  const ram = $("ram");
  if (m?.ram_used != null && m?.ram_total) {
    ram.textContent = pct((m.ram_used / m.ram_total) * 100);
    const t = document.createElement("span");
    t.className = "t";
    t.textContent = ` · ${gb(m.ram_used)}/${gb(m.ram_total)}GB`;
    ram.append(t);
  } else ram.textContent = "—";
  $("unpair").hidden = s.state === "unpaired";
}

let updating = false;
function renderUpdate(version) {
  if (!updating) $("update").textContent = version ? `업데이트 확인 · ${version}` : "업데이트 확인";
}

async function installUpdate() {
  if (updating) return;
  const b = $("update");
  updating = true;
  b.disabled = true;
  $("update-result").textContent = "";
  $("update-result").hidden = true;
  b.textContent = "확인 및 설치 준비 중…";
  try {
    const started = await invoke("update_check");
    b.textContent = started ? "설치 시작…" : "최신 버전이에요";
  } catch (error) {
    b.textContent = "업데이트 다시 확인";
    $("update-result").textContent = String(error);
    $("update-result").hidden = false;
  } finally {
    updating = false;
    b.disabled = false;
  }
}

function renderSettings() {
  if (!view) return;
  $("name").value = view.device_name;
  $("autostart").checked = view.autostart;
  for (const b of $("interval").children) b.classList.toggle("on", Number(b.dataset.ms) === view.metrics_ms);
  const box = $("cmds");
  box.replaceChildren();
  if (!view.commands.length) {
    const p = document.createElement("div");
    p.className = "empty";
    p.textContent = "없음";
    box.append(p);
  }
  view.commands.forEach((c, i) => {
    const row = document.createElement("div");
    row.className = "cmd";
    const text = document.createElement("div");
    const b = document.createElement("b");
    b.textContent = c.name;
    const small = document.createElement("small");
    small.textContent = [c.program, ...(c.args || [])].join(" ");
    if (c.label) b.textContent = `${c.label} · 덱 버튼`;
    text.append(b, small);
    const del = document.createElement("button");
    del.textContent = "×";
    del.setAttribute("aria-label", `${c.name} 삭제`);
    del.onclick = () => saveCommands(view.commands.filter((_, j) => j !== i));
    row.append(text, del);
    box.append(row);
  });
  if (document.activeElement !== $("presentmon")) $("presentmon").value = view.presentmon_path || "";
  $("version").textContent = `v${view.version}${view.update ? ` · 새 버전 ${view.update}` : ""}`;
}

async function refresh() {
  view = await invoke("get_view");
  renderStatus(view.status);
  renderUpdate(view.update);
}

async function saveSettings(patch) {
  const next = { device_name: view.device_name, autostart: view.autostart, metrics_ms: view.metrics_ms, ...patch };
  try {
    await invoke("save_settings", { settings: next });
  } catch (e) {
    console.error(e);
  }
  await refresh();
  renderSettings();
}

async function saveCommands(commands) {
  await invoke("set_commands", { commands });
  await refresh();
  renderSettings();
}

// 이벤트 연결 / wiring
for (const b of document.querySelectorAll("[data-go]")) b.onclick = () => go(b.dataset.go);
$("name").onchange = () => saveSettings({ device_name: $("name").value });
$("autostart").onchange = () => saveSettings({ autostart: $("autostart").checked });
for (const b of $("interval").children) b.onclick = () => saveSettings({ metrics_ms: Number(b.dataset.ms) });
$("cmd-add").onclick = () => {
  const name = $("cmd-name").value.trim();
  const program = $("cmd-prog").value.trim();
  if (!name || !program) return;
  $("cmd-name").value = "";
  $("cmd-prog").value = "";
  saveCommands([...view.commands.filter((c) => c.name !== name), { name, program, args: [] }]);
};
$("unpair").onclick = async () => {
  await invoke("unpair");
  await refresh();
  go("home");
};

$("pair-go").onclick = async () => {
  try {
    await invoke("pair_start", { addr: $("addr").value });
    $("pair-msg").textContent = "연결 중";
    showStep("pair-wait");
  } catch (e) {
    $("addr").focus();
  }
};
$("addr").onkeydown = (e) => e.key === "Enter" && $("pair-go").click();
$("pair-yes").onclick = () => invoke("pair_confirm", { accept: true });
$("pair-no").onclick = () => invoke("pair_confirm", { accept: false });
$("pair-done").onclick = () => go("home");
$("update").onclick = installUpdate;

// FPS 측정 / FPS capture
$("presentmon").onchange = async () => {
  try {
    await invoke("save_presentmon", { path: $("presentmon").value });
    $("fps-permission-status").textContent = $("presentmon").value.trim() ? "경로를 저장했어요" : "PresentMon을 쓰지 않아요";
  } catch (e) {
    $("fps-permission-status").textContent = String(e);
  }
  await refresh();
};
$("fps-permission").onclick = async () => {
  const button = $("fps-permission");
  const status = $("fps-permission-status");
  button.disabled = true;
  status.textContent = "Windows 관리자 승인 창을 확인해 주세요";
  try {
    await invoke("configure_fps_permission");
    status.textContent = "설정했어요. 로그아웃 후 다시 로그인해 주세요";
  } catch (e) {
    status.textContent = String(e);
  } finally {
    button.disabled = false;
  }
};

// Home Assistant 연결 / Home Assistant connection
function showHa(reply) {
  const s = $("ha-state");
  if (reply.url && document.activeElement !== $("ha-url")) $("ha-url").value = reply.url;
  const [text, cls] = !reply.configured ? ["설정 안 됨", ""] : reply.ok ? ["● 연결됨", "on"] : [(reply.error || "연결 안 됨").split(" / ")[0], "bad"];
  s.textContent = text;
  s.className = "state " + cls;
}
async function loadHa() {
  if (view?.status.state !== "connected") {
    $("ha-state").textContent = "토스프론트와 연결되면 확인할 수 있어요";
    $("ha-state").className = "state";
    return;
  }
  try {
    showHa(await invoke("ha_status"));
  } catch (e) {
    $("ha-state").textContent = String(e).split(" / ")[0];
    $("ha-state").className = "state bad";
  }
}
$("ha-save").onclick = async () => {
  $("ha-state").textContent = "확인 중…";
  $("ha-state").className = "state";
  try {
    showHa(await invoke("ha_config", { url: $("ha-url").value, token: $("ha-token").value || null }));
    $("ha-token").value = "";
  } catch (e) {
    $("ha-state").textContent = String(e).split(" / ")[0];
    $("ha-state").className = "state bad";
  }
};
listen("update_available", ({ payload }) => {
  if (view) view.update = payload;
  renderUpdate(payload);
});

listen("pair", ({ payload: e }) => {
  if (e.stage === "connecting") {
    $("pair-msg").textContent = "연결 중";
    showStep("pair-wait");
  } else if (e.stage === "code") {
    $("code").textContent = `${e.code.slice(0, 3)} ${e.code.slice(3)}`;
    showStep("pair-code");
  } else if (e.stage === "waiting") {
    $("pair-msg").textContent = "토스프론트에서 승인해 주세요";
    showStep("pair-wait");
  } else if (e.stage === "done") {
    $("pair-result").textContent = `${e.hub_name}에 연결했어요`;
    showStep("pair-end");
    refresh();
  } else if (e.stage === "failed") {
    $("pair-result").textContent = e.message.split(" / ")[0];
    showStep("pair-end");
  }
});

listen("status", ({ payload }) => {
  if (view) view.status = payload;
  renderStatus(payload);
});

document.addEventListener("keydown", (e) => {
  if (e.key === "Escape") go("home");
});

// 처음 열 때도 저장된 값을 채움 / Fill saved values on first open
refresh().then(() => { renderSettings(); loadHa(); });
