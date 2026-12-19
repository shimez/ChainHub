import {keyboardApi as api, decode, encode, fixed, osc, wait, stop, callChain, loop, chain, trigger} from "./config.js";
import * as Keyboard from "./keyboard.js";
import {addressHint, openPicker, confirmStructure} from "./osc-picker.js";
import {obs,obsChoices,voices,midiFields,midiMatch,limits,midiAction} from "./config.js";
import * as OBS from "./obs.js";
import {editValue,reference,variableIcon,waitTime} from "./values.js";
import {routeFields,routeInfo} from "./routes.js";

// The server pins the editor contract at build time, never from a response.
let migration = false, searchNumber = 0;
let saved, draft, base, appliedSettings;
let credential, activeCredential, runtime;
let busy = false, pending = false, stopped = false, dirty = false;
let unresolved = "", outcome = "";
let unsupported = false;
let tab = "chains", expanded = "";
// Keep sibling destinations visible while editing or dragging between Loops.
const openLoops = new WeakSet();
const selected = {chains:null,triggers:null};
const $ = selector => document.querySelector(selector);
const main = $("main");
const dialog = $("dialog");
const tabs = {chains:"Action Chains",triggers:"Triggers",settings:"Settings"};
const aliases = Object.freeze({
  chains:"chain", triggers:"trigger", "Call Chain":"chain", "Stop All Chains":"stop",
  plus:"add", trash:"delete", right:"choose", down:"expand", up:"collapse",
  moveUp:"move-up", moveDown:"move-down", grip:"drag", check:"success"
});
function icon(name) {
  const id = Object.hasOwn(aliases,name) ? aliases[name] : name.toLowerCase();
  return Object.hasOwn(artwork,id) ? artwork[id] : "";
}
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
function field(obj, key, label, options, compact = false, number = "") {
  const id = bindings.push({obj,key}) - 1;
  const attrs = `data-field="${id}" aria-label="${label}"`;
  if (typeof obj[key] === "boolean") return `<label class="choice"><input type="checkbox" ${attrs} ${obj[key] ? "checked" : ""}>${label}</label>`;
  const control = options
    ? `<select ${attrs}>${options.map(option => {
      const [value,text,disabled] = Array.isArray(option) ? option : [option,option];
      return `<option value="${esc(value)}" ${obj[key] === value ? "selected" : ""} ${disabled ? "disabled" : ""}>${esc(text)}</option>`;
    }).join("")}</select>`
    : `<input ${attrs} ${number} value="${esc(obj[key])}" autocomplete="off" spellcheck="false">`;
  return `<label>${compact ? "" : label}${control}</label>`;
}
function updateBar(note) {
  dirty = OBS.secret.action !== "keep" || JSON.stringify(saved) !== JSON.stringify(draft);
  const message = dirty ? "編集中・未保存" : pending ? "保存済み・未適用" : "未変更";
  if (dirty && outcome.endsWith("適用済み")) outcome="";
  const result = unresolved || outcome;
  const label = note || (result && dirty ? `${result} · ${message}` : result) || (draft ? message : "設定未取得");
  const symbol = note && busy ? "busy" : unresolved ? (unresolved.includes("不明")?"unknown":"warning") :
    outcome.includes("失敗") ? "error" : dirty ? "edit" : pending ? "warning" : outcome ? "success" : "info";
  $("#message").className = symbol;
  $("#message").innerHTML = icon(symbol) + esc(label);
  $("#inspect").hidden = !unresolved;
  $("#inspect").disabled = busy;
  $("#retry").hidden = !(pending || stopped || appliedTriggers.some(t=>t.kind==="Keyboard" && t.enabled) ||
    ["release_unconfirmed","unavailable"].includes(runtime?.keyboard?.state)) || dirty || !saved;
  $("#discard").disabled = busy || unsupported || !dirty;
  $("#save").disabled = $("#discard").disabled || !!unresolved;
  $("#retry").disabled = busy || unsupported || !!unresolved;
  $("#refresh").disabled = $("#status").disabled = $("#about").disabled = busy;
  main.inert = $("nav").inert = busy || unsupported;
}
function showDialog(heading, text, confirmLabel, onConfirm) {
  $("#question").innerHTML = icon(confirmLabel ? "warning" : "info") + esc(heading);
  $("#description").textContent = text;
  const cancel = $("dialog [value=cancel]");
  cancel.hidden = !confirmLabel;
  const ok = $("dialog [value=ok]");
  ok.disabled=false;
  const destructive=["削除","破棄する"].includes(confirmLabel);
  ok.className=destructive?"danger":confirmLabel?"primary":"";
  ok.innerHTML = icon(!confirmLabel?"close":destructive?(confirmLabel==="削除"?"delete":"discard"):
    confirmLabel==="保存・適用"?"save":confirmLabel==="再適用"?"reapply":confirmLabel==="再取得"?"refresh":"choose") + esc(confirmLabel || "閉じる");
  dialog.returnValue = "";
  dialog.onclose = () => { if (dialog.returnValue === "ok") onConfirm?.(); };
  dialog.showModal();
}
function sidebar() {
  const chains = tab === "chains";
  return `<aside><h2>${tabs[tab]} <span class="count">${draft[tab].length}</span></h2>
    ${draft[tab].map(item => `<button class="list-item" data-action="select:${item.id}" ${item === current() ? "aria-current=true" : ""}>
      ${icon(chains ? tab : item.kind)}<span><b>${esc(title(item,draft[tab]))}</b><small>${chains
        ? `${item.actions.length || "No"} Action${item.actions.length === 1 ? "" : "s"} · ${item.mode}`
        : `${item.enabled ? "有効" : "無効"} · ${item.kind==="Keyboard" ? "Keyboard · "+esc(Keyboard.combination(item)) : item.kind==="MIDI" ? "MIDI · "+voices[item.message][0] : esc(item.address)}`}</small></span></button>`).join("")}
    ${draft[tab].length ? button("new",chains ? "Action Chainを追加" : "Triggerを追加","plus","add") : "<small>未登録</small>"}</aside>`;
}
const argText = arg => arg.type === "String" ? `"${arg.value}"` : `${arg.type}: ${arg.value}`;
function summary(a) {
  const linked=parameters(a).filter(s=>s.v.source!=="Fixed Value");
  if (linked.length) {
    const s=linked.find(s=>s.v.convert) || linked[0];
    const context=a.kind==="OSC" ? a.address : a.kind==="MIDI" ? voices[a.message][0] :
      a.kind==="OBS" ? a.input_name?.value ?? `${a.scene_name} ID ${a.scene_item_id}` : "";
    const policy=s.v.convert?.kind==="linear" ? " · "+(s.v.convert.out_of_range==="clamp"?"Clamp":"Error") : "";
    return `${s.name} · ${reference(s)}${policy}${linked.length>1?" ＋"+(linked.length-1):""}${context?" · "+context:""}${a.kind==="Loop"?` · ${a.actions.length} Actions`:""}`;
  }
  if (a.kind === "OBS") return OBS.summary(a);
  if (a.kind === "MIDI") return `${voices[a.message][0]} · ${midiFields(a.message).map(k=>`${fieldTitle(k)} ${a.values[k].value}`).join(" · ")} → ${a.output ? draft.settings.midi.outputs.find(d=>d.id===a.output)?.name || "登録なし" : "既定出力"}`;
  if (a.kind === "Call Chain") {
    const target = draft.chains.find(c => c.id === a.target);
    return target ? title(target,draft.chains) : "呼び出し先を選択してください";
  }
  if (a.kind === "Loop") return `${a.count.value} 回 · ${a.actions.length} Action${a.actions.length===1?"":"s"}`;
  if (a.kind === "Wait") {
    const time=waitTime(a.duration);
    return `${a.duration.value} ms${time?`（${time}）`:""}`;
  }
  if (a.kind === "OSC") return `${a.address}  ${a.args.map(argText).join(", ")}${a.override ? ` → ${a.ip}:${a.port}` : ""}`;
  return "自身以外のChainを停止";
}
function parameters(a) {
  const slot=(v,name,target,type,min,max,unit="")=>({v,name,target,type,min,max,unit});
  switch (a.kind) {
    case "OSC": return a.args.map((v,i)=>slot(v,`引数 ${i+1}`,{target:"osc"}));
    case "Wait": return [slot(a.duration,"待機時間",{target:"wait"},"int32",1,3600000," ms")];
    case "Loop": return [slot(a.count,"反復回数",{target:"loop"},"int32",1,10000," 回")];
    case "MIDI": return midiFields(a.message).map(k=>slot(a.values[k],fieldTitle(k),
      {target:"midi",message:a.message,field:k},"int32",...sendLimits(k)));
    case "OBS":
      if (a.volume_db) {
        const mode=obsChoices[a.selected].params.mode;
        return [slot(a.volume_db,"音量",{target:"volume_db",mode},"float32",...(mode==="absolute"?[-100,26]:[-126,126])," dB")];
      }
      if (a.muted) return [slot(a.muted,"ミュート",{target:"muted"},"bool")];
      if (a.enabled) return [slot(a.enabled,"表示状態",{target:"enabled"},"bool")];
  }
  return [];
}
const indexScope=(a,parent)=>parent && ["OSC","MIDI","Wait"].includes(a.kind) ? position(parent) : "";
function control(s,i,scope) {
  const {v,name,min,max}=s,linked=v.source!=="Fixed Value";
  const title=esc(linked ? `${name}の動的指定を編集・解除（${reference(s)}）` :
    `${name}の動的指定を設定（入力引数${scope?"・Loop Index":""}）`);
  const attrs=`data-action="value:${i}" aria-label="${title}" title="${title}" aria-haspopup="dialog"`;
  let html="";
  if (linked) {
    const invalid=v.source==="Loop Index"&&!scope;
    html=`<button class="reference" ${attrs}><span>${esc(reference(s))}${invalid?"（範囲外）":""}</span></button>`;
  } else {
    if (!s.type) html+=field(v,"type",name+"の型",["Int32","Float32","String","Bool"],true);
    const options=v.type!=="Bool" ? null : s.target.target==="muted" ? [["True","ミュート"],["False","解除"]] :
      s.target.target==="enabled" ? [["True","表示"],["False","非表示"]] : ["True","False"];
    const numeric=["Int32","Float32"].includes(v.type) ?
      `type="number" step="${v.type==="Int32"?1:"any"}" ${min==null?"":`min="${min}" max="${max}"`}` : "";
    html+=field(v,"value",name,options,true,numeric);
  }
  return `<div class="control-track">${html}<button class="link-edit${linked?" on":""}" ${attrs}>${variableIcon}</button></div>`;
}
function valueGrid(a,parent) {
  const slots=parameters(a);
  if (!slots.length) return "";
  return `<div class="param-grid">${slots.map((s,i)=>`<div class="value-row">
    <div class="param-name">${s.name}${s.unit?`（${s.unit.trim()}）`:""}${s.min==null?"":`<small>${s.min}～${s.max}</small>`}</div>
    ${control(s,i,indexScope(a,parent))}
    ${a.kind==="Wait" && s.v.source==="Fixed Value" ? `<small class="wait-time">${waitTime(s.v)}</small>` : ""}</div>`).join("")}</div>`;
}
function argumentsEditor(item, isTrigger = false, parent = "") {
  const slots=isTrigger ? [] : parameters(item);
  return `<h3 class="rule">Arguments <span class="count">${item.args.length}</span></h3>
    ${item.args.map((arg,i) => `<div class="args${isTrigger?"":" value-row"}"><span class="number">${i+1}</span>
      ${!isTrigger ? control(slots[i],i,indexScope(item,parent)) :
        field(arg,"type","型",["Int32","Float32","String","Bool"],true) +
        field(arg,"value","値",arg.type === "Bool" ? ["True","False"] : null,true)}
      ${isTrigger ? "" : `<div class="arg-moves">
        ${tool(`argUp:${i}`,"引数を上へ移動","moveUp",i === 0)}
        ${tool(`argDown:${i}`,"引数を下へ移動","moveDown",i === item.args.length-1)}
      </div>`}
      ${tool(`removeArg:${i}`,"引数を削除","trash")}</div>`).join("")}
    ${button("addArg","引数を追加","plus","mini")}`;
}
const sendLimits=k=>k==="velocity" ? [0,127] : limits(k);
function outputHint(a) {
  const m=draft.settings.midi,id=a.output||m.default_output_id;
  const d=m.outputs.find(x=>x.id===id);
  if(!d) return "Settings → MIDI で既定出力を設定するか、登録済みの出力を選択してください。";
  if(!m.enabled) return "MIDI は無効です。送信するには Settings で有効にしてください。";
  const active=appliedSettings?.midi.outputs.find(x=>x.id===id);
  if(JSON.stringify(active?.binding)!==JSON.stringify(d.binding)) return "登録の変更は保存・適用後に反映されます。";
  const state=runtime?.generation===base.generation && runtime.midi?.devices.find(x=>x.id===id)?.state;
  return state==="接続済み" ? "出力デバイスは接続済みです。" : `${state||"接続状態未確認"}。未接続でも保存できます。送信前に Settings → MIDI で接続を確認してください。`;
}
function sendEditor(a,parent) {
  const m=draft.settings.midi;
  const options=m.outputs.map((d,i)=>[d.id,`${i+1}. ${display(d)}`]);
  if(a.output && !options.some(([id])=>id===a.output)) options.push([a.output,"登録が削除されています"]);
  options.unshift(["",`既定出力 · ${m.outputs.find(d=>d.id===m.default_output_id)?.name||"未設定"}`]);
  return `<div class="fields">${field(a,"output","MIDI出力",options)}
    ${field(a,"message","メッセージ",Object.entries(voices).map(([id,[name]])=>[id,name]))}</div>
    <p class="hint">既定出力は Settings の選択に従います。個別指定はこの Action だけに適用します。<br><span id="midi-output-hint">${esc(outputHint(a))}</span></p>
    ${valueGrid(a,parent)}
    <p class="hint">${a.message==="note_on" ? "Velocity 0 も Note On として送信します。" : ""}送信 API の成功後に次へ進みます。受信側の処理や発音は確認しません。</p>`;
}
function details(a, references, path) {
  const parent = parentPath(path);
  if (a.kind === "OBS") return OBS.editor(a,path,field,button,valueGrid(a,parent));
  if(a.kind==="MIDI") return sendEditor(a,parent);
  if (a.kind === "Loop") {
    return `${valueGrid(a,parent)}
      <div class="loop-body"><h3>Loop ${position(path)} <span class="count">${a.actions.length}</span></h3>
      ${a.actions.map((child,i) => card(child,i,references,path)).join("") || '<p class="hint">本体にActionを追加してください。</p>'}
      ${button(`add:${path}`,"Loop内にActionを追加","plus","add")}
      <p class="hint">${icon("loop")} Loop ${position(path)} 終了</p></div>`;
  }
  if (a.kind === "Call Chain") return callEditor(a,references);
  if (a.kind === "Wait") return valueGrid(a,parent);
  if (a.kind !== "OSC") return "<p>他の実行中のChainを停止し、このChainの後続Actionは継続します。</p>";
  return `<div class="osc-address">${field(a,"address","OSC Address")}
      ${button(`pick:${path}`,"一覧から選択","search","mini")}</div>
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
        <b>${a.kind}</b><span class="detail${parameters(a).some(s=>s.v.source!=="Fixed Value")?" converted":""}">${esc(summary(a))}</span>
      </button>
      ${tool(`duplicate:${path}`,a.kind === "Loop" ? "Loop全体を複製" : "Actionを複製","duplicate")}
      ${tool(`up:${path}`,"上へ移動","moveUp",i === 0)}
      ${tool(`down:${path}`,"下へ移動","moveDown",i === at(parent).actions.length-1)}
      ${tool(`expand:${path}`,open ? "折りたたむ" : "展開する",open ? "up" : "down")}
    </div>
    ${open ? `<div class="editor">${details(a,references,path)}<div class="row rule">${button(`remove:${path}`,"削除","trash","plain danger")}
      ${parent || current().actions.some(x => x.kind === "Loop" && x !== a) ? button(`move:${path}`,"移動先…","move-to","mini") : ""}
      ${button(`expand:${path}`,"編集完了",null,"push")}</div></div>` : ""}
  </article>`;
}
function chainEditor(c) {
  const references = refs(c.id);
  const calls = callReferences();
  const callers = calls.get(c.id) || [];
  return `<div class="row"><h2>${icon("chain")}Action Chainの編集</h2><span class="push"></span>${tool("delete","Chainを削除","trash")}</div>
    <div class="fields retrigger">${field(c,"name","Chain名")}${field(c,"mode","実行中に再度トリガーされた場合",[
      ["Ignore","Ignore（現在の実行を継続）"],["Restart","Restart（先頭から再実行）"]
    ])}</div>
    <p class="hint">Triggerからの起点実行に適用されます。Call Chainによる内部呼び出しには適用されません。</p>
    ${chainInputs(c,calls)}
    <h3 class="rule">Actions <span class="count">${c.actions.length}</span></h3>
    ${c.actions.map((a,i) => card(a,i,calls)).join("") || '<p class="empty">「Actionを追加」で実行する操作を選んでください。</p>'}
    ${button("add","Actionを追加","plus","add")}
    ${callers.length ? `<div class="pills callers"><span class="hint">呼び出し元Chain（${callers.length}か所）</span>
      ${callers.map(site => button(`caller:${site.caller.id}:${site.path}`,esc(callSite(site)),"Call Chain")).join("")}</div>` : ""}
    <div class="pills"><span class="hint">参照元Trigger（${references.length}）</span>
    ${references.map(t => button(`ref:${t.id}`,esc(title(t,draft.triggers)) + (t.enabled ? "" : "（無効）"),"triggers")).join("")}</div>`;
}
const fieldTitle = key=>key.split("_").map(s=>s[0].toUpperCase()+s.slice(1)).join(" ");
const argumentHint = msg=>midiFields(msg).map((k,i)=>`${i+1}: ${fieldTitle(k)}`).join(" · ");
function chainInputs(c,calls) {
  const origins=new Set([c.id]);
  for (const id of origins) for(const {caller} of calls.get(id)??[]) origins.add(caller.id);
  const sources=draft.triggers.filter(t=>origins.has(t.target) && t.enabled);
  const messages=new Set(sources.filter(t=>t.kind==="MIDI").map(t=>t.message));
  const keyboard=sources.some(t=>t.kind==="Keyboard") ? `<p class="hint">Keyboard 起動時は受信引数がないため、Input Argument を参照するとエラーになります。</p>` : "";
  if(!messages.size) return keyboard;
  return keyboard+`<div class="osc-hint">Input Argument（MIDIはすべてInt32）${sources.length>1 || origins.size>1 ? " · 起動元ごとに確認してください" : ""}
${[...messages].map(msg=>`${voices[msg][0]} → ${argumentHint(msg)}`).join("\n")}${sources.some(t=>t.kind==="OSC") ? "\nOSC起動時は受信した引数を使用します。" : ""}</div>`;
}
function inputHint(t) {
  const m=draft.settings.midi;
  if(!m.inputs.length) return "Settings → MIDI で「入力を追加」を押してください。";
  if(!m.enabled) return "MIDIは無効です。受信するにはSettingsで有効にしてください。";
  const d=m.inputs.find(d=>d.id===t.input);
  if(!d) return "登録済みの入力を選択してください。";
  const active=appliedSettings?.midi.inputs.find(x=>x.id===t.input);
  if(JSON.stringify(active?.binding)!==JSON.stringify(d.binding)) return "入力デバイスの登録変更は「保存・適用」で反映されます。";
  const state=runtime?.generation===base.generation && runtime?.midi?.devices.find(d=>d.id===t.input)?.state;
  return state==="接続済み" ? "入力デバイスは接続済みです。" : "未接続でも保存できます。接続は Settings → MIDI で確認してください。";
}
function midiTrigger(t) {
  const m=draft.settings.midi;
  const options=m.inputs.map((d,i)=>[d.id,`${i+1}. ${display(d)}`]);
  if(!m.inputs.some(d=>d.id===t.input)) options.unshift([t.input,t.input ? "登録が削除されています" : "入力を選択"]);
  return `<div class="fields">${field(t,"input","MIDI入力デバイス",options)}
    ${field(t,"message","メッセージ",Object.entries(voices).map(([id,[name]])=>[id,name]))}</div>
    <p class="hint" id="midi-trigger-hint">${inputHint(t)}</p>
    <h3 class="rule">入力条件</h3>
    <p class="hint">すべての条件に一致すると起動します。Range は両端を含みます。${t.message.startsWith("note_") ? "Velocity 0 の Note On は Note Off として判定します。" : ""}</p>
    ${midiFields(t.message).map(k=>{
      const c=t.conditions[k], name=fieldTitle(k);
      return `<div class="fields midi-condition">${field(c,"op",`${name}（${limits(k).join("～")}）`,[["any","Any · すべて"],["exact","Exact · 一致"],["range","Range · 範囲"]])}
        ${c.op==="exact" ? field(c,"value",name+" 値") : c.op==="range" ? field(c,"min",name+" 最小")+field(c,"max",name+" 最大") : ""}</div>`;
    }).join("")}
    <div class="osc-hint">Input Argument（すべてInt32）\n${argumentHint(t.message)}</div>`;
}
function keyboardTrigger(t){
  return `<h3 class="rule">ホットキー</h3>
    <div class="fields">${field(t,"key","主キー",Keyboard.keys)}
    <div class="pills">${Keyboard.modifiers.map(m=>`<label class="choice"><input type="checkbox" data-modifier="${m}" ${t.modifiers.includes(m)?"checked":""}>${Keyboard.label(m)}</label>`).join("")}</div></div>
    <div class="pills">${button("capture","直接登録","keyboard","primary")}<strong>${esc(Keyboard.combination(t))}</strong></div>
    <p class="hint">${Keyboard.reserved(t.key,t.modifiers)?"予約操作です。別の組み合わせを選択してください。":""}
    有効・無効の変更は「保存・適用」で確定します。
    左右の修飾キーは区別せず完全一致で判定します。実行先が違っても同じ有効な組み合わせは登録できません。</p>
    <p class="hint">通常入力は止まりません。他アプリのショートカットも動作します。パスワード入力中にも反応するため、単独文字や普段の操作との重複は避けてください。Win・F12・IME・配列依存記号は対象外です。テンキーは NumLock により移動キー扱いになる場合があります。AltGr は Ctrl + Alt と競合する場合があります。</p>
    <div class="osc-hint">Keyboard は受信引数なしで起動します。Input Argument の参照はエラーになります。</div>`;
}
function triggerEditor(t) {
  const targets = draft.chains.map(c => [c.id,title(c,draft.chains)]);
  if (!t.target) targets.unshift(["","Chainを選択"]);
  return `<div class="row"><h2>${icon(t.kind)}Triggerの編集</h2><span class="push"></span>${tool("copyTrigger","Triggerを複製","duplicate")}${tool("delete","Triggerを削除","trash")}</div>
    ${field(t,"enabled","このTriggerを有効にする")}${field(t,"name","Trigger名")}
    ${field(t,"kind","Trigger種別",["OSC","MIDI","Keyboard"])}
    ${t.kind==="Keyboard" ? keyboardTrigger(t) : t.kind==="MIDI" ? midiTrigger(t) : `
    <div class="fields identity">${field(t,"address","OSC Address")}${field(t,"mode","判定モード",["Exact Match","Address Only"])}</div>
    ${t.mode === "Exact Match" ? argumentsEditor(t,true) : '<p class="hint">引数に関係なくAddressのみで判定します。</p>'}`}
    <h3 class="rule">実行先</h3>${field(t,"target","Action Chain",targets)}
    <div class="pills">${t.target ? button(`target:${t.target}`,"実行先のChainを編集","chains","plain") : ""}</div>`;
}
let ports = null;
const selections = new Map();
const portNames = new Map();
// Unsaved picker choices and post-apply manual requests are never serialized.
const picked = new Map();
let midiNote = "";

function portConflict(key,p,self) {
    if (p.registered && p.registered!==self) return "登録済み";
    if (p.usedBy) return "使用中";
    for (const [id,choice] of selections) if (id!==self && choice===p) return "追加予定";
    if (!p.tokens[!self || self===key ? p.newId : self]) return "再検索が必要";
    return "";
}
function portPicker(key,id,label,manualOnly=false) {
  const options = ports?.filter(p => p.input === (key==="inputs") && (!manualOnly || p.binding.kind==="manual")) ?? [];
  const placeholder = !ports ? `${label}（検索前）` : options.length ? label : `${label}（候補なし）`;
  const self = manualOnly ? id.slice(5) : id;
  return `<select aria-label="${label}" data-port="${id}" ${options.length ? "" : "disabled"}>
    <option value="">${placeholder}</option>${options.map(p => {
      const conflict = portConflict(key,p,self);
      const reason = conflict || (p.usedBy ? "再利用には再検索してください" : "");
      const disabled = conflict || (p.usedBy && p.usedBy!==self);
      if (disabled && picked.get(id)===p.token) picked.delete(id);
      const number = options.filter(q=>q.name===p.name).length>1 ? ` (#${p.index})` : "";
      return `<option value="${esc(p.token)}" ${disabled ? "disabled" : picked.get(id)===p.token ? "selected" : ""}>${esc(p.name)}${number} · ${p.binding.kind==="manual" ? "手動" : "自動"}${reason ? `（${reason}）` : ""}</option>`;
    }).join("")}</select>`;
}

function addPort(key) {
  const name = key==="inputs" ? "入力" : "出力";
  const snapshot = ports, version = searchNumber, owner=draft;
  if (!snapshot) return;
  const available = snapshot.some(p=>p.input===(key==="inputs") && !portConflict(key,p));
  showDialog(`${name}デバイスを追加`,midiNote,available?"編集案に追加":null,()=>{
    if (!available || owner!==draft || snapshot!==ports || searchNumber!==version || busy) return;
    picked.set(key,select.value);
    editMidi("register",key);
  });
  $("#description").insertAdjacentHTML("beforeend",portPicker(key,key,`${name}ポートを選択`)+
    `<p>${available?"追加後に「保存・適用」で確定します。":"追加できるポートがありません。機器の接続と既存登録を確認してください。"}</p>`);
  const select=$("#description select"),ok=$("dialog [value=ok]");
  if (available) {
    ok.disabled=true;
    select.onchange=()=>{ok.disabled=!select.value || select.selectedOptions[0].disabled;};
    select.focus();
  }
}
function midiEditor(m) {
  const group = (key,title) => {
    const list = m[key];
    return `<div class="midi-group"><h4>${icon(key==="inputs"?"input":"output")}${title} <span class="count">${list.length} / 16</span>
      ${list.length>=16 ? "最大16件です" : button(`addPort:${key}`,`${title}を追加`,"plus","mini push")}</h4>
      ${!list.length ? `<p class="hint">登録された${title}デバイスはありません。</p>` : ""}
      ${list.map((d,i)=>`<article class="midi-device" id="midi-${d.id}">
        <div class="midi-head"><strong>${esc(display(d))}</strong>
          <small>${d.binding.kind==="manual" ? "手動接続" : "自動接続"}</small>
          <span class="midi-state"></span></div>
        <div class="midi-live"></div>
        ${key==="inputs"?routeFields(d,m.outputs,field):""}
        <details class="midi-edit"><summary>${icon("expand")}${icon("collapse")} 登録内容を編集</summary>
          <div class="midi-line">${field(d,"name","表示名")}${button(`removePort:${key}:${i}`,"登録を削除","trash","mini danger")}</div>
          <div class="midi-binding"></div>
          <small>登録内容の変更・削除は画面下の「保存・適用」で反映します。</small>
        </details></article>`).join("")}</div>`;
  };
  return `<div id="midi-panel">
    <p class="hint">登録と既定出力の変更は「保存・適用」で確定します。</p>
    ${!m.inputs.length && !m.outputs.length ? `<p>${icon("info")} MIDIデバイスが未登録です。「入力を追加」または「出力を追加」で利用可能なポートを検索してください。</p>`:""}
    <div class="midi-tools">${field(m,"enabled","MIDIを有効にする")}
      ${button("ports","利用可能なポートを検索","search","mini push")}
      ${button("connections","接続状態を更新","refresh","mini")}
      ${button("category:Diagnostics","詳細診断","diagnostics","mini")}</div>
    ${migration?'<p class="hint">初回保存時に元の設定を退避します。未選択の登録は休止したまま保存できます。</p>':""}
    <div id="midi-note" role="status"></div><div id="midi-changes"></div>
    <div class="midi-groups">${group("inputs","入力")}${group("outputs","出力")}</div>
    <div class="midi-default">${icon("default-output")}
    ${field(m,"default_output_id","MIDI 既定出力",[["","未設定"],...m.outputs.map((d,i)=>[d.id,`${i+1}. ${display(d)}`])])}</div>
    <p class="hint">自動接続は機器を検出すると接続します。接続中の機器は設定適用時も可能な限り維持します。手動接続は再起動・切断後にポートを選び直してください。</p>
    <div id="loopback">
      <div class="midi-head">
        <h4>${icon("loopback")}仮想MIDIポート（Loopback）</h4>
        <span id="pair-state" role="status"></span>
      </div>
      <p class="hint">ChainHubとPC上の他のアプリをMIDIで接続するための仮想ポートです。物理MIDIデバイスのみを使用する場合は、作成する必要はありません。</p>
      <div class="pair-diagram" role="img" aria-label="ChainHub側のChainHubInternalと外部アプリ側のChainHubExternalを双方向に接続">
        <div><img src="/about.png" alt="" width="22" height="22"><strong>ChainHub</strong>ChainHubInternal</div>
        ${icon("loopback")}
        <div>${icon("midi")}<strong>外部アプリ</strong>ChainHubExternal</div>
      </div>
      <div id="pair-controls" aria-live="polite"></div>
      <p class="hint">ポートの作成・削除や管理の解除はすぐに反映されます。出力の登録と既定出力の変更は「保存・適用」で確定します。</p>
      <p class="hint">作成後は通常起動時に条件を満たせば再作成します。外部ツールとの同時操作はできません。</p>
    </div></div>`;
}

function connectionView(key,i,d,p,savedDevice,unsaved) {
  const m = draft.settings.midi, manual = d.binding.kind==="manual";
  const changed = JSON.stringify(savedDevice)!==JSON.stringify(d);
  const next = selections.get(d.id);
  const state = p?.state ?? "";
  const isolated = state.startsWith("隔離");
  const waiting = ["接続準備中","確認中","接続中","停止中"].includes(state);
  const active = state==="接続済み";
  const occupied = state.startsWith("占有");
  const failed = occupied || state.startsWith("接続失敗");
  const ambiguous = state.includes("複数");
  const label = isolated ? "隔離中" : !savedDevice ? "追加予定" : !p ? (pending ? "未適用" : "状態未取得") :
    occupied ? "占有中" : failed ? "接続失敗" : ambiguous ? "候補が複数" : state.includes("識別情報なし") ? "未接続" : state;
  const tone = isolated || failed ? "error" : active ? "ok" : waiting ? "wait" : "off";
  const el = $(`#midi-${d.id}`);
  el.querySelector("strong").textContent = display(d);
  const badge = el.querySelector(".midi-state");
  badge.className = `midi-state ${tone}`;
  badge.innerHTML = icon(isolated||failed?"error":active?"success":waiting?"waiting":!p?"unknown":state==="無効"?"disabled":"warning")+" "+esc(label);
  const bindingChanged = !savedDevice || JSON.stringify(savedDevice.binding)!==JSON.stringify(d.binding);
  const instant = manual && !unsaved && !pending && !bindingChanged && (OBS.secret.action==="keep");
  const paused = d.binding.kind==="reselect";
  el.querySelector(".midi-head small").textContent = (bindingChanged ? "適用後：" : "") + (paused ? "休止中" : manual ? "手動接続" : "自動接続");
  const matches = manual ? [] : ports?.filter(x=>x.input===(key==="inputs") &&
    x.registered===d.id) ?? [];
  const current = !bindingChanged && !pending ? p?.port : null;
  const name = paused ? "未選択" : manual ? next?.name ?? current ?? "接続時に選択" :
    (matches.length===1 ? matches[0].name : current ?? portNames.get(d.id) ?? "自動接続（ポート名未取得）");
  const edit = el.querySelector(".midi-binding");
  edit.innerHTML = `<div>使用するMIDIポート：${esc(name)}</div>`;
  if (!isolated) {
    edit.innerHTML += `<div class="midi-line">${portPicker(key,d.id,"別のポートを選択")}
      ${button(`choose:${key}:${i}`,"このポートを指定",null,"mini",true)}</div>
      <small></small>`;
    const select = edit.querySelector("select");
    select.dataset.instant = instant && (!m.enabled || waiting || !p) ? "blocked" : String(instant);
    pickerAction(select);
  }
  let help = "", actions = "";
  if (isolated) help = `${state}。安全に解放されるまで再接続できません。しばらく待って接続状態を更新してください。`;
  else if (pending && !unsaved) help = "保存済みの設定が未適用です。原因を解消して「保存済み設定を再適用」を押してください。";
  else if (!m.enabled) help = "接続するにはMIDIを有効にして「保存・適用」を押してください。";
  else if (bindingChanged || (next && !instant)) {
    help = next?.stale ? "前の選択は失効しました。「登録内容を編集」でポートを選び直してください。" :
      "「保存・適用」すると接続を開始します。";
  } else if (paused) help = "ポートを検索し、「登録内容を編集」で再選択してください。登録名と参照は維持されます。";
  else if (state==="Windows の接続復帰待ち") help = "Windows のBluetoothと接続状態を確認してください。";
  else if (state==="識別情報不足") help = "機器を識別できません。ポートを再検索してください。";
  else if (!p) help = "接続状態を更新してください。";
  else if (waiting) help = "処理中です。少し待ってから接続状態を更新してください。";
  else if (state==="無効") help = "「保存・適用」でMIDIを有効にしてください。";
  else if (state.includes("待ち") && !failed) help = "別の接続の終了を待っています。しばらくしてから接続状態を更新してください。";
  else if (ambiguous) {
    help = "候補が複数あります。重複を解消して再検索するか、「登録内容を編集」で別のポートを指定してください。";
  } else if (manual && !active) {
    help = (occupied ? "他のアプリで使用中です。使用を終了してください。" : failed ? "接続できませんでした。" : "") +
      (ports ? "再登録は不要です。このデバイスで使うポートを選んでください。" : "手動接続が必要です。上の「利用可能なポートを検索」を押してください。");
    actions = `<div class="midi-line">${portPicker(key,`live-${d.id}`,"今回接続するポート",true)}
      ${button(`manualPort:${key}:${i}`,instant ? "接続" : "適用後に使う","connect","mini primary",true)}</div>
      <small>${instant ? "今回だけ接続します。保存は不要です。" : "未保存の変更があるため、指定後に「保存・適用」を押してください。"}</small>`;
  } else if (!active) {
    help = occupied ? "他のアプリで使用中です。使用を終了してから再接続してください。" :
      failed ? "接続に失敗しました。機器の電源と接続を確認してください。" : "機器が見つかりません。電源と接続を確認してください。";
    if (state==="接続失敗（監視）") help = p.bluetooth ?
      "WindowsのBluetoothと接続状態を確認してください。" :
      `この${key==="inputs" ? "入力" : "出力"}ではMIDIを利用できません。再試行してください。`;
    if (state.includes("再試行待ち")) help += " 自動で再試行します。";
    if (state.includes("アクセス権")) help = "Windows のアクセス権を確認して再接続してください。";
    if (p.retry && !unsaved && !pending && OBS.secret.action==="keep")
      actions = `<div class="midi-line">${button(`retryPort:${key}:${i}`,"再接続を試す","reconnect","mini")}<small>すぐに実行・保存不要</small></div>`;
  }
  const body = el.querySelector(".midi-live");
  body.innerHTML = `${active ? `<div class="midi-port">接続中のポート：${esc(p.port ?? "名称未取得")}</div>` : ""}
    ${bindingChanged || next ? `<div class="midi-port">${next?.stale ? "前の選択" : active ? "適用後のポート" : "使用するポート"}：${esc(name)}</div>` : ""}
    ${changed ? `<small class="midi-pending">登録内容に未保存の変更があります</small>` : ""}
    ${help ? `<p>${esc(help)}</p>` : ""}${actions}`;
  const select = body.querySelector("select");
  if (select) pickerAction(select);
}
function pickerAction(select) {
  const row = select.parentElement;
  const btn = row.querySelector("button");
  const port = ports?.find(p=>p.token===select.value);
  btn.disabled = !port || !!port.usedBy || select.selectedOptions[0]?.disabled;
  if (!select.dataset.instant) return;
  if (select.dataset.instant==="blocked" && port?.binding.kind==="manual") {
    btn.disabled = true;
    btn.textContent = "接続不可";
    row.nextElementSibling.textContent = "MIDIが有効で、接続処理中でないときに手動で接続できます。";
    return;
  }
  const immediate = select.dataset.instant==="true" && port?.binding.kind==="manual";
  btn.innerHTML = immediate ? icon("connect")+"今回だけ接続" : icon("select-device")+"このポートを指定";
  row.nextElementSibling.textContent = !ports ? "変更するには上の「利用可能なポートを検索」を押してください。" :
    immediate ? "手動ポートの切り替えはすぐに実行します。保存は不要です。" :
    "ポートを変更しても、この登録を使う設定は維持されます。";
}

let appliedTriggers=[];
function midiStatus() {
  if (!$("#midi-panel")) return;
  const m = draft.settings.midi;
  const snapshot = runtime?.generation === base?.generation ? runtime?.midi : null;
  const live = snapshot?.busy ? null : snapshot;
  const unsaved = JSON.stringify(saved)!==JSON.stringify(draft);
  $("#midi-note").textContent = midiNote;
  const info = [];
  if (snapshot?.busy) info.push("設定処理中のため接続状態は未取得です。処理後に接続状態を更新してください。");
  else if (!live) info.push(runtime ? "適用中の設定が変わりました。"+refreshHint : "接続状態を取得できません。もう一度更新してください。");
  if (pending) info.push("保存済み・未適用。接続状態は現在の動作を示します。");
  if (unsaved) info.push("未保存の変更があります。追加・編集・削除・既定出力の変更は「保存・適用」で反映します。");
  if (live?.isolated) info.push("隔離中の機器があります。解放を待って接続状態を更新してください。");
  if (live && (live.trigger_lost || live.action_rejected || live.forward || live.unknown ||
      live.devices.some(p=>p.lost || p.failed || p.driver_errors)))
    info.push("MIDI の欠落または送受信エラーの記録があります。接続先と詳細診断情報を確認してください。");
  $("#midi-changes").textContent = info.join("\n");
  for (const key of ["inputs","outputs"]) m[key].forEach((d,i)=>{
    const p = live?.devices.find(x=>x.id===d.id);
    const old = saved.settings.midi[key].find(x=>x.id===d.id);
    connectionView(key,i,d,p,old,unsaved);
    if(key==="inputs") {
      const el=$(`#midi-${d.id} .route-info`);
      const html=routeInfo(d,m.outputs,draft.triggers,appliedSettings?.midi,live,esc,appliedTriggers);
      if(el.dataset.view!==html) {
        el.innerHTML=html;
        el.dataset.view=html;
      }
    }
  });
  $("#midi-diagnostics div").innerHTML = live ? `設定世代 ${live.generation} · 所有枠 ${live.owners} · 隔離数 ${live.isolated}<br>起動候補の最大待機 ${live.trigger_peak} · 欠落 ${live.trigger_lost} イベント / ${live.roots_lost} 起点`+
    ` · MIDI Action 受付失敗 ${live.action_rejected} · 転送欠落 ${live.forward} · 結果不明 ${live.unknown}`+live.devices.map(p=>{
      const d = appliedSettings && [...appliedSettings.midi.inputs,...appliedSettings.midi.outputs].find(x=>x.id===p.id);
      return `<p>${esc(d?.name ?? p.id)}（${esc(d?.binding.kind ?? "不明")}） · ${esc(p.state)}${p.error ? ` · WinRT ${esc(p.error)}` : ""}
        ${p.connection ? `<br>接続世代 ${p.connection} · ${p.thru?"受信":"送信API成功"} ${p.ok} · 失敗 ${p.failed} · 欠落 ${p.lost} · 対象外 ${p.unsupported}` : ""}
        ${p.thru ? `<br>受信予約 ${p.input_used==null?"未取得":`${p.input_used} / ${p.input_limit}`} · 最大使用数 ${p.connection?p.peak:"未取得"}` : ` · FIFO 最大 ${p.peak}`}
        ${p.stale_input!=null?`<br>SysEx・EOX ${p.sysex} · 未定義 ${p.undefined} · 不正 ${p.invalid} · 通知エラー ${p.driver_errors} · 旧入力失効 ${p.stale_input}`:""}
        ${p.thru?`<br>入力ID累計：一致 ${p.thru.matched} · 転送成功 ${p.thru.sent} · 意図的抑止 ${p.thru.suppressed}
        <br>転送欠落：出力利用不可 ${p.thru.offline} · 満杯 ${p.thru.full} · 送信失敗 ${p.thru.failed} · 失効 ${p.thru.stale} · 循環 ${p.thru.cycle} · 結果不明 ${p.thru.unknown}`:""}</p>`;
    }).join("") : snapshot?.busy ? "設定処理中のため診断情報は未取得です。" : "状態未取得";
}
async function connectPort(id,token) {
  await api("midi/connect",JSON.stringify({format,...base,id,token}));
}
async function editMidi(action,key,index) {
  if (action==="addPort" && ports) return addPort(key);
  if (action==="ports" && (selections.size || picked.size) &&
      !confirm("再検索すると選択中のポートが失効し、未保存の登録は再指定が必要になります。続けますか？")) return;
  const adding=action==="addPort";
  if (adding) action="ports";
  const m = draft.settings.midi;
  const d = m[key]?.[index];
  busy = true;
  updateBar();
  midiNote = "";
  try {
    if (action==="ports") {
      $("#midi-note").textContent = "利用可能なポートを検索中…";
      const number = ++searchNumber;
      const ids = list=>list.map(d=>d.id);
      {
        ports=null;
        picked.clear();
        for (const p of selections.values()) p.stale=true;
      }
      const found = await api("midi/devices",JSON.stringify({format,base,inputs:ids(m.inputs),outputs:ids(m.outputs)}));
      if (number!==searchNumber || m!==draft.settings.midi) return;
      ports=found;
      picked.clear();
      for (const p of selections.values()) p.stale = true;
      midiNote = `検索結果：入力 ${ports.filter(p=>p.input).length} 件 · 出力 ${ports.filter(p=>!p.input).length} 件`;
      if (ports[0]?.warning) midiNote += `（一部のみ）${ports[0].warning}`;
    } else if (action==="retryPort") {
      await connectPort(d.id);
      midiNote = "再接続を要求しました。接続状態を更新して確認してください。";
    } else if (action==="removePort") {
      if (m.default_output_id===d.id) m.default_output_id="";
      picked.delete(d.id);
      picked.delete(`live-${d.id}`);
      portNames.delete(d.id);
      selections.delete(d.id);
      m[key].splice(index,1);
      midiNote = `「${display(d)}」は保存・適用すると削除されます。`;
    } else if (action!=="connections") {
      const pickerId = action==="manualPort" ? `live-${d.id}` : d?.id ?? key;
      const p = ports?.find(p=>p.token===picked.get(pickerId));
      if (!p || p.stale || p.usedBy || p.input!==(key==="inputs") || portConflict(key,p,d?.id) || (!d && m[key].length>=16)) return;
      picked.delete(pickerId);
      if (d) {
        picked.delete(d.id);
        picked.delete(`live-${d.id}`);
      }
      const instant = d?.binding.kind==="manual" && m.enabled && !pending && JSON.stringify(saved)===JSON.stringify(draft) && (OBS.secret.action==="keep");
      const device = d ?? {id:p.newId ?? crypto.randomUUID(),name:p.name};
      if(!d && p.input) device.route={mode:"off"};
      if (instant && p.binding.kind==="manual") {
        await connectPort(device.id,p.tokens[device.id]);
        p.usedBy=device.id;
        midiNote="接続を要求しました。接続状態を更新して確認してください。";
        await status();
        return;
      }
      device.binding = {kind:p.binding.kind,token:p.tokens[device.id]};
      if (p.binding.kind==="manual") portNames.delete(device.id);
      else portNames.set(device.id,p.name);
      if (!d) m[key].push(device);
      selections.delete(device.id);
      selections.set(device.id,p);
      if (!midiNote) midiNote = JSON.stringify(saved)===JSON.stringify(draft) ? "登録内容に変更はありません。" :
        `「${p.name}」を指定しました。画面下の「保存・適用」で反映します。`;
    }
    if (["register","removePort","choose","manualPort","ports"].includes(action)) {
      const opened = [...main.querySelectorAll(".midi-edit[open]")].map(x=>x.closest("article").id);
      render();
      for (const id of opened) {
        const edit = $(`#${id} .midi-edit`);
        if (edit) edit.open = true;
      }
    }
    await status();
    if (adding && m===draft.settings.midi) addPort(key);
  } catch(e) {
    midiNote = e.message.includes("列挙中") ? "ポートの自動検索中です。少し待ってからもう一度「利用可能なポートを検索」を押してください。" : `MIDI：${e.message}`;
    midiStatus();
  } finally {
    busy = false;
    updateBar();
  }
}
let pairView, pairTask = "", pairSerial = 0, pairNote = "";
function showPair() {
  const panel = $("#pair-controls");
  if (!panel) return;
  const v = pairView;
  const current = v && v.generation === base.generation && v.revision === base.revision;
  const action = current && !pairTask ? v.nextAction : "";
  const label = pairTask || (v?.tools==="missing" ? "Tools 未導入" : v?.tools==="unavailable" ? "Tools 利用不能" : v?.message ? "管理処理保留" : v && !current ? "設定変更あり・再確認してください" :
    ({available:"作成済み・利用可能（終了後も維持）",external:"外部管理（利用のみ）",absent:"未作成",held:"管理処理保留"})[v?.availability] || "未確認");
  const offer = v?.registration;
  const m = draft.settings.midi;
  const supplement = current && !pairTask && offer && (offer.existing ? !m.default_output_id :
    !m.outputs.some(d=>d.id===offer.newId || selections.get(d.id)?.standard));
  const badge=$("#pair-state");
  badge.textContent=label;
  badge.className=pairTask ? "wait" : v?.message || (v && !current) || v?.availability==="held" ||
    ["missing","unavailable"].includes(v?.tools) ? "warning" : v?.availability==="available" ? "ok" : "";
  panel.innerHTML = `<div class="midi-head">
    ${action==="create" ? button("pair:create","仮想ポートを作成","plus") : ""}
    ${supplement ? button("pair:register","Internal 出力を補完","plus","mini") : ""}
    ${action==="remove" ? button("pair:remove","仮想ポートを削除…","trash","mini danger") : ""}
    ${action==="releaseAbsent" ? button("pair:releaseAbsent","管理のみ解除…","unmanage","mini") : ""}
    ${v && v.tools!=="ready" ? `<a href="https://github.com/microsoft/MIDI/releases" rel="noopener noreferrer" target="_blank">${icon("external-link")} Windows MIDI Services 公式配布先</a>` : ""}
    ${button("pair:refresh","再確認","refresh","mini push",!!pairTask)}</div>
    ${pairNote ? `<p>${esc(pairNote)}</p>` : ""}
    ${v?.reason ? `<p>${esc(v.reason)}</p>` : ""}
    ${v?.tools==="missing"?"<p>仮想ポートの管理にはWindows MIDI Services Toolsが必要です。通常のMIDI機器は追加できます。</p>":""}`;
  $("#pair-detail").textContent=`管理状態：${v?.availability??"未取得"} · Tools：${v?.tools??"未取得"} ${v?.reason || ""}`;
}
function supplementPair(m,offer) {
  if (!offer) return "出力を補完できません。登録上限と接続を確認し、再確認してください。";
  let d = m.outputs.find(x=>x.id===offer.existing || x.id===offer.newId || selections.get(x.id)?.standard);
  if (!d) {
    if (offer.existing || m.outputs.length>=16 || m.outputs.some(x=>x.binding.token))
      return "出力の編集内容を確認し、保存・適用後に再確認してください。";
    d={id:offer.newId,name:offer.name,binding:{kind:"auto",token:offer.token}};
    m.outputs.push(d);
    selections.set(d.id,{standard:true,name:offer.name,newId:d.id,tokens:{[d.id]:offer.token}});
    portNames.set(d.id,d.name);
  }
  if (!m.default_output_id) m.default_output_id=d.id;
  return "Internal 出力を補完しました。未保存の変更は「保存・適用」で確定します。";
}
async function managePair(action) {
  if (pairTask || busy || !draft) return;
  const original=draft, start=JSON.stringify(draft), version=++pairSerial, anchor=base;
  const unchanged=()=>!busy && !unresolved && tab==="settings" && category==="MIDI" && original===draft && anchor===base && start===JSON.stringify(draft) && version===pairSerial;
  const edited=()=>pending || JSON.stringify(saved)!==JSON.stringify(draft) || OBS.secret.action!=="keep";
  const run=async (path,body)=>{
    let result=await api("loopback"+path,body && JSON.stringify(body));
    if (result.stage==="startup") {pairTask="起動時の照合・再作成中…";showPair();}
    const end=performance.now()+45000;
    while (result.result==="running" && performance.now()<end) {
      await new Promise(resolve=>setTimeout(resolve,300));
      result=await api("loopback?operationId="+result.operationId);
    }
    if (result.result==="running") throw new Error("管理処理の完了を再確認してください。");
    return result;
  };
  const req=v=>({...anchor,managementGeneration:v.managementGeneration,requestId:v.requestId});
  pairNote="";
  pairTask=action==="create"?"作成中…":action==="refresh"?"確認中…":"削除・管理解除の確認中…";
  showPair();
  try {
    if (action==="refresh") pairView=await run("?refresh=1");
    else if (action==="create" || action==="register") {
      if (action==="create") pairView=await run("/create",{...req(pairView),editVersion:version});
      if (unchanged() && pairView.owned && pairView.revision===anchor.revision && pairView.generation===anchor.generation) {
        pairNote=supplementPair(draft.settings.midi,pairView.registration);
        render();
      } else pairNote="画面または設定が変更されました。再確認してください。";
    } else {
      if (edited()) {pairNote="変更を保存・適用または破棄してください。";return;}
      const body={mode:action,dirty:false};
      const ticket=await run("/remove",{...req(pairView),...body,step:"prepare"});
      if (unchanged() && !edited() && ticket.confirmationToken &&
          confirm(`${ticket.endpoints.join(" / ")}\n${ticket.association || "管理記録のみ"}\n${ticket.impact}\n別画面の編集・他アプリでの使用を終了しましたか？`)) {
        pairTask="削除・管理解除中…";showPair();
        await run("/remove",{...req(ticket),...body,step:"confirm",confirmationToken:ticket.confirmationToken});
      }
      pairView=await run("?refresh=1");
    }
  } catch(e) {
    pairView={message:e.message,reason:e.message,tools:e.tools};
  } finally {
    pairTask="";
    showPair();
  }
}
let signInView, signInBusy=false, signInError="";
const signInActions = {
  off:["未登録","register","この exe を登録"],
  registered:["この exe を登録済み","remove","登録を解除"],
  moved:["別の場所または Edition を登録済み","replace","この exe に変更…"]
};
function showSignIn() {
  const panel=$("#sign-in");
  if (!panel) return;
  const view=signInView, choice=signInActions[view?.state];
  const text=signInBusy?"確認中…":signInError || choice?.[0] ||
    (view ? "所有を確認できない登録があります。変更せず、Windows の登録を確認してください。" : "状態未取得");
  panel.innerHTML=`<strong>サインイン時に起動</strong><span>${esc(text)}</span>
    ${choice&&!signInBusy?button("signIn:"+choice[1],choice[2],null,"mini"):""}
    ${button("signIn:refresh","再確認","refresh","mini",signInBusy)}
    ${view?.state==="moved"?`<small>現在の登録：${esc(view.previous.join(" · "))}</small>`:""}`;
}
async function signIn(action) {
  if (signInBusy) return;
  const view=signInView;
  if (action!=="refresh" && signInActions[view?.state]?.[1]!==action) return;
  if (action==="replace" && !confirm(`Windows の自動起動を変更しますか？\n現在：${view.previous.join(" · ")}\n変更後：${view.current.join(" · ")}`)) return;
  signInBusy=true;
  signInView=null;
  signInError="";
  showSignIn();
  try {
    signInView=await api("sign-in",action==="refresh"?undefined:JSON.stringify({action,token:view.token}));
  } catch(e) {
    signInError=e.error==="busy"?"処理中のため未取得です。再確認してください。":
      e.error?e.message:"登録状態を確認できません。再確認してください。";
  } finally {
    signInBusy=false;
    showSignIn();
  }
}
const categories = {General:"settings",OSC:"osc",OBS:"obs",MIDI:"midi",Diagnostics:"diagnostics"};
let category = "General";
const folds = new Map();
function selectCategory(name) {
  category = name;
  for (const panel of main.querySelectorAll("[data-panel]")) panel.hidden = panel.dataset.panel !== name;
  for (const btn of main.querySelectorAll("[data-category]")) {
    if (btn.dataset.category === name) btn.setAttribute("aria-current","page");
    else btn.removeAttribute("aria-current");
  }
}
function settingsEditor(s) {
  const heading = name => `<section class="settings" data-panel="${name}"><h2>${icon(categories[name])}${name}</h2>`;
  return `<aside class="categories"><h2>Settings</h2>${Object.entries(categories).map(([name,id])=>
    `<button class="list-item" data-category="${name}" data-action="category:${name}">${icon(id)}<b>${name}</b></button>`).join("")}</aside>
    ${heading("General")}
    <h3 class="rule">自動起動</h3>
    <div id="sign-in" class="midi-line" role="status"></div>
    <p class="hint">このユーザーの Windows にすぐに反映します。「保存・適用」は不要です。Windows の設定によっては起動が遅れるか、無効になることがあります。</p>
    </section>${heading("OSC")}<h3 class="rule">OSC Receive</h3>
    <div class="fields">${field(s,"receive","受信インターフェース",["Local Only","All Interfaces"])}${field(s,"port","受信ポート")}</div>
    <p class="hint">${s.receive === "Local Only" ? "このPCからのOSCのみ受信します。" : "LANを含む全IPv4インターフェースからOSCを受信します。WebUIはこのPC限定です。"}</p>
    <h3 class="rule">OSC Destination</h3>
    <div class="fields">${field(s,"ip","既定の送信先 IPv4")}${field(s,"destination","送信ポート")}</div>
    <p class="hint">Destination Overrideを使用していないすべてのOSC Actionに反映されます。</p>
    </section>${heading("OBS")}
    ${!s.obs.enabled?`<p class="hint">${icon("info")} OBS StudioでWebSocketを有効にし、接続先を入力してテストできます。</p>`:""}
    ${OBS.settings(s.obs,field,icon)}
    </section>${heading("MIDI")}${midiEditor(s.midi)}
    </section>${heading("Diagnostics")}
    <div class="row rule">${button("connections","状態を更新","refresh","mini")}${button("category:MIDI","MIDIに戻る","choose","mini")}</div>
    <p class="diagnostics" id="runtime-detail"></p>
    <details id="midi-diagnostics"><summary>MIDI 詳細診断</summary><div></div></details>
    <details id="pair-diagnostics"><summary>Loopback 管理の詳細</summary><p id="pair-detail"></p></details>
    <h3 class="rule">${icon("keyboard")} Keyboard</h3>
    <p class="hint">有効な登録がある場合だけ、他アプリの操作中も押下を判定します。通常入力やショートカットは止まりません。単独キーは文字入力中にも反応するため注意してください。</p>
    <p class="osc-hint" id="keyboard-state"></p>
    <details class="diagnostics" id="keyboard-diagnostics"><summary>Keyboard の詳細診断</summary><div id="keyboard-detail"></div></details>
    <p class="hint">登録済みは最後の確認結果です。Windows による監視の解除は検出できない場合があります。反応しない場合は設定を再適用してください。</p>
    <p class="hint">Keyboard非対応版に戻す前に設定を退避し、Keyboard Trigger をすべて削除して保存してください。</p>
    <h3 class="rule">Logging</h3><p class="hint">ログはトレイの「Open Log Folder」から確認できます。</p>${field(s,"log","ログレベル",["Normal","Debug"])}</section>`;
}
function obsStatus() {
  const keyboard=$("#keyboard-state");
  if(keyboard) {
    $("#runtime-detail").textContent=runtime ? `OSC受信：${runtime.received}（不正：${runtime.invalid}）\n${OBS.diagnostic(runtime)}\nログ：${runtime.log_error || "正常"}・欠落 ${runtime.log_drops} 件\n設定世代：${runtime.generation ?? "未適用"}` : "状態未取得";
    keyboard.textContent=Keyboard.diagnostic(runtime?.keyboard);
    $("#keyboard-detail").textContent=Keyboard.diagnostic(runtime?.keyboard,true);
  }
  midiStatus();
  if (tab === "settings" && draft) OBS.refresh(draft.settings.obs,saved.settings.obs,appliedSettings?.obs,credential,activeCredential,runtime,base);
}
function render(note) {
  endDrag();
  for (const el of main.querySelectorAll(".settings details")) {
    const id = el.id || (el.matches(".midi-edit") && el.closest(".midi-device").id);
    if (id) folds.set(id,el.open);
  }
  bindings = [];
  $("nav").innerHTML = Object.entries(tabs).map(([id,name]) =>
    `<button data-tab="${id}" ${tab === id ? "aria-current=page" : ""}>${icon(id)}${name}</button>`).join("");
  if (tab === "settings") {
    main.innerHTML = settingsEditor(draft.settings);
    selectCategory(category);
    if (settingsError) {
      const {obj,field,error}=settingsError;
      const index=bindings.findIndex(b=>b.obj===obj && b.key===field);
      const input=$(`[data-field="${index}"]`);
      if (input) markError(input,error);
    }
  }
  else {
    const item = current();
    const editor = !item ? `<h2>${icon(tab)}${tab==="chains"?"Action Chain":"Trigger"}がありません</h2><p>${
      tab==="chains" ? "実行したいActionを順番に登録します。" :
      draft.chains.length ? "起動のきっかけと実行するAction Chainを選びます。" :
      "先に実行先のAction Chainを作成してください。"}</p>${
      tab==="triggers" && !draft.chains.length ? button("chains","Action Chainsへ","chain","primary") :
      button("new",tab==="chains"?"Action Chainを追加":"Triggerを追加","plus","primary")}` :
      tab === "chains" ? chainEditor(item) : triggerEditor(item);
    main.innerHTML = `${sidebar()}<section>${editor}</section>`;
  }
  obsStatus();
  showPair();
  showSignIn();
  for (const el of main.querySelectorAll(".settings details")) {
    const id = el.id || (el.matches(".midi-edit") && el.closest(".midi-device").id);
    if (folds.has(id)) el.open=folds.get(id);
  }
  updateBar(note);
}
function navigate(page,id,path = "") {
  if (page==="settings" && id) category=id;
  tab = page;
  if (id && page!=="settings") selected[tab] = id;
  expanded = path;
  render();
  if (page==="settings" && !pairView && !busy) managePair("refresh");
  if (page==="settings") signIn("refresh");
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
  const usesIndex = parameters(action).some(s=>s.v.source==="Loop Index");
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
  for (const action of [osc("/",fixed()),obs(),midiAction(),wait("500"),stop(),callChain(),loop()]) {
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
    if (tab === "settings" || tab==="triggers") status();
  }
};
main.oninput = e => {
  outcome="";
  if(e.target.dataset.modifier){
    current().modifiers=Keyboard.modifiers.filter(m=>main.querySelector(`[data-modifier="${m}"]`).checked);
    render();
    return;
  }
  if (e.target.dataset.port) {
    picked.set(e.target.dataset.port,e.target.value);
    pickerAction(e.target);
    return;
  }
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
  if(key==="mode" && e.target.closest(".route")) {
    if(obj.mode==="off") delete obj.output_id;
    else obj.output_id??="";
  }
  if(tab==="triggers") {
    const t=current();
    if(obj===t && key==="kind"){
      const {id,name,target,enabled}=t;
      draft.triggers[draft.triggers.indexOf(t)]=t.kind==="Keyboard" ?
        {id,name,target,enabled:false,kind:"Keyboard",key:"K",modifiers:["ctrl"]} : t.kind==="MIDI" ?
        {id,name,target,enabled,kind:"MIDI",input:draft.settings.midi.inputs[0]?.id??"",message:"note_on",conditions:midiMatch("note_on")} :
        trigger(id,name,"/",target,enabled);
    } else if(obj===t && key==="message") {
      t.conditions=midiMatch(t.message,{channel:t.conditions.channel});
    } else if(key==="op"){
      const k=Object.keys(t.conditions).find(k=>t.conditions[k]===obj);
      const [min,max]=limits(k).map(String);
      t.conditions[k]=obj.op==="any" ? {op:"any"} : obj.op==="exact" ? {op:"exact",value:min} : {op:"range",min,max};
    }
  }
  if (e.target.closest(".midi-edit")) {
    const i = draft.settings.midi.outputs.indexOf(obj);
    if (i>=0) $('#midi-panel [aria-label="MIDI 既定出力"]').options[i+1].text = `${i+1}. ${display(obj)}`;
    if (i>=0) document.querySelectorAll('.route [aria-label="転送先"]').forEach(s=>s.options[i+1].text=`${i+1}. ${display(obj)}`);
  }
  if (obj === draft.settings.obs || obj === OBS.secret) {
    OBS.invalidate();
    obsStatus();
  }
  const card = e.target.closest(".card");
  if(card && obj.kind==="MIDI" && key==="message") obj.values=midiAction(obj.message,obj.output,obj.values.channel).values;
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
    if (path) {
      const action=at(path);
      card.querySelector(".detail").textContent=summary(action);
      if (action.kind==="Wait") card.querySelector(".wait-time").textContent=waitTime(action.duration);
    }
    if (path && key === "address") cardAt(path).querySelector(".osc-hint").textContent = addressHint(obj);
    updateBar();
    midiStatus();
  }
};
main.onclick = e => {
  const target = e.target.closest("[data-action]");
  if (!target) return;
  const [action,id,position] = target.dataset.action.split(":");
  if (action==="category") {
    selectCategory(id);
    if (!target.dataset.category) $(`[data-category="${id}"]`).focus();
    return;
  }
  if (unresolved && (action==="pair" && id!=="refresh" || ["manualPort","choose","retryPort"].includes(action))) {
    return notice("現在の状態を確認し、設定を再取得してから操作してください。");
  }
  if (action==="pair") return managePair(id);
  if (action==="signIn") return signIn(id);
  const i = Number(id), item = tab === "settings" ? null : current();
  if (["addPort","ports","connections","register","choose","manualPort","removePort","retryPort"].includes(action)) return editMidi(action,id,position);
  switch (action) {
    case "chains": return navigate("chains");
    case "capture": {
      const before=base;
      return Keyboard.capture(base.generation,choice=>{
        if(before!==base||tab!=="triggers"||current()!==item||item.kind!=="Keyboard"||busy)return;
        Object.assign(item,choice);
        render();
      },notice);
    }
    case "value": {
      const path=target.closest(".card").dataset.index,a=at(path),s=parameters(a)[i];
      return editValue(s,a.kind,indexScope(a,parentPath(path)),esc,()=>{
        if (a.kind==="OBS" && s.v.source==="Fixed Value") OBS.changed(a,s.v,"value");
        render();
        cardAt(path).querySelector(`[data-action="value:${i}"]`)?.focus({preventScroll:true});
      });
    }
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
    case "copyTrigger": {
      const copy={...structuredClone(item),id:crypto.randomUUID(),name:item.name+" のコピー",enabled:false};
      draft.triggers.push(copy);
      return navigate("triggers",copy.id);
    }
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
  clearInputError();
  outcome="";
  portNames.clear();
  selections.clear();
  picked.clear();
  midiNote = "";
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
let statusNumber = 0, editionRequest = 0, editionTimer, lastEdition = "", productInfo;
$("#about").onclick=()=>{
  showDialog("ChainHub", "");
  $("#description").innerHTML=`<div class="product"><img src="/about.png" width="80" height="80" alt="">
    <div>${productInfo ? `<strong>${esc(productInfo.edition)}</strong>
    <div>Version ${esc(productInfo.version)}</div><small>Commit ${esc(productInfo.revision)}</small>` : "版情報未取得"}
    <a href="https://github.com/shimez/ChainHub" target="_blank" rel="noopener noreferrer">プロジェクトページを開く ${icon("external-link")}</a></div></div>`;
};
function midiSummary(m,settings) {
  if (m?.busy) return "MIDI：設定処理中のため状態未取得。完了後に更新してください。";
  if (!m) return "MIDI：状態未取得";
  if (m.isolated) return "MIDI：隔離中の機器があります。Settings で接続状態を確認してください。";
  if (!settings) return "MIDI：適用中の設定を再取得してください。";
  if (!settings.midi.enabled) return "MIDI：無効";
  if (!m.devices.length) return "MIDI：有効・機器未登録";
  return m.devices.every(p=>p.state==="接続済み") ? "MIDI：接続済み" :
    "MIDI：未接続または処理中の機器があります。Settings で確認してください。";
}
function showEdition(s, rechecked = false) {
  clearTimeout(editionTimer);
  const label = $("#edition"), note = $("#trial-note");
  note.hidden = true;
  if (!s || !["Trial Edition","Full Edition"].includes(s.edition)) {
    label.textContent = lastEdition ? `状態取得失敗（前回：${lastEdition}）` : "Edition 未取得";
    return;
  }
  lastEdition = `${s.version} · ${s.edition} · ${s.revision}`;
  productInfo = {version:s.version,edition:s.edition,revision:s.revision};
  label.textContent = lastEdition;
  if (s.edition === "Full Edition") return;
  if (s.expired === true && s.remaining_ms === 0) {
    label.textContent += " · 残り 00:00";
    note.textContent = (s.clock_fault ? "経過時間の異常を検出しました。" : "体験時間に到達しました。") +
      "新規Chain起動は停止中です。実行中の処理とMIDI転送は継続します。";
    note.hidden = false;
    return;
  }
  if (s.expired !== false || !Number.isSafeInteger(s.remaining_ms) || s.remaining_ms <= 0) {
    label.textContent += " · 残時間未取得";
    return;
  }
  const end = performance.now() + s.remaining_ms;
  function tick() {
    if (document.hidden) return;
    const left = end - performance.now();
    if (left <= 0) {
      if (rechecked) label.textContent = `${lastEdition} · 残時間を再取得してください`;
      else syncEdition(true);
      return;
    }
    const seconds = Math.ceil(left / 1000);
    const pad = n => String(n).padStart(2,"0");
    label.textContent = `${lastEdition} · 残り ${pad(Math.floor(seconds / 60))}:${pad(seconds % 60)}`;
    editionTimer = setTimeout(tick, Math.ceil(left - (seconds - 1) * 1000));
  }
  tick();
}
// Display only. Syncing the clock must not cancel an open status dialog request.
async function syncEdition(rechecked = false) {
  const number = ++editionRequest;
  $("#edition").textContent = "Edition 確認中…";
  $("#trial-note").hidden = true;
  const s = await api("status").catch(() => null);
  if (number === editionRequest) showEdition(s, rechecked);
}
document.addEventListener("visibilitychange", () => {
  clearTimeout(editionTimer);
  if (!document.hidden) syncEdition();
});
async function status(details = false) {
  const number = ++statusNumber;
  const edition = ++editionRequest;
  const button = $("#status");
  try {
    const s = await api("status");
    if (number !== statusNumber) return;
    if (edition === editionRequest) showEdition(s);
    runtime = s;
    const hint=$("#midi-trigger-hint");
    if(hint) hint.textContent=inputHint(current());
    const output=$("#midi-output-hint");
    if(output) output.textContent=outputHint(at(output.closest(".card").dataset.index));
    obsStatus();
    stopped = !s.receiving;
    const settings = s.generation === base?.generation && appliedSettings;
    const address = settings && s.receiving ?
      `${settings.receive === "Local Only" ? "127.0.0.1" : "0.0.0.0"}:${settings.port}` : "";
    button.classList.toggle("fault", !s.receiving || !!s.log_error);
    const reception = s.receiving ? "OSC受信中" : "OSC受信停止";
    button.innerHTML = `${icon("osc")}${reception} <small>${esc(address)}</small>${icon("diagnostics")} 状態の詳細`;
    const phase = s.phase.replace(/^Receiving(?: \| generation \d+)?(?: \| )?/,"");
    if (details) {
      showDialog("動作状態", [
      `${reception} ${address}`, s.busy ? "設定処理中" : "",
      !s.receiving ? "受信ポートを確認し、設定を再適用してください。" : "",
      pending ? "保存済み・未適用。設定を確認して再適用してください。" : "",
      midiSummary(s.midi,settings),
      OBS.diagnostic(s),
      Keyboard.diagnostic(s.keyboard),
      `実行中の起点Chain：${s.active}（内部呼び出しを除く）`,
      s.log_error || s.log_drops ? "ログにエラーまたは欠落があります。詳細を確認してください。" : "",
      s.midi?.action_error ? "MIDI Action にエラーがあります。詳細を確認してください。" : "",
      base && s.generation !== base.generation ? `適用中の設定が変わりました。${refreshHint}` : ""
      ].filter(Boolean).join("\n"));
      const more=document.createElement("details");
      more.className="diagnostics";
      more.innerHTML="<summary>詳細診断情報</summary>";
      more.append([
      phase, Keyboard.diagnostic(s.keyboard,true),
      s.midi?.action_error ? `直近のMIDI Action診断：${s.midi.action_error}` : "",
      `OSC受信：${s.received}（不正：${s.invalid}）`,
      `ログ：${s.log_error || "正常"}・欠落 ${s.log_drops} 件${s.log_dropping ? "（欠落中）" : ""}`,
      `設定ファイル：${diskLabels.get(s.disk_result) || s.disk_result}`,
      s.generation ? `適用中の設定世代：${s.generation}（設定の適用ごとに更新）` : "適用中の設定なし",
      ].filter(Boolean).join("\n"));
      $("#description").append(more);
    }
    return s;
  } catch (e) {
    if (number !== statusNumber) return;
    if (edition === editionRequest) showEdition(null);
    runtime = null;
    obsStatus();
    button.textContent = "状態取得失敗";
    button.classList.add("fault");
    if (details) showDialog("状態取得失敗",e.message);
  }
}

async function load() {
  busy = true;
  outcome="";
  updateBar("設定を取得中…");
  try {
    // Never bind an older draft to a new revision on a partial decode failure.
    unsupported = true;
    const view = await api("config");
    if (!view.config) throw new Error(`${view.disk_error}\nconfig.json を修正して再取得してください。`);
    if (view.format !== format) throw new Error("未対応の設定形式です。");
    const disk = decode(view.config);
    const applied = view.applied && decode(view.applied);
    ++searchNumber;ports=null;migration=view.migration;
    unsupported = false;
    unresolved="";
    saved = disk;
    base = {generation:view.generation, revision:view.revision};
    pairView=null;pairNote="";
    appliedSettings = applied?.settings;
    appliedTriggers = applied?.triggers ?? [];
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

let settingsError;
function clearInputError() {
  settingsError=null;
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
  if(item.kind==="MIDI" && item.values) {
    const [k,part]=key.split(".");
    if(k==="output") return issue("output","Settings で既定出力を設定するか、登録済み出力を選んでください。");
    if(item.values[k]) return issue(part,part==="source" ? "Loop 内で指定してください。" : part==="index" ? "1以上の引数番号を指定してください。" : `${sendLimits(k).join("～")} の整数を指定してください。`,item.values[k]);
  }
  if(item.kind==="MIDI" && key.startsWith("match.")){
    const [,k,part]=key.split(".");
    if(k==="input_id") return issue("input","Settingsで登録したMIDI入力を選択してください。");
    const c=item.conditions[k];
    if(c) return issue(part || (c.op==="range" ? "min" : "value"),`${limits(k).join("～")} の整数を指定してください。範囲は最小値を最大値以下にしてください。`,c);
  }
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
      if(item.kind==="Keyboard")return {
        ...issue("key",names.length ? `有効なホットキーが重複しています。組み合わせを変更するか、一方を無効にしてください。関連Trigger：${names.join("、")}` : message),
        duplicate:names.length>0
      };
      if (message === "duplicate enabled trigger") return {
        ...issue(item.kind==="MIDI" ? "message" : "address",`同じ条件・実行先の有効なTriggerが重複しています。条件や実行先を変更するか、一方を無効にしてください。関連Trigger：${names.join("、")}`),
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
  if (path) {
    const key=match[4].split(".")[0];
    const slot=parameters(item).findIndex((s,i)=>s.v.source!=="Fixed Value" &&
      (item.args ? key===`arguments[${i}]` : (item.values?.[key] || item[key] || (key==="duration_ms" && item.duration))===s.v));
    if (slot>=0) {
      navigate(page,owner.id,path);
      notice(`Action ${position(path)} · ${e.message}`);
      const edit=cardAt(path).querySelector(`[data-action="value:${slot}"]`);
      edit.focus();
      edit.click();
      return;
    }
  }
  const problem = inputIssue(item,match ? match[4] : e.path.slice(4),e.message,names);
  if (!problem) {
    if (!match) navigate("settings",e.path.startsWith("obs.")?"OBS":"OSC");
    return fallback();
  }
  navigate(page,match ? owner.id : e.path.startsWith("obs.") ? "OBS" : "OSC",path);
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
  if (!match) settingsError={...problem,error};
  markError(control,error);
  control.scrollIntoView({block:"center"});
}
function markError(control,error) {
  control.closest(".card,section").classList.add("invalid");
  control.setAttribute("aria-invalid","true");
  control.setAttribute("aria-describedby",error.id);
  (control.closest(".args,.fields,.osc-address") || control.closest("label") || control).after(error);
}

async function submit(retry) {
  if (busy || unresolved || unsupported) return;
  outcome="";
  clearInputError();
  busy = true;
  updateBar(retry ? "適用中" : "検証中");
  let sentPassword = false;
  try {
    let change;
    if (!retry) {
      const warning = OBS.warning(draft.settings.obs,saved.settings.obs,credential);
      if (warning) {
        navigate("settings","OBS");
        notice(warning);
        return;
      }
      change = {format,base,config:encode(draft)};
      await api("config/validate",JSON.stringify({...change,secret:OBS.intent()}));
      updateBar("保存・適用中");
    }
    let result;
    sentPassword = !retry && OBS.secret.action === "replace";
    try {
      result = await (retry ? api("config/reapply",JSON.stringify({format,base})) : OBS.post("config/apply",change,api));
      if (result.saved!==!retry || !Number.isSafeInteger(result.applied_generation)) throw new Error("応答を確認できません。");
    } catch (e) {
      if (!e.error || e.error === "outcome_unknown") {
        unresolved=retry ? "適用結果不明" : "保存・適用結果不明";
        notice(`${unresolved}。自動再送していません。「現在の状態を確認」で照合してください。${refreshHint}`);
        return;
      }
      if (e.error !== "apply") throw e;
      result = e;
    }
    let published;
    try {
      if (result.saved!==!retry || typeof result.revision!=="string" ||
          (result.error==="apply" && result.applied_generation!==null)) throw new Error();
      if (result.saved) published=decode(result.config);
    } catch {
      unresolved=retry ? "適用結果不明" : "保存・適用結果不明";
      notice(`${unresolved}。応答を確認できません。「現在の状態を確認」で照合してください。${refreshHint}`);
      return;
    }
    if (result.saved) {
      {
        draft.settings.midi=published.settings.midi;
        draft.settings.keyboard=published.settings.keyboard;
        ++searchNumber; ports=null; migration=false;
      }
      saved = structuredClone(draft);
      base.revision = result.revision;
      if (OBS.secret.action !== "keep") credential = OBS.secret.action === "replace" ? "set" : "unset";
      OBS.resetSecret();
    }
    pending = result.applied_generation === null;
    pairView=null;pairNote="";
    midiNote = "";
    picked.clear();
    if (pending) {
      outcome=retry ? "適用失敗・未適用" : "保存済み・適用失敗（未適用）";
      selections.clear();
      notice(`${retry ? "再適用できませんでした。" : "保存しましたが、適用できませんでした。"}原因を解消して再適用してください。\n原因：${result.message}`);
    } else {
      base.generation = result.applied_generation;
      appliedSettings = saved.settings;
      appliedTriggers = saved.triggers;
      activeCredential = credential;
      notice();
      selections.clear();
      outcome = retry ? "適用済み" : "保存済み・適用済み";
    }
    render();
  } catch (e) {
    switch (e.error) {
      case "validation":
        if (e.path?.startsWith("midi")) {navigate("settings","MIDI");notice(`${e.path}：${e.message}`);}
        else if (e.path) validationError(e); else notice("入力エラー："+e.message);
        break;
      case "conflict": unresolved="設定の競合";notice(`設定が競合したため、上書きしていません。${refreshHint}`); break;
      case "selection": navigate("settings","MIDI");notice(e.message);break;
      case "busy": notice("別の設定処理が進行中です。完了後に再試行してください。"); break;
      case "save": outcome="保存失敗・適用なし";notice(`保存失敗・適用なし：${e.message}`); break;
      case "read": notice(`再適用の読み込み失敗：${e.message}`); break;
      default: notice(`設定処理に失敗しました。${e.message}`);
    }
  } finally {
    if (sentPassword && OBS.secret.action === "replace") notice(`${$("#notice").textContent}\n送信したパスワードは消去しました。再入力してください。`);
    await status();
    busy = false;
    updateBar();
    main.querySelector("[aria-invalid=true]")?.focus({preventScroll:true});
  }
}

$("#status").onclick = async () => {
  busy = true;
  updateBar();
  await status(true);
  busy = false;
  updateBar();
};
$("#inspect").onclick = async () => {
  busy=true;
  updateBar("現在の状態を確認中");
  try {
    const view=await api("config");
    if (!view.config || view.format!==format || typeof view.pending!=="boolean" ||
        typeof view.revision!=="string" || !Number.isSafeInteger(view.generation)) throw new Error();
    showDialog("現在の状態を確認",[
      `保存内容：${view.revision===base.revision?"編集開始時と同じ":"編集開始時から変更あり"}`,
      `適用世代：${base.generation??"なし"} → ${view.generation??"なし"}`,
      view.pending?"保存済み・未適用":"保存内容と適用内容が一致",
      "直前の要求の成否は確定していません。編集内容は保持しています。",refreshHint
    ].join("\n"));
  } catch {
    showDialog("現在の状態を確認できません","編集内容は保持しています。接続を確認して再度照合してください。");
  } finally { busy=false;updateBar(); }
};
$("#refresh").onclick = () => dirty || unresolved ?
  showDialog("設定を再取得","取得に成功すると全タブの未保存の変更が失われます。","再取得",load) : load();
$("#discard").onclick = () => showDialog("変更を破棄","全タブの変更を破棄し、編集前の状態に戻しますか？","破棄する",() => {
  notice();
  resetDraft();
});
$("#refresh").innerHTML=icon("refresh")+"設定を再取得";
$("#save").innerHTML = icon("save") + "保存・適用";
$("#discard").innerHTML=icon("discard")+"変更を破棄";
$("#retry").innerHTML=icon("reapply")+"保存済み設定を再適用";
$("#inspect").innerHTML=icon("refresh")+"現在の状態を確認";
$("dialog [value=cancel]").innerHTML=icon("close")+"取消";
new ResizeObserver(([entry])=>{
  document.documentElement.style.setProperty("--bar-height",`${entry.target.offsetHeight+16}px`);
}).observe($("footer"));
function applyWarning() {
  const m = appliedSettings?.midi;
  const next=(pending && !dirty ? saved : draft).settings.midi;
  const manual = m?.enabled && ["inputs","outputs"].some(k=>m[k].some(d=>d.binding.kind==="manual" &&
    (!next.enabled || !next[k].some(x=>x.id===d.id && x.binding.kind==="manual"))));
  return "適用すると、実行中のすべてのChainが停止します。" +
    (manual ? "\n無効化・削除・登録変更の対象となる手動接続は解除されます。" : "");
}
$("#save").onclick = () => showDialog("全タブの設定を保存・適用",applyWarning(),"保存・適用",() => submit(false));
$("#retry").onclick = () => showDialog("保存済み設定を再適用",applyWarning(),"再適用",() => submit(true));
window.addEventListener("beforeunload", e => {
  if (dirty || busy) {
    e.preventDefault();
    e.returnValue = true;
  }
});
load();
