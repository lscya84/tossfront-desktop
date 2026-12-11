// 토스 커넥터 상태 창 / Toss connector status window
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

let view = null;

function go(name) {
  if (name === "home") { window.location.assign("editor.html"); return; }
  for (const v of document.querySelectorAll(".view")) v.hidden = v.id !== name;
  if (name === "pair") showStep("pair-addr");
  if (name === "settings") renderSettings();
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

function renderUpdate(version) {
  const b = $("update");
  b.hidden = !version;
  b.disabled = false;
  if (version) b.textContent = `새 버전 ${version} · 업데이트`;
}

async function installUpdate() {
  const b = $("update");
  b.disabled = true;
  b.textContent = "받는 중…";
  try {
    await invoke("update_install");
  } catch (e) {
    b.disabled = false;
    b.textContent = `실패 · 다시 시도`;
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
$("version").onclick = async () => {
  const b = $("version");
  b.textContent = "확인 중…";
  try {
    const v = await invoke("update_check");
    if (view) view.update = v;
    renderUpdate(v);
    b.textContent = v ? `v${view.version} · 새 버전 ${v}` : `v${view.version} · 최신 버전`;
  } catch (e) {
    b.textContent = `v${view.version} · 확인 실패`;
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

refresh();
