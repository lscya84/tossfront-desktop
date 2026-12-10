// 덱 편집기 / Deck editor
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);

const SIZE = 288; // 덱 이미지 한 변 / key image edge
const SWATCHES = [null, "#FFFFFF", "#F2F4F6", "#191F28", "#3182F6", "#15C47E", "#FFB331", "#F04452", "#8B5CF6"];
const SERVICES = {
  light: [["toggle", "토글"], ["turn_on", "켜기"], ["turn_off", "끄기"]],
  switch: [["toggle", "토글"], ["turn_on", "켜기"], ["turn_off", "끄기"]],
  fan: [["toggle", "토글"], ["turn_on", "켜기"], ["turn_off", "끄기"]],
  input_boolean: [["toggle", "토글"], ["turn_on", "켜기"], ["turn_off", "끄기"]],
  humidifier: [["toggle", "토글"], ["turn_on", "켜기"], ["turn_off", "끄기"]],
  siren: [["toggle", "토글"], ["turn_on", "켜기"], ["turn_off", "끄기"]],
  media_player: [["media_play_pause", "재생·정지"], ["toggle", "전원"]],
  climate: [["toggle", "토글"], ["turn_on", "켜기"], ["turn_off", "끄기"]],
  cover: [["toggle", "토글"], ["open_cover", "열기"], ["close_cover", "닫기"]],
  lock: [["lock", "잠금"], ["unlock", "열림"]],
  scene: [["turn_on", "실행"]],
  script: [["turn_on", "실행"]],
  automation: [["trigger", "실행"], ["toggle", "켜기·끄기"]],
  button: [["press", "누르기"]],
  input_button: [["press", "누르기"]],
  vacuum: [["start", "시작"], ["return_to_base", "복귀"]],
};
const DOMAIN_NAMES = {
  light: "조명", switch: "스위치", fan: "선풍기", cover: "커튼·블라인드", climate: "냉난방", scene: "장면", script: "스크립트",
  automation: "자동화", input_boolean: "토글", input_button: "버튼", button: "버튼", media_player: "미디어", lock: "잠금",
  vacuum: "청소기", humidifier: "가습기", siren: "사이렌",
};

let layout = null;
let hubImages = new Set();
const imgs = new Map(); // sha → { data, url }
let progs = {}; // key id → { program, args }
let pageId = "deck";
let selId = null;
let dirty = false;
let connected = false;
let entities = [];
let edit = null; // { bitmap, zoom, ox, oy }

// ---------- 공통 / helpers ----------
const page = () => layout.pages.find((p) => p.id === pageId);
const sel = () => (selId ? page().keys.find((k) => k.id === selId) : null);
const newId = () => "k-" + Array.from(crypto.getRandomValues(new Uint8Array(4)), (b) => b.toString(16).padStart(2, "0")).join("");

function b64(buf) {
  const bytes = new Uint8Array(buf);
  let s = "";
  for (let i = 0; i < bytes.length; i += 0x8000) s += String.fromCharCode.apply(null, bytes.subarray(i, i + 0x8000));
  return btoa(s);
}

function blobOf(sha) {
  const bin = atob(imgs.get(sha).data);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return new Blob([bytes], { type: "image/png" });
}

async function shaHex(buf) {
  const d = await crypto.subtle.digest("SHA-256", buf);
  return Array.from(new Uint8Array(d), (b) => b.toString(16).padStart(2, "0")).join("");
}

function say(text, bad = false) {
  $("msg").textContent = text;
  $("msg").className = "msg" + (bad ? " bad" : "");
}

function markDirty() {
  dirty = true;
  $("save").disabled = !connected;
  say("저장하지 않은 변경이 있어요");
}

async function imageUrl(sha) {
  if (!sha) return null;
  if (!imgs.has(sha)) {
    const data = await invoke("deck_image", { sha });
    imgs.set(sha, { data, url: "data:image/png;base64," + data });
  }
  return imgs.get(sha).url;
}

// ---------- 불러오기 / load ----------
async function load() {
  try {
    const d = await invoke("deck_load");
    layout = d.layout;
    if (!page()) pageId = "deck";
    $("presentmon").value = d.presentmon_path || "";
    hubImages = new Set(d.images);
    progs = {};
    for (const c of d.commands) if (c.name.startsWith("k-")) progs[c.name] = { program: c.program, args: c.args || [] };
    dirty = false;
    $("save").disabled = true;
    say("");
    selectKey(null);
    renderAll();
    loadHa();
  } catch (e) {
    say(String(e), true);
  }
}

// ---------- 그리드 / grid ----------
function renderAll() {
  for (const b of $("tabs").children) b.classList.toggle("on", b.dataset.page === pageId);
  $("ha").hidden = pageId !== "home";
  const p = page();
  renderProfiles();
  $("profile-fields").hidden = p.program === undefined;
  $("profile-program").textContent = p.program || "";
  $("act-hotkey").disabled = p.program === undefined;
  $("cols").value = p.columns;
  $("rows").value = p.rows;
  renderGrid();
}

function renderProfiles() {
  $("profiles").replaceChildren(
    new Option("앱 선택", ""),
    ...layout.pages.filter((p) => p.program !== undefined).map((p) => new Option(p.program || "새 앱", p.id)),
  );
  $("profiles").value = page().program === undefined ? "" : pageId;
}

function choosePage(id) {
  pageId = id;
  selectKey(null);
  renderAll();
}

$("profiles").onchange = () => choosePage($("profiles").value || "deck");
let processes = [];

function renderProcesses() {
  const query = $("process-filter").value.trim().toLowerCase();
  const list = $("process-list");
  const selected = list.value;
  const matches = processes.filter((name) => name.toLowerCase().includes(query));
  list.replaceChildren(...matches.map((name) => new Option(name, name)));
  list.value = selected;
  $("process-select").disabled = !list.value;
  $("process-status").textContent = matches.length ? "" : "프로그램을 실행한 뒤 새로고침해 주세요";
}

async function refreshProcesses() {
  $("process-refresh").disabled = true;
  $("process-select").disabled = true;
  $("process-status").textContent = "프로세스 확인 중…";
  try {
    processes = await invoke("deck_processes");
    renderProcesses();
  } catch (e) {
    processes = [];
    renderProcesses();
    $("process-status").textContent = String(e);
  } finally {
    $("process-refresh").disabled = false;
  }
}

$("profile-add").onclick = () => {
  if (!layout) return;
  $("process-filter").value = "";
  $("process-picker").showModal();
  $("process-filter").focus();
  refreshProcesses();
};
$("process-filter").oninput = renderProcesses;
$("process-refresh").onclick = refreshProcesses;
$("process-cancel").onclick = () => $("process-picker").close();
$("process-list").onchange = () => { $("process-select").disabled = !$("process-list").value; };
$("process-list").ondblclick = () => $("process-select").click();
$("process-select").onclick = () => {
  const program = $("process-list").value;
  if (!program) return;
  $("process-picker").close();
  const existing = layout.pages.find((p) => p.program?.toLowerCase() === program.toLowerCase());
  if (existing) {
    choosePage(existing.id);
    return;
  }
  const id = newId();
  layout.pages.push({ id, name: "앱 프로필", program, columns: 4, rows: 3, keys: [] });
  choosePage(id);
  markDirty();
};
$("profile-remove").onclick = () => {
  if (!page() || page().program === undefined) return;
  layout.pages = layout.pages.filter((p) => p.id !== pageId);
  choosePage("deck");
  markDirty();
};
$("presentmon").oninput = () => { if (layout) markDirty(); };

function fitGrid() {
  const p = page();
  const stage = document.querySelector(".stage");
  const w = stage.clientWidth - 48;
  const h = stage.clientHeight - 48;
  const perRow = h / p.rows; // 칸 + 이름 줄 / slot + caption
  const cell = Math.min(w / p.columns, perRow / 1.25);
  $("grid").style.width = Math.max(200, cell * p.columns) + "px";
}

async function renderGrid() {
  const p = page();
  const grid = $("grid");
  grid.style.gridTemplateColumns = `repeat(${p.columns}, minmax(0, 1fr))`;
  fitGrid();
  const cells = [];
  for (let slot = 0; slot < p.columns * p.rows; slot++) {
    const key = p.keys.find((k) => k.slot === slot);
    const cell = document.createElement("div");
    cell.className = "cell";
    const box = document.createElement("div");
    box.className = "slot";
    box.dataset.slot = slot;
    const cap = document.createElement("div");
    cap.className = "cap";
    if (key) {
      box.classList.add("key");
      box.classList.toggle("sel", key.id === selId);
      box.draggable = true;
      box.dataset.key = key.id;
      if (key.image) {
        const img = document.createElement("img");
        img.alt = key.label;
        imageUrl(key.image).then((u) => (img.src = u)).catch(() => {});
        box.append(img);
        if (key.show_label) cap.textContent = key.label;
      } else {
        box.style.background = key.bg || "#FFFFFF";
        const t = document.createElement("span");
        t.className = "t";
        t.textContent = key.label || "버튼";
        if (key.bg && ["#191F28", "#3182F6", "#F04452", "#8B5CF6", "#15C47E"].includes(key.bg)) t.style.color = "#fff";
        box.append(t);
      }
      box.onclick = () => selectKey(key.id);
      box.ondragstart = (e) => e.dataTransfer.setData("text/plain", key.id);
    } else {
      box.textContent = "+";
      box.setAttribute("aria-label", "버튼 추가");
      box.onclick = () => addKey(slot);
    }
    box.ondragover = (e) => {
      e.preventDefault();
      box.classList.add("over");
    };
    box.ondragleave = () => box.classList.remove("over");
    box.ondrop = (e) => {
      e.preventDefault();
      box.classList.remove("over");
      moveKey(e.dataTransfer.getData("text/plain"), slot);
    };
    cell.append(box, cap);
    cells.push(cell);
  }
  grid.replaceChildren(...cells);
}

function addKey(slot) {
  const key = { id: newId(), slot, label: "", show_label: true, mask: "rounded", bg: "#FFFFFF", action: { type: "none" } };
  page().keys.push(key);
  markDirty();
  selectKey(key.id);
  $("label").focus();
}

function moveKey(id, slot) {
  const p = page();
  const key = p.keys.find((k) => k.id === id);
  if (!key || key.slot === slot) return;
  const other = p.keys.find((k) => k.slot === slot);
  if (other) other.slot = key.slot;
  key.slot = slot;
  markDirty();
  renderGrid();
}

function resizeGrid(cols, rows) {
  const p = page();
  const cells = cols * rows;
  if (p.keys.length > cells) {
    say(`버튼이 ${p.keys.length}개라 ${cols}×${rows}에 다 들어가지 않아요`, true);
    renderAll();
    return;
  }
  const used = new Set(p.keys.filter((k) => k.slot < cells).map((k) => k.slot));
  for (const k of p.keys.filter((k) => k.slot >= cells)) {
    let s = 0;
    while (used.has(s)) s++;
    k.slot = s;
    used.add(s);
  }
  p.columns = cols;
  p.rows = rows;
  markDirty();
  renderAll();
}

// ---------- 오른쪽 설정 / inspector ----------
async function selectKey(id) {
  selId = id;
  const key = sel();
  $("pick").hidden = !!key;
  $("insp").hidden = !key;
  edit = null;
  if (layout) renderGrid();
  if (!key) return;
  $("label").value = key.label;
  $("show-label").checked = key.show_label;
  setSeg("mask", key.mask || "rounded");
  renderSwatches();
  renderAction();
  const src = key.source || key.image;
  if (src) {
    try {
      await imageUrl(src);
      const bitmap = await createImageBitmap(blobOf(src));
      if (selId === id) edit = { bitmap, zoom: 1, ox: 0, oy: 0 };
    } catch (e) {
      edit = null;
    }
  }
  $("zoom").value = 1;
  drawCrop();
}

function setSeg(id, value) {
  for (const b of $(id).children) b.classList.toggle("on", b.dataset.v === value);
}

function renderSwatches() {
  const key = sel();
  const box = $("bg");
  box.replaceChildren(
    ...SWATCHES.map((c) => {
      const b = document.createElement("button");
      b.className = (c ? "" : "none ") + ((key.bg || null) === c ? "on" : "");
      if (c) b.style.background = c;
      b.setAttribute("aria-label", c || "투명");
      b.onclick = () => {
        key.bg = c;
        renderSwatches();
        changed(true);
      };
      return b;
    }),
  );
}

function actionKind(a) {
  if (!a || a.type === "none") return "none";
  if (a.type === "ha" || a.type === "hotkey") return a.type;
  const k = a.action.kind;
  return { run: "run", media_key: "media", volume: "volume", sleep: "sleep", lock: "lock" }[k] || "none";
}

function renderAction() {
  const key = sel();
  const kind = actionKind(key.action);
  $("act").value = kind;
  for (const f of ["run", "media", "volume", "ha", "hotkey"]) $("f-" + f).hidden = kind !== f;
  if (kind === "run") {
    const p = progs[key.id] || { program: "", args: [] };
    $("prog").value = p.program;
    $("args").value = (p.args || []).map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(" ");
  }
  if (kind === "hotkey") $("shortcut").value = key.action.shortcut;
  if (kind === "media") setSeg("media", key.action.action.key);
  if (kind === "volume") setSeg("volume", key.action.action.step);
  if (kind === "ha") renderHaFields();
}

function setAction(kind) {
  const key = sel();
  const pc = (action) => ({ type: "pc", action });
  key.action = {
    none: { type: "none" },
    hotkey: { type: "hotkey", shortcut: "" },
    run: pc({ kind: "run", name: key.id }),
    media: pc({ kind: "media_key", key: "play_pause" }),
    volume: pc({ kind: "volume", step: "up" }),
    sleep: pc({ kind: "sleep" }),
    lock: pc({ kind: "lock" }),
    ha: entities.length
      ? { type: "ha", domain: entities[0].domain, service: SERVICES[entities[0].domain][0][0], entity_id: entities[0].entity_id }
      : { type: "none" },
  }[kind];
  if (kind === "run" && !progs[key.id]) progs[key.id] = { program: "", args: [] };
  if (kind === "ha" && !entities.length) say("스마트홈 탭에서 Home Assistant를 먼저 연결해 주세요", true);
  markDirty();
  renderAction();
}

function renderHaFields() {
  const key = sel();
  const select = $("entity");
  const groups = {};
  for (const e of entities) (groups[e.domain] ||= []).push(e);
  select.replaceChildren(
    ...Object.entries(groups).map(([d, list]) => {
      const g = document.createElement("optgroup");
      g.label = DOMAIN_NAMES[d] || d;
      for (const e of list) {
        const o = document.createElement("option");
        o.value = e.entity_id;
        o.textContent = e.name;
        g.append(o);
      }
      return g;
    }),
  );
  if (key.action.type === "ha" && !entities.some((e) => e.entity_id === key.action.entity_id)) {
    const o = document.createElement("option");
    o.value = key.action.entity_id;
    o.textContent = key.action.entity_id;
    select.prepend(o);
  }
  select.value = key.action.entity_id;
  const services = SERVICES[key.action.domain] || [["toggle", "토글"]];
  $("service").replaceChildren(
    ...services.map(([v, name]) => {
      const b = document.createElement("button");
      b.dataset.v = v;
      b.textContent = name;
      b.classList.toggle("on", v === key.action.service);
      b.onclick = () => {
        key.action.service = v;
        markDirty();
        renderHaFields();
      };
      return b;
    }),
  );
}

// ---------- 이미지 자르기·마스킹 / crop and mask ----------
function maskPath(ctx, mask) {
  ctx.beginPath();
  if (mask === "circle") ctx.arc(SIZE / 2, SIZE / 2, SIZE / 2, 0, Math.PI * 2);
  else if (mask === "rounded") ctx.roundRect(0, 0, SIZE, SIZE, SIZE * 0.22);
  else ctx.rect(0, 0, SIZE, SIZE);
}

function placement() {
  const b = edit.bitmap;
  const scale = Math.max(SIZE / b.width, SIZE / b.height) * edit.zoom;
  const w = b.width * scale;
  const h = b.height * scale;
  const mx = (w - SIZE) / 2;
  const my = (h - SIZE) / 2;
  edit.ox = Math.max(-mx, Math.min(mx, edit.ox));
  edit.oy = Math.max(-my, Math.min(my, edit.oy));
  return { x: (SIZE - w) / 2 + edit.ox, y: (SIZE - h) / 2 + edit.oy, w, h };
}

/// 미리보기 = 덱에 보일 최종 모습 / Preview equals what the deck shows.
function paint(ctx, { masked, withBg, key = sel() }) {
  ctx.clearRect(0, 0, SIZE, SIZE);
  ctx.save();
  if (masked) {
    maskPath(ctx, key.mask || "rounded");
    ctx.clip();
  }
  if (withBg && key.bg) {
    ctx.fillStyle = key.bg;
    ctx.fillRect(0, 0, SIZE, SIZE);
  }
  if (edit) {
    const p = placement();
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(edit.bitmap, p.x, p.y, p.w, p.h);
  }
  ctx.restore();
}

function drawCrop() {
  const has = !!edit;
  $("paste-hint").hidden = has;
  $("zoom").disabled = !has;
  $("img-clear").disabled = !has;
  const ctx = $("crop").getContext("2d");
  if (!has) {
    ctx.clearRect(0, 0, SIZE, SIZE);
    return;
  }
  paint(ctx, { masked: true, withBg: true });
}

let bakeTimer = null;
function changed(imageChanged) {
  drawCrop();
  markDirty();
  if (imageChanged) {
    clearTimeout(bakeTimer);
    bakeTimer = setTimeout(bake, 180);
  } else renderGrid();
}

async function pngOf(opts) {
  // opts.key: 굽는 동안 선택이 바뀌어도 같은 버튼 / same key even if the selection changes meanwhile
  const c = document.createElement("canvas");
  c.width = c.height = SIZE;
  paint(c.getContext("2d"), opts);
  const blob = await new Promise((r) => c.toBlob(r, "image/png"));
  const buf = await blob.arrayBuffer();
  const sha = await shaHex(buf);
  const data = b64(buf);
  imgs.set(sha, { data, url: "data:image/png;base64," + data });
  return sha;
}

/// 원본(자르기만)과 최종(마스킹·바탕) 두 장을 만든다 / Produce the cropped source and the final image.
async function bake() {
  const key = sel();
  if (!key) return;
  if (!edit) {
    key.image = undefined;
    key.source = undefined;
  } else {
    key.source = await pngOf({ masked: false, withBg: false, key });
    key.image = await pngOf({ masked: true, withBg: true, key });
  }
  renderGrid();
}

async function takeImage(blob) {
  if (!sel() || !blob || !blob.type.startsWith("image/")) return;
  try {
    edit = { bitmap: await createImageBitmap(blob), zoom: 1, ox: 0, oy: 0 };
    $("zoom").value = 1;
    changed(true);
  } catch (e) {
    say("이미지를 읽지 못했어요", true);
  }
}

document.addEventListener("paste", (e) => {
  if (!sel()) return;
  const item = [...(e.clipboardData?.items || [])].find((i) => i.type.startsWith("image/"));
  if (item) {
    e.preventDefault();
    takeImage(item.getAsFile());
  }
});
const imgbox = document.querySelector(".imgbox");
imgbox.ondragover = (e) => {
  if ([...e.dataTransfer.items].some((i) => i.kind === "file")) {
    e.preventDefault();
    imgbox.classList.add("drop");
  }
};
imgbox.ondragleave = () => imgbox.classList.remove("drop");
imgbox.ondrop = (e) => {
  e.preventDefault();
  imgbox.classList.remove("drop");
  takeImage(e.dataTransfer.files[0]);
};

let drag = null;
$("crop").onpointerdown = (e) => {
  if (!edit) return;
  drag = { x: e.clientX, y: e.clientY, ox: edit.ox, oy: edit.oy };
  $("crop").setPointerCapture(e.pointerId);
};
$("crop").onpointermove = (e) => {
  if (!drag) return;
  const k = SIZE / $("crop").clientWidth;
  edit.ox = drag.ox + (e.clientX - drag.x) * k;
  edit.oy = drag.oy + (e.clientY - drag.y) * k;
  drawCrop();
};
$("crop").onpointerup = () => {
  if (drag) {
    drag = null;
    changed(true);
  }
};
$("crop").onwheel = (e) => {
  if (!edit) return;
  e.preventDefault();
  edit.zoom = Math.max(1, Math.min(4, edit.zoom * (e.deltaY < 0 ? 1.06 : 0.94)));
  $("zoom").value = edit.zoom;
  changed(true);
};
$("zoom").oninput = () => {
  if (!edit) return;
  edit.zoom = Number($("zoom").value);
  changed(true);
};
for (const b of $("mask").children)
  b.onclick = () => {
    sel().mask = b.dataset.v;
    setSeg("mask", b.dataset.v);
    changed(true);
  };
$("img-clear").onclick = () => {
  edit = null;
  changed(true);
};

// ---------- 입력 연결 / inputs ----------
$("label").oninput = () => {
  sel().label = $("label").value;
  markDirty();
  renderGrid();
};
$("show-label").onchange = () => {
  sel().show_label = $("show-label").checked;
  markDirty();
  renderGrid();
};
$("act").onchange = () => setAction($("act").value);
$("prog").oninput = () => {
  (progs[selId] ||= { program: "", args: [] }).program = $("prog").value;
  markDirty();
};
$("args").oninput = () => {
  const parts = [...$("args").value.matchAll(/"([^"]*)"|(\S+)/g)].map((m) => m[1] ?? m[2]);
  (progs[selId] ||= { program: "", args: [] }).args = parts;
  markDirty();
};
$("browse").onclick = async () => {
  const path = await invoke("pick_program");
  if (!path) return;
  $("prog").value = path;
  $("prog").oninput();
  const key = sel();
  if (key && !key.label) {
    key.label = path.split(/[\\/]/).pop().replace(/\.(exe|lnk|bat|cmd|url)$/i, "");
    $("label").value = key.label;
    renderGrid();
  }
};
for (const id of ["media", "volume"])
  for (const b of $(id).children)
    b.onclick = () => {
      const a = sel().action.action;
      if (id === "media") a.key = b.dataset.v;
      else a.step = b.dataset.v;
      setSeg(id, b.dataset.v);
      markDirty();
    };
$("entity").onchange = () => {
  const key = sel();
  const e = entities.find((x) => x.entity_id === $("entity").value);
  if (!e) return;
  const before = entities.find((x) => x.entity_id === key.action.entity_id);
  key.action = { type: "ha", domain: e.domain, service: SERVICES[e.domain]?.[0]?.[0] || "toggle", entity_id: e.entity_id };
  if (!key.label || (before && key.label === before.name)) {
    key.label = e.name;
    $("label").value = e.name;
  }
  markDirty();
  renderHaFields();
  renderGrid();
};
$("del").onclick = () => {
  const p = page();
  p.keys = p.keys.filter((k) => k.id !== selId);
  delete progs[selId];
  markDirty();
  selectKey(null);
};
$("shortcut").oninput = () => {
  const key = sel();
  if (key?.action.type !== "hotkey") return;
  key.action.shortcut = $("shortcut").value.trim();
  markDirty();
};
for (const b of $("tabs").children)
  b.onclick = () => { if (layout) choosePage(b.dataset.page); };
for (const id of ["cols", "rows"]) {
  $(id).replaceChildren(
    ...[2, 3, 4, 5, 6].map((n) => {
      const o = document.createElement("option");
      o.value = n;
      o.textContent = n;
      return o;
    }),
  );
  $(id).onchange = () => resizeGrid(Number($("cols").value), Number($("rows").value));
}
window.addEventListener("resize", fitGrid);

// ---------- 저장 / save ----------
$("save").onclick = async () => {
  $("save").disabled = true;
  say("저장 중…");
  clearTimeout(bakeTimer);
  try {
    const needed = new Set();
    for (const p of layout.pages)
      for (const k of p.keys) {
        if (k.image) needed.add(k.image);
        if (k.source) needed.add(k.source);
      }
    const images = [...needed].filter((s) => !hubImages.has(s) && imgs.has(s)).map((sha) => ({ sha, data: imgs.get(sha).data }));
    const programs = [];
    for (const p of layout.pages)
      for (const k of p.keys)
        if (actionKind(k.action) === "run") {
          const prog = progs[k.id] || { program: "", args: [] };
          programs.push({ key: k.id, label: k.label || "버튼", program: prog.program, args: prog.args || [] });
        }
    await invoke("deck_save", { layout, images, programs, presentmonPath: $("presentmon").value.trim() });
    for (const s of needed) hubImages.add(s);
    dirty = false;
    say("저장했어요");
  } catch (e) {
    $("save").disabled = false;
    say(String(e), true);
  }
};

// ---------- 스마트홈 연결 / Home Assistant ----------
function haState(reply) {
  const s = $("ha-state");
  if (reply.url) $("ha-url").value = reply.url;
  if (!reply.configured) {
    s.textContent = "설정 안 됨";
    s.className = "ha-state";
  } else if (reply.ok) {
    s.textContent = "● 연결됨";
    s.className = "ha-state on";
  } else {
    s.textContent = (reply.error || "연결 안 됨").split(" / ")[0];
    s.className = "ha-state bad";
  }
  return reply.ok;
}

async function loadHa() {
  try {
    if (haState(await invoke("ha_status"))) entities = await invoke("ha_entities");
  } catch (e) {
    $("ha-state").textContent = String(e).split(" / ")[0];
  }
  if (sel()) renderAction();
}

$("ha-save").onclick = async () => {
  $("ha-state").textContent = "확인 중…";
  $("ha-state").className = "ha-state";
  try {
    const reply = await invoke("ha_config", { url: $("ha-url").value, token: $("ha-token").value || null });
    $("ha-token").value = "";
    if (haState(reply)) entities = await invoke("ha_entities");
    if (sel()) renderAction();
  } catch (e) {
    $("ha-state").textContent = String(e).split(" / ")[0];
    $("ha-state").className = "ha-state bad";
  }
};

// ---------- 연결 상태 / link ----------
function setLink(s) {
  const was = connected;
  connected = s.state === "connected";
  $("link").textContent = connected ? `● ${s.hub_name || "토스프론트"}` : "토스프론트 연결 안 됨";
  $("link").className = "state" + (connected ? " on" : "");
  $("offline").hidden = connected;
  $("save").disabled = !connected || !dirty;
  if (connected && !was && !dirty) load();
}

listen("status", ({ payload }) => setLink(payload));
invoke("get_view").then((v) => setLink(v.status));
