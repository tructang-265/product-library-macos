// Product Library UI: JS thuần, gọi lệnh Rust qua Tauri. Mọi thay đổi dữ liệu đi qua act(); Rust lưu rồi trả snapshot mới.
const invoke = (cmd, args) => window.__TAURI__.core.invoke(cmd, args);
const SWIFT_EPOCH = 978307200;
const WAITING = "Đang chờ đọc nội dung";
const SCREENS = [
  ["inbox", "Hộp thư đến"], ["library", "Thư viện"], ["overview", "Yêu cầu hiện hành"], ["changes", "Thay đổi yêu cầu"],
  ["grill", "Chốt quyết định"], ["handoff", "Bàn giao"], ["brd", "Phiên bản BRD"], ["cleanup", "Rà soát lưu trữ"], ["catalog", "Danh mục"], ["settings", "Cài đặt AI"], ["connectors", "Connectors MCP"],
];

let snap = null;          // snapshot từ Rust
let aiReady = false;
const ui = { picked: new Set(), shownIds: [], mail: "", via: "", dropped: null, tab: "wait", jobs: {},
  screen: "library", query: "", kind: "", tag: "", source: "", archived: false, selected: null, expanded: null, version: null,
  approvals: {}, suggestion: {}, advice: {}, outline: {}, ask: { question: "", hits: null, busy: false, error: "" },
  grill: freshGrill(), handoff: { focus: "", notes: "", documents: [], changes: [], preview: "", output: "", notice: "" },
  modal: null, previewURL: null, previewFor: null,
  tabs: {}, // tab đang mở của từng mục menu, để bấm lại mục thì về đúng tab
  layout: "grid", hits: null, suggest: false, option: -1, thumbs: {}, texts: {},
  allProjects: localStorage.getItem("scope") === "all", // phạm vi Tất cả Project, nhớ theo máy
};
// Thanh bên chỉ có 4 mục; mỗi mục là một trang, các màn cùng loại thành tab ở đầu trang. `ui.screen` vẫn là id của từng màn.
const MENU = [["docs", "Tài liệu", ["inbox", "library"]], ["req", "Yêu cầu", ["overview", "changes", "brd"]],
              ["flow", "Chốt & bàn giao", ["grill", "handoff"]], ["admin", "Quản lý", ["catalog", "cleanup", "settings", "connectors"]]];
const menuOf = (screen) => MENU.find(([, , ids]) => ids.includes(screen));
const COLOR_NAMES = ["Xanh mòng két", "Xanh dương", "Xanh xám", "Tím", "Đỏ gạch", "Nâu", "Xanh rêu", "Vàng đất"];

function freshGrill() {
  return { topic: "", requirement: "", source: "", rounds: [], question: "", answer: "", decision: "", rationale: "",
           term: "", definition: "", useAI: false, working: false, notice: "", completed: false, proposed: false };
}

// Tiện ích
const esc = (v) => String(v ?? "").replace(/[&<>"']/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" }[c]));
const date = (t, time = false) => t == null ? "" : new Date((t + SWIFT_EPOCH) * 1000).toLocaleString("vi-VN", time ? { dateStyle: "medium", timeStyle: "short" } : { dateStyle: "medium" });
const lib = () => snap.library;
const active = () => snap.active;
const projectOf = (d) => (lib().projects ?? []).find((p) => p.id === d.project);
// Tài liệu chưa gán Project chỉ hiện ở Hộp thư đến và phạm vi Tất cả Project.
const projectDocs = () => lib().documents.filter((d) => ui.allProjects || (d.project && d.project === active()?.id));
const BRD_SCREENS = ["overview", "changes", "grill", "handoff", "brd"];
/// Hộp thư đến dùng chung cho mọi Project và mọi kênh nhận.
const docsHere = () => ui.screen === "inbox" ? lib().documents : projectDocs();
const wide = () => ui.allProjects || ui.screen === "inbox";
const projectName = (id) => (lib().projects ?? []).find((p) => p.id === id)?.name;
const projectChanges = () => lib().changes.filter((c) => c.project === active()?.id);
const brd = () => lib().revisions.filter((r) => r.project === active()?.id);
const docById = (id) => lib().documents.find((d) => d.id === id);
const code = (c) => "CR-" + String(c.number).padStart(3, "0");
const approved = (c) => c.approvedRevision != null;
const assigned = (c) => c.requirement !== "";
const fold = (s) => String(s ?? "").normalize("NFD").replace(/\p{M}/gu, "").replace(/[đĐ]/g, "d").toLowerCase();
const sectionOf = (p, c) => p.placement[c] ?? p.sections[0] ?? "Yêu cầu";
const latestDecision = (req) => projectChanges().filter((c) => c.requirement === req && approved(c)).sort((a, b) => b.approvedRevision - a.approvedRevision)[0];

// Danh mục có ID (Tag lồng nhau, Nguồn, luật Loại) theo mô hình Paperless-ngx.
const ALGORITHMS = [["none", "Không tự gán"], ["auto", "Tự động: học từ tài liệu đã phân loại"], ["any", "Có bất kỳ từ nào"], ["all", "Có tất cả các từ"], ["exact", "Có đúng cụm"],
                    ["regex", "Biểu thức chính quy"], ["fuzzy", "Gần đúng (≥ 90%)"]];
const cat = () => lib().catalog ?? { tags: [], correspondents: [], kinds: [] };
const tagById = (id) => cat().tags.find((t) => t.id === id);
function ancestors(id) {
  const out = [];
  for (let p = tagById(id)?.parent; p != null && !out.includes(p) && out.length < 6; p = tagById(p)?.parent) out.push(p);
  return out;
}
const tagPath = (id) => [...ancestors(id).reverse(), id].map((x) => tagById(x)?.name).filter(Boolean).join(" / ");
const tagProject = (id) => [id, ...ancestors(id)].map(tagById).find((t) => t?.project)?.project ?? null;
const byPath = (a, b) => tagPath(a.id).localeCompare(tagPath(b.id), "vi");
const tagsFor = (pid) => cat().tags.filter((t) => [null, pid || null].includes(tagProject(t.id))).sort(byPath);
const scopedTags = () => wide() ? cat().tags.slice().sort(byPath) : tagsFor(active()?.id);
const sourceName = (id) => cat().correspondents.find((c) => c.id === id)?.name;
const hasTagNamed = (d, name) => (d.tagIds ?? []).some((t) => tagById(t)?.name === name);
/// Tag hiển thị: chỉ tag sâu nhất của mỗi nhánh, ghi cả đường dẫn.
const leafTags = (d) => (d.tagIds ?? []).filter((t) => tagById(t) && !(d.tagIds ?? []).some((o) => ancestors(o).includes(t)));
const tagColor = (id) => tagById(id)?.color ?? snap.tagColors[id % snap.tagColors.length];
/// Tag phân loại: mọi tag trừ tag gốc Project (cùng điều kiện với backend).
const hasClassTag = (d) => (d.tagIds ?? []).some((t) => tagById(t) && !tagById(t).project);
const tagBadges = (d) => leafTags(d).map((t) => `<span class="tag" style="background:${tagColor(t)}" title="${esc(tagPath(t))}">${esc(tagById(t).name)}</span>`).join("");
/// Nguồn và REQ; tag hiện riêng bằng màu.
const labels = (d) => [sourceName(d.correspondent) && `Nguồn: ${sourceName(d.correspondent)}`, ...(d.requirements ?? [])].filter(Boolean);
const ruleText = (r) => !r || r.algorithm === "none" ? "Không tự gán" : r.algorithm === "auto" ? ALGORITHMS[1][1] : `${ALGORITHMS.find(([a]) => a === r.algorithm)?.[1]}: ${r.pattern}${r.insensitive ? "" : " (phân biệt hoa thường)"}`;

function matches(d) {
  if (ui.kind && d.kind !== ui.kind) return false;
  if (ui.tag && !(d.tagIds ?? []).includes(Number(ui.tag))) return false;
  if (ui.source && d.correspondent !== Number(ui.source)) return false;
  if (!ui.query.trim()) return true;
  return ui.hits?.query === ui.query && ui.hits.rank.has(d.id);
}

// Tìm bằng Tantivy phía Rust. Kết quả cũ bị bỏ nếu người dùng đã gõ tiếp.
let searchTimer = null;
function runSearch() {
  clearTimeout(searchTimer);
  const query = ui.query;
  if (!query.trim()) { ui.hits = null; ui.suggest = false; refreshDocs(); return; }
  searchTimer = setTimeout(async () => {
    let r;
    try { r = await invoke("search", { query }); } catch (e) { showError(String(e)); return; }
    if (query !== ui.query) return;
    ui.hits = { query, rank: new Map(r.ids.map((id, i) => [id, i])), words: r.words };
    ui.option = -1;
    refreshDocs();
  }, 120);
}

/// Vẽ lại phần thân và hộp gợi ý mà không đụng ô tìm kiếm (WebView rơi ký tự nếu thay DOM giữa lúc gõ).
function refreshDocs() {
  document.getElementById("body").innerHTML = screen();
  document.getElementById("filters").innerHTML = filterRow();
  document.getElementById("sidebar").innerHTML = sidebar();
  renderSuggest();
  attachThumbs();
}

async function call(cmd, args) {
  try { return await invoke(cmd, args); } catch (e) { showError(String(e)); throw e; }
}

async function act(action) {
  const next = await call("act", { action });
  apply(next);
  return next;
}

function apply(next) {
  snap = next;
  render();
  if (ui.query.trim()) runSearch();
}

function showError(message) { ui.modal = { type: "error", message }; render(); }

let polling = false;
async function refresh() {
  if (!snap || polling) return;
  polling = true;
  let next;
  try { next = await invoke("snapshot", { known: snap.stamp }); } finally { polling = false; }
  if (!next) return; // dữ liệu chưa đổi
  snap = next;
  // Không vẽ lại khi người dùng đang gõ trong hộp thoại; lần làm mới sau sẽ cập nhật.
  if (!ui.modal) { render(); if (ui.query.trim()) runSearch(); }
}

// Vẽ giao diện. Giữ focus và vị trí con trỏ qua mỗi lần vẽ lại.
function tabBar() {
  const m = menuOf(ui.screen);
  if (!m) return "";
  const count = counts();
  return `<div class="tabs" role="tablist" aria-label="${esc(m[1])}">${m[2].map((id) => `<button role="tab" data-go="${id}" aria-selected="${ui.screen === id}">
    ${SCREENS.find(([s]) => s === id)[1]}${count[id] != null ? ` <span class="count">${count[id]}</span>` : ""}</button>`).join("")}</div>`;
}

function render() {
  if (!snap) return;
  const menu = menuOf(ui.screen);
  if (menu) ui.tabs[menu[0]] = ui.screen;
  const focused = document.activeElement;
  const keep = focused?.dataset?.bind ? { bind: focused.dataset.bind, start: focused.selectionStart, end: focused.selectionEnd } : null;
  document.getElementById("sidebar").innerHTML = sidebar();
  document.getElementById("main").innerHTML = snap.loadError
    ? header() + `<div class="empty"><p>Không gian dữ liệu chưa sẵn sàng.</p><p class="error">${esc(snap.loadError)}</p></div>`
    : tabBar() + header() + `<div id="body" style="display:contents">${screen()}</div>`;
  renderModal();
  attachPreview();
  renderSuggest();
  attachThumbs();
  updateNeeds();
  if (keep) {
    const el = document.querySelector(`[data-bind="${keep.bind}"]`);
    if (el) { el.focus(); try { el.setSelectionRange(keep.start, keep.end); } catch {} }
  }
}

const counts = () => ({ inbox: snap.loadError ? 0 : lib().documents.filter((d) => d.inbox && !d.archived).length,
                        library: snap.loadError ? 0 : projectDocs().filter((d) => !d.archived).length });

function sidebar() {
  const count = counts();
  // Mục Tài liệu hiện số tài liệu chờ phân loại (Hộp thư đến), việc cần làm ngay.
  const item = ([id, title, ids]) => `<button data-menu="${id}" ${ids.includes(ui.screen) && !currentView() ? 'aria-current="page"' : ""}>
    <span>${title}</span>${id === "docs" ? `<span class="count">${count.inbox}</span>` : ""}</button>`;
  const views = snap.loadError ? [] : lib().views ?? [];
  return `${projectBox()}${item(MENU[0])}
    ${views.length ? `<h2>Bộ lọc đã lưu</h2>${views.map((v) => `<div class="view">
      <button data-view="${v.id}" ${currentView()?.id === v.id ? 'aria-current="page"' : ""}>${esc(v.name)}</button>
      <button class="remove" data-open="deleteView" data-id="${v.id}" aria-label="Xoá bộ lọc ${esc(v.name)}">×</button></div>`).join("")}` : ""}
    ${MENU.slice(1).map(item).join("")}
    <details class="more" ${ui.help ? "open" : ""}><summary>Trợ giúp và dữ liệu</summary>
    <button data-act="tour">Hướng dẫn</button>
    <button data-act="openMirror" title="Documents/Product Library, xếp theo Project và tag">Mở thư mục tài liệu</button>
    <button data-act="openLog" title="Nhật ký thao tác trên máy bạn: giờ, tên thao tác, id, kết quả. Không có nội dung tài liệu.">Mở nhật ký thao tác</button></details>
    <div class="update">
      ${snap.queueStatus ? `<span class="small muted" role="status">${esc(snap.queueStatus)}</span>` : ""}
      ${snap.sample ? `<button data-act="exitSample">Thoát dữ liệu mẫu</button>`
        : ui.screen === "overview" && !snap.loadError && lib().documents.length ? `<button data-act="showSample">Thử dữ liệu mẫu</button>` : ""}
      ${update.version ? `<button class="primary" data-act="installUpdate">Cài bản ${esc(update.version)} và mở lại</button>`
        : `<button data-act="checkUpdate" ${update.busy ? "disabled" : ""}>Kiểm tra cập nhật</button>`}
      <span class="small muted" role="status" title="${esc(update.error)}">${esc(update.note || `Phiên bản ${snap.version}`)}</span>
    </div>`;
}

const filterOf = (v) => ({ screen: v.screen, query: v.query, kind: v.kind, tag: v.tag, source: v.source });
const currentView = () => (lib().views ?? []).find((v) => JSON.stringify(filterOf(v)) === JSON.stringify(filterOf(ui)));

/// Nguồn đến của một tài liệu đang chờ.
const viaOf = (d) => d.kind === "Email" ? "Email" : d.kind === "Biên bản họp" ? "Biên bản"
  : d.channel === "Ghi âm" || d.kind === "Ghi nhận lời nói" ? "Ghi âm" : d.file ? "Tệp" : "Ghi chú";

const isFollowed = (d) => d.seen != null && d.inbox !== true && !d.archived;
const inQueue = (d) => ui.tab === "follow" ? isFollowed(d) : d.inbox === true && !d.archived && (!ui.via || viaOf(d) === ui.via);

function viaRow() {
  const all = lib().documents.filter((d) => d.inbox === true && !d.archived);
  const chip = (v, label, n) => `<button data-via="${v}" aria-pressed="${ui.via === v}">${label} ${n}</button>`;
  const followed = lib().documents.filter(isFollowed).length;
  const tab = (v, label, n) => `<button data-tab="${v}" aria-pressed="${ui.tab === v}">${label} ${n}</button>`;
  const tabs = `<div class="seg" role="group" aria-label="Trạng thái">${tab("wait", "Chờ xử lý", all.length)}${tab("follow", "Đang theo dõi", followed)}</div>`;
  if (ui.tab === "follow") return tabs;
  return `${tabs}<div class="seg" role="group" aria-label="Lọc theo nguồn đến">${chip("", "Tất cả", all.length)}${[...new Set(all.map(viaOf))].sort().map((v) =>
      chip(v, v, all.filter((d) => viaOf(d) === v).length)).join("")}</div>
    ${[["tag", ui.tag && `Tag: ${tagPath(Number(ui.tag))}`], ["source", ui.source && `Nguồn: ${sourceName(Number(ui.source))}`], ["kind", ui.kind && `Loại: ${ui.kind}`]]
      .filter(([, l]) => l).map(([k, l]) => `<button class="chip" data-clear="${k}" aria-label="Bỏ lọc ${esc(l)}">${esc(l)} <span aria-hidden="true">×</span></button>`).join("")}`;
}

function filterRow() {
  if (ui.screen === "inbox") return viaRow();
  return `    <select data-bind="tag" aria-label="Lọc theo tag"><option value="">Tag: tất cả</option>${scopedTags().map((t) => `<option value="${t.id}" ${ui.tag === String(t.id) ? "selected" : ""}>${esc(tagPath(t.id))}</option>`).join("")}</select>
    <select data-bind="source" aria-label="Lọc theo nguồn"><option value="">Nguồn: tất cả</option>${cat().correspondents.map((c) => `<option value="${c.id}" ${ui.source === String(c.id) ? "selected" : ""}>${esc(c.name)}</option>`).join("")}</select>
    <select data-bind="kind" aria-label="Lọc theo loại"><option value="">Loại: tất cả</option>${snap.kinds.map((k) => `<option ${ui.kind === k ? "selected" : ""}>${esc(k)}</option>`).join("")}</select>
    ${ui.screen === "library" ? `<label class="row small"><input type="checkbox" data-bind="archived" ${ui.archived ? "checked" : ""}> Đã lưu trữ</label>` : ""}
    ${[["tag", ui.tag && `Tag: ${tagPath(Number(ui.tag))}`], ["source", ui.source && `Nguồn: ${sourceName(Number(ui.source))}`], ["kind", ui.kind && `Loại: ${ui.kind}`]]
      .filter(([, l]) => l).map(([k, l]) => `<button class="chip" data-clear="${k}" aria-label="Bỏ lọc ${esc(l)}">${esc(l)} <span aria-hidden="true">×</span></button>`).join("")}
    ${(ui.query.trim() || ui.tag || ui.source || ui.kind) && !currentView() ? `<button data-open="saveView">Lưu bộ lọc</button>` : ""}
    <span class="grow"></span>
    <div class="seg" role="group" aria-label="Kiểu hiển thị">${[["grid", "Lưới"], ["list", "Danh sách"]].map(([v, l]) =>
      `<button data-layout="${v}" aria-pressed="${ui.layout === v}">${l}</button>`).join("")}</div>`;
}

// Chỉ Thư viện và Hộp thư đến có phần đầu trang: thanh tìm kiếm cùng nút nhập. Project, trạng thái và dữ liệu mẫu nằm ở thanh bên.
function header() {
  if (ui.screen !== "library" && ui.screen !== "inbox") return `<h1 class="sr-only">${SCREENS.find(([id]) => id === ui.screen)[1]}</h1>`;
  const indexing = lib().documents.some((d) => d.ocrStatus === WAITING);
  return `<h1 class="sr-only">${SCREENS.find(([id]) => id === ui.screen)[1]}</h1>
  <div class="row bar"><div class="search">
    <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="11" cy="11" r="7"/><path d="m20 20-3.5-3.5"/></svg>
    <input type="search" id="q" data-bind="query" value="${esc(ui.query)}" placeholder="${aiReady && ui.screen === "library" ? "Tìm từ khoá, hoặc gõ câu hỏi cho AI" : "Tìm theo từ khoá, ví dụ: napas hoàn tiền"}"
      aria-label="Tìm trong tên, nội dung, ghi chú, tag" role="combobox" aria-autocomplete="list" aria-controls="suggest" aria-expanded="false" autocomplete="off">
    <div id="suggest" class="suggest" role="listbox" aria-label="Gợi ý" hidden></div>
  </div>
  ${ui.screen === "library" && aiReady ? `<button data-act="ask" data-need="query" title="AI trả lời bằng cách chọn tài liệu liên quan cho chữ đang gõ. Phím tắt: ⌘/Ctrl + Enter" ${ui.ask.busy ? "data-block" : ""}>${ui.ask.busy ? "Đang tìm…" : "✦ Hỏi AI"}</button>` : ""}
  ${addMenu()}</div>
  ${ui.screen === "inbox" && ui.dropped ? `<div class="row" role="status"><span class="small muted">Đã bỏ “${esc(ui.dropped.title)}”, tài liệu nằm ở mục lưu trữ.</span><button data-act="undoDrop">Hoàn tác</button></div>` : ""}
  ${ui.screen === "inbox" && ui.mail ? `<span class="status" role="status">${esc(ui.mail)}</span>` : ""}
  <div class="row" id="filters">${filterRow()}</div>
  ${indexing ? `<span class="status">Đang đọc nội dung tệp…</span>` : ""}
  ${ui.screen === "library" && aiReady ? askPanel() : ""}`;
}

/// Hộp thư đến ghi nhận theo nguồn đến (email, biên bản, ghi âm) rồi mới phân loại; Thư viện thêm tài liệu lưu trữ.
function addMenu() {
  const off = snap.sample ? "disabled" : "";
  const item = (attrs, label) => `<button ${attrs} ${off}>${label}</button>`;
  const inbox = ui.screen === "inbox";
  const items = inbox ? [
    item(`data-act="inboxMail"`, "Lấy email từ Gmail"),
    item(`data-open="document" data-kind="Email"`, "Dán email, tin nhắn"),
    item(`data-open="document" data-kind="Biên bản họp"`, "Dán biên bản họp"),
    item(`data-open="record"`, "Ghi âm"),
    item(`data-act="importFiles"`, "Nhập tệp đính kèm"),
  ] : [
    item(`data-act="importFiles"`, "Nhập tệp"),
    item(`data-act="importFolder"`, "Nhập thư mục"),
    item(`data-open="document"`, "Viết ghi chú"),
  ];
  return `<details class="menu" id="add-menu"><summary class="primary">${inbox ? "Ghi nhận" : "Thêm tài liệu"}</summary><div class="menu-items">${items.join("")}</div></details>`;
}

// Project và các nút đi kèm đứng đầu thanh bên để mọi màn đều đổi được Project.
function projectBox() {
  const p = active();
  if (!p || snap.loadError) return "";
  return `<div class="scope"><label class="small muted">Project <select data-change="project"><option value="*" ${ui.allProjects ? "selected" : ""}>Tất cả Project</option>
      ${(lib().projects ?? []).map((x) => `<option value="${x.id}" ${!ui.allProjects && x.id === p.id ? "selected" : ""}>${esc(x.name)}</option>`).join("")}</select></label>
    <div class="row"><button data-open="addProject" ${snap.sample ? "disabled" : ""}>Thêm Project</button>
    ${ui.allProjects ? "" : `<button data-open="sections">Mục BRD</button>`}</div></div>`;
}

// "Tạo đề xuất" đứng đầu hai màn BRD cần nó, không còn nằm ở đầu trang.
const proposeBar = () => ui.allProjects ? "" : `<div class="row"><span class="grow"></span><button class="primary" data-open="change" ${sourceDocs().length ? "" : "disabled"}>Tạo đề xuất</button></div>`;

function screen() {
  if (ui.allProjects && BRD_SCREENS.includes(ui.screen)) {
    return empty("Mỗi Project có BRD và mã REQ riêng. Chọn một Project ở ô Project phía trên để xem màn này.");
  }
  switch (ui.screen) {
    case "overview": return overview();
    case "library": case "inbox": return documentWorkspace();
    case "changes": return changes();
    case "grill": return grill();
    case "handoff": return handoff();
    case "brd": return revisions();
    case "catalog": return catalog();
    case "settings": return settings();
    case "connectors": return connectors();
    case "cleanup": return documentCards(snap.cleanup.map(docById).filter((d) => d && projectDocs().includes(d)), "Chưa có tài liệu trên 6 tháng cần rà soát.", true);
  }
}

const empty = (message) => `<div class="empty"><p>${esc(message)}</p></div>`;

// Thư viện và Hộp thư đến

/// shortcut: vẽ 100 thẻ mỗi lượt (2.000 thẻ một lúc mất 200 ms mỗi lần gõ); ảo hoá danh sách nếu người dùng hay mở rất sâu.
const PAGE = 100;

function documentWorkspace() {
  const list = JSON.stringify([ui.screen, ui.allProjects, active()?.id, ui.query, ui.kind, ui.tag, ui.source, ui.archived, ui.via, ui.tab]);
  if (ui.list !== list) { Object.assign(ui, { list, shown: PAGE }); ui.picked.clear(); }
  const items = docsHere().slice().reverse().filter((d) =>
    (ui.screen === "inbox" ? inQueue(d) : d.archived === ui.archived) && matches(d));
  if (ui.hits && ui.query.trim()) items.sort((a, b) => ui.hits.rank.get(a.id) - ui.hits.rank.get(b.id));
  const waiting = ui.query.trim() && ui.hits?.query !== ui.query;
  if (!items.length) return waiting ? `<span class="status">Đang tìm…</span>`
    : ui.query.trim() || ui.tag || ui.source || ui.kind ? empty("Không có tài liệu khớp. Bỏ bớt từ khoá hoặc bộ lọc.")
    : empty(ui.screen === "inbox" && ui.tab === "follow" ? "Chưa theo dõi chuỗi nào. Email, biên bản đã quyết định sẽ nằm ở đây để nhận thư trả lời."
      : ui.screen === "inbox" ? "Tài liệu mới từ mọi kênh (nhập tệp, ghi chú, MCP) nằm ở đây để phân loại và gán Project."
      : ui.allProjects ? "Chưa có tài liệu nào đã gán Project. Bấm Thêm tài liệu." : "Project này chưa có tài liệu. Bấm Thêm tài liệu, hoặc gán Project cho tài liệu ở Hộp thư đến.");
  const selected = items.find((d) => d.id === ui.selected) ?? (ui.selected && docById(ui.selected));
  return `${bulkBar(items)}
    <div class="docs ${ui.screen === "inbox" ? "queue" : ui.layout}">${items.slice(0, ui.shown).map(ui.screen === "inbox" && !snap.sample ? queueRow : docCard).join("")}</div>
    ${items.length > ui.shown ? `<div><button data-act="showMore">Hiện thêm ${Math.min(PAGE, items.length - ui.shown)} tài liệu</button></div>` : ""}
    ${selected ? `<aside id="drawer" tabindex="-1" aria-label="Chi tiết tài liệu"><div class="row spread"><span class="small muted">Chi tiết</span>
      <button data-act="closeDoc" aria-label="Đóng chi tiết">Đóng</button></div>${documentDetail(selected)}</aside>` : ""}`;
}

/// Thanh chọn nhiều: gắn tag và đánh dấu đã phân loại cho cả nhóm, không mở từng tài liệu.
function bulkBar(items) {
  if (snap.sample) return `<span class="small muted">${items.length} tài liệu</span>`;
  ui.shownIds = items.map((d) => d.id);
  const picked = ui.shownIds.filter((id) => ui.picked.has(id)).map(docById);
  const all = picked.length < items.length ? `<button data-act="pickAll">Chọn tất cả ${items.length}</button>` : "";
  if (!picked.length) return `<div class="row"><span class="small muted">${items.length} tài liệu</span><span class="grow"></span>${all}</div>`;
  // Chỉ tag dùng được cho mọi tài liệu đang chọn (tag chung hoặc cùng Project).
  const tags = picked.map((d) => tagsFor(d.project)).reduce((a, b) => a.filter((t) => b.some((x) => x.id === t.id)));
  const ready = picked.every(hasClassTag);
  return `<div class="row bulk" role="group" aria-label="Thao tác cho tài liệu đã chọn"><strong>Đã chọn ${picked.length}</strong>
    <select data-bulktag aria-label="Gắn tag cho tài liệu đã chọn"><option value="">+ Gắn tag</option>${tags.map((t) =>
      `<option value="${t.id}">${esc(tagPath(t.id))}</option>`).join("")}<option value="new">Tag mới…</option></select>
    ${ui.screen === "inbox" ? `<button class="primary" data-act="classifyMany" ${ready ? "" : `disabled title="Gắn tag cho mọi tài liệu đã chọn trước"`}>Đánh dấu đã phân loại</button>` : ""}
    <span class="grow"></span>${all}<button data-act="pickNone">Bỏ chọn</button></div>`;
}

/// Một dòng ở hàng chờ hoặc đang theo dõi: xem nguồn, sửa Project và tag tại chỗ, rồi quyết định.
function queueRow(d) {
  const who = d.sender || d.speaker, job = jobOf(d), follow = ui.tab === "follow";
  const ai = aiReady && !snap.sample, need = d.project ? "" : `disabled title="Chọn Project trước"`;
  const n = job?.items?.length;
  const analyze = !ai ? "" : job?.busy ? `<button class="primary" disabled>AI đang đọc…</button>`
    : n ? `<button class="primary" data-act="findings" data-id="${d.id}">Xem ${n} thay đổi</button>`
    : `<button class="primary" data-act="analyze" data-id="${d.id}" ${need}>Phân tích yêu cầu</button>`;
  const actions = follow ? `<button data-act="addReply" data-id="${d.id}">Dán thư trả lời</button>
      <button data-act="unfollow" data-id="${d.id}">Ngừng theo dõi</button>`
    : `${analyze}
      <button ${ai ? "" : `class="primary"`} data-act="decidePropose" data-id="${d.id}" ${need}>Tự nhập đề xuất</button>
      <button data-act="markClassified" data-id="${d.id}" ${hasClassTag(d) ? "" : `disabled title="Gắn ít nhất một tag trước"`}>Chỉ lưu</button>
      <button data-act="decideDrop" data-id="${d.id}">Bỏ</button>`;
  return `<article class="doc" ${d.id === ui.selected ? 'aria-current="true"' : ""}>
    <input type="checkbox" class="pick" data-pick="${d.id}" ${ui.picked.has(d.id) ? "checked" : ""} aria-label="Chọn ${esc(d.title)}">
    <div class="q-main">
      <button class="doc-open" data-select="${d.id}">
        <span class="small muted">${esc([!follow && d.seen != null && "Có thư mới", viaOf(d), who, date(d.receivedAt ?? d.added, true)].filter(Boolean).join(" · "))}</span>
        <strong>${esc(d.title)}</strong>
        <span class="q-excerpt">${esc(excerpt(d))}</span>
      </button>
      ${d.ocrStatus === WAITING ? `<span class="status">Đang đọc nội dung…</span>` : d.aiNote ? `<span class="status">${esc(d.aiNote)}</span>` : ""}
      ${job?.error ? `<span class="small error" role="status">${esc(job.error)}</span>` : n === 0 ? `<span class="status" role="status">AI không thấy thay đổi yêu cầu nào. Model nhỏ có thể sót, hãy đọc lại.</span>` : ""}
      <div class="row">
        <select data-setproject="${d.id}" aria-label="Project của ${esc(d.title)}"><option value="">Chọn Project</option>${(lib().projects ?? []).map((x) =>
          `<option value="${x.id}" ${x.id === d.project ? "selected" : ""}>${esc(x.name)}</option>`).join("")}</select>
        ${tagEditor(d)}
      </div>
    </div>
    <div class="q-act">${actions}</div>
  </article>`;
}

/// Kết quả phân tích chỉ đúng với nội dung đã đọc: có thư mới thì bỏ.
const jobOf = (d) => ui.jobs[d.id]?.notes === d.notes ? ui.jobs[d.id] : undefined;

/// AI chạy nền: không khoá màn hình, kết quả nằm chờ trên dòng tài liệu.
// shortcut: kết quả chỉ giữ trong phiên; đóng app thì phân tích lại.
async function analyze(id) {
  const d = docById(id);
  if (jobOf(d)?.busy) return;
  const job = (ui.jobs[id] = { busy: true, notes: d.notes });
  render();
  try { job.items = await invoke("ai_analyze", { id }) ?? []; }
  catch (e) { job.error = String(e); }
  job.busy = false;
  render();
}

const excerpt = (d) => d.excerpt ?? ""; // đoạn trích do Rust tính sẵn trong snapshot

function docCard(d) {
  const thumb = d.file && previewable(d.file) ? `<img data-thumb="${d.id}" alt="">` : `<span class="page">${esc(excerpt(d))}</span>`;
  const sub = [wide() && (projectName(d.project) ?? "Chưa gán Project"), d.kind, date(d.added), sourceName(d.correspondent)].filter(Boolean).join(" · ");
  // Tag đứng đầu thẻ, bấm để lọc; phần còn lại là một nút mở chi tiết (không lồng nút trong nút).
  const tags = leafTags(d).map((t) => `<button class="tag" data-filter="${t}" style="background:${tagColor(t)}" title="Lọc theo tag ${esc(tagPath(t))}">${esc(tagById(t).name)}</button>`).join("");
  const pick = snap.sample || (ui.screen !== "library" && ui.screen !== "inbox") ? "" : `<input type="checkbox" class="pick" data-pick="${d.id}" ${ui.picked.has(d.id) ? "checked" : ""} aria-label="Chọn ${esc(d.title)}">`;
  return `<article class="doc" ${d.id === ui.selected ? 'aria-current="true"' : ""}>
    <div class="badges doc-tags">${pick}${tags || `<span class="small muted">Chưa có tag</span>`}</div>
    <button class="doc-open" data-select="${d.id}">
      <span class="thumb">${thumb}</span>
      <span class="doc-body"><strong>${esc(d.title)}</strong><span class="small muted">${esc(sub)}</span>
        ${d.inbox ? `<span class="state">Chờ phân loại</span>` : ""}${d.ocrStatus === WAITING ? `<span class="status">Đang đọc nội dung…</span>` : ""}</span>
    </button>
  </article>`;
}

/// Ảnh trang đầu: tải một lần mỗi tài liệu, lỗi thì hiện đoạn chữ thay ảnh.
async function attachThumbs() {
  for (const img of document.querySelectorAll("img[data-thumb]:not([src])")) {
    const id = img.dataset.thumb;
    if (!(id in ui.thumbs)) {
      ui.thumbs[id] = invoke("thumbnail", { id }).then((b) => URL.createObjectURL(new Blob([new Uint8Array(b)], { type: "image/jpeg" })), () => null);
    }
    const url = await ui.thumbs[id];
    document.querySelectorAll(`img[data-thumb="${id}"]:not([src])`).forEach((el) => {
      if (url) el.src = url; else el.outerHTML = `<span class="page">${esc(excerpt(docById(id) ?? {}))}</span>`;
    });
  }
}

/// Gợi ý dưới ô tìm: hoàn tất từ cuối (từ điển Tantivy) và tài liệu khớp nhất.
function suggestOptions() {
  if (!ui.suggest || ui.hits?.query !== ui.query) return [];
  const docs = [...ui.hits.rank.keys()].map(docById).filter((d) => d && docsHere().includes(d)).slice(0, 5);
  return [...ui.hits.words.map((w) => ({ word: w })), ...docs.map((d) => ({ doc: d }))];
}

function renderSuggest() {
  const box = document.getElementById("suggest"), input = document.getElementById("q");
  if (!box) return;
  const opts = suggestOptions();
  box.hidden = !opts.length;
  input.setAttribute("aria-expanded", String(opts.length > 0));
  input.setAttribute("aria-activedescendant", ui.option >= 0 && opts.length ? `opt-${ui.option}` : "");
  if (!opts.length) { box.innerHTML = ""; return; }
  const typed = fold(ui.query).trim();
  const option = (o, i) => o.word
    ? `<div class="opt" role="option" id="opt-${i}" data-option="${i}" aria-selected="${i === ui.option}"><span>${esc(typed)}<mark>${esc(o.word.text.slice(typed.length))}</mark></span><span class="k">${o.word.count} tài liệu</span></div>`
    : `<div class="opt" role="option" id="opt-${i}" data-option="${i}" aria-selected="${i === ui.option}"><span>${esc(o.doc.title)}</span><span class="k">${esc(o.doc.kind)} · ${date(o.doc.added)}</span></div>`;
  const words = opts.filter((o) => o.word).length;
  box.innerHTML = (words ? `<h3>Từ</h3>` : "") + opts.slice(0, words).map(option).join("")
    + (opts.length > words ? `<h3>Tài liệu</h3>` + opts.slice(words).map((o, i) => option(o, i + words)).join("") : "")
    + `<div class="hint">Khớp đủ mọi từ, không cần dấu. <kbd>↑</kbd> <kbd>↓</kbd> chọn, <kbd>Enter</kbd> mở, <kbd>Esc</kbd> đóng.</div>`;
}

function pickOption(i) {
  const o = suggestOptions()[i];
  if (!o) return;
  if (o.word) { ui.query = o.word.text + " "; document.getElementById("q").value = ui.query; ui.suggest = false; runSearch(); }
  else { ui.suggest = false; ui.selected = o.doc.id; render(); document.getElementById("drawer")?.focus(); }
}

function documentDetail(d) {
  const origin = [`Project · ${projectName(d.project) ?? "Chưa gán"}`, d.channel && `Kênh · ${d.channel}`, d.sender && `Người gửi · ${d.sender}`, d.speaker && `Người nói · ${d.speaker}`, d.recordedBy && `Người ghi · ${d.recordedBy}`,
                  d.receivedAt != null && `Ngày · ${date(d.receivedAt, true)}`].filter(Boolean);
  const s = ui.suggestion[d.id];
  return `<section class="detail" aria-label="Chi tiết tài liệu">
    <h3 style="font-size:21px">${esc(d.title)}</h3>
    <span class="muted">${esc(d.kind)} · ${date(d.added)}</span>
    ${origin.length ? `<span class="small muted">${esc(origin.join(" · "))}</span>` : ""}
    ${tagEditor(d)}
    ${labels(d).length ? `<span class="tags">${esc(labels(d).join(" · "))}</span>` : ""}
    <div class="row">
      <button data-open="document" data-id="${d.id}">Sửa thông tin</button>
      ${d.inbox ? `<button data-act="markClassified" data-id="${d.id}" ${hasClassTag(d) ? "" : `disabled aria-describedby="need-tag"`}>Đánh dấu đã phân loại</button>` : ""}
      ${d.file ? `<button data-act="openOriginal" data-id="${d.id}">Mở tệp gốc</button>` : ""}
      ${d.link ? `<button data-act="openLink" data-id="${d.id}" title="${esc(d.link)}">Mở liên kết</button>` : ""}
      <details class="menu"><summary>Khác</summary><div class="menu-items">
      ${(d.file || d.link) && d.ocrStatus !== WAITING && !snap.sample ? `<button data-act="reindex" data-id="${d.id}">Đọc lại nội dung</button>` : ""}
      <button data-act="toggleArchive" data-id="${d.id}">${d.archived ? "Khôi phục" : "Chuyển vào lưu trữ"}</button>
      <button class="danger" data-open="deleteDocument" data-id="${d.id}" ${snap.sample ? "disabled" : ""}>Xoá tài liệu</button>
      </div></details>
    </div>
    ${d.inbox && !hasClassTag(d) ? `<span class="small muted" id="need-tag">Thêm ít nhất một tag để đánh dấu đã phân loại.</span>` : ""}
    ${(d.sourceDocuments ?? []).map((id) => docById(id)).filter(Boolean).map((x) => `<button class="link" data-source="${x.id}">↗ ${esc(x.title)}</button>`).join("")}
    ${d.aiNote && d.inbox ? `<span class="status">${esc(d.aiNote)}</span>` : ""}
    ${d.summary && !d.outline ? `<p class="muted">${esc(d.summary)}</p>` : ""}
    ${outlineBlock(d)}
    ${aiReady && !snap.sample ? `<div class="ai">${s?.result ? `
        <strong>Gợi ý của AI</strong>
        ${s.result.projectName ? `<span class="small">Project: ${esc(s.result.projectName)}</span>` : ""}
        <span class="small">Tag: ${esc(s.result.tags.join(" · ") || "không có tag phù hợp trong danh mục")}</span>
        ${s.result.newTags.length ? `<span class="small">Tag mới (AI tạo): ${esc(s.result.newTags.join(" · "))}</span>` : ""}
        ${s.result.correspondentName ? `<span class="small">Nguồn: ${esc(s.result.correspondentName)}</span>` : ""}
        ${s.result.kind ? `<span class="small">Loại: ${esc(s.result.kind)}</span>` : ""}
        ${s.result.requirements.length ? `<span class="small">REQ: ${esc(s.result.requirements.join(", "))}</span>` : ""}
        <span>${esc(s.result.summary)}</span>
        <div class="row"><button data-act="acceptSuggestion" data-id="${d.id}">Nhận gợi ý</button><button data-act="dropSuggestion" data-id="${d.id}">Bỏ qua</button></div>`
      : `<div><button data-act="suggest" data-id="${d.id}" ${s?.busy ? "disabled" : ""}>${s?.busy ? "AI đang đọc…" : d.project ? "✦ Gợi ý tag, nguồn, loại, REQ" : "✦ Gợi ý Project, tag, nguồn, loại"}</button></div>`}
      ${s?.error ? `<span class="small error">${esc(s.error)}</span>` : ""}</div>` : ""}
    ${d.notes ? `<p style="white-space:pre-wrap">${esc(d.notes)}</p>` : ""}
    ${d.file && previewable(d.file) ? `<div id="preview" data-id="${d.id}" data-kind="${previewKind(d.file)}"></div>` : ""}
    ${d.ocrStatus ? `<span class="status">${esc(d.ocrStatus)}</span>` : ""}
    ${d.hasText ? `<details data-text-for="${d.id}"><summary>Văn bản tìm kiếm</summary><p style="white-space:pre-wrap"></p></details>` : ""}
  </section>`;
}

/// Tag AI hoặc luật đã gắn, người dùng bỏ hoặc thêm ngay tại đây.
function tagEditor(d) {
  const rest = tagsFor(d.project).filter((t) => !(d.tagIds ?? []).includes(t.id));
  return `<div class="row tag-edit">${leafTags(d).map((t) => `<span class="tag" style="background:${tagColor(t)}" title="${esc(tagPath(t))}">${esc(tagById(t).name)}
      <button data-act="removeTag" data-id="${d.id}" data-tag="${t}" aria-label="Bỏ tag ${esc(tagById(t).name)}">×</button></span>`).join("")}
    <select data-addtag="${d.id}" aria-label="Thêm tag"><option value="">+ Thêm tag</option>${rest.map((t) =>
      `<option value="${t.id}">${esc(tagPath(t.id))}</option>`).join("")}<option value="new">Tag mới…</option></select></div>`;
}

const extOf = (f) => f.split(".").pop().toLowerCase();
const previewKind = (f) => extOf(f) === "pdf" ? "pdf" : "image";
const previewable = (f) => ["pdf", "png", "jpg", "jpeg", "gif", "webp", "bmp"].includes(extOf(f));

async function attachPreview() {
  const box = document.getElementById("preview");
  if (!box) return;
  const id = box.dataset.id;
  if (ui.previewFor !== id) {
    if (ui.previewURL) URL.revokeObjectURL(ui.previewURL);
    ui.previewURL = null;
    ui.previewFor = id;
    try {
      const bytes = await invoke("preview_bytes", { id });
      const type = box.dataset.kind === "pdf" ? "application/pdf" : "image/" + extOf(docById(id).file).replace("jpg", "jpeg");
      ui.previewURL = URL.createObjectURL(new Blob([new Uint8Array(bytes)], { type }));
    } catch (e) { box.innerHTML = `<span class="status">${esc(e)}</span>`; return; }
  }
  const current = document.getElementById("preview");
  if (current && ui.previewURL && current.dataset.id === id) {
    current.innerHTML = current.dataset.kind === "pdf"
      ? `<iframe class="preview" src="${ui.previewURL}" title="Xem trước PDF"></iframe>`
      : `<img class="preview" src="${ui.previewURL}" alt="Xem trước ảnh">`;
  }
}

// Văn bản trích xuất không nằm trong snapshot (có thể dài hàng trăm KB); lấy khi người dùng mở phần xem văn bản.
// Khoá có ocrStatus nên đọc lại tệp xong (OCR, AI) thì lần mở sau lấy bản mới.
const docText = (d, limit) => {
  const key = `${d.id}|${limit ?? ""}|${d.ocrStatus ?? ""}`;
  return ui.texts[key] ??= invoke("document_text", { id: d.id, limit: limit ?? null }).catch((e) => { delete ui.texts[key]; throw e; });
};
document.addEventListener("toggle", async (e) => {
  const box = e.target;
  const d = box.open && box.dataset?.textFor && docById(box.dataset.textFor);
  const out = d && box.querySelector("p");
  if (!out) return;
  const limit = box.dataset.limit ? Number(box.dataset.limit) : null;
  out.textContent = "Đang tải…";
  try {
    const text = await docText(d, limit);
    // Màn rà soát hiện ghi chú rồi đến văn bản trích xuất, cắt ở `limit`.
    out.textContent = limit ? (`${d.notes}\n${text}`.trim().slice(0, limit) || "Tài liệu chưa có văn bản trích xuất hoặc ghi chú.") : text;
  } catch (err) { out.textContent = String(err); }
}, true);

function askPanel() {
  const a = ui.ask;
  if (!a.busy && !a.hits && !a.error) return "";
  return `<div class="ai"><div class="row"><span class="small grow">Hỏi AI: <strong>${esc(a.question)}</strong></span>
      ${a.hits || a.error ? `<button data-act="closeAsk">Đóng</button>` : ""}</div>
    ${a.busy ? `<span class="small muted">Đang tìm tài liệu liên quan…</span>` : ""}
    ${a.error ? `<span class="small error">${esc(a.error)}</span>` : ""}
    ${a.hits && !a.hits.length ? `<span class="small muted">Không tìm thấy tài liệu liên quan ${ui.allProjects ? "trong thư viện" : "trong Project này"}.</span>` : ""}
    ${(a.hits ?? []).map((h) => `<button class="link" data-source="${h.id}"><strong>${esc(h.title)}</strong><br><span class="small muted">${esc(h.reason)}</span></button>`).join("")}
  </div>`;
}

// Yêu cầu hiện hành, Thay đổi yêu cầu

function overview() {
  const pending = projectChanges().filter((c) => !approved(c) && !c.rejected);
  if (!projectDocs().length) {
    return `<div class="card"><h3>Đưa quyết định trong cuộc họp vào BRD</h3>
      <span class="muted">Thêm biên bản, tạo đề xuất có dẫn nguồn và duyệt để phát hành BRD đầu tiên.</span>
      <div class="row"><button class="primary" data-open="document">Thêm biên bản</button><button data-act="showSample">Thử bằng dữ liệu mẫu</button></div></div>`;
  }
  const p = active();
  const current = Object.keys(p.requirements).sort();
  const last = brd().at(-1);
  return proposeBar() + `<div class="cards">
      <div class="card"><span class="small muted">Yêu cầu có hiệu lực</span><span class="stat">${current.length}</span></div>
      <div class="card"><span class="small muted">Đề xuất chờ duyệt</span><span class="stat">${pending.length}</span></div>
      <button class="card" data-version=""><span class="small muted">BRD hiện hành</span><span class="stat">${last ? "v" + last.id : "—"}</span></button>
    </div>
    ${pending.length ? `<h3>Chờ quyết định</h3>${pending.slice().reverse().map((c) => decisionCard(c, true)).join("")}` : ""}
    <h3>Yêu cầu đã chốt</h3>
    ${current.length ? "" : `<span class="muted">Yêu cầu sẽ xuất hiện ở đây sau lần duyệt đầu tiên.</span>`}
    ${current.map((req) => {
      const c = latestDecision(req);
      if (!c) return "";
      const linked = projectDocs().filter((d) => (d.requirements ?? []).includes(req) && d.id !== c.source);
      return decisionCard(c, false, `${linked.map((d) => `<button class="link" data-source="${d.id}">↗ ${esc(d.title)} · tài liệu liên quan</button>`).join("")}
        <label class="row small muted">Mục BRD <select data-move="${esc(req)}">${p.sections.map((s) =>
        `<option ${sectionOf(p, req) === s ? "selected" : ""}>${esc(s)}</option>`).join("")}</select></label>`);
    }).join("")}`;
}

function decisionCard(c, controls, extra = "") {
  const source = docById(c.source);
  return `<div class="card">
    <div class="row spread"><div class="row">
      <strong class="mono">${assigned(c) ? esc(c.requirement) : `Chưa gán REQ · gợi ý ${esc(c.suggested ?? "new")}`}</strong>
      ${c.origin?.startsWith("mcp") ? `<span class="small mono muted">${esc(c.origin)}</span>` : ""}</div>
      ${approved(c) ? `<button class="link" data-version="${c.approvedRevision}">${code(c)} · BRD v${c.approvedRevision}</button>` : `<span class="small mono muted">${code(c)}</span>`}
    </div>
    ${controls && c.previous != null ? `<span class="muted">Hiện hành · ${esc(c.previous)}</span>` : ""}
    <strong>${esc(c.proposed)}</strong>
    <span class="muted">${esc(c.reason)}</span>
    ${source ? `<button class="link" data-source="${source.id}">↗ ${esc(source.title)} · ${esc(c.sourceNote)}</button>` : ""}
    ${c.approvedBy ? `<span class="small muted">Duyệt bởi ${esc(c.approvedBy)}${c.approvedAt != null ? " · " + date(c.approvedAt, true) : ""}</span>` : ""}
    ${controls ? approvalControls(c) : ""}${extra}
  </div>`;
}

/// PO xác nhận REQ đích và mục BRD rồi duyệt (US-CR-02).
function approvalControls(c) {
  const p = (lib().projects ?? []).find((x) => x.id === (c.project ?? lib().activeProject));
  if (!p) return "";
  let s = ui.approvals[c.id];
  if (!s) {
    const suggested = c.suggested && p.requirements[c.suggested] != null ? c.suggested : "";
    const req = assigned(c) ? c.requirement : suggested;
    s = ui.approvals[c.id] = { target: suggested, section: p.requirements[req] != null ? sectionOf(p, req) : p.sections[0], shown: p.requirements[suggested] ?? null, error: "" };
  }
  return `${!assigned(c) ? `<label class="row small muted">REQ đích <select data-target="${c.id}">
      <option value="">Tạo REQ mới</option>${Object.keys(p.requirements).sort().map((r) => `<option ${s.target === r ? "selected" : ""}>${esc(r)}</option>`).join("")}</select></label>
    ${s.target ? `<span class="muted">Hiện hành · ${esc(s.shown ?? "")}</span>` : `<span class="small muted">App cấp mã REQ-${String(p.nextNumber).padStart(3, "0")} khi duyệt.</span>`}` : ""}
    <label class="row small muted">Mục BRD <select data-section="${c.id}">${p.sections.map((x) => `<option ${s.section === x ? "selected" : ""}>${esc(x)}</option>`).join("")}</select></label>
    <div class="row"><button class="primary" data-act="approve" data-id="${c.id}">Duyệt và phát hành BRD</button><button data-act="reject" data-id="${c.id}">Từ chối</button></div>
    ${s.error ? `<span class="error">${esc(s.error)}</span>` : ""}`;
}

function changes() {
  const list = projectChanges();
  if (!list.length) return proposeBar() + empty("Mỗi đề xuất dẫn về tài liệu gốc. Khi duyệt, app tự tạo một phiên bản BRD.");
  return proposeBar() + list.slice().reverse().map((c) => {
    const source = docById(c.source);
    const open = !approved(c) && !c.rejected;
    return `<div class="card"><div class="row spread">
        <strong>${assigned(c) ? esc(c.requirement) : `Chưa gán REQ · gợi ý ${esc(c.suggested ?? "new")}`} · ${code(c)}</strong>
        <span class="small ${approved(c) ? "tags" : "muted"}">${approved(c) ? "Đã duyệt" : c.rejected ? "Đã từ chối" : "Chờ duyệt"}</span></div>
      ${c.previous != null ? `<span class="muted">Trước · ${esc(c.previous)}</span>` : ""}
      <span>${esc(c.proposed)}</span><span class="muted">${esc(c.reason)}</span>
      ${source ? `<button class="link" data-source="${source.id}">↗ ${esc(source.title)} · ${esc(c.sourceNote)}</button>` : ""}
      ${c.approvedBy ? `<span class="small muted">Duyệt bởi ${esc(c.approvedBy)}</span>` : ""}
      ${open ? approvalControls(c) : ""}</div>`;
  }).join("");
}

// Phiên bản BRD, Rà soát lưu trữ

function revisions() {
  const list = brd();
  const latest = list.at(-1);
  if (!latest) return empty("BRD sẽ xuất hiện sau khi duyệt đề xuất đầu tiên.");
  const r = list.find((x) => x.id === (ui.version ?? latest.id)) ?? latest;
  const change = r.structural !== true && projectChanges().find((c) => c.approvedRevision === r.id);
  return `<div class="row">
      <label class="row small muted">Phiên bản <select data-change="version">${list.slice().reverse().map((x) =>
        `<option value="${x.id}" ${x.id === r.id ? "selected" : ""}>v${x.id}${x.id === latest.id ? " · Hiện hành" : ""}</option>`).join("")}</select></label>
      <span class="muted">${date(r.date, true)}${r.by ? " · " + esc(r.by) : ""}${r.structural ? " · Đổi cấu trúc" : ""}</span>
      <span class="grow"></span><button data-act="exportBRD" data-id="${r.id}">Xuất Markdown</button></div>
    ${change ? `<h3>Thay đổi trong bản này</h3>
      ${change.previous != null ? `<span class="muted">− ${esc(change.previous)}</span>` : ""}
      <span class="tags" style="font-size:14px">+ ${esc(change.proposed)}</span>${decisionCard(change, false)}` : ""}
    <h3>Toàn bộ BRD</h3><pre class="brd mono">${esc(r.markdown)}</pre>`;
}

function documentCards(items, message, cleanup) {
  if (!items.length) return empty(message);
  return items.map((d) => {
    const open = ui.expanded === d.id;
    const a = ui.advice[d.id];
    return `<div class="card">
      <button class="link row spread" style="color:inherit" data-expand="${d.id}" aria-expanded="${open}">
        <strong>${esc(d.title)}</strong><span class="small muted">${esc(d.kind)} ${open ? "▴" : "▾"}</span></button>
      ${open ? `<span class="small muted">${date(d.added)}</span>
        ${d.notes ? `<p style="white-space:pre-wrap;margin:0">${esc(d.notes)}</p>` : ""}
        ${cleanup && aiReady ? (a?.result ? `<span class="small"><strong>${a.result.archive ? "AI: nên lưu trữ" : "AI: nên giữ"}</strong> · ${esc(a.result.reason)}</span>`
          : `<div><button data-act="advise" data-id="${d.id}" ${a?.busy ? "disabled" : ""}>${a?.busy ? "AI đang đọc…" : "✦ Hỏi AI có nên lưu trữ"}</button></div>`) : ""}
        ${a?.error ? `<span class="small error">${esc(a.error)}</span>` : ""}
        <div class="row">${d.file ? `<button data-act="openOriginal" data-id="${d.id}">Mở tệp gốc</button>` : ""}
          <button data-act="toggleArchive" data-id="${d.id}">${d.archived ? "Khôi phục" : "Chuyển vào lưu trữ"}</button></div>` : ""}
    </div>`;
  }).join("");
}

// Chốt quyết định (bản 0.8.0 trở về trước gọi là Grill with Docs)

function grill() {
  const g = ui.grill;
  if (g.completed) {
    return `<div class="card"><h3>Đã lưu biên bản rà soát</h3>
      <span>${g.proposed ? "Mở Thay đổi yêu cầu để duyệt đề xuất và phát hành BRD." : "Mở Thư viện để xem biên bản và thuật ngữ đã lưu."}</span>
      <div><button data-act="grillReset">Bắt đầu phiên mới</button></div></div>`;
  }
  const started = g.rounds.length > 0 || g.question || g.working;
  const source = docById(g.source);
  const current = active()?.requirements[g.requirement.trim().toUpperCase()];
  const glossary = lib().documents.slice().reverse().filter((d) => !d.archived && hasTagNamed(d, "Thuật ngữ"));
  const ready = g.rounds.length >= snap.grillPrompts.length;
  const dis = started ? "disabled" : "";
  return `<div style="max-width:750px;display:flex;flex-direction:column;gap:12px">
    <input type="text" data-bind="grill.topic" value="${esc(g.topic)}" placeholder="Chủ đề cần rà soát" aria-label="Chủ đề" ${dis}>
    <input type="text" data-bind="grill.requirement" value="${esc(g.requirement)}" placeholder="Mã yêu cầu, nếu có" aria-label="Mã yêu cầu" ${dis}>
    <select data-bind="grill.source" aria-label="Tài liệu nguồn" ${dis}><option value="">Chọn tài liệu</option>${projectDocs().filter((d) => !d.archived).map((d) =>
      `<option value="${d.id}" ${g.source === d.id ? "selected" : ""}>${esc(d.title)}</option>`).join("")}</select>
    ${source ? `<details data-text-for="${source.id}" data-limit="1800"><summary>Đoạn đầu của tài liệu nguồn</summary><p style="white-space:pre-wrap"></p></details>` : ""}
    ${current != null ? `<span class="muted">✓ ${esc(current)}</span>` : ""}
    ${glossary.length ? `<details><summary>Quyết định có thuật ngữ đã lưu</summary>${glossary.slice(0, 5).map((d) => `<strong>${esc(d.title)}</strong><p style="white-space:pre-wrap">${esc(d.notes.slice(0, 1300))}</p>`).join("")}</details>` : ""}
    ${!started ? `<label class="row"><input type="checkbox" data-bind="grill.useAI" ${g.useAI ? "checked" : ""} ${aiReady ? "" : "disabled"}> Gợi ý câu hỏi bằng AI</label>
      ${aiReady ? "" : `<span class="small muted">AI chưa khả dụng. Có thể dùng câu hỏi hướng dẫn có sẵn.</span>`}
      <div><button class="primary" data-act="grillStart" data-need="grill.topic" ${source ? "" : "data-block"}>Bắt đầu rà soát</button></div>` : ""}
    ${g.notice ? `<span class="muted">${esc(g.notice)}</span>` : ""}
    ${g.rounds.map((r) => `<details><summary>Vòng ${r.id}</summary><p style="white-space:pre-wrap">${esc(r.question)}</p><p class="muted" style="white-space:pre-wrap">${esc(r.answer)}</p></details>`).join("")}
    ${g.working ? `<span class="status">Đang đối chiếu tài liệu…</span>` : ""}
    ${g.question ? `<strong>Vòng ${g.rounds.length + 1}</strong><p style="white-space:pre-wrap;margin:0">${esc(g.question)}</p>
      <textarea data-bind="grill.answer" aria-label="Câu trả lời">${esc(g.answer)}</textarea>
      <div><button class="primary" data-act="grillAnswer" data-need="grill.answer">Ghi câu trả lời</button></div>` : ""}
    ${ready ? `<h3>Quyết định</h3>
      <textarea data-bind="grill.decision" aria-label="Nội dung quyết định">${esc(g.decision)}</textarea>
      <input type="text" data-bind="grill.rationale" value="${esc(g.rationale)}" placeholder="Lý do và hệ quả" aria-label="Lý do">
      <input type="text" data-bind="grill.term" value="${esc(g.term)}" placeholder="Thuật ngữ cần lưu, nếu có" aria-label="Thuật ngữ">
      <input type="text" data-bind="grill.definition" value="${esc(g.definition)}" placeholder="Định nghĩa thuật ngữ" aria-label="Định nghĩa">
      <div class="row"><button data-act="grillSave" data-propose="false">Lưu biên bản</button>
        <button class="primary" data-act="grillSave" data-propose="true" data-need="grill.requirement">Lưu và tạo đề xuất BRD</button></div>` : ""}
    ${started && !g.working ? `<div><button data-act="grillReset">Bắt đầu lại</button></div>` : ""}
  </div>`;
}

async function grillNext() {
  const g = ui.grill;
  const prompts = snap.grillPrompts;
  if (!g.source || g.rounds.length >= prompts.length) return;
  const fallback = prompts[g.rounds.length];
  if (!g.useAI) { g.question = fallback; render(); return; }
  g.working = true;
  render();
  const history = g.rounds.slice(-2).map((r) => `${r.question.slice(0, 250)}\nAnswer: ${r.answer.slice(0, 300)}`).join("\n");
  try {
    g.question = await invoke("ai_grill", { theme: fallback, topic: g.topic.slice(0, 300), source: g.source, requirement: g.requirement, history }) || fallback;
  } catch {
    g.notice = "Không tạo được câu hỏi bằng AI. Phiên tiếp tục với câu hỏi hướng dẫn.";
    g.useAI = false;
    g.question = fallback;
  }
  g.working = false;
  render();
}

// Bàn giao

function handoff() {
  const h = ui.handoff;
  const check = (list, id, label, kind) => `<label class="row small"><input type="checkbox" data-pick="${kind}" value="${id}" ${list.includes(id) ? "checked" : ""}> ${esc(label)}</label>`;
  return `<div class="split" style="grid-template-columns:minmax(280px,1fr) minmax(290px,1fr)">
    <div style="display:flex;flex-direction:column;gap:10px">
      <input type="text" data-bind="handoff.focus" value="${esc(h.focus)}" placeholder="Mục tiêu của phiên tiếp theo" aria-label="Mục tiêu phiên tiếp theo">
      <span class="muted">Việc cần làm, câu hỏi còn mở hoặc đường dẫn ngoài thư viện</span>
      <textarea data-bind="handoff.notes" aria-label="Ghi chú bàn giao">${esc(h.notes)}</textarea>
      <details><summary>Chọn đề xuất · ${h.changes.length}</summary><div class="checks">${lib().changes.slice().reverse().map((c) => check(h.changes, c.id, `${code(c)} · ${c.requirement}`, "changes")).join("")}</div></details>
      <details><summary>Chọn tài liệu · ${h.documents.length}</summary><div class="checks">${lib().documents.slice().reverse().map((d) => check(h.documents, d.id, d.title, "documents")).join("")}</div></details>
      <div><button class="primary" data-act="handoffPreview" data-need="handoff.focus">Tạo bản xem trước</button></div>
    </div>
    <div style="display:flex;flex-direction:column;gap:10px">
      <strong>Markdown bàn giao</strong>
      <span class="small muted">Đọc lại nội dung trước khi lưu hoặc sao chép, đặc biệt là tên người và thông tin nội bộ.</span>
      <textarea class="mono" style="min-height:320px" data-bind="handoff.preview" aria-label="Bản bàn giao Markdown">${esc(h.preview)}</textarea>
      <div class="row"><button data-act="handoffSave" data-need="handoff.preview">Lưu vào thư mục tạm</button>
        <button data-act="handoffCopy" data-need="handoff.preview">Sao chép nội dung</button></div>
      ${h.output ? `<button data-act="handoffCopyPath">Sao chép đường dẫn tệp</button><span class="small mono">${esc(h.output)}</span>` : ""}
      ${h.notice ? `<span class="small muted">${esc(h.notice)}</span>` : ""}
    </div></div>`;
}

// Danh mục

function catalog() {
  const row = (name, rule, buttons) => `<div class="card"><div class="row spread"><strong>${name}</strong><div class="row">${buttons}</div></div>
    <span class="small muted">${esc(ruleText(rule))}</span></div>`;
  const tags = scopedTags();
  return `<div class="card" style="max-width:750px"><label class="row"><input type="checkbox" data-change="aiAuto" ${snap.aiAuto ? "checked" : ""} ${snap.sample ? "disabled" : ""}>
      <strong>Tự phân loại bằng AI khi nhập</strong></label>
    <span class="small muted">Sau luật tự gán, AI chọn tag, nguồn, loại, REQ trong danh mục, gợi ý Project cho tài liệu chưa gán, và tạo tối đa 2 tag
      mới khi danh mục chưa có tag tả đúng nội dung. Tài liệu vẫn ở Hộp thư đến để bạn kiểm lại. ${aiReady ? (snap.aiOnDevice ? "AI chạy trên máy này." : `Nội dung tài liệu được gửi tới ${esc(snap.aiHost)}.`)
        : "AI chưa khả dụng nên công tắc chưa có tác dụng."} <button class="link" data-go="settings">Mở Cài đặt AI</button></span></div>
    <p class="muted" style="max-width:750px">Luật tự gán chạy một lần khi tài liệu vào Hộp thư đến (tạo ghi chú, nhập tệp, MCP) và sau khi đọc xong nội dung tệp.
    Tag gốc mang tên Project; tag con của nó là feature. Tag không thuộc Project nào dùng chung cho mọi Project.
    Luật Tự động học từ tài liệu đã đánh dấu phân loại, cần ít nhất 3 tài liệu mang tag đó.</p>
    ${tags.some((t) => t.ai) ? `<p class="status" style="max-width:750px">${tags.filter((t) => t.ai).length} tag do AI tạo. Bấm Giữ nếu dùng được, hoặc Xoá.</p>` : ""}
    <div class="row spread"><h3>Tag</h3><button data-open="catalog" data-kind="tag">Thêm tag</button></div>
    ${tags.length ? tags.map((t) => row(`<span style="padding-left:${ancestors(t.id).length * 18}px"><span class="tag" style="background:${tagColor(t.id)}">${esc(t.name)}</span></span>${t.project ? ` <span class="small muted">· Project</span>` : ""}${t.ai ? ` <span class="small muted">· AI tạo</span>` : ""}`, t.rule,
      `${t.ai ? `<button data-act="keepTag" data-id="${t.id}">Giữ</button>` : ""}<button data-open="catalog" data-kind="tag" data-id="${t.id}">Sửa</button>${t.project ? "" : `<button data-open="delete" data-kind="tag" data-id="${t.id}">Xoá</button>`}`)).join("") : empty("Chưa có tag.")}
    <div class="row spread"><h3>Nguồn</h3><button data-open="catalog" data-kind="nguon">Thêm nguồn</button></div>
    ${cat().correspondents.length ? cat().correspondents.map((c) => row(esc(c.name), c.rule,
      `<button data-open="catalog" data-kind="nguon" data-id="${c.id}">Sửa</button><button data-open="delete" data-kind="nguon" data-id="${c.id}">Xoá</button>`)).join("")
      : empty("Chưa có nguồn. Ví dụ: đối tác, phòng ban, khách hàng gửi tài liệu.")}
    <h3>Loại tài liệu</h3>
    ${snap.kinds.map((k) => row(esc(k), cat().kinds.find((x) => x.kind === k)?.rule, `<button data-open="catalog" data-kind="loai" data-label="${esc(k)}">Sửa luật</button>`)).join("")}`;
}

// Tóm tắt: đoạn tổng quan và sơ đồ cây vẽ bằng danh sách lồng nhau, không cần thư viện vẽ.
function outlineBlock(d) {
  const o = d.outline, s = ui.outline[d.id];
  const button = aiReady && !snap.sample ? `<div><button data-act="outline" data-id="${d.id}" ${s?.busy ? "disabled" : ""}>${s?.busy ? "AI đang tóm tắt…" : o ? "Tóm tắt lại" : "Tóm tắt thành sơ đồ"}</button></div>` : "";
  const error = s?.error ? `<span class="small error" role="alert">${esc(s.error)}</span>` : "";
  if (!o) return button + error;
  return `<section class="outline" aria-label="Tóm tắt"><h3>Tóm tắt</h3><p>${esc(o.overview)}</p>
    <div class="tree"><strong class="root">${esc(d.title)}</strong><ul>${o.points.map((p) => `<li><strong>${esc(p.title)}</strong>
      ${p.details.length ? `<ul>${p.details.map((x) => `<li><span>${esc(x)}</span></li>`).join("")}</ul>` : ""}</li>`).join("")}</ul></div></section>
    ${button}${error}`;
}

// Cài đặt AI

// Địa chỉ API theo README; model của hãng cloud để người dùng chọn trong danh sách máy chủ trả về.
const PROVIDERS = [["ollama", "Ollama trên máy này", ""], ["openai", "OpenAI", "https://api.openai.com/v1"],
  ["gemini", "Gemini", "https://generativelanguage.googleapis.com/v1beta/openai"], ["claude", "Claude", "https://api.anthropic.com/v1"],
  ["other", "Địa chỉ khác", null]];

async function loadAI() {
  const c = await invoke("ai_config");
  const provider = PROVIDERS.find(([, , url]) => url === c.url)?.[0] ?? "other";
  ui.ai = { provider, url: c.url, model: c.model, key: "", savedURL: c.url, hasKey: c.hasKey, backups: c.backups ?? [], models: [], busy: false, ok: "", error: "" };
  render();
  if (c.hasKey || provider === "ollama") { ui.ai.models = await invoke("ai_models"); render(); }
}

function settings() {
  const a = ui.ai;
  if (!a) { loadAI(); return `<span class="status">Đang tải cài đặt…</span>`; }
  const cloud = a.provider !== "ollama";
  const kept = (a.hasKey && a.url === a.savedURL) || a.backups.some((b) => b.url === a.url);
  const page = { openai: "Lấy API key của OpenAI", gemini: "Lấy API key của Gemini", claude: "Lấy API key của Claude", ollama: "Tải Ollama" }[a.provider];
  return `<div class="card" style="max-width:620px">
    <span class="small muted">AI dùng để gắn tag, tóm tắt, gợi ý Project và đọc ảnh khó. Không cài đặt thì app vẫn tìm kiếm và gắn tag theo luật.</span>
    <label class="field">Dùng AI nào<select data-change="provider">${PROVIDERS.map(([k, label]) => `<option value="${k}" ${a.provider === k ? "selected" : ""}>${label}</option>`).join("")}</select></label>
    ${a.provider === "other" ? `<label class="field">Địa chỉ API<input type="text" data-bind="ai.url" value="${esc(a.url)}" placeholder="https://…/v1"></label>` : ""}
    ${cloud ? `<label class="field">API key<input type="password" data-bind="ai.key" value="${esc(a.key)}" autocomplete="off" placeholder="${kept ? "Đã lưu. Để trống nếu không đổi." : "Dán key vào đây"}"></label>` : ""}
    ${page ? `<div><button class="link" data-act="keyPage" data-id="${a.provider}">${page} (mở trình duyệt)</button></div>` : ""}
    <label class="field">Model<input type="text" data-bind="ai.model" value="${esc(a.model)}" list="ai-models" placeholder="${cloud ? "Bấm Lưu và thử để lấy danh sách model" : "qwen2.5:3b"}">
      <datalist id="ai-models">${a.models.map((m) => `<option value="${esc(m)}">`).join("")}</datalist></label>
    <span class="small muted">${cloud ? "Nội dung tài liệu được gửi lên máy chủ của hãng. Key lưu trên máy này, chỉ tài khoản của bạn đọc được."
      : "Model tải về máy thì tài liệu không rời máy. Model có đuôi cloud chạy trên máy chủ Ollama, nội dung tài liệu được gửi đi. Cần cài Ollama và chạy một lần: ollama pull qwen2.5:3b"}</span>
    <div class="row"><button class="primary" data-act="saveAI" ${a.busy ? "disabled" : ""}>${a.busy ? "Đang thử…" : "Lưu và thử kết nối"}</button></div>
    <span class="small" role="status">${esc(a.ok)}</span>${a.error ? `<span class="small error" role="alert">${esc(a.error)}</span>` : ""}
  </div>
  <div class="card" style="max-width:620px"><h3>AI dự phòng</h3>
    <span class="small muted">${a.backups.length ? "Khi AI đang chọn hết hạn mức, app tự gửi nội dung sang AI dưới đây, theo thứ tự."
      : "Chưa có. Lưu thêm một AI khác ở trên, AI đang dùng sẽ thành dự phòng và được gọi khi AI mới hết hạn mức."}</span>
    ${a.backups.map((b) => { const name = PROVIDERS.find(([, , url]) => url === b.url)?.[1] ?? b.url;
      return `<div class="row spread"><span>${esc(name)} · ${esc(b.model)}</span>
        <button data-act="removeBackup" data-id="${esc(b.url)}" aria-label="Bỏ ${esc(name)} khỏi dự phòng">Bỏ</button></div>`; }).join("")}
  </div>`;
}

async function saveAI() {
  const a = ui.ai;
  Object.assign(a, { busy: true, ok: "", error: "" });
  render();
  try {
    await invoke("ai_save", { url: a.url, model: a.model, key: a.key });
    Object.assign(a, { key: "", savedURL: a.url.trim().replace(/\/+$/, ""), url: a.url.trim().replace(/\/+$/, "") });
    const saved = await invoke("ai_config");
    Object.assign(a, { hasKey: saved.hasKey, backups: saved.backups ?? [] });
    a.models = await invoke("ai_models");
    a.ok = await invoke("ai_test");
  } catch (e) {
    a.error = a.models.length && !a.model ? `Đã lưu. Chọn một model trong danh sách rồi thử lại. (${e})` : String(e);
  }
  a.busy = false;
  aiReady = await invoke("ai_status");
  ui.grill.useAI = aiReady;
  apply(await invoke("snapshot"));
}

// Connectors MCP: app gọi ra máy chủ MCP bên ngoài. Kiểm tra kết nối (liệt kê công cụ); connector Google (Gmail) đăng nhập
// bằng OAuth và lấy email chỉ đọc vào Hộp thư đến.

const GMAIL_URL = "https://gmailmcp.googleapis.com/mcp/v1";
const CONN_BLANK = { id: null, name: "", url: "", token: "", mode: "bearer", clientId: "", secret: "", error: "" };

async function loadConnectors() {
  const list = await invoke("connector_list");
  const old = ui.conn ?? {};
  const queries = { ...(old.queries ?? {}) };
  list.forEach((x) => { if (x.oauth && queries[x.id] === undefined) queries[x.id] = x.oauth.query || "in:inbox newer_than:7d"; });
  ui.conn = { ...CONN_BLANK, id: old.id ?? null, name: old.name ?? "", url: old.url ?? "", mode: old.mode ?? "bearer", clientId: old.clientId ?? "",
    list, queries, tests: old.tests ?? {}, login: old.login ?? {}, fetch: old.fetch ?? {}, busy: false };
  render();
}

function connGoogle(x, c) {
  const l = c.login[x.id], f = c.fetch[x.id];
  if (!x.oauth.signedIn) {
    return `<div class="row"><button class="primary" data-act="connLogin" data-id="${x.id}" ${l?.busy ? "disabled" : ""}>${l?.busy ? "Đang chờ đăng nhập…" : "Đăng nhập Google"}</button>
      <span class="small muted">${l?.busy ? "Hoàn tất trong trình duyệt vừa mở (chờ tối đa 3 phút)." : "Mở trình duyệt để bạn đăng nhập và cho phép đọc email."}</span></div>
      ${l?.error ? `<span class="small error" role="alert">${esc(l.error)}</span>` : ""}`;
  }
  return `<span class="small" role="status">Đã đăng nhập Google, chỉ đọc email.</span>
    <label class="field">Câu tìm kiếm Gmail<input type="text" data-bind="conn.queries.${x.id}" value="${esc(c.queries[x.id] ?? "")}" placeholder="in:inbox newer_than:7d"></label>
    <div class="row"><button data-act="connFetch" data-id="${x.id}" ${f?.busy ? "disabled" : ""}>${f?.busy ? "Đang lấy…" : "Lấy email"}</button>
      <button data-act="connLogin" data-id="${x.id}" ${l?.busy ? "disabled" : ""}>${l?.busy ? "Đang chờ đăng nhập…" : "Đăng nhập lại"}</button></div>
    <span class="small muted">Lấy tối đa 25 chuỗi thư mới nhất khớp câu tìm kiếm, thư đã lấy không lấy lại. Email vào Hộp thư đến; AI không tự phân loại vì nội dung do bên ngoài gửi.</span>
    ${f?.error ? `<span class="small error" role="alert">${esc(f.error)}</span>` : ""}
    ${l?.error ? `<span class="small error" role="alert">${esc(l.error)}</span>` : ""}
    ${f?.result ? `<span class="small" role="status">Tìm thấy ${f.result.found} chuỗi thư: thêm ${f.result.added} mới, ${f.result.known} đã có${f.result.updated ? `, ${f.result.updated} chuỗi có thư mới` : ""}${f.result.failed ? `, ${f.result.failed} không đọc được` : ""}.${f.result.added ? " Xem ở Hộp thư đến." : ""}</span>` : ""}`;
}

function connectors() {
  const c = ui.conn;
  if (!c) { loadConnectors(); return `<span class="status">Đang tải connector…</span>`; }
  const editing = c.list.find((x) => x.id === c.id);
  const google = c.mode === "google";
  return `<div class="card" style="max-width:620px"><h3>Connector đã thêm</h3>
    <span class="small muted">Thêm máy chủ MCP của ứng dụng khác (ví dụ Gmail) để app biết kết nối được với ứng dụng nào và dùng được công cụ gì. Connector Gmail đăng nhập bằng tài khoản Google của bạn và lấy email về Hộp thư đến, chỉ đọc.</span>
    ${c.list.length ? c.list.map((x) => { const t = c.tests[x.id];
      return `<div class="card"><div class="row spread"><span><strong>${esc(x.name)}</strong> <span class="small muted mono">${esc(x.url)}</span></span>
        <span class="row"><button data-act="connTest" data-id="${x.id}" ${t?.busy ? "disabled" : ""}>${t?.busy ? "Đang thử…" : "Kiểm tra kết nối"}</button>
          <button data-act="connEdit" data-id="${x.id}">Sửa</button><button data-act="connDelete" data-id="${x.id}" aria-label="Xoá connector ${esc(x.name)}">Xoá</button></span></div>
        ${t?.error ? `<span class="small error" role="alert">${esc(t.error)}</span>` : ""}
        ${t?.probe ? `<span class="small" role="status">Kết nối được: ${esc(t.probe.server)} ${esc(t.probe.version)} · ${t.probe.tools.length} công cụ</span>
          <details><summary class="small">Xem công cụ</summary><ul class="small">${t.probe.tools.map((o) => `<li><strong>${esc(o.name)}</strong>${o.description ? ` · ${esc(o.description)}` : ""}</li>`).join("")}</ul></details>` : ""}
        ${x.oauth ? connGoogle(x, c) : (x.hasToken ? "" : `<span class="small muted">Chưa có token.</span>`)}</div>`; }).join("")
      : `<span class="small muted">Chưa có connector.</span>`}
  </div>
  <div class="card" style="max-width:620px"><h3>${editing ? `Sửa ${esc(editing.name)}` : "Thêm connector"}</h3>
    <label class="field">Cách đăng nhập<select data-bind="conn.mode"><option value="bearer" ${google ? "" : "selected"}>Token dán tay (Bearer)</option>
      <option value="google" ${google ? "selected" : ""}>Đăng nhập Google (Gmail)</option></select></label>
    <label class="field">Tên<input type="text" data-bind="conn.name" value="${esc(c.name)}" placeholder="Gmail"></label>
    <label class="field">Địa chỉ MCP<input type="text" data-bind="conn.url" value="${esc(c.url)}" placeholder="https://…/mcp"></label>
    ${google ? `<label class="field">Client ID<input type="text" data-bind="conn.clientId" value="${esc(c.clientId)}" autocomplete="off" placeholder="….apps.googleusercontent.com"></label>
      <label class="field">Client secret (nếu có)<input type="password" data-bind="conn.secret" value="${esc(c.secret)}" autocomplete="off"
        placeholder="${editing?.oauth?.hasSecret ? "Đã lưu. Để trống nếu không đổi." : "Ứng dụng máy tính thường không bắt buộc"}"></label>
      <details><summary class="small">Cách tạo ứng dụng OAuth trên Google Cloud</summary>
        <ol class="small"><li>Mở trang hướng dẫn của Google (developers.google.com/workspace/gmail/api/guides/configure-mcp-server), mục "Thiết lập nhanh cho mục đích cá nhân".</li>
          <li>Tạo ứng dụng OAuth loại ứng dụng máy tính (Desktop) và tick "Sử dụng ứng dụng này cho một tác nhân dựa trên AI".</li>
          <li>Chép Client ID (và secret nếu có) vào hai ô trên, bấm thêm connector rồi "Đăng nhập Google".</li></ol></details>
      <span class="small muted">App chỉ xin quyền đọc email (gmail.readonly). Token lưu trên máy này, chỉ tài khoản của bạn đọc được, và chỉ gửi tới máy chủ Google.</span>`
    : `<label class="field">Token (Bearer)<input type="password" data-bind="conn.token" value="${esc(c.token)}" autocomplete="off"
      placeholder="${editing?.hasToken ? "Đã lưu. Để trống nếu không đổi." : "Dán token nếu connector cần"}"></label>
    <span class="small muted">Chỉ dùng https (http chỉ cho localhost). Token lưu trên máy này, chỉ tài khoản của bạn đọc được.</span>`}
    <div class="row"><button class="primary" data-act="connSave" ${c.busy ? "disabled" : ""}>${editing ? "Lưu thay đổi" : "Thêm connector"}</button>
      ${editing ? `<button data-act="connCancel">Huỷ sửa</button>` : ""}</div>
    ${c.error ? `<span class="small error" role="alert">${esc(c.error)}</span>` : ""}
  </div>`;
}

async function connSave() {
  const c = ui.conn;
  const google = c.mode === "google";
  if (google && !c.clientId.trim()) { c.error = "Nhập Client ID của ứng dụng OAuth."; render(); return; }
  c.busy = true; c.error = ""; render();
  try {
    await invoke("connector_save", { id: c.id, name: c.name, url: c.url, token: google || c.token === "" ? null : c.token,
      clientId: google ? c.clientId : "", clientSecret: google && c.secret !== "" ? c.secret : null });
    Object.assign(ui.conn, CONN_BLANK);
    await loadConnectors();
  } catch (e) { c.error = String(e); c.busy = false; render(); }
}

async function connTest(id) {
  ui.conn.tests[id] = { busy: true };
  render();
  try { ui.conn.tests[id] = { probe: await invoke("connector_test", { id }) }; }
  catch (e) { ui.conn.tests[id] = { error: String(e) }; }
  render();
}

async function connLogin(id) {
  ui.conn.fetch[id] = {};
  ui.conn.login[id] = { busy: true };
  render();
  try { await invoke("connector_google_login", { id }); ui.conn.login[id] = {}; await loadConnectors(); }
  catch (e) { ui.conn.login[id] = { error: String(e) }; render(); }
}

async function connFetch(id) {
  ui.conn.login[id] = {};
  ui.conn.fetch[id] = { busy: true };
  render();
  try {
    ui.conn.fetch[id] = { result: await invoke("gmail_fetch", { id, query: ui.conn.queries[id] ?? "" }) };
    const next = await invoke("snapshot"); // thư mới và chuỗi có thư trả lời hiện ngay
    if (next) snap = next;
  }
  catch (e) { ui.conn.fetch[id] = { error: String(e) }; }
  render();
}

// Hộp thoại

function tagBoxes(pid, checked) {
  const tags = tagsFor(pid);
  return `<legend>Tag (chọn tag con thì tag cha được chọn theo)</legend>${tags.length ? tags.map((t) =>
    `<label class="row small" style="padding-left:${ancestors(t.id).length * 18}px"><input type="checkbox" value="${t.id}" ${checked.includes(t.id) ? "checked" : ""}> ${esc(t.name)}</label>`).join("")
    : `<span class="small muted">Chưa có tag. Thêm ở mục Danh mục.</span>`}`;
}

function reqBoxes(pid, checked) {
  const reqs = (lib().projects ?? []).find((p) => p.id === pid)?.requirements ?? {};
  const codes = Object.keys(reqs).sort();
  return codes.length ? `<fieldset id="f-reqs"><legend>Căn cứ cho REQ</legend>${codes.map((r) =>
    `<label class="row small"><input type="checkbox" value="${esc(r)}" ${checked.includes(r) ? "checked" : ""}> ${esc(r)} · ${esc(reqs[r].slice(0, 60))}</label>`).join("")}</fieldset>` : "";
}

// Như Paperless: chọn tag con thì chọn cả tag cha, bỏ tag cha thì bỏ cả tag con.
function bindTags(box) {
  box.querySelectorAll("#f-tags input").forEach((cb) => cb.onchange = () => {
    const id = Number(cb.value);
    box.querySelectorAll("#f-tags input").forEach((o) => {
      if (cb.checked && ancestors(id).includes(Number(o.value))) o.checked = true;
      if (!cb.checked && ancestors(Number(o.value)).includes(id)) o.checked = false;
    });
  });
}

// Ghi âm bằng micro: MediaRecorder trong cửa sổ, gửi nguyên byte cho Rust nhập như tệp ghi âm thường.
// shortcut: một đoạn ghi liền, tối đa 30 phút (~25 MB ở 48 kbps, giới hạn của API chép lời); chia đoạn nếu cần ghi dài hơn.
const REC_MAX = 30 * 60;
let rec = null; // { stream, recorder, chunks, mime, started, timer }
const RECORD_TYPES = [["audio/mp4", "mp4"], ["audio/webm;codecs=opus", "webm"], ["audio/webm", "webm"], ["audio/ogg", "ogg"]];

function recMessage(text, error = false) {
  const el = document.getElementById("rec-msg");
  if (el) { el.textContent = text; el.classList.toggle("error", error); }
}

async function recStart() {
  if (rec) return;
  const pick = window.MediaRecorder && RECORD_TYPES.find(([t]) => MediaRecorder.isTypeSupported(t));
  if (!navigator.mediaDevices?.getUserMedia || !pick) { recMessage("Cửa sổ này không hỗ trợ ghi âm. Ghi bằng ứng dụng ghi âm của máy rồi nhập tệp.", true); return; }
  let stream;
  recMessage("Chờ bạn cho phép Product Library dùng micro…");
  try { stream = await navigator.mediaDevices.getUserMedia({ audio: true }); }
  catch (e) { recMessage(`Không dùng được micro (${e.name}). Cho phép Product Library dùng micro trong Cài đặt hệ thống, mục Quyền riêng tư và bảo mật.`, true); return; }
  const recorder = new MediaRecorder(stream, { mimeType: pick[0], audioBitsPerSecond: 48000 });
  rec = { stream, recorder, chunks: [], ext: pick[1], started: Date.now(), save: false };
  recorder.ondataavailable = (e) => e.data.size && rec?.chunks.push(e.data);
  recorder.onstop = recFinish;
  recorder.start(1000);
  const tick = () => {
    const sec = Math.floor((Date.now() - rec.started) / 1000);
    const time = document.getElementById("rec-time");
    if (time) time.textContent = `${String(Math.floor(sec / 60)).padStart(2, "0")}:${String(sec % 60).padStart(2, "0")}`;
    if (sec >= REC_MAX) recStop(true);
  };
  rec.timer = setInterval(tick, 500);
  document.getElementById("rec-start").hidden = true;
  document.getElementById("rec-stop").hidden = false;
  document.getElementById("rec-dot").hidden = false;
  recMessage("Đang ghi…");
}

// save=false: đóng hộp thoại thì bỏ bản ghi, chỉ tắt micro.
async function recStop(save) {
  if (!rec) return;
  rec.save = save;
  clearInterval(rec.timer);
  if (rec.recorder.state !== "inactive") rec.recorder.stop(); else await recFinish();
}

async function recFinish() {
  const r = rec;
  if (!r) return;
  rec = null;
  r.stream.getTracks().forEach((t) => t.stop());
  if (!r.save) return;
  try {
    recMessage("Đang lưu…");
    const bytes = new Uint8Array(await new Blob(r.chunks).arrayBuffer());
    const next = await window.__TAURI__.core.invoke("import_recording", bytes, { headers: { ext: r.ext, project: (!ui.allProjects && active()?.id) || "" } });
    Object.assign(ui, { screen: "inbox", selected: next.imported?.[0] ?? null, query: "", kind: "", tag: "", source: "", archived: false });
    closeWith(next);
  } catch (e) { recMessage(String(e), true); }
}

function renderModal() {
  const box = document.getElementById("modal");
  const m = ui.modal;
  box.hidden = !m;
  if (!m) { box.innerHTML = ""; if (rec) recStop(false); return; }
  if (box.dataset.key === m.key && m.type !== "error") return; // giữ nội dung đang gõ
  box.dataset.key = m.key ?? "";
  const buttons = (save) => `<span class="error" id="modal-error"></span><div class="row" style="justify-content:flex-end">
    <button data-act="closeModal">Huỷ</button>${save ? `<button class="primary" data-act="saveModal">${save}</button>` : ""}</div>`;
  let html = "";
  if (m.type === "error") {
    html = `<h3>Không thể hoàn tất</h3><p style="white-space:pre-wrap">${esc(m.message)}</p><div class="row" style="justify-content:flex-end"><button class="primary" data-act="closeModal">Đóng</button></div>`;
  } else if (m.type === "prompt") {
    html = `<h3>${esc(m.title)}</h3>${m.extra ?? ""}<label>${esc(m.label)}${m.multiline ? `<textarea id="f-text" style="min-height:150px">${esc(m.text)}</textarea>` : `<input type="text" id="f-text" value="${esc(m.text)}">`}</label>${buttons(m.save ?? "Lưu")}`;
  } else if (m.type === "findings") {
    const d = docById(m.doc), reqs = projectOf(d)?.requirements ?? {};
    const options = (code) => `<option value="">Yêu cầu mới</option>${Object.keys(reqs).sort().map((r) =>
      `<option value="${esc(r)}" ${r === code ? "selected" : ""}>Sửa ${esc(r)}</option>`).join("")}`;
    html = `<h3>Thay đổi tìm thấy trong “${esc(d.title)}”</h3>
      <span class="small muted">Bỏ chọn mục sai, sửa lại chỗ cần, rồi áp dụng một lần. BRD cũ vẫn được giữ.</span>
      ${ui.jobs[d.id].items.map((f, i) => `<fieldset class="finding">
        <label class="row small"><input type="checkbox" data-f="on" ${f.kind === "question" ? "" : "checked"}> ${f.kind === "question" ? "Cần hỏi lại, chưa đưa vào BRD" : "Đưa vào BRD"}</label>
        <label>Yêu cầu<select data-f="code">${options(f.code)}</select></label>
        ${f.code ? `<span class="small muted">Hiện tại: ${esc(reqs[f.code] ?? "")}</span>` : ""}
        <label>Mục BRD (cho yêu cầu mới)<select data-f="section">${(projectOf(d)?.sections ?? []).map((s) => `<option ${s === "Yêu cầu chức năng" ? "selected" : ""}>${esc(s)}</option>`).join("")}</select></label>
        <label>Nội dung<textarea data-f="content">${esc(f.content)}</textarea></label>
        <span class="small muted">${esc(f.reason)}</span>
        <span class="small muted">Trích: “${esc(f.quote)}”</span></fieldset>`).join("")}${buttons("Áp dụng vào BRD")}`;
  } else if (m.type === "document") {
    const d = m.doc;
    // Tạo mới trong phạm vi Tất cả Project thì để trống Project; gán sau khi phân loại.
    const pid = d ? d.project ?? "" : ui.allProjects ? "" : active()?.id ?? "";
    html = `<h3>${d ? "Sửa thông tin tài liệu" : m.kind === "Email" ? "Ghi nhận email, tin nhắn" : m.kind ? "Ghi nhận biên bản họp" : "Tạo ghi chú"}</h3>
      <label>Tên tài liệu<input type="text" id="f-title" value="${esc(d?.title)}"></label>
      <label>Loại tài liệu<select id="f-kind">${snap.kinds.map((k) => `<option ${(d?.kind ?? m.kind ?? snap.kinds[0]) === k ? "selected" : ""}>${esc(k)}</option>`).join("")}</select></label>
      <label>Project<select id="f-project"><option value="">Chưa gán Project</option>${(lib().projects ?? []).map((x) =>
        `<option value="${x.id}" ${x.id === pid ? "selected" : ""}>${esc(x.name)}</option>`).join("")}</select></label>
      <div id="f-verbal" style="display:flex;flex-direction:column;gap:12px">
        <label>Người nói<input type="text" id="f-speaker" value="${esc(d?.speaker)}"></label>
        <label>Người ghi<input type="text" id="f-recorded" value="${esc(d?.recordedBy ?? snap.reviewer)}"></label>
        <label>Thời điểm nói<input type="datetime-local" id="f-when" value="${localInput(d?.receivedAt)}"></label></div>
      <label>Ghi chú hoặc nội dung<textarea id="f-notes">${esc(d?.notes)}</textarea></label>
      <details class="extra" ${d ? "open" : ""}><summary>Liên kết, tag, nguồn (không bắt buộc)</summary>
      <label>Liên kết<input type="text" id="f-link" value="${esc(d?.link)}" placeholder="https://… thư trên web, bài nghiên cứu, bản ghi âm"></label>
      <fieldset id="f-tags">${tagBoxes(pid, d?.tagIds ?? [])}</fieldset>
      <label>Nguồn<select id="f-source-of"><option value="">Không rõ</option>${cat().correspondents.map((c) => `<option value="${c.id}" ${d?.correspondent === c.id ? "selected" : ""}>${esc(c.name)}</option>`).join("")}</select></label>
      <div id="f-reqs-box">${reqBoxes(pid, d?.requirements ?? [])}</div></details>
      ${d ? "" : `<div><button data-act="attach" id="f-file">📎 Đính kèm tệp</button></div>`}${buttons("Lưu tài liệu")}`;
  } else if (m.type === "record") {
    html = `<h3>Ghi âm</h3>
      <p class="small muted" id="rec-msg">Ghi cuộc họp hoặc lời nói, tối đa ${REC_MAX / 60} phút. Khi dừng, app lưu vào Hộp thư đến và chép lời ở nền.</p>
      <div class="rec"><span class="rec-dot" id="rec-dot" hidden></span><strong class="mono" id="rec-time">00:00</strong></div>
      <div class="row" style="justify-content:flex-end"><button data-act="closeModal">Huỷ</button>
        <button class="primary" data-act="recStart" id="rec-start">Bắt đầu ghi</button>
        <button class="primary" data-act="recStop" id="rec-stop" hidden>Dừng và lưu</button></div>`;
  } else if (m.type === "confirm") {
    html = `<h3>${esc(m.title)}</h3><p>${esc(m.message)}</p>${buttons(m.confirm)}`;
  } else if (m.type === "catalog") {
    // Như Paperless: tag và nguồn mới mặc định Tự động; luật loại tài liệu mặc định không tự gán.
    const it = m.item, r = it?.rule ?? { algorithm: m.kind === "loai" ? "none" : "auto", pattern: "", insensitive: true };
    const blocked = it && m.kind === "tag" ? [it.id, ...cat().tags.filter((t) => ancestors(t.id).includes(it.id)).map((t) => t.id)] : [];
    const root = m.kind === "tag" && it?.project;
    html = `<h3>${m.kind === "loai" ? `Luật cho loại ${esc(m.label)}` : `${it ? "Sửa" : "Thêm"} ${m.kind === "tag" ? "tag" : "nguồn"}`}</h3>
      ${m.kind === "loai" ? "" : `<label>Tên<input type="text" id="f-name" value="${esc(it?.name)}" ${root ? "disabled" : ""}></label>`}
      ${m.kind === "tag" ? `<label>Tag cha<select id="f-parent" ${root ? "disabled" : ""}><option value="">Không có (tag gốc)</option>${scopedTags().filter((t) => !blocked.includes(t.id)).map((t) =>
        `<option value="${t.id}" ${it?.parent === t.id ? "selected" : ""}>${esc(tagPath(t.id))}</option>`).join("")}</select></label>
        ${root ? `<span class="small muted">Tag gốc của Project: tên theo Project, chỉ sửa được luật tự gán.</span>` : ""}
        <fieldset id="f-color" class="colors"><legend>Màu</legend>
          <label class="row small"><input type="radio" name="color" value="" ${it?.color ? "" : "checked"}> Tự chọn</label>
          ${snap.tagColors.map((c, i) => `<label class="row small"><input type="radio" name="color" value="${c}" ${it?.color === c ? "checked" : ""}>
            <span class="tag" style="background:${c}">${COLOR_NAMES[i]}</span></label>`).join("")}</fieldset>` : ""}
      <label>Tự gán khi tài liệu vào Hộp thư đến<select id="f-algo">${ALGORITHMS.map(([a, l]) => `<option value="${a}" ${r.algorithm === a ? "selected" : ""}>${l}</option>`).join("")}</select></label>
      <div id="f-match" style="display:flex;flex-direction:column;gap:12px">
        <label>Chuỗi khớp<input type="text" id="f-pattern" value="${esc(r.pattern)}" placeholder='napas "hoàn tiền"'></label>
        <label class="row small"><input type="checkbox" id="f-insensitive" ${r.insensitive ? "checked" : ""}> Không phân biệt hoa thường</label></div>${buttons("Lưu")}`;
  } else if (m.type === "change") {
    const reqs = active()?.requirements ?? {};
    html = `<h3>Tạo đề xuất thay đổi</h3>
      <label>Yêu cầu<select id="f-code"><option value="">Yêu cầu mới · ${esc(snap.nextCode)} (app tự cấp mã)</option>${Object.keys(reqs).sort().map((r) =>
        `<option value="${esc(r)}">Sửa ${esc(r)} · ${esc(reqs[r].slice(0, 60))}</option>`).join("")}</select></label>
      <label>Tài liệu nguồn<input type="search" id="f-doc-q" placeholder="Tìm email, biên bản, chat… kể cả trong Hộp thư đến" autocomplete="off"></label>
      <div id="f-docs" class="picker" role="radiogroup" aria-label="Tài liệu nguồn"></div>
      <div id="f-passages"></div>
      <label>Đoạn trích hoặc vị trí<textarea id="f-note" rows="2" placeholder="Bấm chọn một đoạn ở trên, hoặc gõ vị trí"></textarea></label>
      <label>Nội dung yêu cầu sau khi thay đổi<textarea id="f-content"></textarea></label>
      <label>Lý do thay đổi<input type="text" id="f-reason"></label>${buttons("Lưu đề xuất")}`;
  }
  box.innerHTML = `<div class="dialog" role="dialog" aria-modal="true">${html}</div>`;
  const kind = document.getElementById("f-kind");
  if (kind) { const sync = () => document.getElementById("f-verbal").style.display = kind.value === "Ghi nhận lời nói" ? "flex" : "none"; kind.onchange = sync; sync(); }
  bindTags(box);
  if (m.type === "change") bindChange(m);
  m.bind?.();
  const algo = document.getElementById("f-algo");
  if (algo) { const sync = () => document.getElementById("f-match").style.display = ["none", "auto"].includes(algo.value) ? "none" : "flex"; algo.onchange = sync; sync(); }
  // Đổi Project trong form: chỉ còn tag chung, tag và REQ của Project mới; giữ lựa chọn còn hợp lệ.
  const project = document.getElementById("f-project");
  if (project) project.onchange = () => {
    const keep = (id) => [...box.querySelectorAll(`#${id} input:checked`)].map((x) => x.value);
    document.getElementById("f-tags").innerHTML = tagBoxes(project.value, keep("f-tags").map(Number));
    document.getElementById("f-reqs-box").innerHTML = reqBoxes(project.value, keep("f-reqs"));
    bindTags(box);
  };
  box.querySelector("input:not(:disabled), textarea, select:not(:disabled), button.primary")?.focus();
}

/// Nguồn cho đề xuất: tài liệu của Project đang chọn và tài liệu chưa gán Project (còn trong Hộp thư đến).
const sourceDocs = () => lib().documents.filter((d) => !d.archived && (d.project == null || d.project === active()?.id))
  .sort((a, b) => Number(b.inbox === true) - Number(a.inbox === true) || b.added - a.added);

function bindChange(m) {
  const el = (id) => document.getElementById(id);
  let found = null, timer = null, filled = "";
  // Chia đoạn, so với bản cũ và chọn bản cũ đều chạy ở Rust (lệnh compare_passages); giao diện chỉ vẽ kết quả.
  let seq = 0;
  const drawPassages = async () => {
    const mine = ++seq;
    const d = m.source && docById(m.source);
    if (!d) { el("f-passages").innerHTML = ""; return; }
    // Đổi tài liệu nguồn thì tự gợi ý bản cũ (base null = để Rust chọn); người dùng chọn lại được.
    const others = lib().documents.filter((x) => x.id !== d.id && (x.project == null || x.project === active()?.id));
    if (m.baseFor !== d.id) { m.baseFor = d.id; m.base = null; m.only = true; }
    let r;
    try {
      r = await invoke("compare_passages", { source: d.id, candidates: others.map((x) => x.id), base: m.base ?? null, onlyChanged: !!m.only,
        query: `${el("f-content")?.value ?? ""} ${el("f-reason")?.value ?? ""} ${el("f-doc-q")?.value ?? ""}` });
    } catch (e) { const box = el("modal-error"); if (box) box.textContent = String(e); return; }
    if (mine !== seq || !el("f-passages")) return; // đã có lần vẽ mới hơn, hoặc hộp thoại đã đóng
    m.base = r.base;
    const base = r.base && docById(r.base);
    const list = r.passages, changed = r.changed;
    const label = { new: "Mới", edit: "Đã đổi" };
    el("f-passages").innerHTML = `<label>So với bản cũ<select id="f-base"><option value="">Không so (xếp theo từ khoá)</option>${others.map((x) =>
        `<option value="${x.id}" ${x.id === m.base ? "selected" : ""}>${esc(x.title)} · ${esc(date(x.added))}</option>`).join("")}</select></label>`
      + (base ? `<label class="row small"><input type="checkbox" id="f-only" ${m.only ? "checked" : ""}> Chỉ hiện đoạn thay đổi · ${changed} đoạn khác bản cũ</label>` : "")
      + (list.length
        ? `<fieldset class="passages"><legend>Chọn đoạn trích${base ? " · đoạn thay đổi ở trên" : list[0].score ? " · đoạn khớp nhất ở trên" : ""}</legend>${list.map((p) =>
            `<label class="row small"><input type="radio" name="passage" value="${p.n}" ${p.n === m.passage ? "checked" : ""}> <span>${p.change ? `<span class="chg">${label[p.change]}</span> ` : ""}${p.section ? `<span class="sec">${esc(p.section)}</span> ` : ""}${esc(p.text)}${p.old ? `<br><span class="muted">Bản cũ: ${esc(p.old.length > 160 ? p.old.slice(0, 160) + "…" : p.old)}</span>` : ""}</span></label>`).join("")}</fieldset>`
        : base ? `<span class="small muted">${m.only ? "Không có đoạn nào khác bản cũ. Bỏ chọn “Chỉ hiện đoạn thay đổi” để xem toàn bộ." : "Tài liệu chưa có nội dung chữ."}</span>`
        : `<span class="small muted">Tài liệu chưa có nội dung chữ. Gõ vị trí vào ô dưới, ví dụ: phút 12 của cuộc gọi.</span>`);
    el("f-base").onchange = (e) => { m.base = e.target.value; m.only = true; m.passage = null; drawPassages(); };
    if (base) el("f-only").onchange = (e) => { m.only = e.target.checked; drawPassages(); };
    el("f-passages").querySelectorAll("input[name=passage]").forEach((r) => r.onchange = () => {
      const p = list.find((x) => x.n === Number(r.value));
      m.passage = p.n;
      el("f-note").value = `Đoạn ${p.n}: “${p.text.length > 300 ? p.text.slice(0, 300) + "…" : p.text}”`;
      // Điền sẵn nội dung từ đoạn đã chọn, không đè lên chữ người dùng đã sửa.
      if (el("f-content").value === filled) el("f-content").value = filled = p.text;
    });
  };
  const drawDocs = () => {
    const all = sourceDocs();
    const list = found ? found.map((id) => all.find((d) => d.id === id)).filter(Boolean) : all;
    const shown = list.slice(0, 6);
    const picked = m.source && all.find((d) => d.id === m.source);
    if (picked && !shown.includes(picked)) shown.unshift(picked);
    el("f-docs").innerHTML = (shown.map((d) => `<label class="row small"><input type="radio" name="doc" value="${d.id}" ${d.id === m.source ? "checked" : ""}>
        <span>${esc(d.title)}<br><span class="muted">${esc([d.inbox ? "Hộp thư đến" : "Thư viện", d.kind, d.channel, date(d.added)].filter(Boolean).join(" · "))}</span></span></label>`).join("")
      || `<span class="small muted">Không có tài liệu khớp.</span>`)
      + (list.length > 6 ? `<span class="small muted">Còn ${list.length - 6} tài liệu, gõ để tìm.</span>` : "");
    el("f-docs").querySelectorAll("input").forEach((r) => r.onchange = () => {
      if (m.source !== r.value) { m.source = r.value; m.passage = null; el("f-note").value = ""; }
      drawPassages();
    });
  };
  el("f-doc-q").oninput = () => {
    clearTimeout(timer);
    const query = el("f-doc-q").value;
    timer = setTimeout(async () => {
      let ids = null;
      if (query.trim()) try { ids = (await invoke("search", { query })).ids; } catch (e) { el("modal-error").textContent = String(e); return; }
      if (el("f-doc-q")?.value !== query) return; // đã gõ tiếp hoặc đã đóng hộp thoại
      found = ids;
      drawDocs();
      drawPassages();
    }, 150);
  };
  el("f-content").onchange = el("f-reason").onchange = drawPassages;
  drawDocs();
}

function localInput(stamp) {
  const d = stamp != null ? new Date((stamp + SWIFT_EPOCH) * 1000) : new Date();
  return new Date(d.getTime() - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
}

async function saveModal() {
  const m = ui.modal;
  const val = (id) => document.getElementById(id)?.value ?? "";
  const fail = (e) => { document.getElementById("modal-error").textContent = String(e); };
  try {
    if (m.type === "findings") {
      const d = docById(m.doc), reqs = projectOf(d)?.requirements ?? {};
      const items = [...document.querySelectorAll(".finding")].flatMap((box, i) => {
        const get = (k) => box.querySelector(`[data-f="${k}"]`);
        if (!get("on").checked) return [];
        const code = get("code").value, f = ui.jobs[d.id].items[i];
        // Đã sửa tay thì lý do của AI không còn đúng với nội dung, không ghi vào BRD.
        const content = get("content").value;
        return [{ code, previous: code ? reqs[code] ?? null : null, content, reason: content === f.content ? f.reason : "", quote: f.quote, section: code ? "" : get("section").value }];
      });
      if (d.project !== active()?.id) await invoke("act", { action: { type: "selectProject", id: d.project } });
      const next = await invoke("act", { action: { type: "applyFindings", source: d.id, items } });
      delete ui.jobs[d.id];
      closeWith(next);
    } else if (m.type === "prompt") {
      if (m.submit) await m.submit(val("f-text"));
      else await invoke("act", { action: m.action(val("f-text")) }).then(closeWith);
    } else if (m.type === "document") {
      const checked = (id) => [...document.querySelectorAll(`#${id} input:checked`)].map((x) => x.value);
      const when = val("f-when") ? new Date(val("f-when")).getTime() / 1000 - SWIFT_EPOCH : null;
      const next = await invoke("act", { action: { type: "saveDocument", id: m.doc?.id ?? null, title: val("f-title"), kind: val("f-kind"),
        notes: val("f-notes"), tagIds: checked("f-tags").map(Number), correspondent: val("f-source-of") ? Number(val("f-source-of")) : null,
        requirements: checked("f-reqs"), speaker: val("f-speaker"), recordedBy: val("f-recorded"), receivedAt: when, file: m.file ?? null, project: val("f-project") || null, link: val("f-link") } });
      if (!m.doc) Object.assign(ui, { selected: next.library.documents.at(-1)?.id, query: "", kind: "", tag: "", source: "", archived: false });
      closeWith(next);
    } else if (m.type === "confirm") {
      await invoke("act", { action: m.action }).then((next) => { if (m.action.type === "deleteDocument") ui.selected = null; closeWith(next); });
    } else if (m.type === "catalog") {
      const rule = { algorithm: val("f-algo"), pattern: val("f-pattern"), insensitive: document.getElementById("f-insensitive").checked };
      const id = m.item?.id ?? null;
      const action = m.kind === "loai" ? { type: "setKindRule", kind: m.label, rule }
        : m.kind === "tag" ? { type: "saveTag", id, name: m.item?.project ? m.item.name : val("f-name"), parent: val("f-parent") ? Number(val("f-parent")) : null, rule,
            color: document.querySelector("#f-color input:checked")?.value || null }
        : { type: "saveCorrespondent", id, name: val("f-name"), rule };
      await invoke("act", { action }).then(closeWith);
    } else if (m.type === "change") {
      await invoke("act", { action: { type: "propose", code: val("f-code"), content: val("f-content"), reason: val("f-reason"),
        source: m.source ?? null, note: val("f-note") } }).then(closeWith);
    }
  } catch (e) { fail(e); }
}

function closeWith(next) { ui.modal = null; apply(next); }

let modalCounter = 0;
function openModal(spec) { ui.modal = { ...spec, key: String(++modalCounter) }; render(); }

// Sự kiện

const getBound = (path) => path.split(".").reduce((o, k) => o[k], ui);

/// Nút có data-need chỉ bật khi các ô được nêu đã có nội dung; data-block khoá hẳn.
function updateNeeds() {
  document.querySelectorAll("[data-need]").forEach((b) => {
    b.disabled = "block" in b.dataset || b.dataset.need.split(" ").some((p) => !String(getBound(p) ?? "").trim());
  });
}

function setBound(path, value) {
  const parts = path.split(".");
  let target = ui;
  while (parts.length > 1) target = target[parts.shift()];
  target[parts[0]] = value;
}

document.addEventListener("input", (e) => {
  const bind = e.target.dataset?.bind;
  if (!bind) return;
  setBound(bind, e.target.type === "checkbox" ? e.target.checked : e.target.value);
  // Ô gõ chữ không vẽ lại header: thay DOM giữa lúc gõ làm WebView rơi ký tự.
  if (["kind", "tag", "source", "archived", "grill.source", "grill.useAI"].includes(bind)) render();
  else if (bind === "conn.mode") {
    if (ui.conn.mode === "google") { ui.conn.url ||= GMAIL_URL; ui.conn.name ||= "Gmail"; }
    render();
  }
  else if (bind === "query") { ui.suggest = true; runSearch(); }
  updateNeeds();
});

document.addEventListener("change", async (e) => {
  const t = e.target;
  if (t.dataset.change === "project") {
    Object.assign(ui, { selected: null, version: null, approvals: {}, tag: "", allProjects: t.value === "*" });
    if (ui.allProjects) { localStorage.setItem("scope", "all"); render(); }
    else { localStorage.removeItem("scope"); await act({ type: "selectProject", id: t.value }); }
  }
  else if (t.dataset.change === "aiAuto") { await act({ type: "setAiAuto", on: t.checked }); }
  else if (t.dataset.change === "provider") {
    const url = PROVIDERS.find(([k]) => k === t.value)[2];
    const model = ui.ai.backups.find((b) => b.url === url)?.model ?? "";
    Object.assign(ui.ai, { provider: t.value, url: url ?? "", model, key: "", models: [], ok: "", error: "" });
    render();
  }
  else if (t.dataset.pick) { ui.picked[t.checked ? "add" : "delete"](t.dataset.pick); render(); document.querySelector(`[data-pick="${t.dataset.pick}"]`)?.focus(); }
  else if (t.hasAttribute("data-bulktag")) {
    const ids = ui.shownIds.filter((id) => ui.picked.has(id));
    if (t.value === "new") { t.value = ""; openModal({ type: "prompt", title: "Tag mới", label: "Tên tag", text: "", multiline: false, action: (newTag) => ({ type: "tagMany", ids, newTag }) }); }
    else if (t.value) await act({ type: "tagMany", ids, tagId: Number(t.value) });
  }
  else if (t.dataset.setproject) await act({ type: "setProject", id: t.dataset.setproject, project: t.value || null });
  else if (t.dataset.addtag) {
    const id = t.dataset.addtag, tagIds = docById(id).tagIds ?? [];
    if (t.value === "new") { t.value = ""; openModal({ type: "prompt", title: "Tag mới", label: "Tên tag", text: "", multiline: false, action: (newTag) => ({ type: "setTags", id, tagIds, newTag }) }); }
    else if (t.value) await act({ type: "setTags", id, tagIds: [...tagIds, Number(t.value)] });
  }
  else if (t.dataset.change === "version") { ui.version = Number(t.value); render(); }
  else if (t.dataset.move) { await act({ type: "moveRequirement", code: t.dataset.move, section: t.value }).catch(() => {}); }
  else if (t.dataset.target) {
    const s = ui.approvals[t.dataset.target];
    const p = active();
    s.target = t.value; s.shown = p.requirements[t.value] ?? null; s.error = "";
    if (p.requirements[t.value] != null) s.section = sectionOf(p, t.value);
    render();
  } else if (t.dataset.section) { ui.approvals[t.dataset.section].section = t.value; }
  else if (t.dataset.pick) {
    const list = ui.handoff[t.dataset.pick];
    ui.handoff[t.dataset.pick] = t.checked ? [...list, t.value] : list.filter((x) => x !== t.value);
    render();
  }
});

document.addEventListener("click", async (e) => {
  const tab = e.target.closest("[data-tab]");
  if (tab) { ui.tab = tab.dataset.tab; render(); document.querySelector(`[data-tab="${ui.tab}"]`)?.focus(); return; }
  const via = e.target.closest("[data-via]");
  if (via) { ui.via = via.dataset.via; render(); document.querySelector(`[data-via="${ui.via}"]`)?.focus(); return; }
  const el = e.target.closest("button");
  if (!el || el.disabled) return;
  const d = el.dataset;
  const go = d.go ?? (d.menu ? ui.tabs[d.menu] ?? MENU.find(([id]) => id === d.menu)[2][0] : null);
  if (go) { ui.screen = go; ui.version = null; ui.selected = null; ui.expanded = null; ui.query = ""; ui.kind = ""; ui.tag = ""; ui.source = ""; ui.hits = null; render(); return; }
  if (d.view) {
    const v = lib().views.find((x) => x.id === d.view);
    Object.assign(ui, filterOf(v), { selected: null, archived: false, hits: null, suggest: false });
    render(); runSearch(); return;
  }
  if (d.clear) { ui[d.clear] = ""; render(); return; }
  if (d.filter) { ui.tag = d.filter; ui.selected = null; render(); return; }
  if (d.layout) { ui.layout = d.layout; render(); return; }
  if (d.select) { ui.selected = d.select; ui.suggest = false; render(); document.getElementById("drawer")?.focus(); return; }
  if (d.expand) { ui.expanded = ui.expanded === d.expand ? null : d.expand; render(); return; }
  if (d.source) { const doc = docById(d.source); Object.assign(ui, { screen: "library", query: "", kind: "", tag: "", source: "", hits: null, archived: !!doc?.archived, selected: d.source }); render(); return; }
  if ("version" in d) { ui.version = d.version ? Number(d.version) : null; ui.screen = "brd"; render(); return; }
  if (d.open) {
    if (d.open === "addProject") openModal({ type: "prompt", title: "Thêm Project", label: "Tên Project", text: "", multiline: false, action: (name) => { ui.allProjects = false; localStorage.removeItem("scope"); return { type: "addProject", name }; } });
    if (d.open === "sections") {
      // Gợi ý mục từ một tài liệu của Project; chỉ điền vào ô, người dùng sửa rồi bấm Lưu mới áp dụng.
      const docs = projectDocs().filter((x) => !x.archived && (x.hasText || x.notes)).sort((a, b) => b.added - a.added);
      const first = docs.find((x) => /brd|yêu cầu/i.test(x.kind)) ?? docs[0];
      openModal({ type: "prompt", title: "Mục BRD", label: "Mỗi dòng một mục, theo thứ tự trong BRD", text: (active()?.sections ?? []).join("\n"), multiline: true,
        action: (text) => ({ type: "setSections", text }),
        extra: docs.length ? `<label>Lấy mục từ tài liệu<select id="f-sec-doc">${docs.map((x) => `<option value="${x.id}" ${x === first ? "selected" : ""}>${esc(x.title)}</option>`).join("")}</select></label>
          <div class="row"><button type="button" id="f-sec-run">Gợi ý mục từ tài liệu</button><span id="f-sec-msg" class="small muted" role="status"></span></div>` : "",
        bind: () => {
          const run = document.getElementById("f-sec-run"), msg = document.getElementById("f-sec-msg");
          if (!run) return;
          run.onclick = async () => {
            run.disabled = true; msg.textContent = "Đang đọc tài liệu…";
            try {
              const r = await invoke("suggest_sections", { id: document.getElementById("f-sec-doc").value });
              document.getElementById("f-text").value = r.sections.join("\n");
              msg.textContent = `Nhận ${r.found} mục bằng ${r.method === "AI" ? "AI" : "đọc tiêu đề"}. Chưa lưu: sửa tiếp nếu cần rồi bấm Lưu.`;
            } catch (e) { msg.textContent = String(e); } finally { run.disabled = false; }
          };
        } });
    }
    if (d.open === "record") openModal({ type: "record" });
    if (d.open === "document") openModal({ type: "document", doc: d.id ? docById(d.id) : null, kind: d.kind });
    if (d.open === "change") openModal({ type: "change" });
    if (d.open === "catalog") {
      const item = d.kind === "tag" ? tagById(Number(d.id)) : d.kind === "nguon" ? cat().correspondents.find((c) => c.id === Number(d.id)) : null;
      const rule = d.kind === "loai" ? cat().kinds.find((k) => k.kind === d.label)?.rule : null;
      openModal({ type: "catalog", kind: d.kind, label: d.label, item: d.kind === "loai" ? { rule } : item });
    }
    if (d.open === "saveView") openModal({ type: "prompt", title: "Lưu bộ lọc", label: "Tên bộ lọc, hiện ở thanh bên", text: "", multiline: false,
      action: (name) => ({ type: "saveView", view: { id: crypto.randomUUID(), name, ...filterOf(ui) } }) });
    if (d.open === "deleteView") {
      const v = lib().views.find((x) => x.id === d.id);
      openModal({ type: "confirm", title: `Xoá bộ lọc ${v.name}?`, confirm: "Xoá", message: "Chỉ xoá bộ lọc ở thanh bên, tài liệu giữ nguyên.", action: { type: "deleteView", id: v.id } });
    }
    if (d.open === "deleteDocument") {
      const doc = docById(d.id);
      openModal({ type: "confirm", title: `Xoá tài liệu ${doc.title}?`, confirm: "Xoá",
        message: `Xoá hẳn tài liệu${doc.file ? " và bản sao tệp trong thư viện" : ""}. Tệp gốc của bạn ngoài app không bị xoá. Không hoàn tác được; nếu chỉ muốn ẩn đi, dùng Chuyển vào lưu trữ.`,
        action: { type: "deleteDocument", id: d.id } });
    }
    if (d.open === "delete") {
      const isTag = d.kind === "tag";
      const name = isTag ? tagPath(Number(d.id)) : sourceName(Number(d.id));
      const used = lib().documents.filter((x) => isTag ? (x.tagIds ?? []).includes(Number(d.id)) : x.correspondent === Number(d.id)).length;
      openModal({ type: "confirm", title: `Xoá ${isTag ? "tag" : "nguồn"} ${name}?`, confirm: "Xoá",
        message: `${used} tài liệu đang gắn ${isTag ? "tag" : "nguồn"} này sẽ bị gỡ. Không hoàn tác được.`,
        action: { type: isTag ? "deleteTag" : "deleteCorrespondent", id: Number(d.id) } });
    }
    return;
  }
  const id = d.id;
  try {
    switch (d.act) {
      case "closeModal": ui.modal = null; render(); break;
      case "saveAI": await saveAI(); break;
      case "connSave": await connSave(); break;
      case "connTest": await connTest(d.id); break;
      case "connEdit": { const x = ui.conn.list.find((o) => o.id === d.id); Object.assign(ui.conn, { ...CONN_BLANK, id: x.id, name: x.name, url: x.url, mode: x.oauth ? "google" : "bearer", clientId: x.oauth?.clientId ?? "" }); render(); break; }
      case "connCancel": Object.assign(ui.conn, CONN_BLANK); render(); break;
      case "connLogin": await connLogin(d.id); break;
      case "connFetch": await connFetch(d.id); break;
      case "connDelete":
        await call("connector_delete", { id: d.id });
        if (ui.conn.id === d.id) Object.assign(ui.conn, CONN_BLANK);
        delete ui.conn.tests[d.id]; delete ui.conn.login[d.id]; delete ui.conn.fetch[d.id]; delete ui.conn.queries[d.id];
        await loadConnectors();
        break;
      case "removeBackup":
        await call("ai_remove_backup", { url: d.id });
        ui.ai.backups = ui.ai.backups.filter((b) => b.url !== d.id);
        render();
        break;
      case "keyPage": await call("open_key_page", { provider: d.id }); break;
      case "outline": {
        ui.outline[id] = { busy: true };
        render();
        try { const next = await invoke("ai_outline", { id }); delete ui.outline[id]; apply(next); }
        catch (e) { ui.outline[id] = { error: String(e) }; render(); }
        break;
      }
      case "closeDoc": closeDoc(); break;
      case "tour": startTour(); break;
      case "openMirror": await call("open_mirror"); break;
      case "openLog": await call("open_log"); break;
      case "recStart": await recStart(); break;
      case "recStop": await recStop(true); break;
      case "openLink": await call("open_link", { url: docById(id).link }); break;
      case "checkUpdate": await checkUpdate(false); break;
      case "showMore": {
        const first = ui.shown;
        ui.shown += PAGE;
        refreshDocs();
        document.querySelectorAll(".docs .doc-open")[first]?.focus({ preventScroll: true });
        break;
      }
      case "installUpdate": await installUpdate(); break;
      case "saveModal": await saveModal(); break;
      case "attach": {
        const file = await invoke("pick_file");
        if (file) {
          ui.modal.file = file;
          el.textContent = "📎 " + file.split(/[\\/]/).pop();
          const title = document.getElementById("f-title");
          if (!title.value) title.value = file.split(/[\\/]/).pop().replace(/\.[^.]*$/, "");
        }
        break;
      }
      case "showSample": ui.screen = "overview"; ui.version = null; ui.approvals = {}; await act({ type: "showSample" }); break;
      case "exitSample": ui.screen = "overview"; ui.version = null; ui.approvals = {}; await act({ type: "exitSample" }); break;
      case "importFiles": {
        const toLibrary = ui.screen === "library";
        const next = await call("import_files", { project: ui.allProjects ? null : active()?.id ?? null, toLibrary });
        if (next.imported?.length) Object.assign(ui, { screen: toLibrary ? "library" : "inbox", query: "", kind: "", tag: "", source: "", selected: next.imported.at(-1) });
        apply(next);
        if (next.error) showError(next.error);
        break;
      }
      case "importFolder": {
        const name = await call("pick_folder");
        if (!name) break;
        const project = ui.allProjects ? null : active()?.id ?? null;
        openModal({ type: "prompt", title: `Nhập thư mục ${name}`, label: "Tag cho cả thư mục", text: name, save: "Nhập",
          extra: `<p class="small muted">Thư mục con thành tag con. Tệp vào thẳng Thư viện.</p>`,
          submit: async (tag) => {
            if (!tag.trim()) throw "Nhập tên tag.";
            const next = await invoke("import_dropped", { project, tag });
            if (next.imported.length) Object.assign(ui, { screen: "library", query: "", kind: "", tag: "", source: "", selected: null, archived: false });
            closeWith(next);
            if (next.error) showError(next.error);
          } });
        break;
      }
      case "inboxMail": {
        if (!ui.conn) { try { await loadConnectors(); } catch (e) { showError(String(e)); break; } }
        const x = ui.conn.list.find((c) => c.oauth?.signedIn);
        if (!x) { ui.screen = "connectors"; render(); break; } // chưa đăng nhập Gmail: đưa tới chỗ kết nối
        ui.mail = "Đang lấy email…";
        await connFetch(x.id);
        const { result, error } = ui.conn.fetch[x.id];
        ui.mail = "";
        if (error) showError(error);
        else if (result) ui.mail = `Gmail: ${result.added} thư mới, ${result.updated ?? 0} chuỗi có thư trả lời, ${result.known} đã có${result.failed ? `, ${result.failed} lỗi` : ""}.`;
        render();
        break;
      }
      case "analyze": analyze(id); break;
      case "findings": openModal({ type: "findings", doc: id }); break;
      case "addReply": openModal({ type: "prompt", title: "Thư trả lời mới", label: "Nội dung", text: "", multiline: true, save: "Đưa lại hàng chờ",
        action: (text) => ({ type: "appendReply", id, text }) }); break;
      case "unfollow": await act({ type: "unfollow", id }); break;
      case "decidePropose": {
        const d0 = docById(id);
        // Đề xuất ghi vào Project đang chọn, nên chuyển sang Project của tài liệu trước.
        if (d0.project !== active()?.id) await act({ type: "selectProject", id: d0.project });
        ui.allProjects = false; localStorage.removeItem("scope"); render();
        openModal({ type: "change", source: id });
        break;
      }
      case "decideDrop": { const title = docById(id).title; await act({ type: "toggleArchive", id }); ui.dropped = { id, title }; render(); break; }
      case "undoDrop": { const dropped = ui.dropped.id; ui.dropped = null; await act({ type: "toggleArchive", id: dropped }); break; }
      case "pickAll": ui.picked = new Set(ui.shownIds); render(); break;
      case "pickNone": ui.picked.clear(); render(); break;
      case "classifyMany": { const ids = ui.shownIds.filter((id) => ui.picked.has(id)); ui.picked.clear(); await act({ type: "classifyMany", ids }); break; }
      case "markClassified": await act({ type: "markClassified", id }); break;
      case "removeTag": await act({ type: "setTags", id, tagIds: docById(id).tagIds.filter((t) => t !== Number(d.tag)) }); break;
      case "toggleArchive": await act({ type: "toggleArchive", id }); break;
      case "reindex": await act({ type: "reindex", id }); break;
      case "openOriginal": await call("open_original", { id }); break;
      case "approve": {
        const s = ui.approvals[id];
        const c = lib().changes.find((x) => x.id === id);
        try {
          await apply(await invoke("act", { action: { type: "approve", id, target: assigned(c) ? null : s.target, section: s.section, expected: assigned(c) ? null : s.shown } }));
          delete ui.approvals[id];
        } catch (err) {
          s.error = String(err);
          if (s.target) s.shown = active()?.requirements[s.target] ?? null;
          render();
        }
        break;
      }
      case "reject": await act({ type: "reject", id }); break;
      case "exportBRD": {
        const r = brd().find((x) => x.id === Number(id));
        await call("export_markdown", { name: `BRD-${active()?.name ?? "Project"}-v${r.id}.md`, markdown: r.markdown });
        break;
      }
      case "suggest": {
        ui.suggestion[id] = { busy: true };
        render();
        try { ui.suggestion[id] = { result: await invoke("ai_suggest", { id }) }; }
        catch (err) { ui.suggestion[id] = { error: "AI không gợi ý được: " + err }; }
        render();
        break;
      }
      case "acceptSuggestion": {
        const r = ui.suggestion[id].result;
        delete ui.suggestion[id];
        await act({ type: "acceptSuggestion", id, tagIds: r.tagIds, correspondent: r.correspondent, kind: r.kind, requirements: r.requirements, summary: r.summary, project: r.project ?? null, newTags: r.newTags });
        break;
      }
      case "dropSuggestion": delete ui.suggestion[id]; render(); break;
      case "keepTag": {
        // Lưu lại tag không đổi gì: backend bỏ đánh dấu AI tạo.
        const t = tagById(Number(id));
        await act({ type: "saveTag", id: t.id, name: t.name, parent: t.parent ?? null, rule: t.rule, color: t.color ?? null });
        break;
      }
      case "advise": {
        ui.advice[id] = { busy: true };
        render();
        try { ui.advice[id] = { result: await invoke("ai_advise", { id }) }; }
        catch (err) { ui.advice[id] = { error: "AI không đánh giá được: " + err }; }
        render();
        break;
      }
      case "ask": {
        Object.assign(ui.ask, { question: ui.query.trim(), hits: null, busy: true, error: "" });
        render();
        try { ui.ask.hits = await invoke("ai_ask", { question: ui.ask.question, allProjects: ui.allProjects }); }
        catch (err) { ui.ask.error = "AI không tìm được: " + err; }
        ui.ask.busy = false;
        render();
        break;
      }
      case "closeAsk": ui.ask = { question: "", hits: null, busy: false, error: "" }; render(); break;
      case "grillStart": grillNext(); break;
      case "grillAnswer": {
        const g = ui.grill;
        g.rounds.push({ id: g.rounds.length + 1, question: g.question, answer: g.answer });
        g.answer = ""; g.question = "";
        if (g.rounds.length < snap.grillPrompts.length) grillNext(); else render();
        break;
      }
      case "grillSave": {
        const g = ui.grill;
        const propose = d.propose === "true";
        try {
          apply(await invoke("act", { action: { type: "recordReview", propose, draft: {
            topic: g.topic, requirement: g.requirement.trim().toUpperCase(), source: g.source, rounds: g.rounds,
            decision: g.decision, rationale: g.rationale, term: g.term, definition: g.definition } } }));
          Object.assign(g, { completed: true, proposed: propose, notice: "" });
        } catch (err) { g.notice = String(err); }
        render();
        break;
      }
      case "grillReset": ui.grill = freshGrill(); ui.grill.useAI = aiReady; render(); break;
      case "handoffPreview": {
        const h = ui.handoff;
        h.notice = "";
        try { h.preview = await invoke("handoff_preview", { focus: h.focus, notes: h.notes, documents: h.documents, changes: h.changes }); h.output = ""; }
        catch (err) { h.notice = String(err); }
        render();
        break;
      }
      case "handoffSave": ui.handoff.output = await call("handoff_save", { markdown: ui.handoff.preview }); ui.handoff.notice = "Đã lưu bản bàn giao."; render(); break;
      case "handoffCopy": await navigator.clipboard.writeText(await call("redact_text", { text: ui.handoff.preview })); ui.handoff.notice = "Đã sao chép nội dung."; render(); break;
      case "handoffCopyPath": await navigator.clipboard.writeText(ui.handoff.output); ui.handoff.notice = "Đã sao chép đường dẫn."; render(); break;
    }
  } catch { /* lỗi đã hiện trong hộp thoại */ }
});

function closeDoc() {
  const id = ui.selected;
  ui.selected = null;
  render();
  document.querySelector(`[data-select="${id}"]`)?.focus();
}

// Menu gộp: bấm ra ngoài, chọn một mục hoặc Esc thì đóng.
document.addEventListener("click", (e) => {
  if (e.target.closest("#sidebar .more > summary")) ui.help = !e.target.closest(".more").open;
  for (const m of document.querySelectorAll("details.menu[open]")) if (!m.contains(e.target) || e.target.closest("button")) m.open = false;
});
document.addEventListener("keydown", (e) => {
  const m = e.key === "Escape" && document.querySelector("details.menu[open]");
  if (m) { m.open = false; m.querySelector("summary").focus(); e.stopImmediatePropagation(); }
}, true);

document.addEventListener("mousedown", (e) => {
  const opt = e.target.closest("[data-option]");
  if (opt) { e.preventDefault(); pickOption(Number(opt.dataset.option)); }
  else if (ui.suggest && !e.target.closest(".search")) { ui.suggest = false; renderSuggest(); }
});

document.addEventListener("keydown", (e) => {
  if (e.target.id === "q") {
    const n = suggestOptions().length;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      ui.suggest = true;
      if (n) ui.option = (ui.option + (e.key === "ArrowDown" ? 1 : n - 1 + (ui.option < 0 ? 1 : 0))) % n;
      renderSuggest();
      return;
    }
    if (e.key === "Enter") {
      if (e.metaKey || e.ctrlKey) { if (ui.query.trim() && !ui.ask.busy) document.querySelector('[data-act="ask"]')?.click(); }
      else if (ui.option >= 0 && n) pickOption(ui.option);
      else { ui.suggest = false; renderSuggest(); }
      return;
    }
    if (e.key === "Escape" && ui.suggest) { ui.suggest = false; ui.option = -1; renderSuggest(); return; }
  }
  if (e.key === "Escape" && ui.modal) { ui.modal = null; render(); }
  else if (e.key === "Escape" && ui.selected && document.getElementById("drawer")) closeDoc();
});

// Hướng dẫn cho người mới: chỉ từng nút theo thứ tự làm việc, như tour của Paperless-ngx.
// Khác Paperless: tự chạy lần đầu mở app (Paperless chỉ mời ở dashboard).
const TOUR_SEEN = "tour.v1";
const TOUR = [
  ['[data-change="project"]', "Chọn Project", "Mỗi Project có tài liệu, yêu cầu và BRD riêng. Chọn Tất cả Project để xem mọi tài liệu cùng lúc."],
  ['[data-open="addProject"]', "Thêm Project", "Tạo Project mới khi bắt đầu một sản phẩm hoặc một đợt thay đổi khác."],
  ['[data-open="sections"]', "Mục BRD", "Khai báo các mục của BRD theo thứ tự. Yêu cầu được xếp vào các mục này khi phát hành BRD."],
  ['#add-menu summary', "Thêm tài liệu", "Thư viện: nhập tệp, cả thư mục, viết ghi chú. Hộp thư đến: ghi nhận email, biên bản họp, ghi âm. Bấm nút này hoặc kéo tệp thả vào cửa sổ: PDF, Word, ảnh, TXT, Markdown, CSV. Ảnh và PDF scan được OCR tự động. Tệp mới vào Hộp thư đến. Nhập thư mục (hoặc kéo thư mục vào) thì thư mục con thành tag con, tệp vào thẳng Thư viện."],
  ['[data-go="inbox"]', "Hộp thư đến", "Email, biên bản, ghi âm chờ quyết định. Sửa Project và tag ngay trên dòng, rồi chọn Phân tích yêu cầu, Chỉ lưu (cần một tag) hoặc Bỏ."],
  ['[data-go="library"]', "Thư viện", "Mọi tài liệu của Project. Tài liệu chuyển vào lưu trữ thì xem bằng ô Đã lưu trữ."],
  ["#q", "Tìm kiếm", "Gõ không cần dấu, không cần đúng thứ tự từ. Gợi ý hiện ngay khi gõ: ↑ ↓ để chọn, Enter để mở."],
  ["#filters select", "Bộ lọc", "Lọc theo tag, nguồn, loại. Khi đang lọc, nút Lưu bộ lọc đưa tổ hợp đó lên thanh bên để dùng lại."],
  [".seg", "Lưới hoặc danh sách", "Lưới cho thấy ảnh trang đầu; danh sách gọn hơn khi có nhiều tài liệu."],
  [".doc", "Thẻ tài liệu", "Tag nằm đầu thẻ, bấm để lọc. Bấm phần còn lại để mở chi tiết: sửa thông tin, xem trước, mở tệp gốc. Esc để đóng."],
  ['[data-act="ask"]', "Hỏi AI", "Gõ câu hỏi vào ô tìm kiếm rồi bấm Hỏi AI: AI chỉ ra tài liệu liên quan kèm lý do. Gõ từ khoá thì danh sách lọc ngay, không gọi AI."],
  ['[data-menu="req"]', "Yêu cầu", "Ba tab: Yêu cầu hiện hành (yêu cầu đang có hiệu lực và đề xuất chờ duyệt), Thay đổi yêu cầu (tạo đề xuất kèm tài liệu nguồn; duyệt thì app phát hành BRD mới) và Phiên bản BRD (mở lại bản cũ hoặc xuất Markdown)."],
  ['[data-menu="flow"]', "Chốt & bàn giao", "Chốt quyết định: chốt một chủ đề hoặc một REQ qua bốn vòng hỏi dựa trên tài liệu nguồn. Bàn giao: soạn bản Markdown cho phiên làm việc sau từ đề xuất và tài liệu đã chọn."],
  ['[data-menu="admin"]', "Quản lý", "Danh mục (tag có màu, nguồn, loại tài liệu và luật tự gán), Rà soát lưu trữ (tài liệu trên sáu tháng chưa dùng) và Cài đặt AI."],
  ['#sidebar .more summary', "Xem lại hướng dẫn", "Mục Hướng dẫn nằm trong đây, bấm bất cứ lúc nào để xem lại các bước này."],
];
let tour = null; // { steps, i, back }

function startTour() {
  Object.assign(ui, { screen: "library", selected: null, modal: null, query: "", kind: "", tag: "", source: "", hits: null, suggest: false, archived: false });
  render();
  tour = { i: 0, back: document.activeElement };
  showStep(1);
}

function endTour() {
  localStorage.setItem(TOUR_SEEN, "1");
  const box = document.getElementById("tour");
  box.hidden = true;
  box.innerHTML = "";
  tour.back?.focus?.();
  tour = null;
}

// Bước nào không có nút trên màn hình (chưa có tài liệu, chưa cấu hình AI) thì đi tiếp theo hướng đang đi.
const tourSteps = () => TOUR.filter(([sel]) => document.querySelector(sel));

function showStep(dir) {
  const box = document.getElementById("tour");
  if (!document.querySelector(TOUR[tour.i][0])) {
    const s = tourSteps(), at = (x) => TOUR.indexOf(x);
    tour.i = at((dir > 0 ? s.find((x) => at(x) > tour.i) : s.findLast((x) => at(x) < tour.i)) ?? s.at(dir > 0 ? -1 : 0));
  }
  const [sel, title, text] = TOUR[tour.i];
  const steps = tourSteps(), n = steps.findIndex(([x]) => x === sel);
  const target = document.querySelector(sel);
  target.scrollIntoView({ block: "nearest" });
  const r = target.getBoundingClientRect(), pad = 6;
  const last = n === steps.length - 1;
  box.hidden = false;
  box.innerHTML = `<div class="tour-spot" style="left:${r.left - pad}px;top:${r.top - pad}px;width:${r.width + pad * 2}px;height:${r.height + pad * 2}px"></div>
    <div class="tour-tip" role="dialog" aria-modal="true" aria-labelledby="tour-title" aria-describedby="tour-text">
      <span class="small muted">Bước ${n + 1}/${steps.length}</span>
      <h3 id="tour-title">${esc(title)}</h3><p id="tour-text">${esc(text)}</p>
      <div class="row"><button data-tour="skip">${last ? "Đóng" : "Bỏ qua"}</button><span class="grow"></span>
        ${n ? `<button data-tour="prev">Quay lại</button>` : ""}<button class="primary" data-tour="next">${last ? "Xong" : "Tiếp"}</button></div>
    </div>`;
  // Đặt bong bóng bên phải nút ở thanh bên, bên dưới nút ở vùng chính; không đủ chỗ thì lật lên trên.
  const tip = box.querySelector(".tour-tip"), w = tip.offsetWidth, h = tip.offsetHeight;
  const side = r.right < 240;
  let left = side ? r.right + 16 : Math.min(Math.max(r.left, 12), innerWidth - w - 12);
  let top = side ? Math.min(r.top - 8, innerHeight - h - 12) : r.bottom + 14;
  if (!side && top + h > innerHeight - 12) top = Math.max(r.top - h - 14, 12);
  tip.style.left = `${left}px`; tip.style.top = `${Math.max(top, 12)}px`;
  box.querySelector('[data-tour="next"]').focus();
}

function tourGo(action) {
  const steps = tourSteps(), n = steps.findIndex(([x]) => x === TOUR[tour.i][0]);
  if (action === "skip" || (action === "next" && n === steps.length - 1)) return endTour();
  if (action === "prev" && n === 0) return;
  tour.i = TOUR.indexOf(steps[n + (action === "next" ? 1 : -1)]);
  showStep(action === "next" ? 1 : -1);
}

document.getElementById("tour").addEventListener("click", (e) => {
  const b = e.target.closest("[data-tour]");
  if (b && tour) tourGo(b.dataset.tour);
});

// Trong lúc hướng dẫn: ← → chuyển bước, Esc bỏ qua, Tab chỉ đi trong bong bóng.
document.addEventListener("keydown", (e) => {
  if (!tour) return;
  const keys = { ArrowRight: "next", ArrowLeft: "prev", Escape: "skip" };
  if (keys[e.key]) { e.preventDefault(); e.stopImmediatePropagation(); tourGo(keys[e.key]); return; }
  if (e.key === "Tab") {
    const btns = [...document.querySelectorAll("#tour button")];
    const i = btns.indexOf(document.activeElement);
    e.preventDefault();
    btns[(i + (e.shiftKey ? btns.length - 1 : 1)) % btns.length].focus();
  }
}, true);
window.addEventListener("resize", () => { if (tour) showStep(1); });

/// Bắt buộc cập nhật, nhưng kiểm tra chạy nền để mở app là dùng được ngay. Có bản mới lúc người dùng chưa
/// thao tác gì thì cài luôn; đã thao tác thì hiện nút, để việc khởi động lại không làm mất chữ đang gõ.
let update = { busy: false, version: null, note: "", error: "" };
let touched = false;
for (const type of ["pointerdown", "keydown"]) addEventListener(type, () => { touched = true; }, { once: true, capture: true });

function setUpdate(next) {
  update = { busy: false, version: null, note: "", error: "", ...next };
  document.getElementById("sidebar").innerHTML = sidebar();
}

async function checkUpdate(atLaunch) {
  if (update.busy) return;
  setUpdate({ busy: true, note: "Đang kiểm tra bản mới…" });
  let version;
  try { version = await invoke("update_check"); }
  catch (e) {
    setUpdate({ note: "Chưa kiểm tra được bản mới. Xem lại mạng rồi thử lại.", error: String(e) });
    if (atLaunch) setTimeout(() => { if (update.error) checkUpdate(false); }, 60000);
    return;
  }
  if (!version) return setUpdate({ note: "Bạn đang dùng bản mới nhất." });
  setUpdate({ version, note: "Đã có bản mới." });
  if (atLaunch && !touched) installUpdate();
}

async function installUpdate() {
  const { version } = update;
  const box = document.getElementById("update");
  box.innerHTML = `<div class="dialog" role="alertdialog" aria-busy="true"><h3>Đang cập nhật lên phiên bản ${esc(version)}</h3>
    <span class="muted">App sẽ tự mở lại khi cài xong. Không cần thao tác.</span></div>`;
  box.hidden = false;
  try { await invoke("update_install"); }
  catch (e) {
    box.hidden = true;
    setUpdate({ note: "Chưa cài được bản mới.", error: String(e) });
    showError(`Chưa cập nhật được lên phiên bản ${version}. Bấm Kiểm tra cập nhật để thử lại.\n${e}`);
  }
}

// Kéo thả tệp: Rust giữ đường dẫn của lần thả, giao diện chỉ báo Project đang chọn.
const listen = window.__TAURI__.event?.listen;
if (listen) {
  const drop = (on) => document.body.classList.toggle("dropping", on);
  listen("tauri://drag-enter", (e) => drop(!!e.payload.paths?.length));
  listen("tauri://drag-leave", () => drop(false));
  listen("tauri://drag-drop", async () => {
    drop(false);
    const next = await call("import_dropped", { project: ui.allProjects ? null : active()?.id ?? null, toLibrary: ui.screen === "library" });
    // Kéo thả thư mục thì tệp đã có tag, nằm ở Thư viện.
    const inbox = next.library.documents.some((d) => next.imported.includes(d.id) && d.inbox);
    if (next.imported.length) Object.assign(ui, { screen: inbox ? "inbox" : "library", query: "", kind: "", tag: "", source: "", selected: null });
    apply(next);
    if (next.error) showError(next.error);
  });
}

// Khởi động: tải snapshot, kiểm AI một lần, rồi nhập hàng chờ 3 giây/lần và khi cửa sổ được kích hoạt lại.
(async () => {
  apply(await invoke("snapshot"));
  checkUpdate(true);
  if (!snap.loadError && !snap.sample && !localStorage.getItem(TOUR_SEEN)) startTour();
  invoke("ai_status").then((ok) => { aiReady = ok; ui.grill.useAI = ok; render(); });
  // shortcut: quét hàng chờ 3 giây/lần thay cho theo dõi thư mục; đổi sang watcher nếu hàng chờ lớn.
  setInterval(refresh, 3000);
  window.addEventListener("focus", refresh);
})();
