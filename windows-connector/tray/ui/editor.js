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

const METRICS = {minimap:"와우 미니맵",cpu:"CPU", gpu:"GPU", ram:"RAM", fps:"FPS", system:"PC 성능 통합", clock:"시계", date:"날짜", calendar:"시계·날짜"};
const readOnly = (action) => ["sensor", "weather", "metric"].includes(action.type);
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

let hubDeckSchema = null;
const needsHubUpdate = () => layout && hubDeckSchema !== null && layout.version > hubDeckSchema;

function markDirty() {
  dirty = true;
  layout.version = layout.pages.some((p) => p.keys.some((k) => k.action.metric === "minimap")) ? 4 : layout.pages.some((p) => p.id.startsWith("page-")) ? 3 : layout.pages.some((p) => p.keys.some((k) => k.width || k.height || k.appearance || ["photo","immich","web","text_input","hotkey"].includes(k.action.type) || readOnly(k.action))) ? 2 : 1;
  $("save").disabled = !connected || needsHubUpdate();
  say(needsHubUpdate() ? "연결 기기 수신기를 업데이트해 주세요" : "저장하지 않은 변경이 있어요");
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
    $("minimap-fps").value = String(d.minimap_fps || 5);
    for (const field of ["x", "y", "size"]) $("minimap-" + field).value = d.minimap_crop?.[field] ?? "";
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
const smartHomeActions = new Set(["none", "ha", "sensor", "weather", "clock", "date", "calendar", "photo", "immich"]);
const canAddAction = (kind) => kind === "minimap" ? page()?.program?.toLowerCase() === "wow.exe" : pageId !== "home" || smartHomeActions.has(kind);

function renderWidgetCatalog() {
  selectedWidget = null;
  for (const group of $("widgets").querySelectorAll(".widget-group")) {
    const buttons = [...group.querySelectorAll("[data-widget]")];
    for (const button of buttons) {
      button.hidden = !canAddAction(button.dataset.widget);
      button.setAttribute("aria-pressed", "false");
    }
    group.hidden = buttons.every((button) => button.hidden);
  }
}

function renderAll() {
  const p = page();
  renderTabs();
  renderPageEdit();
  renderWidgetCatalog();
  renderHaCatalog();

  $("cols").value = p.columns;
  $("rows").value = p.rows;
  renderGrid();
}

// ---------- 페이지 탭 / page tabs ----------
// 기기 아래쪽 탭과 같은 순서: 스트림덱, 스마트홈, 용도별 페이지, 앱 프로필
// Same order as the device's bottom tabs: deck, smart home, custom pages, app profiles.
const MAX_MANUAL = 4;
const manualPages = () => layout.pages.filter((p) => !p.program && p.id.startsWith("page-"));
const appPages = () => layout.pages.filter((p) => p.program !== undefined);
const customProfileName = (p) => (p.name && p.name !== "앱 프로필" ? p.name : "");
// 기기 Main.qml profileTabName과 같은 규칙 / Same rule as profileTabName on the device.
function tabName(p) {
  if (p.program === undefined) return p.name;
  const name = customProfileName(p).trim() || (p.program || "새 앱").replace(/\.exe$/i, "");
  return /^wow(?:classic|t)?$/i.test(name) ? name.toUpperCase() : name;
}

function renderTabs() {
  const pages = ["deck", "home"].map((id) => layout.pages.find((p) => p.id === id)).filter(Boolean).concat(manualPages(), appPages());
  $("tabs").replaceChildren(...pages.map((p) => {
    const b = document.createElement("button");
    b.role = "tab";
    b.textContent = tabName(p);
    b.title = p.program || "";
    b.classList.toggle("on", p.id === pageId);
    b.classList.toggle("app", p.program !== undefined);
    b.setAttribute("aria-selected", String(p.id === pageId));
    b.onclick = () => choosePage(p.id);
    return b;
  }));
  $("page-add").disabled = manualPages().length >= MAX_MANUAL;
}

function renderPageEdit() {
  const p = page();
  const manual = manualPages().indexOf(p);
  const app = p.program !== undefined;
  $("page-edit").hidden = manual < 0 && !app;
  if ($("page-edit").hidden) return;
  $("page-name").value = app ? customProfileName(p) : p.name;
  $("page-name").placeholder = app ? "비워 두면 프로그램 이름" : "탭 이름";
  $("profile-program").textContent = app ? p.program : "";
  $("profile-program").hidden = !app;
  $("page-up").hidden = $("page-down").hidden = app;
  $("page-up").disabled = manual <= 0;
  $("page-down").disabled = manual === manualPages().length - 1;
}

function closeAddMenu() { $("add-menu").hidden = true; }
$("tab-add").onclick = (e) => {
  e.stopPropagation();
  if (layout) $("add-menu").hidden = !$("add-menu").hidden;
};
document.addEventListener("click", (e) => { if (!$("add-menu").contains(e.target)) closeAddMenu(); });
$("page-add").onclick = () => {
  closeAddMenu();
  if (!layout || manualPages().length >= MAX_MANUAL) return;
  const id = "page-" + newId().slice(2);
  layout.pages.push({ id, name: "새 페이지", columns: 4, rows: 3, keys: [] });
  choosePage(id);
  markDirty();
  $("page-name").select();
};
$("page-name").oninput = () => {
  const p = page();
  p.name = p.program !== undefined ? $("page-name").value.trim() : $("page-name").value.trim() || "새 페이지";
  renderTabs();
  $("edit-title").textContent = tabName(p);
  markDirty();
};
function reorderPage(delta) {
  const extras = manualPages();
  const current = extras.indexOf(page());
  const other = extras[current + delta];
  if (current < 0 || !other) return;
  const from = layout.pages.indexOf(page());
  const to = layout.pages.indexOf(other);
  [layout.pages[from], layout.pages[to]] = [layout.pages[to], layout.pages[from]];
  markDirty();
  renderAll();
}
$("page-up").onclick = () => reorderPage(-1);
$("page-down").onclick = () => reorderPage(1);
$("page-remove").onclick = () => {
  const p = page();
  if (!p || p.id === "deck" || p.id === "home") return;
  if (p.keys.length && !window.confirm(`'${tabName(p)}' 탭과 카드 ${p.keys.length}개를 지울까요?`)) return;
  layout.pages = layout.pages.filter((x) => x.id !== p.id);
  choosePage("deck");
  markDirty();
};

function choosePage(id) {
  pageId = id;
  selectedEntity = null;
  selectKey(null);
  renderAll();
}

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
  closeAddMenu();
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
$("minimap-fps").oninput = () => { if (layout) markDirty(); };
for (const field of ["x", "y", "size"]) $("minimap-" + field).oninput = () => { if (layout) markDirty(); };
$("minimap-crop-preset").onclick = () => {
  for (const field of ["x", "y", "size"]) $("minimap-" + field).value = "";
  markDirty();
};

function deviceGridGeometry(p) {
  const gap = 24;
  const caption = 30;
  const contentWidth = 752;
  const maxHeight = p.id === "home" ? 944 : 3 * ((contentWidth - 4 * gap) / 5) + 2 * gap;
  const side = Math.max(48, Math.min((contentWidth - gap * (p.columns - 1)) / p.columns,
    (maxHeight - p.rows * caption - gap * (p.rows - 1)) / p.rows));
  return {gap, caption, side};
}

// 기기와 같은 비율로 캔버스에 맞춰 키운다 / Scale the device geometry to fill the canvas.
function fitGrid() {
  if (!layout) return;
  const p = page();
  const grid = $("grid");
  const frame = $("edit-frame");
  const dev = deviceGridGeometry(p);
  const devWidth = dev.side * p.columns + dev.gap * (p.columns - 1);
  const devHeight = p.rows * (dev.side + dev.caption) + dev.gap * (p.rows - 1);
  const width = frame.clientWidth - 32;
  const height = frame.clientHeight - $("edit-title").offsetHeight - 24;
  const scale = Math.max(0.15, Math.min(1, width / devWidth, height / devHeight));
  const side = Math.floor(dev.side * scale);
  const gap = Math.round(dev.gap * scale);
  const caption = Math.round(dev.caption * scale);
  frame.style.setProperty("--frame-scale", scale);
  frame.style.setProperty("--cap-height", caption + "px");
  grid.style.gap = gap + "px";
  grid.style.width = side * p.columns + gap * (p.columns - 1) + "px";
  grid.style.setProperty("--widget-row", (side + caption) + "px");
  grid.style.setProperty("--widget-font", Math.max(11, side * .15) + "px");
  grid.style.setProperty("--widget-value-font", Math.max(12, side * .20) + "px");
}

const fonts = {pretendard:"Pretendard, sans-serif", sans:"sans-serif", mono:"monospace", noto_sans_kr:'"Noto Sans CJK KR", "Noto Sans KR", sans-serif', noto_serif_kr:'"Noto Serif CJK KR", "Noto Serif KR", serif', noto_mono_kr:'"Noto Sans Mono CJK KR", "Noto Sans Mono CJK KR", monospace', jua:"Jua, sans-serif", gaegu:"Gaegu, sans-serif", dongle:"Dongle, sans-serif"};
const styles = ["caption","border","transparent","font","size","bold","color","caption_background","caption_opacity","caption_shape"];
function appearance(key) {
  return {caption_background:"#191f28",caption_opacity:0, // 기기 기본값과 같게 / match the device default
    caption_shape:"rounded",caption:key.image ? (key.show_label ? "below" : "hidden") : "inside", shape:"rounded", border:false, transparent:false, font:"pretendard", size:14, bold:false, color:"#191f28", ...key.appearance};
}
for (const name of styles) {
  $("style-" + name).onchange = () => {
    const key = sel();
    if (!key) return;
    const input = $("style-" + name);
    const value = input.type === "checkbox" ? input.checked : input.type === "number" ? Math.max(Number(input.min), Math.min(Number(input.max), Math.round(Number(input.value)))) : input.value;
    key.appearance = { ...appearance(key), [name]: value };
    if (name === "caption_shape" && key.appearance.caption_opacity === 0) {
      key.appearance.caption_opacity = 75;
      $("style-caption_opacity").value = 75;
    }
    if (input.type === "number") input.value = value;
    $("caption-background-fields").hidden = key.appearance.caption !== "inside";
    markDirty();
    renderGrid();
  };
}

function occupied(k, cols, rows) {
  const w = k.width || 1;
  const h = k.height || 1;
  if (k.slot < 0 || k.slot % cols + w > cols || Math.floor(k.slot / cols) + h > rows) return [];
  return Array.from({ length: w * h }, (_, i) => k.slot + Math.floor(i / w) * cols + i % w);
}

function fits(keys, cols, rows) {
  const cells = new Set();
  for (const k of keys) {
    const slots = occupied(k, cols, rows);
    if (!slots.length || slots.some((slot) => cells.has(slot))) return false;
    slots.forEach((slot) => cells.add(slot));
  }
  return true;
}

const weatherIcons = {sunny:"☀", cloudy:"☁", partlycloudy:"⛅", rainy:"☂", pouring:"☂", snowy:"❄", "snowy-rainy":"❄", lightning:"ϟ", "lightning-rainy":"ϟ", "clear-night":"☾", fog:"≋", windy:"≋", "windy-variant":"≋"};
const widgetIcons = {clock:"◷", date:"▦", sensor:"◉", ha:"⏻"};
function widgetGraphic(kind, state, sample = false) {
  if (["cpu","gpu","ram","fps"].includes(kind)) {
    const graph = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    graph.setAttribute("viewBox", "0 0 80 20");
    graph.classList.add("widget-spark");
    const line = document.createElementNS(graph.namespaceURI, "polyline");
    if (!sample) return null;
    line.setAttribute("points", {cpu:"0,16 10,13 19,15 29,6 40,12 50,8 60,10 70,4 80,7", gpu:"0,17 12,17 22,9 34,5 48,8 59,5 68,9 80,4", ram:"0,14 12,14 24,11 35,11 47,8 59,8 70,6 80,6", fps:"0,12 10,6 20,10 30,4 40,7 50,5 60,9 70,5 80,8"}[kind]);
    graph.append(line);
    return graph;
  }
  const symbol = kind === "weather" ? weatherIcons[state] || "◇" : widgetIcons[kind];
  if (!symbol) return null;
  const icon = document.createElement("span");
  icon.className = "widget-symbol";
  icon.setAttribute("aria-hidden", "true");
  icon.textContent = symbol;
  return icon;
}
let selectedWidget = null;
let selectedEntity = null;
let haCatalogStatus = "Home Assistant를 연결하면 기기가 표시됩니다.";
const homeDomains = [
  ["조명·스위치", ["light", "switch", "input_boolean"]],
  ["냉난방·환기", ["climate", "fan", "humidifier"]],
  ["커튼·청소", ["cover", "vacuum"]],
  ["센서·날씨", ["sensor", "weather"]],
  ["장면·스크립트", ["scene", "script"]],
];
function renderHaCatalog() {
  const home = pageId === "home";
  $("ha-catalog").hidden = !home;
  $("widgets").hidden = home;
  $("home-extra").hidden = !home;
  if (!home) return;
  const terms = $("ha-catalog-search").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const list = $("ha-catalog-items");
  list.replaceChildren();
  let count = 0;
  for (const [name, domains] of homeDomains) {
    const matches = entities.filter((e) => domains.includes(e.domain) && terms.every((term) => `${e.name} ${e.entity_id} ${name}`.toLowerCase().includes(term)));
    if (!matches.length) continue;
    count += matches.length;
    const group = document.createElement("section");
    group.className = "widget-group";
    const heading = document.createElement("h3");
    heading.textContent = name;
    const options = document.createElement("div");
    options.className = "widget-options";
    for (const entity of matches) {
      const card = document.createElement("button");
      card.type = "button";
      card.draggable = true;
      card.dataset.entity = entity.entity_id;
      card.setAttribute("aria-pressed", String(selectedEntity === entity.entity_id));
      const title = document.createElement("strong");
      title.textContent = entity.name;
      const value = document.createElement("span");
      value.className = "widget-thumbnail";
      const graphic = widgetGraphic(entity.domain, entity.state);
      if (graphic) value.append(graphic);
      value.append(document.createTextNode(entityValue(entity)));
      card.append(value, title);
      card.onclick = () => {
        selectedEntity = selectedEntity === entity.entity_id ? null : entity.entity_id;
        list.querySelectorAll("[data-entity]").forEach((item) => item.setAttribute("aria-pressed", String(item.dataset.entity === selectedEntity)));
        say(selectedEntity ? "배치할 빈 칸을 눌러 주세요" : "");
      };
      card.ondragstart = (event) => event.dataTransfer.setData("application/x-toss-entity", entity.entity_id);
      options.append(card);
    }
    group.append(heading, options);
    list.append(group);
  }
  $("ha-catalog-status").textContent = count ? `${count}개 · 불러온 시점의 상태` : entities.length ? "표시할 기기가 없습니다." : haCatalogStatus;
}
$("ha-catalog-search").oninput = renderHaCatalog;
for (const button of $("home-extra").querySelectorAll("[data-kind]")) {
  button.onclick = () => {
    selectedEntity = null;
    selectedWidget = button.dataset.kind;
    say("배치할 빈 칸을 눌러 주세요");
  };
  button.ondragstart = (event) => event.dataTransfer.setData("application/x-toss-widget", button.dataset.kind);
}

function placeEntity(id, slot) {
  const entity = entities.find((e) => e.entity_id === id && homeDomains.some(([, domains]) => domains.includes(e.domain)));
  if (!entity || pageId !== "home") return;
  const kind = ["weather", "sensor"].includes(entity.domain) ? entity.domain : "ha";
  selectedEntity = null;
  if (!placeWidget(kind, slot)) return;
  const key = sel();
  key.label = entity.name;
  key.action = kind === "ha"
    ? {type:"ha", domain:entity.domain, service:SERVICES[entity.domain][0][0], entity_id:entity.entity_id}
    : {type:kind, entity_id:entity.entity_id};
  markDirty();
  selectKey(key.id);
  renderHaCatalog();
}

const preferredWidgetWidths = { minimap: 2, weather: 2, system: 4, photo: 2, immich: 2, calendar: 2 };

function placeWidget(kind, slot) {
  if (!kind || !layout || !canAddAction(kind)) return;
  if (["sensor", "weather"].includes(kind) && !entities.some((entity) => entity.domain === kind)) return say("Home Assistant를 연결하고 기기 목록을 불러와 주세요", true);
  if (kind === "ha" && !entities.some((entity) => Object.hasOwn(SERVICES, entity.domain))) return say("Home Assistant를 연결하고 기기 목록을 불러와 주세요", true);
  selectedWidget = null;
  for (const button of $("widgets").querySelectorAll("[aria-pressed]")) button.setAttribute("aria-pressed", "false");
  const p = page();
  const preferred = preferredWidgetWidths[kind] || 1;
  const available = Math.min(preferred, p.columns - slot % p.columns);
  for (let width = available; width > 0; width--) {
    const footprint = width > 1 ? { width } : {};
    if (["photo","immich","minimap"].includes(kind) && fits([...p.keys, { slot, ...footprint, height:2 }], p.columns, p.rows)) footprint.height = 2;
    if (!fits([...p.keys, { slot, ...footprint }], p.columns, p.rows)) continue;
    addKey(slot, footprint);
    setAction(kind);
    if (kind === "photo") $("image-input").click();
    if (width < preferred && !needsHubUpdate()) say(`공간에 맞춰 ${width}×1로 놓았어요 (권장 ${preferred}×1)`);
    return true;
  }
  say("빈 칸에 위젯을 놓아 주세요", true);
}

const samples = {none:"＋", run:"▣", ha:"켜짐", sensor:"24.3 °C", weather:"맑음 · 19 °C", cpu:"24%", gpu:"56%", ram:"62%", fps:"120 FPS", system:"CPU 24% · GPU 56%\nRAM 62% · FPS 120", clock:"13:57", date:"12.11", photo:"▧", calendar:"13:57 · 12.11", minimap:"◎ 미니맵"};
for (const widget of $("widgets").querySelectorAll("[data-widget]")) {
  const thumbnail = document.createElement("span");
  thumbnail.className = "widget-thumbnail";
  thumbnail.setAttribute("aria-hidden", "true");
  if (widget.dataset.widget === "system") {
    for (const entry of [["CPU", "24%"], ["GPU", "56%"], ["RAM", "62%"], ["FPS", "120"]]) {
      const stat = document.createElement("span");
      const label = document.createElement("small");
      label.textContent = entry[0];
      const value = document.createElement("strong");
      value.textContent = entry[1];
      stat.append(label, value);
      thumbnail.append(stat);
    }
  } else {
    const graphic = widgetGraphic(widget.dataset.widget, "sunny", true);
    if (graphic) thumbnail.append(graphic);
    thumbnail.append(document.createTextNode(samples[widget.dataset.widget]));
  }
  widget.prepend(thumbnail);
  const size = document.createElement("small");
  size.className = "widget-size";
  size.textContent = `${preferredWidgetWidths[widget.dataset.widget] || 1}×1`;
  widget.append(size);
  widget.setAttribute("aria-pressed", "false");
  widget.onclick = () => {
    selectedWidget = selectedWidget === widget.dataset.widget ? null : widget.dataset.widget;
    for (const button of $("widgets").querySelectorAll("[data-widget]")) button.setAttribute("aria-pressed", String(button.dataset.widget === selectedWidget));
    say(selectedWidget ? "배치 편집의 빈 칸을 눌러 주세요" : "");
  };
  widget.ondragstart = (event) => event.dataTransfer.setData("application/x-toss-widget", widget.dataset.widget);
}

function resizeHandle(key, cell) {
  const handle = document.createElement("button");
  handle.type = "button";
  handle.className = "resize-handle";
  handle.setAttribute("aria-label", "카드 모서리에서 크기 조절");
  handle.draggable = false;
  handle.onclick = (event) => event.stopPropagation();
  handle.ondragstart = (event) => event.preventDefault();
  handle.onpointerdown = (event) => {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const p = page();
    const grid = $("grid");
    const style = getComputedStyle(grid);
    const stepX = (grid.clientWidth + parseFloat(style.columnGap)) / p.columns;
    const stepY = parseFloat(style.gridAutoRows) + parseFloat(style.rowGap);
    const start = { x: event.clientX, y: event.clientY, width: key.width || 1, height: key.height || 1 };
    let candidate = { ...key };
    let valid = true;
    const outline = document.createElement("div");
    outline.className = "resize-outline";
    cell.append(outline);
    handle.setPointerCapture(event.pointerId);
    handle.onpointermove = (move) => {
      candidate.width = Math.max(1, Math.min(p.columns - key.slot % p.columns, start.width + Math.round((move.clientX - start.x) / stepX)));
      candidate.height = Math.max(1, Math.min(p.rows - Math.floor(key.slot / p.columns), start.height + Math.round((move.clientY - start.y) / stepY)));
      valid = fits(p.keys.map((item) => item.id === key.id ? candidate : item), p.columns, p.rows);
      outline.style.width = (cell.offsetWidth + (candidate.width - start.width) * stepX) + "px";
      outline.style.height = (cell.offsetHeight + (candidate.height - start.height) * stepY) + "px";
      outline.classList.toggle("invalid", !valid);
    };
    const finish = (commit) => {
      handle.onpointermove = handle.onpointerup = handle.onpointercancel = handle.onlostpointercapture = null;
      outline.remove();
      if (!commit) return;
      if (!valid) return say("카드가 겹칩니다. 빈 칸 쪽으로 크기를 조절해 주세요", true);
      for (const dim of ["width", "height"]) {
        if (candidate[dim] > 1) key[dim] = candidate[dim];
        else delete key[dim];
        $("widget-" + dim).value = key[dim] || 1;
      }
      if (start.width !== (key.width || 1) || start.height !== (key.height || 1)) markDirty();
      renderGrid();
    };
    handle.onpointerup = () => finish(true);
    handle.onpointercancel = handle.onlostpointercapture = () => finish(false);
  };
  return handle;
}

let renderTimer;
let previewRevision = 0;
let previewBusy = false;
async function renderDevicePreview(p) {
  $("edit-title").textContent = p.id === "home" ? "스마트홈" : p.id === "deck" ? "스트림덱" : tabName(p);
  const revision = ++previewRevision;
  const draft = structuredClone(p);
  clearTimeout(renderTimer);
  $("preview-image").hidden = true;
  $("preview-status").hidden = false;
  $("preview-status").textContent = "연결 기기에서 렌더링 중…";
  const render = async () => {
    if (revision !== previewRevision) return;
    if (previewBusy) { renderTimer = setTimeout(render, 150); return; }
    previewBusy = true;
    try {
      const missing = draft.keys.some((key) => key.image && !hubImages.has(key.image));
      if (missing) throw Error("새 아이콘은 저장 후 연결 기기 미리보기에 표시됩니다");
      const png = await invoke("render_deck_preview", {page:draft});
      if (revision !== previewRevision) return;
      $("preview-image").src = "data:image/png;base64," + png;
      $("preview-image").hidden = false;
      $("preview-status").hidden = true;
    } catch (error) {
      if (revision === previewRevision) $("preview-status").textContent = String(error);
    } finally {
      previewBusy = false;
    }
  };
  renderTimer = setTimeout(render, 350);
}

new ResizeObserver(fitGrid).observe($("edit-frame"));

async function renderGrid() {
  const p = page();
  const grid = $("grid");
  grid.style.gridTemplateColumns = `repeat(${p.columns}, minmax(0, 1fr))`;
  fitGrid();
  const cells = [];
  for (let slot = 0; slot < p.columns * p.rows; slot++) {
    const key = p.keys.find((k) => k.slot === slot);
    if (!key && p.keys.some((k) => occupied(k, p.columns, p.rows).includes(slot))) continue;
    const cell = document.createElement("div");
    cell.style.gridColumn = `${slot % p.columns + 1} / span ${key?.width || 1}`;
    cell.style.gridRow = `${Math.floor(slot / p.columns) + 1} / span ${key?.height || 1}`;
    cell.className = "cell";
    if (key?.width || key?.height) cell.classList.add("expanded");
    const box = document.createElement("div");
    box.className = "slot";
    box.dataset.slot = slot;
    const cap = document.createElement("div");
    cap.className = "cap";
    if (key) {
      box.classList.add("key");
      box.classList.toggle("photo-widget", key.action.type === "photo");
      box.classList.toggle("sel", key.id === selId);
      box.draggable = true;
      box.dataset.key = key.id;
      if (readOnly(key.action)) {
        const sensor = entities.find((e) => e.entity_id === key.action.entity_id);
        const value = document.createElement("span");
        value.className = "t";
        value.textContent = sensor && !["unknown", "unavailable"].includes(sensor.state) ? entityValue(sensor) : "—";
        if (key.action.type === "metric") {
          if (key.action.metric === "clock") value.textContent = new Date().toLocaleTimeString("ko-KR", { hour:"2-digit", minute:"2-digit", hour12:false });
          else if (key.action.metric === "date") value.textContent = new Date().toLocaleDateString("ko-KR");
          else if (key.action.metric === "system") value.textContent = "CPU —   GPU —\nRAM —   FPS —";
        }
        box.classList.add("sensor");
        const graphic = widgetGraphic(key.action.metric || key.action.type, sensor?.state);
        if (graphic) box.append(graphic);
        const available = value.textContent !== "—";
        const expanded = key.width || key.height;
        if (expanded && !key.appearance) {
          const title = document.createElement("span");
          title.textContent = key.label || sensor?.name || "위젯";
          box.append(title);
        }
        if (key.action.metric === "system") {
          const metrics = document.createElement("div");
          metrics.className = "system-preview";
          metrics.dataset.columns = key.width >= 4 ? "4" : key.height >= 4 && !key.width ? "1" : "2";
          for (const name of ["CPU", "GPU", "RAM", "FPS"]) {
            const item = document.createElement("span");
            item.textContent = name + " —";
            metrics.append(item);
          }
          box.append(metrics);
        } else {
          box.append(value);
        }
        if (key.height > 1 && !available) {
          const hint = document.createElement("span");
          hint.textContent = "값 없음";
          box.append(hint);
        }
      } else if (key.image) {
        const img = document.createElement("img");
        img.alt = key.label;
        imageUrl(key.image).then((url) => {
          img.src = url;
        }).catch(() => {});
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
      if (key.appearance) {
        const look = appearance(key);
        box.style.background = look.transparent ? "transparent" : key.bg || "#FFFFFF";
        box.style.borderRadius = {none:"0",rounded:"14px",circle:"50%"}[look.shape];
        if (look.border) box.classList.add("card-border");
        cap.textContent = look.caption === "below" ? key.label : "";
        const existing = !readOnly(key.action) && !key.image ? box.querySelector(".t") : null;
        if (existing) existing.remove();
        if (look.caption === "inside" && key.label) {
          const caption = document.createElement("span");
          caption.className = key.image || readOnly(key.action) ? "inside-caption overlay" : "inside-caption";
          caption.textContent = key.label;
          const alpha = Math.round(look.caption_opacity * 255 / 100).toString(16).padStart(2, "0");
          caption.style.backgroundColor = look.caption_background + alpha;
          caption.style.borderRadius = look.caption_shape === "circle" ? "999px" : look.caption_shape === "none" ? "0" : "6px";
          box.append(caption);
        }
        for (const caption of [cap, box.querySelector(".inside-caption")].filter(Boolean)) {
          caption.style.fontFamily = fonts[look.font];
          caption.style.fontSize = `calc(${look.size}px * var(--frame-scale))`;
          caption.style.fontWeight = look.bold ? "700" : "400";
          caption.style.color = look.color;
        }
      }
      if (key.id === selId) box.append(resizeHandle(key, cell));
    } else {
      box.textContent = "+";
      box.setAttribute("aria-label", "버튼 추가");
      box.onclick = () => selectedEntity && pageId === "home" ? placeEntity(selectedEntity, slot) : selectedWidget ? placeWidget(selectedWidget, slot) : addKey(slot);
    }
    box.ondragover = (e) => {
      e.preventDefault();
      box.classList.add("over");
    };
    box.ondragleave = () => box.classList.remove("over");
    box.ondrop = (e) => {
      e.preventDefault();
      box.classList.remove("over");
      const entity = e.dataTransfer.getData("application/x-toss-entity");
      if (entity) {
        if (key) return say("빈 칸에 기기를 놓아 주세요", true);
        return placeEntity(entity, slot);
      }
      const widget = e.dataTransfer.getData("application/x-toss-widget");
      if (widget) {
        if (widget === "minimap" && key?.action.type === "none" && canAddAction(widget)) {
          selectKey(key.id);
          setAction(widget);
          return;
        }
        if (key) return say("빈 칸에 위젯을 놓아 주세요", true);
        if (["sensor", "weather"].includes(widget) && !entities.some((entity) => entity.domain === widget)) return say("Home Assistant를 연결하고 센서를 불러와 주세요", true);
        placeWidget(widget, slot);
      } else {
        moveKey(e.dataTransfer.getData("text/plain"), slot);
      }
    };
    cell.append(box, cap);
    cells.push(cell);
  }
  grid.replaceChildren(...cells);
  renderDevicePreview(p);
}

function addKey(slot, footprint = {}) {
  const key = { id: newId(), slot, ...footprint, label: "", show_label: true, mask: "rounded", bg: "#FFFFFF", action: { type: "none" } };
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
  const old = key.slot;
  if (other) other.slot = old;
  key.slot = slot;
  if (!fits(p.keys, p.columns, p.rows)) {
    key.slot = old;
    if (other) other.slot = slot;
    return say("카드가 겹치거나 배열 밖으로 나갑니다", true);
  }
  markDirty();
  renderGrid();
}

function resizeGrid(cols, rows) {
  const p = page();
  const keys = p.keys.map((k) => ({ ...k, slot: Math.floor(k.slot / p.columns) * cols + k.slot % p.columns }));
  if (p.keys.some((k) => k.slot % p.columns >= cols) || !fits(keys, cols, rows)) {
    renderAll();
    return say("카드를 옮기거나 줄인 뒤 배열을 줄여 주세요", true);
  }
  p.keys = keys;
  p.columns = cols;
  p.rows = rows;
  markDirty();
  renderAll();
}

// ---------- 오른쪽 설정 / inspector ----------
$("back-widgets").onclick = () => selectKey(null);

async function selectKey(id) {
  if (selId !== id) $("entity-search").value = "";
  selId = id;
  const key = sel();
  $("pick").hidden = !!key;
  $("insp").hidden = !key;
  edit = null;
  if (layout) renderGrid();
  if (!key) return;
  $("widget-width").max = page().columns - key.slot % page().columns;
  $("widget-height").max = page().rows - Math.floor(key.slot / page().columns);
  $("widget-width").value = key.width || 1;
  $("widget-height").value = key.height || 1;
  $("label").value = key.label;
  $("caption-background-fields").hidden = appearance(key).caption !== "inside";
  for (const [name, value] of Object.entries(appearance(key))) {
    const input = $("style-" + name);
    if (!input) continue; // 모양은 위쪽 모양 버튼이 맡음 / shape is handled by the shape buttons
    if (input.type === "checkbox") input.checked = value;
    else input.value = value;
  }
  setSeg("mask", key.appearance?.shape || key.mask || "rounded");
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
  if (a.type === "metric") return a.metric;
  if (["photo","immich","web","text_input"].includes(a.type)) return a.type;
  if (["ha", "sensor", "weather", "hotkey"].includes(a.type)) return a.type;
  const k = a.action.kind;
  return { run: "run", media_key: "media", volume: "volume", sleep: "sleep", lock: "lock" }[k] || "none";
}

const BUTTON_ACTIONS = new Set(["none", "hotkey", "text_input", "web", "run", "media", "volume", "sleep", "lock", "ha"]);
function renderAction() {
  const key = sel();
  const kind = actionKind(key.action);
  // 표시 위젯은 종류만 보여 주고, 버튼만 동작을 고름 / Display widgets show their kind; only buttons pick an action.
  const button = BUTTON_ACTIONS.has(kind);
  $("act-row").hidden = !button;
  $("kind-row").hidden = button;
  for (const option of $("act").options) {
    option.hidden = !BUTTON_ACTIONS.has(option.value) || (!canAddAction(option.value) && option.value !== kind);
  }
  $("act").value = kind;
  if (!button) $("kind-name").textContent = $("act").selectedOptions[0]?.textContent || kind;
  $("f-web").hidden = kind !== "web";
  $("f-text-input").hidden = kind !== "text_input";
  if (kind === "text_input") $("input-text").value = key.action.text;
  if (kind === "web") { $("web-url").value = key.action.url; $("web-icon-url").value = ""; }
  $("appearance").hidden = readOnly(key.action) || kind === "immich";
  $("minimap-fps-row").hidden = kind !== "minimap";
  $("minimap-crop-row").hidden = kind !== "minimap";
  $("f-immich").hidden = kind !== "immich";
  if (kind === "immich") $("immich-album").value = key.action.album;
  for (const f of ["run", "media", "volume", "ha", "hotkey"]) $("f-" + f).hidden = kind !== f && !(f === "ha" && ["sensor", "weather"].includes(kind));
  if (kind === "run") {
    const p = progs[key.id] || { program: "", args: [] };
    $("prog").value = p.program;
    $("args").value = (p.args || []).map((a) => (/\s/.test(a) ? `"${a}"` : a)).join(" ");
  }
  if (kind === "hotkey") $("shortcut").value = key.action.shortcut;
  if (kind === "media") setSeg("media", key.action.action.key);
  if (kind === "volume") setSeg("volume", key.action.action.step);
  if (["ha", "sensor", "weather"].includes(kind)) renderHaFields();
}

function setAction(kind) {
  const key = sel();
  if (!canAddAction(kind)) { renderAction(); return; }
  const pc = (action) => ({ type: "pc", action });
  const sensor = entities.find((e) => e.domain === kind);
  const control = entities.find((e) => SERVICES[e.domain]);
  if (["sensor", "weather"].includes(kind) && !sensor) { renderAction(); return say("Home Assistant 센서를 먼저 불러와 주세요", true); }
  key.action = METRICS[kind] ? { type: "metric", metric: kind } : {
    web: { type:"web", url:"" },
    photo: { type:"photo" },
    immich: { type:"immich", album:"" },
    weather: sensor ? { type: "weather", entity_id: sensor.entity_id } : { type: "none" },
    sensor: sensor ? { type: "sensor", entity_id: sensor.entity_id } : { type: "none" },
    none: { type: "none" },
    hotkey: { type: "hotkey", shortcut: "" },
    text_input: { type: "text_input", text: "" },
    run: pc({ kind: "run", name: key.id }),
    media: pc({ kind: "media_key", key: "play_pause" }),
    volume: pc({ kind: "volume", step: "up" }),
    sleep: pc({ kind: "sleep" }),
    lock: pc({ kind: "lock" }),
    ha: control
      ? { type: "ha", domain: control.domain, service: SERVICES[control.domain][0][0], entity_id: control.entity_id }
      : { type: "none" },
  }[kind];
  if (kind === "run" && !progs[key.id]) progs[key.id] = { program: "", args: [] };
  if (kind === "ha" && !entities.length) say("스마트홈 탭에서 Home Assistant를 먼저 연결해 주세요", true);
  if ((METRICS[kind] || ["sensor", "weather"].includes(kind)) && !key.label) { key.label = METRICS[kind] || sensor.name; $("label").value = key.label; }
  markDirty();
  renderAction();
  renderGrid();
}

function entityValue(entity) {
  if (entity?.domain === "weather") {
    const weather = {sunny:"맑음", cloudy:"흐림", partlycloudy:"구름 조금", rainy:"비", pouring:"폭우", snowy:"눈", "snowy-rainy":"진눈깨비", "clear-night":"맑은 밤", fog:"안개", hail:"우박", lightning:"번개", "lightning-rainy":"천둥번개와 비", windy:"바람", "windy-variant":"강한 바람", exceptional:"특이 기상"};
    return weather[entity.state] || "날씨 정보 없음";
  }
  return entity && entity.state && !["unknown", "unavailable"].includes(entity.state)
    ? [({on:"켜짐",off:"꺼짐"})[entity.state] || entity.state, entity.unit].filter(Boolean).join(" ")
    : "—";
}

function renderHaFields() {
  const key = sel();
  const select = $("entity");
  const terms = $("entity-search").value.trim().toLowerCase().split(/\s+/).filter(Boolean);
  const groups = new Map();
  for (const e of entities) {
    if (readOnly(key.action) ? e.domain !== key.action.type : !Object.hasOwn(SERVICES,e.domain)) continue;
    const text = `${e.name} ${e.entity_id}`.toLowerCase();
    if (!terms.every((term) => text.includes(term))) continue;
    if (!groups.has(e.domain)) groups.set(e.domain, []);
    groups.get(e.domain).push(e);
  }
  select.replaceChildren();
  for (const [domain, list] of groups) {
    const group = document.createElement("optgroup");
    group.label = DOMAIN_NAMES[domain] || domain;
    for (const e of list) group.append(new Option(`${e.name} · ${entityValue(e)}`,e.entity_id));
    select.append(group);
  }
  const current = entities.find((e) => e.entity_id === key.action.entity_id);
  const count = select.options.length;
  if (![...select.options].some((o) => o.value === key.action.entity_id)) {
    select.prepend(new Option(`현재 선택: ${current?.name || key.action.entity_id}`, key.action.entity_id));
  }
  select.value = key.action.entity_id;
  $("entity-summary").textContent = count ? `검색 결과 ${count}개 · 현재값 ${entityValue(current)}` : "일치하는 기기가 없어요 · 현재 선택은 유지됩니다";
  const services = readOnly(key.action) ? [] : (SERVICES[key.action.domain] || [["toggle", "토글"]]);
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
    // 이미지 마스크와 카드 모양을 하나로 / One shape for both the image mask and the card.
    const key = sel();
    key.mask = b.dataset.v;
    // 이미지 버튼은 굽는 마스크로 충분, 그 밖에는 기기가 카드 모양을 그림
    // Image keys get the baked mask; otherwise the device draws the card shape.
    if (key.appearance || !key.image) key.appearance = { ...appearance(key), shape: b.dataset.v };
    setSeg("mask", b.dataset.v);
    changed(!!edit);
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
$("image-file").onclick = () => $("image-input").click();
$("image-input").onchange = (event) => {
  takeImage(event.target.files[0]);
  event.target.value = "";
};
$("exe-icon").onclick = async () => {
  const id = selId;
  try {
    const path = progs[id]?.program || await invoke("pick_program");
    if (!path || selId !== id) return;
    const png = await invoke("exe_icon", { path });
    if (selId !== id) return;
    const bytes = Uint8Array.from(atob(png), (char) => char.charCodeAt(0));
    await takeImage(new Blob([bytes], { type:"image/png" }));
  } catch (error) {
    say(String(error), true);
  }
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
$("entity-search").oninput = () => renderHaFields();
$("duplicate-widget").onclick = () => {
  const source = sel();
  if (!source) return;
  const p = page();
  const copy = { ...structuredClone(source), id: newId() };
  const slots = Array.from({length:p.columns * p.rows}, (_, i) => (source.slot + 1 + i) % (p.columns * p.rows));
  const slot = slots.find((candidate) => fits([...p.keys, { ...copy, slot:candidate }], p.columns, p.rows));
  if (slot === undefined) return say("같은 크기로 복제할 빈 공간이 없어요", true);
  copy.slot = slot;
  if (progs[source.id]) {
    progs[copy.id] = structuredClone(progs[source.id]);
    if (actionKind(copy.action) === "run") copy.action.action.name = copy.id;
  }
  p.keys.push(copy);
  markDirty();
  selectKey(copy.id);
};
$("entity").onchange = () => {
  const key = sel();
  const e = entities.find((x) => x.entity_id === $("entity").value);
  if (!e) return;
  const before = entities.find((x) => x.entity_id === key.action.entity_id);
  key.action = ["sensor", "weather"].includes(e.domain) ? { type: e.domain, entity_id: e.entity_id } : { type: "ha", domain: e.domain, service: SERVICES[e.domain]?.[0]?.[0] || "toggle", entity_id: e.entity_id };
  if (!key.label || (before && key.label === before.name)) {
    key.label = e.name;
    $("label").value = e.name;
  }
  markDirty();
  renderHaFields();
  renderGrid();
};
for (const dimension of ["width", "height"]) {
  $("widget-" + dimension).onchange = (event) => {
    const key = sel();
    const size = Number(event.target.value);
    const previous = key[dimension];
    if (size === 1) delete key[dimension];
    else key[dimension] = size;
    if (!Number.isInteger(size) || size < 1 || size > 6 || !fits(page().keys, page().columns, page().rows)) {
      if (previous === undefined) delete key[dimension];
      else key[dimension] = previous;
      event.target.value = previous || 1;
      return say("카드가 겹치거나 배열 밖으로 나갑니다", true);
    }
    markDirty();
    renderGrid();
  };
}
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

const backupFormat = "tossfront-deck";
const backupLimit = 64 * 1024 * 1024;
function referencedImages(draft) {
  return new Set(draft.pages.flatMap((p) => p.keys.flatMap((k) => [k.image, k.source].filter(Boolean))));
}

$("backup-export").onclick = async () => {
  if (!layout) return say("배치를 먼저 불러와 주세요", true);
  try {
    const draft = structuredClone(layout);
    const images = [];
    for (const sha of referencedImages(draft)) {
      await imageUrl(sha);
      images.push({ sha, data: imgs.get(sha).data });
    }
    const blob = new Blob([JSON.stringify({format:backupFormat, version:1, layout:draft, images})], {type:"application/json"});
    if (blob.size > backupLimit) throw Error("백업 파일이 너무 커요");
    const url = URL.createObjectURL(blob);
    const link = document.createElement("a");
    link.href = url;
    link.download = "tossfront-deck-" + new Date().toISOString().slice(0,10) + ".json";
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
    say("배치와 이미지 백업을 내보냈어요");
  } catch (error) { say(String(error), true); }
};

$("backup-import").onclick = () => $("backup-file").click();
$("backup-file").onchange = async (event) => {
  const file = event.target.files[0];
  event.target.value = "";
  if (!file || !layout) return;
  try {
    if (file.size > backupLimit) throw Error("백업 파일이 너무 커요");
    const backup = JSON.parse(await file.text());
    if (backup?.format !== backupFormat || backup.version !== 1 || !Array.isArray(backup.images)) throw Error("토스프론트 배치 백업 파일이 아니에요");
    await invoke("validate_deck_backup", {layout:backup.layout});
    if (!["deck", "home"].every((id) => backup.layout.pages.some((p) => p.id === id))) throw Error("스트림덱과 스마트홈 페이지가 필요해요");
    const needed = referencedImages(backup.layout);
    const verified = new Map();
    for (const image of backup.images) {
      if (!needed.has(image?.sha) || verified.has(image.sha) || typeof image.data !== "string" || image.data.length > 550000) throw Error("백업 이미지 목록이 올바르지 않아요");
      const bytes = Uint8Array.from(atob(image.data), (char) => char.charCodeAt(0));
      if (bytes.length > 400 * 1024 || ![137,80,78,71,13,10,26,10].every((value,index) => bytes[index] === value) || await shaHex(bytes) !== image.sha) throw Error("백업 이미지 검증에 실패했어요");
      verified.set(image.sha, { data:image.data, url:"data:image/png;base64," + image.data });
    }
    if (verified.size !== needed.size) throw Error("백업에 필요한 이미지가 빠졌어요");
    if (dirty && !window.confirm("저장하지 않은 편집 내용을 백업 미리보기로 바꿀까요? 연결 기기에는 아직 적용하지 않아요.")) return;
    // Local executable paths are intentionally excluded and must be selected again.
    progs = {};
    layout = backup.layout;
    for (const [sha, entry] of verified) imgs.set(sha, entry);
    pageId = layout.pages.some((p) => p.id === pageId) ? pageId : layout.pages[0].id;
    markDirty();
    selectKey(null);
    renderAll();
    const hasPrograms = layout.pages.some((p) => p.keys.some((k) => actionKind(k.action) === "run"));
    say(hasPrograms ? "복원 미리보기 · 실행 파일을 다시 지정한 뒤 저장하세요" : "복원 미리보기 · 저장을 눌러야 적용돼요");
  } catch (error) { say(String(error), true); }
};

// ---------- 저장 / save ----------
$("save").onclick = async () => {
  if (needsHubUpdate()) return;
  const cropFields = ["x", "y", "size"].map((field) => $("minimap-" + field));
  const minimapCrop = cropFields.some((input) => input.value || input.validity.badInput)
    ? Object.fromEntries(cropFields.map((input, i) => [["x", "y", "size"][i], input.valueAsNumber]))
    : null;
  if (minimapCrop && cropFields.some((input) => !input.value || !input.checkValidity()))
    return say("미니맵 좌표 X·Y와 크기를 모두 올바르게 입력해 주세요", true);
  const minimapFps = $("minimap-fps").valueAsNumber;
  if (!Number.isInteger(minimapFps) || minimapFps < 1 || minimapFps > 60) return say("미니맵 프레임에 1~60 사이 정수를 입력해 주세요", true);
  $("save").disabled = true;
  say("저장 중…");
  clearTimeout(bakeTimer);
  try {
    const needed = referencedImages(layout);
    const images = [...needed].filter((s) => !hubImages.has(s) && imgs.has(s)).map((sha) => ({ sha, data: imgs.get(sha).data }));
    const programs = [];
    for (const p of layout.pages)
      for (const k of p.keys)
        if (actionKind(k.action) === "run") {
          const prog = progs[k.id] || { program: "", args: [] };
          programs.push({ key: k.id, label: k.label || "버튼", program: prog.program, args: prog.args || [] });
        }
    await invoke("deck_save", { layout, images, programs, minimapFps, minimapCrop });
    for (const s of needed) hubImages.add(s);
    dirty = false;
    say("저장했어요");
    renderDevicePreview(page());
  } catch (e) {
    $("save").disabled = false;
    say(String(e), true);
  }
};

// ---------- 스마트홈 연결 / Home Assistant ----------
// 연결 설정은 설정 화면에서 / Connection settings live on the settings screen.
function haState(reply) {
  if (!reply.configured) haCatalogStatus = "설정에서 Home Assistant를 연결해 주세요.";
  else if (!reply.ok) haCatalogStatus = (reply.error || "Home Assistant에 연결하지 못했어요.").split(" / ")[0];
  return reply.ok;
}

async function loadHa() {
  try {
    entities = [];
    if (haState(await invoke("ha_status"))) {
      entities = await invoke("ha_entities");
      if (layout) renderGrid();
    }
  } catch (e) {
    haCatalogStatus = "HA 기기 목록을 불러오지 못했습니다. 연결을 확인해 주세요.";
  }
  renderHaCatalog();
  if (sel()) renderAction();
}


// ---------- 연결 상태 / link ----------
function setLink(s) {
  const was = connected;
  connected = s.state === "connected";
  $("link").textContent = connected ? `● ${s.hub_name || "토스프론트"}` : "토스프론트 연결 안 됨";
  $("link").className = "state" + (connected ? " on" : "");
  $("offline").hidden = connected;
  hubDeckSchema = s.hub_deck_schema ?? null;
  $("save").disabled = !connected || !dirty || needsHubUpdate();
  if (needsHubUpdate()) say("연결 기기 수신기를 업데이트해 주세요", true);
  if (connected && !was && !dirty) load();
}

listen("status", ({ payload }) => setLink(payload));
invoke("get_view").then((v) => setLink(v.status));

$("connector-settings").onclick = () => {
  if (!dirty || window.confirm("저장하지 않은 변경이 있어요. 설정으로 이동할까요?")) window.location.assign("index.html");
};


$("immich-connect").onclick = async () => {
  const key = sel();
  if (!key || key.action.type !== "immich") return;
  const url = $("immich-url").value.trim();
  const apiKey = $("immich-key").value;
  const album = $("immich-album").value.trim();
  $("immich-key").value = "";
  $("immich-connect").disabled = true;
  try {
    await invoke("configure_immich", {url, apiKey, album});
    key.action.album = album;
    if (!key.label) key.label = "Immich 앨범";
    markDirty();
    renderGrid();
    say("앨범 접근 확인 완료 · 저장하면 연결 기기에 표시됩니다");
  } catch (error) { say(String(error), true); }
  finally { $("immich-connect").disabled = false; }
};

$("web-url").oninput = () => {
  const key = sel();
  if (key?.action.type === "web") { key.action.url = $("web-url").value; markDirty(); }
};
$("web-icon-fetch").onclick = async () => {
  const id = selId;
  try {
    const data = await invoke("fetch_web_icon", {address:$("web-url").value,iconAddress:$("web-icon-url").value || null});
    if (selId !== id) return;
    const bytes = Uint8Array.from(atob(data), (c) => c.charCodeAt(0));
    await takeImage(new Blob([bytes], {type:"image/png"}));
  } catch (error) { say(String(error), true); }
};

$("input-text").oninput = () => {
  const key = sel();
  if (key?.action.type === "text_input") { key.action.text = $("input-text").value; markDirty(); }
};
function assignShortcut(value) {
  const key = sel();
  if (key?.action.type !== "hotkey") return;
  key.action.shortcut = value;
  $("shortcut").value = value;
  markDirty();
}
$("copy-key").onclick = () => assignShortcut("Ctrl+C");
$("paste-key").onclick = () => assignShortcut("Ctrl+V");
let captureShortcut = false;
$("capture-key").onclick = () => {
  captureShortcut = true;
  $("shortcut").focus();
  say("기록할 키 조합을 눌러 주세요");
};
$("shortcut").onblur = () => { captureShortcut = false; };
$("shortcut").onkeydown = (event) => {
  if (!captureShortcut) return;
  event.preventDefault();
  event.stopPropagation();
  if (event.metaKey || !/^(?:[a-z0-9]|F(?:[1-9]|1[0-2])|Enter|Escape|Tab|Backspace| )$/i.test(event.key)) return;
  const key = event.key === " " ? "Space" : event.key.length === 1 ? event.key.toUpperCase() : event.key;
  captureShortcut = false;
  assignShortcut([event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift", key].filter(Boolean).join("+"));
};
