import {api, decode, encode, fixed, osc, wait, stop, callChain, loop, chain, trigger} from "./config.js";

let saved, draft, base, appliedSettings;
let busy = false, pending = false, dirty = false;
let unsupported = false;
let tab = "chains", expanded = "";
// Keep sibling destinations visible while editing or dragging between Loops.
const openLoops = new WeakSet();
const selected = {chains:null,triggers:null};
const $ = selector => document.querySelector(selector);
const main = $("main");
const dialog = $("dialog");
const tabs = {chains:"Action Chains",triggers:"Triggers",settings:"Settings"};
const paths = {
  chains:"M10 13a5 5 0 0 0 7 .1l4-4a5 5 0 0 0-7-7l-2 2M14 11a5 5 0 0 0-7-.1l-4 4a5 5 0 0 0 7 7l2-2",
  triggers:"M13 2 4 14h7l-1 8 10-13h-8z",
  settings:"M3 6h4m4 0h10M3 18h10m4 0h4M7 4h4v4H7zM13 16h4v4h-4z",
  plus:"M12 5v14M5 12h14", right:"m9 6 6 6-6 6", down:"m6 9 6 6 6-6", up:"m6 15 6-6 6 6",
  moveUp:"M12 20V4m-6 6 6-6 6 6", moveDown:"M12 4v16m-6-6 6 6 6-6",
  grip:"M9 5v1m6-1v1m-6 6v1m6-1v1m-6 6v1m6-1v1",
  OSC:"M2 12h4l3-9 5 18 3-13 2 4h3",
  Wait:"M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0M12 6v6l4 2",
  "Stop All Chains":"M5 5h14v14H5z",
  "Call Chain":"M4 4v6a3 3 0 0 0 3 3h13m-5-5 5 5-5 5",
  Loop:"M17 2l4 4-4 4M3 11V9a3 3 0 0 1 3-3h15M7 22l-4-4 4-4m14-1v2a3 3 0 0 1-3 3H3",
  trash:"M3 6h18M9 6V3h6v3M6 6l1 15h10l1-15M10 10v7m4-7v7",
  close:"M6 6l12 12M6 18 18 6", check:"M21 12a9 9 0 1 1-18 0 9 9 0 1 1 18 0m-13 0 3 3 5-6",
  save:"M4 3h13l4 4v14H3V3h1m3 0v6h9V3M7 21v-8h10v8",
  edit:"m4 15 12-12 5 5-12 12-6 1zM14 5l5 5"
};
const icon = name => `<svg aria-hidden="true" viewBox="0 0 24 24"><path d="${paths[name]}"/></svg>`;
const esc = text => String(text).replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;");
const current = () => draft[tab].find(item => item.id === selected[tab]);
const refs = id => draft.triggers.filter(t => t.target === id);
const display = item => item.name.trim() || "名称未設定";
function title(item, group) {
  const name = display(item);
  if (!group.some(other => other !== item && display(other) === name)) return name;
  // Keep the distinguishing part visible even in a narrow sidebar.
  return group === draft.chains ? `#${group.indexOf(item)+1} · ${name}` : `${name} (#${item.id})`;
}
// Zero-based paths are local to a Chain. Only the displayed positions start at 1.
const childPath = (parent,i) => parent ? `${parent}.${i}` : String(i);
const parentPath = path => path.split(".").slice(0,-1).join(".");
const position = path => path.split(".").map(i => Number(i)+1).join(".");
const depth = path => path ? path.split(".").length : 0;
const inside = (path,ancestor) => path === ancestor || path.startsWith(ancestor+".");
const at = path => path ? path.split(".").reduce((node,i) => node.actions[i],current()) : current();
const cardAt = path => $(`[data-index="${path}"]`);
function* walk(node, parent = "") {
  for (const [i,action] of node.actions.entries()) {
    const path = childPath(parent,i);
    yield {action,path};
    if (action.kind === "Loop") yield* walk(action,path);
  }
}
function callReferences() {
  const byTarget = new Map();
  for (const caller of draft.chains) {
    for (const {action,path} of walk(caller)) {
      if (action.kind !== "Call Chain" || !action.target) continue;
      if (!byTarget.has(action.target)) byTarget.set(action.target,[]);
      byTarget.get(action.target).push({caller,path});
    }
  }
  return byTarget;
}
function callSite({caller,path}) {
  return `${title(caller,draft.chains)} · Action ${position(path)}`;
}
function callEditor(action, references) {
  // Walk incoming edges once: every ancestor would close a cycle.
  const excluded = new Set([selected.chains]);
  for (const id of excluded) {
    for (const {caller} of references.get(id) || []) excluded.add(caller.id);
  }
  const options = draft.chains.filter(c => !excluded.has(c.id)).map(c => [c.id,title(c,draft.chains)]);
  const hint = options.length ? "受信引数をそのまま引き継ぎ、呼び出し先の完了後に次へ進みます。" :
    "選択できるChainがありません。新しいChainを追加してください。";
  if (!action.target) options.unshift(["","Chainを選択"]);
  return field(action,"target","呼び出し先Chain",options) +
    `<p class="hint">${hint}</p>` +
    (action.target ? button(`target:${action.target}`,"呼び出し先を編集","chains","mini") : "");
}
function button(action, text, symbol, cls = "", disabled = false) {
  return `<button data-action="${action}" class="${cls}" ${disabled ? "disabled" : ""}>${symbol ? icon(symbol) : ""}${text}</button>`;
}
function tool(action, label, symbol, disabled = false) {
  return `<button class="plain ${symbol === "trash" ? "danger" : ""}" data-action="${action}" title="${label}" aria-label="${label}" ${disabled ? "disabled" : ""}>${icon(symbol)}</button>`;
}
// Bind controls directly to the current draft, without rebuilding text inputs while typing.
let bindings = [];
function field(obj, key, label, options, compact = false) {
  const id = bindings.push({obj,key}) - 1;
  const attrs = `data-field="${id}" aria-label="${label}"`;
  if (typeof obj[key] === "boolean") return `<label class="choice"><input type="checkbox" ${attrs} ${obj[key] ? "checked" : ""}>${label}</label>`;
  const control = options
    ? `<select ${attrs}>${options.map(option => {
      const [value,text] = Array.isArray(option) ? option : [option,option];
      return `<option value="${esc(value)}" ${obj[key] === value ? "selected" : ""}>${esc(text)}</option>`;
    }).join("")}</select>`
    : `<input ${attrs} value="${esc(obj[key])}" autocomplete="off" spellcheck="false">`;
  return `<label>${compact ? "" : label}${control}</label>`;
}
function updateBar(note) {
  dirty = JSON.stringify(saved) !== JSON.stringify(draft);
  $("#message").className = dirty || pending ? "dirty" : "";
  const message = dirty ? "未保存の変更あり" : pending ? "保存済み・未適用" : "変更なし";
  $("#message").innerHTML = icon(dirty || pending ? "edit" : "check") +
    esc(note || (draft ? message : "設定未取得"));
  $("#retry").hidden = !pending || dirty;
  $("#discard").disabled = $("#save").disabled = busy || unsupported || !dirty;
  $("#retry").disabled = busy || unsupported;
  $("#refresh").disabled = $("#status").disabled = busy;
  main.inert = $("nav").inert = busy || unsupported;
}
function showDialog(heading, text, confirmLabel, onConfirm) {
  $("#question").textContent = heading;
  $("#description").textContent = text;
  const cancel = $("dialog [value=cancel]");
  cancel.hidden = !confirmLabel;
  $("dialog [value=ok]").textContent = confirmLabel || "閉じる";
  dialog.returnValue = "";
  dialog.onclose = () => { if (dialog.returnValue === "ok") onConfirm?.(); };
  dialog.showModal();
}
function sidebar() {
  const chains = tab === "chains";
  return `<aside><h2>${tabs[tab]} <span class="count">${draft[tab].length}</span></h2>
    ${draft[tab].map(item => `<button class="list-item" data-action="select:${item.id}" ${item === current() ? "aria-current=true" : ""}>
      ${icon(tab)}<span><b>${esc(title(item,draft[tab]))}</b><small>${chains
        ? `${item.actions.length || "No"} Action${item.actions.length === 1 ? "" : "s"} · ${item.mode}`
        : `${item.enabled ? "有効" : "無効"} · ${esc(item.address)}`}</small></span>${icon("right")}</button>`).join("")}
    ${button("new",chains ? "Chainを追加" : "Triggerを追加","plus","add")}</aside>`;
}
const argText = arg => arg.source === "Loop Index" ? arg.source : arg.source === "Input Argument" ? `Arg #${arg.index}` :
  arg.type === "String" ? `"${arg.value}"` : `${arg.type}: ${arg.value}`;
function summary(a) {
  if (a.kind === "Call Chain") {
    const target = draft.chains.find(c => c.id === a.target);
    return target ? title(target,draft.chains) : "呼び出し先を選択してください";
  }
  if (a.kind === "Loop") return `${a.count.source === "Fixed Value" ? a.count.value : argText(a.count)} 回 · ${a.actions.length} Actions`;
  if (a.kind === "Wait") return a.duration.source !== "Fixed Value" ? argText(a.duration) : `${a.duration.value} ms`;
  if (a.kind === "OSC") return `${a.address}  ${a.args.map(argText).join(", ")}${a.override ? ` → ${a.ip}:${a.port}` : ""}`;
  return "自身以外のChainを停止";
}
function sources(v,parent) {
  const options = ["Fixed Value","Input Argument"];
  if (parent || v.source === "Loop Index") options.push("Loop Index");
  return options;
}
function indexHint(parent,unit = "") {
  return parent ? `<span class="hint">Loop ${position(parent)} の現在の反復番号（Int32・1始まり${unit}）</span>` :
    '<span class="call-error">参照範囲外です。Loop内へ移動するか、値の指定を変更してください。</span>';
}
function argumentsEditor(item, isTrigger = false, parent = "") {
  return `<h3 class="rule">Arguments <span class="count">${item.args.length}</span></h3>
    ${item.args.map((arg,i) => `<div class="args"><span class="number">${i+1}</span>
      ${isTrigger ? "" : field(arg,"source","値の指定",sources(arg,parent),true)}
      ${arg.source === "Loop Index" ? indexHint(parent) : arg.source === "Input Argument" ? field(arg,"index","参照番号（1始まり）") :
        field(arg,"type","型",["Int32","Float32","String","Bool"],true) +
        field(arg,"value","値",arg.type === "Bool" ? ["True","False"] : null,true)}
      ${tool(`removeArg:${i}`,"引数を削除","close")}</div>`).join("")}
    ${button("addArg","引数を追加","plus","mini")}`;
}
function details(a, references, path) {
  const parent = parentPath(path);
  if (a.kind === "Loop") {
    const v = a.count;
    return `<div class="fields">${field(v,"source","回数の指定",["Fixed Value","Input Argument"])}
      ${v.source === "Fixed Value" ? field(v,"value","反復回数（1～10,000）") : field(v,"index","参照番号（1始まり・Int32）")}</div>
      <div class="loop-body"><h3>Loop ${position(path)} <span class="count">${a.actions.length}</span></h3>
      ${a.actions.map((child,i) => card(child,i,references,path)).join("") || '<p class="hint">本体にActionを追加してください。</p>'}
      ${button(`add:${path}`,"Loop内にActionを追加","plus","add")}</div>`;
  }
  if (a.kind === "Call Chain") return callEditor(a,references);
  if (a.kind === "Wait") {
    const v = a.duration;
    return `<div class="fields">${field(v,"source","値の指定",sources(v,parent))}
      ${v.source === "Loop Index" ? indexHint(parent,"・ms") : v.source === "Fixed Value" ? field(v,"value","待機時間（1～3,600,000 ms）") : field(v,"index","参照番号（1始まり・Int32）")}</div>`;
  }
  if (a.kind !== "OSC") return "<p>他の実行中のChainを停止し、このChainの後続Actionは継続します。</p>";
  return field(a,"address","OSC Address") + argumentsEditor(a,false,parent) +
    field(a,"override","Destination Override（送信先を個別に指定）") +
    (a.override ? `<div class="fields">${field(a,"ip","IPv4")}${field(a,"port","ポート")}</div>` :
      `<p class="hint">既定の送信先：${esc(draft.settings.ip)}:${esc(draft.settings.destination)}</p>`);
}
function card(a,i,references,parent = "") {
  const path = childPath(parent,i);
  if (a.kind === "Loop" && inside(expanded,path)) openLoops.add(a);
  const open = expanded === path || openLoops.has(a);
  const tile = ({"Wait":"wait","Stop All Chains":"stop","Call Chain":"call","Loop":"loop"})[a.kind] || "";
  return `<article class="card ${open ? "open" : ""} ${tile === "loop" ? "block" : ""}" data-index="${path}">
    <div class="card-head">
      <span class="handle" draggable="true" title="ドラッグで並べ替え">${icon("grip")}</span>
      <span class="number">${position(path)}</span>
      <button data-action="expand:${path}" class="summary" aria-expanded="${open}">
        <span class="tile ${tile}">${icon(a.kind)}</span>
        <b>${a.kind}</b><span class="detail">${esc(summary(a))}</span>
      </button>
      ${tool(`up:${path}`,"上へ移動","moveUp",i === 0)}
      ${tool(`down:${path}`,"下へ移動","moveDown",i === at(parent).actions.length-1)}
      ${tool(`expand:${path}`,open ? "折りたたむ" : "展開する",open ? "up" : "down")}
    </div>
    ${open ? `<div class="editor">${details(a,references,path)}<div class="row rule">${button(`remove:${path}`,"削除","trash","plain danger")}
      ${parent || current().actions.some(x => x.kind === "Loop" && x !== a) ? button(`move:${path}`,"移動先…",null,"mini") : ""}
      ${button(`expand:${path}`,"編集完了",null,"push")}</div></div>` : ""}
  </article>`;
}
function chainEditor(c) {
  const references = refs(c.id);
  const calls = callReferences();
  const callers = calls.get(c.id) || [];
  return `<div class="row"><h2>Chainの編集</h2><span class="push"></span>${tool("delete","Chainを削除","trash")}</div>
    <div class="fields identity">${field(c,"name","Chain名")}${field(c,"mode","再トリガー時",["Ignore","Restart"])}</div>
    <h3 class="rule">Actions <span class="count">${c.actions.length}</span></h3>
    ${c.actions.map((a,i) => card(a,i,calls)).join("") || '<p class="empty">No Actions</p>'}
    ${button("add","Actionを追加","plus","add")}
    ${callers.length ? `<div class="pills callers"><span class="hint">呼び出し元Chain（${callers.length}か所）</span>
      ${callers.map(site => button(`caller:${site.caller.id}:${site.path}`,esc(callSite(site)),"Call Chain")).join("")}</div>` : ""}
    <div class="pills"><span class="hint">参照元Trigger（${references.length}）</span>
    ${references.map(t => button(`ref:${t.id}`,esc(title(t,draft.triggers)) + (t.enabled ? "" : "（無効）"),"triggers")).join("")}</div>`;
}
function triggerEditor(t) {
  const targets = draft.chains.map(c => [c.id,title(c,draft.chains)]);
  if (!t.target) targets.unshift(["","Chainを選択"]);
  return `<div class="row"><h2>Triggerの編集</h2><span class="push"></span>${tool("delete","Triggerを削除","trash")}</div>
    ${field(t,"enabled","有効")}${field(t,"name","Trigger名")}
    <div class="fields identity">${field(t,"address","OSC Address")}${field(t,"mode","判定モード",["Exact Match","Address Only"])}</div>
    ${t.mode === "Exact Match" ? argumentsEditor(t,true) : '<p class="hint">引数に関係なくAddressのみで判定します。</p>'}
    <h3 class="rule">実行先</h3>${field(t,"target","Action Chain",targets)}
    <div class="pills">${t.target ? button(`target:${t.target}`,"実行先のChainを編集","chains","plain") : ""}</div>`;
}
function settingsEditor(s) {
  return `<section class="settings"><h2>Settings</h2>
    <h3 class="rule">OSC Receive</h3>
    <div class="fields">${field(s,"receive","受信インターフェース",["Local Only","All Interfaces"])}${field(s,"port","受信ポート")}</div>
    <p class="hint">${s.receive === "Local Only" ? "このPCからのOSCのみ受信します。" : "LANを含む全IPv4インターフェースからOSCを受信します。WebUIはこのPC限定です。"}</p>
    <h3 class="rule">OSC Destination</h3>
    <div class="fields">${field(s,"ip","既定の送信先 IPv4")}${field(s,"destination","送信ポート")}</div>
    <p class="hint">Destination Overrideを使用していないすべてのOSC Actionに反映されます。</p>
    <h3 class="rule">Logging</h3>${field(s,"log","ログレベル",["Normal","Debug"])}</section>`;
}
function render(note) {
  endDrag();
  bindings = [];
  $("nav").innerHTML = Object.entries(tabs).map(([id,name]) =>
    `<button data-tab="${id}" ${tab === id ? "aria-current=page" : ""}>${icon(id)}${name}</button>`).join("");
  if (tab === "settings") main.innerHTML = settingsEditor(draft.settings);
  else {
    const item = current();
    const editor = !item ? '<p class="empty">左の追加ボタンから作成してください。</p>' :
      tab === "chains" ? chainEditor(item) : triggerEditor(item);
    main.innerHTML = `${sidebar()}<section>${editor}</section>`;
  }
  updateBar(note);
}
function navigate(page,id,path = "") {
  tab = page;
  if (id) selected[tab] = id;
  expanded = path;
  render();
  if (expanded) cardAt(expanded).querySelector(".card-head").scrollIntoView({block:"center"});
  else window.scrollTo(0,0);
}
const maxDepth = 8;
const lastIndex = path => Number(path.split(".").at(-1));
function height(a) {
  if (a.kind !== "Loop") return 0;
  return 1 + a.actions.reduce((n,child) => Math.max(n,height(child)),0);
}
// Boundaries refer to the original list, before removing the dragged subtree.
function canInsert(from,parent,boundary,levels) {
  if (inside(parent,from) || depth(parent)+levels > maxDepth) return false;
  const i = lastIndex(from);
  return parent !== parentPath(from) || (boundary !== i && boundary !== i+1);
}
function move(from,parent,boundary) {
  const action = at(from), source = parentPath(from);
  if (!canInsert(from,parent,boundary,height(action))) return;
  // Resolve both containers before removing anything: sibling paths can shift.
  const list = at(source).actions, dest = at(parent).actions;
  const to = list === dest && lastIndex(from) < boundary ? boundary-1 : boundary;
  const apply = () => {
    const open = expanded && at(expanded);
    list.splice(lastIndex(from),1);
    dest.splice(to,0,action);
    let moved;
    for (const entry of walk(current())) {
      if (entry.action === action) moved = entry.path;
      if (entry.action === open) expanded = entry.path;
    }
    if (source !== parent && !inside(expanded,moved)) expanded = moved;
    render();
    cardAt(moved).querySelector(".card-head").scrollIntoView({block:"nearest"});
  };
  const usesIndex = [action.duration,...(action.args || [])].some(v => v?.source === "Loop Index");
  if (list !== dest && usesIndex) {
    const scope = p => p ? `Loop ${position(p)}` : "範囲外";
    return showDialog("Loop Indexの参照範囲が変わります",
      `移動前の位置での参照先：${scope(source)} → ${scope(parent)}\n` +
      (parent ? "移動先のLoopの反復番号を使用します。" : "値は保持されますが、範囲外のままでは保存できません。"),"移動",apply);
  }
  apply();
}
function moveDialog(from) {
  const source = parentPath(from);
  const levels = height(at(from));
  showDialog("移動先を選択","選択した場所の末尾に移動します。");
  const destination = (path,label) => {
    if (path === source || inside(path,from)) return;
    const option = document.createElement("button");
    option.textContent = label;
    option.disabled = !canInsert(from,path,at(path).actions.length,levels);
    if (option.disabled) option.textContent += "（8段を超過）";
    option.onclick = () => {
      dialog.close();
      move(from,path,at(path).actions.length);
    };
    $("#description").append(option);
  };
  destination("","Chain直下");
  for (const {action,path} of walk(current())) {
    if (action.kind === "Loop") destination(path,`Loop ${position(path)} · ${summary(action)}`);
  }
}
function addAction(parent = "") {
  showDialog("Actionを追加","",null);
  for (const action of [osc("/",fixed()),wait("500"),stop(),callChain(),loop()]) {
    const option = document.createElement("button");
    option.innerHTML = icon(action.kind) + action.kind;
    if (action.kind === "Loop" && depth(parent) >= maxDepth) {
      option.disabled = true;
      option.append("（最大8段）");
    }
    option.onclick = () => {
      dialog.close();
      expanded = childPath(parent,at(parent).actions.push(action)-1);
      render();
      cardAt(expanded).scrollIntoView({block:"nearest"});
    };
    $("#description").append(option);
  }
}
$("nav").onclick = e => {
  const target = e.target.closest("[data-tab]");
  if (target) navigate(target.dataset.tab);
};
main.oninput = e => {
  const binding = bindings[e.target.dataset.field];
  if (!binding) return;
  const {obj,key} = binding;
  obj[key] = e.target.type === "checkbox" ? e.target.checked : e.target.value;
  if (key === "type") obj.value = ({Int32:"1",Float32:"1.0",String:"",Bool:"True"})[obj.type];
  if (e.target.tagName === "SELECT" || e.target.type === "checkbox") {
    const id = e.target.dataset.field;
    render();
    $(`[data-field="${id}"]`)?.focus({preventScroll:true});
  } else {
    if (tab !== "settings") $("aside").outerHTML = sidebar();
    const path = e.target.closest(".card")?.dataset.index;
    if (path) cardAt(path).querySelector(".detail").textContent = summary(at(path));
    updateBar();
  }
};
main.onclick = e => {
  const target = e.target.closest("[data-action]");
  if (!target) return;
  const [action,id,position] = target.dataset.action.split(":");
  const i = Number(id), item = current();
  switch (action) {
    case "select": return navigate(tab,id);
    case "ref": return navigate("triggers",id);
    case "target": return navigate("chains",id);
    case "caller": return navigate("chains",id,position);
    case "new": {
      if (tab === "triggers" && !draft.chains.length) return showDialog("実行先がありません","先にChainを作成してください。");
      const key = crypto.randomUUID();
      draft[tab].push(tab === "chains" ? chain(key,"新しいChain") : trigger(key,"新しいTrigger","/",selected.chains));
      navigate(tab,key);
      const name = $('main input[type=text],main input:not([type])');
      name.focus();
      name.select();
      return;
    }
    case "delete":
      if (tab === "chains") {
        const sources = [
          ...refs(item.id).map(t => `Trigger：${title(t,draft.triggers)}${t.enabled ? "" : "（無効）"}`),
          ...(callReferences().get(item.id) || []).map(site => `Chain：${callSite(site)}`)
        ];
        if (sources.length) return showDialog("参照中のChainです","次の参照を解除してから削除してください。\n" + sources.join("\n"));
      }
      return showDialog("削除の確認",`「${display(item)}」を削除しますか？`,"削除",() => {
        draft[tab] = draft[tab].filter(x => x !== item);
        selected[tab] = draft[tab][0]?.id;
        navigate(tab);
      });
    case "add": return addAction(id);
    case "expand":
      if (openLoops.delete(at(id))) {
        if (inside(expanded,id)) expanded = parentPath(id);
      } else expanded = expanded === id ? parentPath(id) : id;
      break;
    case "move": return moveDialog(id);
    case "up": return move(id,parentPath(id),lastIndex(id)-1);
    case "down": return move(id,parentPath(id),lastIndex(id)+2);
    case "remove": {
      const remove = () => {
        expanded = parentPath(id);
        at(expanded).actions.splice(lastIndex(id),1);
        render();
      };
      if (at(id).actions?.length) return showDialog("Loopの削除","本体のActionと入れ子のLoopもすべて削除しますか？","削除",remove);
      return remove();
    }
    case "addArg": case "removeArg": {
      const args = (tab === "chains" ? at(target.closest(".card").dataset.index) : item).args;
      if (action === "addArg") args.push(fixed());
      else args.splice(i,1);
      break;
    }
  }
  render();
};
let dragging = null;
function endDrag() {
  if (!dragging) return;
  stopScroll();
  dragging.card.classList.remove("drag-source");
  for (const zone of dragging.zones.values()) zone.remove();
  dragging = null;
}
function highlight(zone) {
  if (dragging.active === zone) return;
  dragging.active?.classList.remove("drop-active");
  dragging.active = zone;
  zone?.classList.add("drop-active");
}
function insertionAt(x,y) {
  const target = document.elementFromPoint(x,y);
  if (!target) return;
  const zone = target.closest(".drop-zone");
  if (zone) return zone;
  const head = target.closest(".card-head");
  if (head) {
    const card = head.closest(".card"), path = card.dataset.index;
    const rect = head.getBoundingClientRect();
    const lower = y >= rect.top + rect.height/2;
    if (lower && card.matches(".block.open")) return dragging.zones.get(childPath(path,0));
    return dragging.zones.get(childPath(parentPath(path),lastIndex(path)+Number(lower)));
  }
  const add = target.closest("section .add");
  if (add) {
    const parent = add.dataset.action.split(":")[1] || "";
    return dragging.zones.get(childPath(parent,at(parent).actions.length));
  }
}
function stopScroll() {
  if (dragging.frame) cancelAnimationFrame(dragging.frame);
  dragging.frame = 0;
}
function scrollDrag(now) {
  const {x,y,speed,last} = dragging;
  dragging.last = now;
  window.scrollBy(0,speed * Math.min(40,Math.max(1,now-last))/1000);
  highlight(insertionAt(x,y));
  dragging.frame = atScrollLimit(speed) ? 0 : requestAnimationFrame(scrollDrag);
}
function atScrollLimit(speed) {
  const root = document.scrollingElement;
  return speed < 0 ? scrollY <= 0 : scrollY + root.clientHeight >= root.scrollHeight - 1;
}
function updateScroll(x,y) {
  const {left,right} = main.querySelector("section").getBoundingClientRect();
  const bottom = $("footer").getBoundingClientRect().top;
  const edge = Math.min(72,bottom/3);
  const distance = Math.min(y,bottom-y);
  if (x < left || x > right || distance >= edge) return stopScroll();
  const proximity = 1 - Math.max(0,distance)/edge;
  dragging.speed = (y < edge ? -1 : 1) * (100 + 660*proximity*proximity);
  if (atScrollLimit(dragging.speed)) return stopScroll();
  if (!dragging.frame) {
    dragging.last = performance.now();
    dragging.frame = requestAnimationFrame(scrollDrag);
  }
}
main.ondragstart = e => {
  if (!e.target.closest(".handle")) return;
  const card = e.target.closest(".card"), from = card.dataset.index;
  const levels = height(at(from)), zones = new Map();
  dragging = {card,from,zones};
  e.dataTransfer.setData("application/x-chainhub-action",from);
  e.dataTransfer.effectAllowed = "move";
  card.classList.add("drag-source");
  // One boundary before each visible card and one at each list's end,
  // including the only boundary in an empty Loop.
  for (const anchor of main.querySelectorAll("section .card,section .add")) {
    const path = anchor.dataset.index;
    const parent = path ? parentPath(path) : anchor.dataset.action.split(":")[1] || "";
    const length = at(parent).actions.length;
    const i = path ? lastIndex(path) : length;
    if (!canInsert(from,parent,i,levels)) continue;
    const zone = document.createElement("span");
    zone.className = "drop-zone";
    zone.dataset.parent = parent;
    zone.dataset.boundary = i;
    const scope = parent ? `Loop ${position(parent)}` : "Chain直下";
    const slot = !length ? "ここに挿入" : !i ? "先頭" : i === length ? "末尾" :
      `${position(childPath(parent,i-1))} と ${position(path)} の間`;
    zone.setAttribute("aria-label",`${scope} · ${slot}`);
    zones.set(childPath(parent,i),zone);
    anchor.append(zone);
  }
};
document.addEventListener("dragover",e => {
  if (!dragging) return;
  dragging.x = e.clientX;
  dragging.y = e.clientY;
  const zone = insertionAt(dragging.x,dragging.y);
  highlight(zone);
  updateScroll(dragging.x,dragging.y);
  e.preventDefault();
  e.dataTransfer.dropEffect = zone ? "move" : "none";
});
document.addEventListener("dragleave",e => {
  if (dragging && !e.relatedTarget) {
    stopScroll();
    highlight(null);
  }
});
document.addEventListener("dragend",endDrag);
document.addEventListener("drop",e => {
  if (!dragging) return;
  e.preventDefault();
  const {from,active} = dragging;
  const zone = insertionAt(e.clientX,e.clientY);
  endDrag();
  if (zone && zone === active) move(from,zone.dataset.parent,Number(zone.dataset.boundary));
});
function resetDraft() {
  draft = structuredClone(saved);
  for (const key of Object.keys(selected)) {
    if (!draft[key].some(x => x.id === selected[key])) selected[key] = draft[key][0]?.id;
  }
  navigate(tab);
}

function notice(message = "") {
  $("#notice").textContent = message;
  $("#notice").hidden = !message;
  if (message) window.scrollTo(0,0);
}

async function status(details = false) {
  const button = $("#status");
  try {
    const s = await api("status");
    const settings = s.generation === base?.generation && appliedSettings;
    const address = settings && s.receiving ?
      `${settings.receive === "Local Only" ? "127.0.0.1" : "0.0.0.0"}:${settings.port}` : "";
    button.classList.toggle("fault", !s.receiving || !!s.log_error);
    button.innerHTML = `${s.receiving ? "Receiving" : "受信停止"} <small>${esc(address)}</small>${icon("down")}`;
    if (details) showDialog("動作状態", [
      s.phase, address, s.busy ? "設定処理中" : "", `実行中のChain：${s.active}`,
      `OSC受信：${s.received}（不正：${s.invalid}）`,
      `ログ：${s.log_error || "正常"}・欠落 ${s.log_drops} 件${s.log_dropping ? "（欠落中）" : ""}`,
      `設定処理：${s.disk_result}`,
      base && s.generation !== base.generation ? "適用世代が変わりました。設定を再取得してください。" : ""
    ].filter(Boolean).join("\n"));
    return s;
  } catch (e) {
    button.textContent = "状態取得失敗";
    button.classList.add("fault");
    if (details) showDialog("状態取得失敗",e.message);
  }
}

async function load() {
  busy = true;
  updateBar("設定を取得中…");
  try {
    const view = await api("config");
    if (!view.config) throw new Error(`${view.disk_error}\nconfig.json を修正して再取得してください。`);
    // Never bind an older draft to a new revision on a partial decode failure.
    unsupported = true;
    const disk = decode(view.config);
    const applied = view.applied && decode(view.applied);
    unsupported = false;
    saved = disk;
    base = {generation:view.generation, revision:view.revision};
    appliedSettings = applied?.settings;
    const s = await status();
    pending = JSON.stringify(view.config) !== JSON.stringify(view.applied) || s?.receiving === false;
    resetDraft();
    notice(pending ? "保存済み設定が適用中の設定と異なるか、受信が停止しています。内容を確認して再適用してください。" : "");
  } catch (e) {
    if (!draft) main.textContent = "「設定を再取得」で再試行できます。";
    notice(`設定取得失敗：${e.message}` + (unsupported ? "\nこの画面では編集・保存できません。設定を確認して再取得してください。" : ""));
    await status();
  } finally {
    busy = false;
    updateBar();
  }
}

function validationError(e) {
  const match = /^(chains|triggers)\[(\d+)\]/.exec(e.path);
  if (match) {
    const path = Array.from(e.path.matchAll(/\.actions\[(\d+)\]/g),m => m[1]).join(".");
    navigate(match[1],draft[match[1]][match[2]].id,path);
  } else if (e.path.startsWith("osc.")) navigate("settings");
  const card = match && expanded && cardAt(expanded);
  (card || $("main section")).classList.add("invalid");
  if (card) {
    const a = at(expanded);
    const editor = card.querySelector(".editor");
    const arg = /\.arguments\[(\d+)\]/.exec(e.path);
    const group = arg ? editor.querySelectorAll(".args")[Number(arg[1])] : editor;
    const field = e.path.split(".").at(-1);
    const control = [...group.querySelectorAll("[data-field]")].find(el => bindings[el.dataset.field].key === field)
      || group.querySelector("input,select");
    let reason = e.message;
    if (a.kind === "Call Chain" && !a.target) reason = "呼び出し先Chainを選択してください。";
    else if (e.message.includes("call depth exceeds")) reason = "呼び出し深度が上限の16段を超えています。";
    else if (e.path.endsWith(".actions")) reason = "Loop本体にActionを追加してください。";
    else if (e.path.endsWith(".index")) reason = "参照番号には1以上の整数を指定してください。";
    else if (a.kind === "Loop") reason = "反復回数は1～10,000の整数で指定してください。";
    else if (e.message.includes("Loop Index")) reason = "Loop IndexはLoop内でのみ使用できます。";
    if (!e.path.endsWith(".actions")) control?.setAttribute("aria-invalid","true");
    const error = document.createElement("p");
    error.className = "call-error";
    error.setAttribute("role","alert");
    error.textContent = `Action ${position(expanded)}：${reason}`;
    if (arg) group.after(error);
    else editor.prepend(error);
    notice();
    error.scrollIntoView({block:"center"});
    return;
  }
  const names = draft.triggers.filter(t => e.related_triggers.includes(t.id)).map(t => title(t,draft.triggers));
  notice(`入力エラー：${e.path} — ${e.message}` + (names.length ? `\n関連Trigger：${names.join("、")}` : ""));
}

async function submit(retry) {
  busy = true;
  updateBar(retry ? "再適用中…" : "保存・適用中…");
  let note;
  try {
    // B3 publishes the exact raw JSON token. Bind subsequent edits to these
    // bytes, never to a later read that could include another editor's work.
    let revision = base.revision;
    let body = JSON.stringify(base);
    if (!retry) {
      const text = JSON.stringify(encode(draft),null,2);
      const digest = await crypto.subtle.digest("SHA-256",new TextEncoder().encode(text));
      revision = Array.from(new Uint8Array(digest), b => b.toString(16).padStart(2,"0")).join("");
      body = `{"base":${body},"config":${text}}`;
    }
    let result;
    try {
      result = await api(retry ? "config/reapply" : "config/apply",body);
    } catch (e) {
      if (e.error !== "apply") throw e;
      result = e;
    }
    if (result.saved) {
      saved = structuredClone(draft);
      base.revision = revision;
    }
    pending = result.applied_generation === null;
    if (pending) {
      notice(`${retry ? "再適用失敗" : "保存成功・適用失敗"}：${result.message}\n保存済み設定は動作に反映されていません。原因を解消して再適用するか、設定を修正してください。`);
    } else {
      base.generation = result.applied_generation;
      appliedSettings = saved.settings;
      notice();
      note = retry ? "保存済み設定を再適用しました" : "全タブの設定を保存・適用しました";
    }
    render();
  } catch (e) {
    switch (e.error) {
      case "validation": validationError(e); break;
      case "conflict": notice("設定が競合しました。上書きしていません。編集内容を控えてから「設定を再取得」してください。"); break;
      case "busy": notice("別の設定処理が進行中です。完了後に再試行してください。"); break;
      case "save": notice(`保存失敗・適用なし：${e.message}`); break;
      case "read": notice(`再適用の読み込み失敗：${e.message}`); break;
      default: notice(`処理結果を確認できません。編集内容を控え、設定を再取得してください。\n${e.message}`);
    }
  } finally {
    await status();
    busy = false;
    updateBar(note);
  }
}

$("#status").onclick = async () => {
  busy = true;
  updateBar();
  await status(true);
  busy = false;
  updateBar();
};
$("#refresh").onclick = () => dirty ?
  showDialog("設定を再取得","取得に成功すると全タブの未保存の変更が失われます。","再取得",load) : load();
$("#discard").onclick = () => showDialog("変更を破棄","全タブの変更を破棄し、編集前の状態に戻しますか？","破棄する",() => {
  notice();
  resetDraft();
});
$("#save").innerHTML = icon("save") + "保存・適用";
const warning = "適用すると、実行中のすべてのChainが停止します。";
$("#save").onclick = () => showDialog("全タブの設定を保存・適用",warning,"保存・適用",() => submit(false));
$("#retry").onclick = () => showDialog("保存済み設定を再適用",warning,"再適用",() => submit(true));
window.addEventListener("beforeunload", e => {
  if (dirty || busy) {
    e.preventDefault();
    e.returnValue = true;
  }
});
load();
