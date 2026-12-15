import {api, decode, encode, fixed, osc, wait, stop, callChain, loop, chain, trigger} from "./config.js";
import {addressHint, openPicker, confirmStructure} from "./osc-picker.js";
import {obs} from "./config.js";
import * as OBS from "./obs.js";

let saved, draft, base, appliedSettings;
let credential, activeCredential, runtime;
let busy = false, pending = false, stopped = false, dirty = false;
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
  OBS:"M3 5h18v14H3z M10 9l5 3-5 3z",
  chains:"M10 13a5 5 0 0 0 7 .1l4-4a5 5 0 0 0-7-7l-2 2M14 11a5 5 0 0 0-7-.1l-4 4a5 5 0 0 0 7 7l2-2",
  triggers:"M13 2 4 14h7l-1 8 10-13h-8z",
  settings:"M3 6h4m4 0h10M3 18h10m4 0h4M7 4h4v4H7zM13 16h4v4h-4z",
  plus:"M12 5v14M5 12h14", right:"m9 6 6 6-6 6", down:"m6 9 6 6 6-6", up:"m6 15 6-6 6 6",
  moveUp:"M12 20V4m-6 6 6-6 6 6", moveDown:"M12 4v16m-6-6 6 6 6-6",
  grip:"M9 5v1m6-1v1m-6 6v1m6-1v1m-6 6v1m6-1v1",
  duplicate:"M9 9h12v12H9zM15 6V3H3v12h3",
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
  const options = draft.chains.filter(c => c.id !== selected.chains).map(c => {
    const cycle = excluded.has(c.id);
    return [c.id,title(c,draft.chains)+(cycle ? "（循環参照）" : ""),cycle];
  });
  const hint = options.some(([, ,disabled]) => !disabled) ?
    "受信引数をそのまま引き継ぎ、呼び出し先の完了後に次へ進みます。" :
    "選択できるChainがありません。新しいChainを追加するか、呼び出し関係を変更してください。";
  // Keep an invalid reference in the draft without displaying the first valid target.
  const selfReference = action.target === selected.chains;
  if (selfReference) options.unshift(["","参照先が不正です。選び直してください。"]);
  else if (!action.target) options.unshift(["","Chainを選択"]);
  return field(action,"target","呼び出し先Chain",options) +
    `<p class="hint">${hint}</p>` +
    (action.target && !selfReference ? button(`target:${action.target}`,"呼び出し先を編集","chains","mini") : "");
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
      const [value,text,disabled] = Array.isArray(option) ? option : [option,option];
      return `<option value="${esc(value)}" ${obj[key] === value ? "selected" : ""} ${disabled ? "disabled" : ""}>${esc(text)}</option>`;
    }).join("")}</select>`
    : `<input ${attrs} value="${esc(obj[key])}" autocomplete="off" spellcheck="false">`;
  return `<label>${compact ? "" : label}${control}</label>`;
}
function updateBar(note) {
  dirty = OBS.secret.action !== "keep" || JSON.stringify(saved) !== JSON.stringify(draft);
  $("#message").className = dirty || pending ? "dirty" : "";
  const message = dirty ? "未保存の変更あり" : pending ? "保存済み・未適用" : "変更なし";
  $("#message").innerHTML = icon(dirty || pending ? "edit" : "check") +
    esc(note || (draft ? message : "設定未取得"));
  $("#retry").hidden = !(pending || stopped) || dirty || !saved;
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
  if (a.kind === "OBS") return OBS.summary(a,argText);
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
      ${isTrigger ? "" : `<div class="arg-moves">
        ${tool(`argUp:${i}`,"引数を上へ移動","moveUp",i === 0)}
        ${tool(`argDown:${i}`,"引数を下へ移動","moveDown",i === item.args.length-1)}
      </div>`}
      ${tool(`removeArg:${i}`,"引数を削除","close")}</div>`).join("")}
    ${button("addArg","引数を追加","plus","mini")}`;
}
function details(a, references, path) {
  if (a.kind === "OBS") return OBS.editor(a,path,field,button);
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
  return `<div class="osc-address">${field(a,"address","OSC Address")}
      ${button(`pick:${path}`,"一覧から選択",null,"mini")}</div>
    <p class="osc-hint">${esc(addressHint(a))}</p>` + argumentsEditor(a,false,parent) +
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
      ${tool(`duplicate:${path}`,a.kind === "Loop" ? "Loop全体を複製" : "Actionを複製","duplicate")}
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
    <div class="fields retrigger">${field(c,"name","Chain名")}${field(c,"mode","実行中に再度トリガーされた場合",[
      ["Ignore","Ignore（現在の実行を継続）"],["Restart","Restart（先頭から再実行）"]
    ])}</div>
    <p class="hint">Triggerからの起点実行に適用されます。Call Chainによる内部呼び出しには適用されません。</p>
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
    ${OBS.settings(s.obs,field)}
    <h3 class="rule">Logging</h3>${field(s,"log","ログレベル",["Normal","Debug"])}</section>`;
}
function obsStatus() {
  if (tab === "settings" && draft) OBS.refresh(draft.settings.obs,saved.settings.obs,appliedSettings?.obs,credential,activeCredential,runtime,base);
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
  obsStatus();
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
  for (const action of [osc("/",fixed()),obs(),wait("500"),stop(),callChain(),loop()]) {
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
  if (target) {
    navigate(target.dataset.tab);
    if (tab === "settings") status();
  }
};
main.oninput = e => {
  if (e.target.type === "password") {
    OBS.invalidate();
    obsStatus();
    return;
  }
  const binding = bindings[e.target.dataset.field];
  if (!binding) return;
  const invalid = main.querySelector("[aria-invalid=true]");
  if (invalid === e.target || invalid?.closest(".args")?.contains(e.target) ||
      main.querySelector("#input-error[data-duplicate]")) clearInputError();
  const {obj,key} = binding;
  obj[key] = e.target.type === "checkbox" ? e.target.checked : e.target.value;
  if (obj === draft.settings.obs || obj === OBS.secret) {
    OBS.invalidate();
    obsStatus();
  }
  const card = e.target.closest(".card");
  if (card && at(card.dataset.index).kind === "OBS") {
    if (key === "selected") {
      const path = card.dataset.index;
      at(parentPath(path)).actions[lastIndex(path)] = obs(obj.selected,obj);
    } else OBS.changed(at(card.dataset.index),obj,key);
  }
  if (key === "type") obj.value = ({Int32:"1",Float32:"1.0",String:"",Bool:"True"})[obj.type];
  if (e.target.tagName === "SELECT" || e.target.type === "checkbox") {
    const id = e.target.dataset.field;
    render();
    $(`[data-field="${id}"]`)?.focus({preventScroll:true});
  } else {
    if (tab !== "settings") $("aside").outerHTML = sidebar();
    const path = e.target.closest(".card")?.dataset.index;
    if (path) cardAt(path).querySelector(".detail").textContent = summary(at(path));
    if (path && key === "address") cardAt(path).querySelector(".osc-hint").textContent = addressHint(obj);
    updateBar();
  }
};
main.onclick = e => {
  const target = e.target.closest("[data-action]");
  if (!target) return;
  const [action,id,position] = target.dataset.action.split(":");
  const i = Number(id), item = tab === "settings" ? null : current();
  switch (action) {
    case "probe": return OBS.probe(draft.settings.obs,base,obsStatus);
    case "candidates": return OBS.candidates(at(id),position,base,appliedSettings?.obs,draft.settings.obs,() => render());
    case "pick":
      return openPicker(at(id),change => {
        const finish = apply => {
          apply();
          render();
          cardAt(id).querySelector(".osc-address button").focus();
        };
        if (change.replace) return confirmStructure(change,finish);
        if (change.confirmation) showDialog("引数型と値の変更",change.confirmation,"変更する",() => finish(change.apply));
        else finish(change.apply);
      });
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
    case "duplicate": {
      const parent = parentPath(id), next = lastIndex(id)+1;
      at(parent).actions.splice(next,0,structuredClone(at(id)));
      expanded = childPath(parent,next);
      render();
      const head = cardAt(expanded).querySelector(".card-head");
      head.querySelector(".summary").focus({preventScroll:true});
      head.scrollIntoView({block:"nearest"});
      return;
    }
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
    case "argUp": case "argDown": {
      const path = target.closest(".card").dataset.index;
      const args = at(path).args;
      const next = i + (action === "argUp" ? -1 : 1);
      if (next < 0 || next >= args.length) return;
      [args[i],args[next]] = [args[next],args[i]];
      render();
      const row = cardAt(path).querySelectorAll(".args")[next];
      const same = row.querySelector(`[data-action="${action}:${next}"]`);
      (same.disabled ? row.querySelector(".arg-moves button:enabled") : same).focus();
      return;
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
  OBS.resetSecret();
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

const diskLabels = new Map([
  ["unread","未読込"],["validated","検証済み"],["saved","保存済み"],
  ["read failed","読込失敗"],["read or validation failed","読込・検証失敗"],["save failed","保存失敗"]
]);
const refreshHint = "未保存の変更を控えてから「設定を再取得」してください。";
let statusNumber = 0;
async function status(details = false) {
  const number = ++statusNumber;
  const button = $("#status");
  try {
    const s = await api("status");
    if (number !== statusNumber) return;
    runtime = s;
    obsStatus();
    stopped = !s.receiving;
    const settings = s.generation === base?.generation && appliedSettings;
    const address = settings && s.receiving ?
      `${settings.receive === "Local Only" ? "127.0.0.1" : "0.0.0.0"}:${settings.port}` : "";
    button.classList.toggle("fault", !s.receiving || !!s.log_error);
    const reception = s.receiving ? "OSC受信中" : "OSC受信停止";
    button.innerHTML = `${reception} <small>${esc(address)}</small>${icon("down")}`;
    const phase = s.phase.replace(/^Receiving(?: \| generation \d+)?(?: \| )?/,"");
    if (details) showDialog("動作状態", [
      `${reception} ${address}`, phase, s.busy ? "設定処理中" : "",
      OBS.diagnostic(s),
      `実行中の起点Chain：${s.active}（内部呼び出しを除く）`,
      `OSC受信：${s.received}（不正：${s.invalid}）`,
      `ログ：${s.log_error || "正常"}・欠落 ${s.log_drops} 件${s.log_dropping ? "（欠落中）" : ""}`,
      `設定ファイル：${diskLabels.get(s.disk_result) || s.disk_result}`,
      s.generation ? `適用中の設定世代：${s.generation}（設定の適用ごとに更新）` : "適用中の設定なし",
      base && s.generation !== base.generation ? `適用中の設定が変わりました。${refreshHint}` : ""
    ].filter(Boolean).join("\n"));
    return s;
  } catch (e) {
    if (number !== statusNumber) return;
    runtime = null;
    obsStatus();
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
    if (view.format !== "obs_v1") throw new Error("未対応の設定形式です。");
    const disk = decode(view.config);
    const applied = view.applied && decode(view.applied);
    unsupported = false;
    saved = disk;
    base = {generation:view.generation, revision:view.revision};
    appliedSettings = applied?.settings;
    credential = view.credential;
    activeCredential = view.applied_credential;
    await status();
    pending = view.pending;
    resetDraft();
    notice(pending ? "保存済み設定は未適用です。内容を確認して再適用してください。" : "");
  } catch (e) {
    if (!draft) main.textContent = "「設定を再取得」で再試行できます。";
    notice(`設定取得失敗：${e.message}` + (unsupported ? "\nこの画面では編集・保存できません。設定を確認して再取得してください。" : ""));
    await status();
  } finally {
    busy = false;
    updateBar();
  }
}

function clearInputError() {
  $("#input-error")?.remove();
  main.querySelector(".invalid")?.classList.remove("invalid");
  const control = main.querySelector("[aria-invalid=true]");
  control?.removeAttribute("aria-invalid");
  control?.removeAttribute("aria-describedby");
}

// Resolve the core's JSON path against the actual draft objects. Nested
// editors can have several controls named "value", "index" or "port".
function inputIssue(item, key, message, names) {
  const issue = (field,reason,obj = item) => ({obj,field,reason});
  const port = "ポートには1～65,535の整数を入力してください。";
  const ip = "送信先をIPv4形式（例：127.0.0.1）で入力してください。";
  if (item.kind === "OBS") return OBS.issue(item,key);
  if (item === draft.settings.obs) return issue(key,key === "port" ? port : ip);
  switch (key) {
    case "name": return issue("name","名前が空欄か空白のみです。名前を入力してください。");
    case "address":
    case "match.address": return issue("address","OSC Addressは / で始め、NUL文字を含めないでください。");
    case "receive.port":
    case "destination_override.port": return issue("port",port);
    case "default_destination.port": return issue("destination",port);
    case "default_destination.ip":
    case "destination_override.ip": return issue("ip",ip);
    case "actions":
      if (item.kind === "Loop") return issue("add","Loop本体が空です。Actionを追加してください。");
      break;
    case "chain_id": {
      if (message.startsWith("call cycle:")) return issue("target","循環参照になります。呼び出し先を変更してください。");
      if (message.startsWith("call depth exceeds")) return issue("target","呼び出し深度が16段を超えています。呼び出し経路を短くしてください。");
      const label = item.kind === "Call Chain" ? "呼び出し先" : "実行先";
      return issue("target",item.target ? `${label}のChainが存在しません。選び直してください。` : `${label}のChainを選択してください。`);
    }
    case "match":
      if (message === "duplicate enabled trigger") return {
        ...issue("address",`同じ条件・実行先の有効なTriggerが重複しています。条件や実行先を変更するか、一方を無効にしてください。関連Trigger：${names.join("、")}`),
        duplicate:true
      };
  }
  const arg = /^(?:match\.)?arguments\[(\d+)\]\.(.+)$/.exec(key);
  const source = /^(count|duration_ms)\.(.+)$/.exec(key);
  const value = arg ? item.args?.[arg[1]] : source && (item.count || item.duration);
  if (!value) return;
  const part = (arg || source)[2];
  const problem = (field,reason) => ({...issue(field,reason,value),argument:arg && Number(arg[1])+1});
  if (part === "index") return problem("index","Input Argumentの参照番号には1以上の整数を入力してください。");
  if (part === "source" && value.source === "Loop Index")
    return problem("source","Loop Indexの参照範囲外です。Loop内へ移動するか、値の指定を変更してください。");
  if (part !== "value" && part !== "value.value") return;
  if (item.kind === "Wait") return problem("value","待機時間は1～3,600,000 msの整数で入力してください。");
  if (item.kind === "Loop") return problem("value","反復回数は1～10,000の整数で入力してください。");
  const reasons = {
    Int32:"Int32は-2,147,483,648～2,147,483,647の整数で入力してください。",
    Float32:"Float32で表せる有限の数値を入力してください（絶対値は約3.4×10³⁸以下）。",
    String:"StringにNUL文字は使用できません。取り除いてください。",
    Bool:"BoolはTrueまたはFalseを選択してください。"
  };
  if (reasons[value.type]) return problem("value",reasons[value.type]);
}

function validationError(e) {
  clearInputError();
  const names = draft.triggers.filter(t => e.related_triggers?.includes(t.id)).map(t => title(t,draft.triggers));
  const fallback = () => notice(`入力エラー：${e.path} — ${e.message}` + (names.length ? `\n関連Trigger：${names.join("、")}` : ""));
  const match = /^(chains|triggers)\[(\d+)\]((?:\.actions\[\d+\])*)\.(.+)$/.exec(e.path);
  if (!match && !/^(osc|obs)\./.test(e.path)) return fallback();
  const page = match ? match[1] : "settings";
  const owner = match ? draft[page][match[2]] : e.path.startsWith("obs.") ? draft.settings.obs : draft.settings;
  const indices = match?.[3].match(/\d+/g) || [];
  const item = indices.reduce((node,i) => node?.actions?.[i],owner);
  if (!item) return fallback();
  const path = indices.join(".");
  const problem = inputIssue(item,match ? match[4] : e.path.slice(4),e.message,names);
  if (!problem) return fallback();
  navigate(page,owner.id,path);
  const id = bindings.findIndex(b => b.obj === problem.obj && b.key === problem.field);
  const control = problem.field === "add" ? $(`[data-action="add:${path}"]`) : $(`[data-field="${id}"]`);
  if (!control) return fallback();
  notice();
  const location = [match ? title(owner,draft[page]) : "Settings"];
  if (path) location.push(`Action ${position(path)}`);
  if (problem.argument) location.push(`引数 ${problem.argument}`);
  location.push(control.getAttribute("aria-label") || control.textContent);
  const error = document.createElement("p");
  error.id = "input-error";
  error.className = "call-error";
  error.setAttribute("role","alert");
  if (problem.duplicate) error.dataset.duplicate = "";
  error.textContent = `${location.join(" · ")}：${problem.reason}`;
  control.closest(".card,section").classList.add("invalid");
  control.setAttribute("aria-invalid","true");
  control.setAttribute("aria-describedby",error.id);
  (control.closest(".args,.fields,.osc-address") || control.closest("label") || control).after(error);
  control.scrollIntoView({block:"center"});
}

async function submit(retry) {
  busy = true;
  updateBar(retry ? "再適用中…" : "保存・適用中…");
  let note, sentPassword = false;
  try {
    let change;
    if (!retry) {
      const warning = OBS.warning(draft.settings.obs,saved.settings.obs,credential);
      if (warning) {
        navigate("settings");
        notice(warning);
        return;
      }
      change = {format:"obs_v1",base,config:encode(draft)};
      await api("config/validate",JSON.stringify({...change,secret:OBS.intent()}));
    }
    let result;
    sentPassword = !retry && OBS.secret.action === "replace";
    try {
      result = await (retry ? api("config/reapply",JSON.stringify(base)) : OBS.post("config/apply",change));
    } catch (e) {
      if (!e.error || e.error === "outcome_unknown") {
        // Inspect but never rebase or replay an ambiguous publication.
        const view = await api("config").catch(() => null);
        const observed = view ? `再取得時：適用世代 ${view.generation}、${view.revision === base.revision ? "ディスク変更なし" : "ディスク変更あり"}、${view.pending ? "未適用" : "保存・適用内容一致"}` : "再取得失敗";
        notice(`処理結果不明。${observed}。自動再送していません。${refreshHint}`);
        return;
      }
      if (e.error !== "apply") throw e;
      result = e;
    }
    if (result.saved) {
      saved = structuredClone(draft);
      base.revision = result.revision;
      if (OBS.secret.action !== "keep") credential = OBS.secret.action === "replace" ? "set" : "unset";
      OBS.resetSecret();
    }
    pending = result.applied_generation === null;
    if (pending) {
      notice(`${retry ? "再適用できませんでした。" : "保存しましたが、適用できませんでした。"}原因を解消して再適用してください。\n原因：${result.message}`);
    } else {
      base.generation = result.applied_generation;
      appliedSettings = saved.settings;
      activeCredential = credential;
      notice();
      note = retry ? "保存済み設定を再適用しました" : "全タブの設定を保存し、適用しました";
    }
    render();
  } catch (e) {
    switch (e.error) {
      case "validation": if (e.path) validationError(e); else notice("入力エラー："+e.message); break;
      case "conflict": notice(`設定が競合したため、上書きしていません。${refreshHint}`); break;
      case "busy": notice("別の設定処理が進行中です。完了後に再試行してください。"); break;
      case "save": notice(`保存失敗・適用なし：${e.message}`); break;
      case "read": notice(`再適用の読み込み失敗：${e.message}`); break;
      default: notice(`設定処理に失敗しました。${e.message}`);
    }
  } finally {
    if (sentPassword && OBS.secret.action === "replace") notice(`${$("#notice").textContent}\n送信したパスワードは消去しました。再入力してください。`);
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
