"use strict";

// B1: session-only sample data. No connection to ChainHub or config.json.
const fixed = (type = "Int32", value = "1") => ({ source:"Fixed Value", type, value, index:"1" });
const osc = (address = "/", ...args) => ({
  kind:"OSC", address, args, override:false, ip:"127.0.0.1", port:"9000"
});
const wait = ms => ({ kind:"Wait", duration:fixed("Int32", ms) });
const stop = () => ({ kind:"Stop All Chains" });
const chain = (id, name, actions = [], mode = "Ignore") => ({ id, name, actions, mode });
const trigger = (id, name, address, target, enabled = true) => ({
  id, name, address, target, enabled, mode:"Exact Match", args:[fixed()]
});
let saved = {
  chains:[
    chain("1","配信開始",[osc("/scene/select",fixed("String","Opening")),wait("500"),
      osc("/audio/bgm",fixed("Float32","0.8")),osc("/stream/start",fixed("Bool","True"))]),
    chain("2","シーン切替",[osc("/scene/select",{...fixed(),source:"Input Argument"})],"Restart"),
    chain("3","マイクミュート",[osc("/audio/mic/mute",fixed("Bool","True"))]),
    chain("4","休憩モード",[stop(),osc("/scene/select",fixed("String","Break")),wait("1000")]),
    chain("5","配信終了",[stop(),osc("/stream/start",fixed("Bool","False"))])
  ],
  triggers:[
    trigger("6","スタートボタン","/pad/start","1"),
    trigger("7","配信ショートカット","/key/live","1",false),
    {...trigger("8","シーン選択","/pad/scene","2"),mode:"Address Only",args:[]},
    trigger("9","ミュート","/pad/mute","3"),
    trigger("10","休憩","/pad/break","4")
  ],
  settings:{ receive:"Local Only", port:"19000", ip:"127.0.0.1", destination:"9000", log:"Normal" }
};
let draft = structuredClone(saved);
let nextId = 11, generation = 1, tab = "chains", expanded = -1;
const selected = {chains:"1",triggers:"6"};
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
  return group.filter(other => display(other) === name).length > 1 ? `${name} (#${item.id})` : name;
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
  const dirty = JSON.stringify(saved) !== JSON.stringify(draft);
  $("#message").className = dirty ? "dirty" : "";
  $("#message").innerHTML = icon(dirty ? "edit" : "check") +
    (dirty ? "未保存の変更あり" : note || "変更なし（モック）");
  $("#discard").disabled = $("#save").disabled = !dirty;
  const settings = saved.settings;
  $("#status").innerHTML = `Receiving <small>${settings.receive === "Local Only" ? "127.0.0.1" : "0.0.0.0"}:${esc(settings.port)}</small>${icon("down")}`;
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
const argText = arg => arg.source === "Input Argument" ? `Arg #${arg.index}` :
  arg.type === "String" ? `"${arg.value}"` : `${arg.type}: ${arg.value}`;
function summary(a) {
  if (a.kind === "Wait") return a.duration.source === "Input Argument" ? argText(a.duration) : `${a.duration.value} ms`;
  if (a.kind === "OSC") return `${a.address}  ${a.args.map(argText).join(", ")}${a.override ? ` → ${a.ip}:${a.port}` : ""}`;
  return "自身以外のChainを停止";
}
function argumentsEditor(item, isTrigger = false) {
  return `<h3 class="rule">Arguments <span class="count">${item.args.length}</span></h3>
    ${item.args.map((arg,i) => `<div class="args"><span class="number">${i+1}</span>
      ${isTrigger ? "" : field(arg,"source","値の指定",["Fixed Value","Input Argument"],true)}
      ${arg.source === "Input Argument" ? field(arg,"index","参照番号（1始まり）") :
        field(arg,"type","型",["Int32","Float32","String","Bool"],true) +
        field(arg,"value","値",arg.type === "Bool" ? ["True","False"] : null,true)}
      ${tool(`removeArg:${i}`,"引数を削除","close")}</div>`).join("")}
    ${button("addArg","引数を追加","plus","mini")}`;
}
function details(a) {
  if (a.kind === "Wait") {
    const v = a.duration;
    return `<div class="fields">${field(v,"source","値の指定",["Fixed Value","Input Argument"])}
      ${v.source === "Fixed Value" ? field(v,"value","待機時間（1～3,600,000 ms）") : field(v,"index","参照番号（1始まり・Int32）")}</div>`;
  }
  if (a.kind !== "OSC") return "<p>他の実行中のChainを停止し、このChainの後続Actionは継続します。</p>";
  return field(a,"address","OSC Address") + argumentsEditor(a) +
    field(a,"override","Destination Override（送信先を個別に指定）") +
    (a.override ? `<div class="fields">${field(a,"ip","IPv4")}${field(a,"port","ポート")}</div>` :
      `<p class="hint">既定の送信先：${esc(draft.settings.ip)}:${esc(draft.settings.destination)}</p>`);
}
function card(a,i) {
  const open = expanded === i;
  return `<article class="card ${open ? "open" : ""}" data-index="${i}">
    <div class="card-head">
      <span class="handle" draggable="true" title="ドラッグで並べ替え">${icon("grip")}</span>
      <span class="number">${String(i+1).padStart(2,"0")}</span>
      <button data-action="expand:${i}" class="summary" aria-expanded="${open}">
        <span class="tile ${a.kind === "Wait" ? "wait" : a.kind === "OSC" ? "" : "stop"}">${icon(a.kind)}</span>
        <b>${a.kind}</b><span class="detail">${esc(summary(a))}</span>
      </button>
      ${tool(`up:${i}`,"上へ移動","moveUp",i === 0)}
      ${tool(`down:${i}`,"下へ移動","moveDown",i === current().actions.length-1)}
      ${tool(`expand:${i}`,open ? "折りたたむ" : "展開する",open ? "up" : "down")}
    </div>
    ${open ? `<div class="editor">${details(a)}<div class="row rule">${button(`remove:${i}`,"削除","trash","plain danger")}
      ${button("collapse","編集完了",null,"push")}</div></div>` : ""}
  </article>`;
}
function chainEditor(c) {
  const references = refs(c.id);
  return `<div class="row"><h2>Chainの編集</h2><span class="push"></span>${tool("delete","Chainを削除","trash")}</div>
    <div class="fields identity">${field(c,"name","Chain名")}${field(c,"mode","再トリガー時",["Ignore","Restart"])}</div>
    <h3 class="rule">Actions <span class="count">${c.actions.length}</span></h3>
    ${c.actions.map(card).join("") || '<p class="empty">No Actions</p>'}
    ${button("add","Actionを追加","plus","add")}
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
function navigate(page,id) {
  tab = page;
  if (id) selected[tab] = id;
  expanded = -1;
  render();
  window.scrollTo(0,0);
}
function move(from,to) {
  const list = current().actions;
  const open = list[expanded];
  list.splice(to,0,list.splice(from,1)[0]);
  expanded = list.indexOf(open);
  render();
  $(`[data-index="${to}"] .card-head`).scrollIntoView({block:"nearest"});
}
function addAction() {
  showDialog("Actionを追加","",null);
  for (const action of [osc("/",fixed()),wait("500"),stop()]) {
    const option = document.createElement("button");
    option.innerHTML = icon(action.kind) + action.kind;
    option.onclick = () => {
      dialog.close();
      expanded = current().actions.push(action)-1;
      render();
      $(".open").scrollIntoView({block:"nearest"});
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
    if (tab === "chains" && expanded >= 0) $(".open .detail").textContent = summary(current().actions[expanded]);
    updateBar();
  }
};
main.onclick = e => {
  const target = e.target.closest("[data-action]");
  if (!target) return;
  const [action,id] = target.dataset.action.split(":");
  const i = Number(id), item = current();
  switch (action) {
    case "select": return navigate(tab,id);
    case "ref": return navigate("triggers",id);
    case "target": return navigate("chains",id);
    case "new": {
      if (tab === "triggers" && !draft.chains.length) return showDialog("実行先がありません","先にChainを作成してください。");
      const key = String(nextId++);
      draft[tab].push(tab === "chains" ? chain(key,"新しいChain") : trigger(key,"新しいTrigger","/",selected.chains));
      navigate(tab,key);
      const name = $('main input[type=text],main input:not([type])');
      name.focus();
      name.select();
      return;
    }
    case "delete":
      if (tab === "chains" && refs(item.id).length)
        return showDialog("参照中のChainです","次のTriggerの実行先を変更してください。\n" + refs(item.id).map(t => title(t,draft.triggers)).join("\n"));
      return showDialog("削除の確認",`「${display(item)}」を削除しますか？`,"削除",() => {
        draft[tab] = draft[tab].filter(x => x !== item);
        selected[tab] = draft[tab][0]?.id;
        navigate(tab);
      });
    case "add": return addAction();
    case "expand": expanded = expanded === i ? -1 : i; break;
    case "collapse": expanded = -1; break;
    case "up": return move(i,i-1);
    case "down": return move(i,i+1);
    case "remove": item.actions.splice(i,1); expanded = -1; break;
    case "addArg": case "removeArg": {
      const args = (tab === "chains" ? item.actions[expanded] : item).args;
      if (action === "addArg") args.push(fixed());
      else args.splice(i,1);
      break;
    }
  }
  render();
};
let dragging = null;
main.ondragstart = e => {
  if (!e.target.closest(".handle")) return;
  dragging = Number(e.target.closest(".card").dataset.index);
  e.dataTransfer.setData("text/plain",String(dragging));
  e.dataTransfer.effectAllowed = "move";
};
main.ondragover = e => {
  if (dragging === null) return;
  e.preventDefault();
  $(".over")?.classList.remove("over");
  e.target.closest(".card")?.classList.add("over");
};
main.ondragend = () => {
  dragging = null;
  $(".over")?.classList.remove("over");
};
main.ondrop = e => {
  if (dragging === null) return;
  e.preventDefault();
  const from = dragging, dest = e.target.closest(".card");
  main.ondragend();
  if (dest) move(from,Number(dest.dataset.index));
};
$("#status").onclick = () => showDialog("状態詳細（ダミー）",
  `Receiving · 適用世代 ${generation}\n実行中のChain：0\n設定エラー：なし\nログ：${saved.settings.log}・正常\n\n実際のOSC通信やファイル保存は行いません。ページを再読み込みすると初期状態に戻ります。`);
$("#discard").onclick = () => showDialog("変更を破棄","全タブの変更を破棄し、最後に保存した状態に戻しますか？","破棄する",() => {
  draft = structuredClone(saved);
  for (const key of Object.keys(selected)) {
    if (!draft[key].some(x => x.id === selected[key])) selected[key] = draft[key][0]?.id;
  }
  navigate(tab);
});
$("#save").innerHTML = icon("save") + "保存・適用";
$("#save").onclick = () => {
  saved = structuredClone(draft);
  generation++;
  updateBar("全タブの設定を保存・適用しました（モック）");
};
render();
