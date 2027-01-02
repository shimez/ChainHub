import {tr, plural, htmlText, locale, joinNames} from "./i18n.js";
import {refreshChoices} from "./config.js";
import * as Lists from "./folders.js";
import {mount} from "./language.js";
import {inputTools,newTrigger} from "./inputs.js";
import {knownMidi,midiState,describe,discovery,portLabels} from "./messages.js";
import {layoutApi as api, sendVoices, request, keyAction, decode, encode, fixed, osc, wait, stop, callChain, loop, chain, trigger} from "./config.js";
import * as HTTP from "./http.js";
import * as Keyboard from "./keyboard.js";
import {addressHint, openPicker, confirmStructure} from "./osc-picker.js";
import {obs,obsChoices,voices,midiFields,midiMatch,limits,midiAction,changeMidiMessage} from "./config.js";
import * as OBS from "./obs.js";
import {editValue,reference,variableIcon,waitTime} from "./values.js";
import {routeFields,routeInfo} from "./routes.js";
import {transferV2 as transfer,checkRequest} from "./chain-file.js";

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
let translationRoot;
const $ = selector => (translationRoot??document).querySelector(selector);
const main = $("main");
const folderView=Lists.preferences(api,failed=>{
  const warning=main.querySelector(".folder-warning");
  if(warning)warning.hidden=!failed;
});
const dialog = $("dialog");
const tabs = {chains:"Action Chains",triggers:"Triggers",monitor:"Monitor",settings:"Settings"};
const aliases = Object.freeze({
  "HTTP Request":"connect",
  monitor:"diagnostics",
  chains:"chain", triggers:"trigger", "Call Chain":"chain", "Stop All Chains":"stop",
  plus:"add", trash:"delete", right:"choose", down:"expand", up:"collapse",
  moveUp:"move-up", moveDown:"move-down", grip:"drag", check:"success"
});
function icon(name) {
  if(name==="import"||name==="export"){
    const arrow=name==="import"?"M12 3v12m-5-5 5 5 5-5":"M12 15V3m-5 5 5-5 5 5";
    return `<svg aria-hidden="true" data-icon="${name}" viewBox="0 0 24 24"><path d="M4 15v5h16v-5${arrow}"/></svg>`;
  }
  const id = Object.hasOwn(aliases,name) ? aliases[name] : name.toLowerCase();
  return Object.hasOwn(artwork,id) ? artwork[id] : "";
}
const esc = text => String(text).replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;");
const current = () => draft[tab].find(item => item.id === selected[tab]);
const refs = id => draft.triggers.filter(t => t.target === id);
const display = item => item.name.trim() || tr("chain.unnamed");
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
const cycleSuffix=()=>L(""," ")+tr("chain.cycle");
function chainField(obj,references,id=bindings.push({obj,key:"target"})-1){
  const call=!!references, label=call?tr("chain.called"):"Action Chain";
  const excluded=call?Lists.ancestors(selected.chains,references):new Set();
  const target=draft.chains.find(c=>c.id===obj.target&&(!call||c.id!==selected.chains));
  const name=target?title(target,draft.chains)+(excluded.has(target.id)?cycleSuffix():""):
    tr(obj.target?"chain.invalidTarget":"chain.choose");
  const hint=call?`<p class="hint">${htmlText(draft.chains.some(c=>!excluded.has(c.id))?"chain.passArguments":"chain.noTargets")}</p>`:"";
  const link=target?button(`target:${target.id}`,tr(call?"chain.editTarget":"trigger.chooseTarget"),"chains",call?"mini":"plain"):"";
  return `<div class="chain-field"><label>${esc(label)}<button type="button" class="chain-target" data-action="chooseChain" data-key="target" data-field="${id}"
    value="${esc(obj.target||"")}" aria-label="${esc(label)}" aria-describedby="chain-value-${id}" aria-haspopup="dialog" aria-expanded="false">
    <span id="chain-value-${id}">${esc(name)}</span>${icon("down")}</button></label>${hint}`+
    (call?link:`<div class="pills">${link}</div>`)+"</div>";
}

let closeChainPicker;
function openChainPicker(anchor){
  if(closeChainPicker)return closeChainPicker(true);
  if(busy||unsupported||unresolved||!anchor.isConnected)return;
  const original=draft, version=base, owner=current(), page=tab, revision=editRevision;
  const path=anchor.closest(".card")?.dataset.index;
  const obj=bindings[anchor.dataset.field].obj;
  const source=page==="chains"?owner.id:undefined;
  const exclusions=()=>source?Lists.ancestors(source,callReferences()):new Set();
  const filter=Lists.chainChoices(draft,display,source,exclusions());
  const folded=new Set(), controller=new AbortController(), {signal}=controller;
  const panel=document.createElement("dialog");
  panel.id="chain-picker";
  panel.setAttribute("aria-labelledby","chain-picker-title");
  panel.innerHTML=`<h2 id="chain-picker-title">${htmlText("chain.select")}</h2>
    <div class="chain-find">${icon("search")}<input type="search" autocomplete="off" autofocus></div>
    <div class="chain-options"></div><div role="alert"></div>
    <div class="row"><small class="count"></small><button type="button">${htmlText("dialog.cancel")}</button></div>`;
  const search=panel.querySelector("input"), options=panel.querySelector(".chain-options");
  const cancel=panel.querySelector("button"), error=panel.querySelector("[role=alert]");
  search.placeholder=tr("chain.search");
  search.setAttribute("aria-label",search.placeholder);
  document.body.append(panel);
  anchor.setAttribute("aria-controls",panel.id);
  anchor.ariaExpanded="true";
  const close=closeChainPicker=(restore=false)=>{
    if(signal.aborted)return;
    controller.abort();
    panel.close();
    panel.remove();
    closeChainPicker=null;
    anchor.removeAttribute("aria-controls");
    anchor.ariaExpanded="false";
    if(restore)anchor.focus({preventScroll:true});
  };
  cancel.onclick=()=>close(true);
  panel.oncancel=e=>{e.preventDefault();close(true);};
  function row(text,icons=""){
    const b=document.createElement("button");
    b.type="button";
    b.innerHTML=icons+"<span></span>";
    b.lastElementChild.textContent=text;
    options.append(b);
    return b;
  }
  function draw(){
    options.replaceChildren();
    const groups=filter(search.value);
    const total=groups.reduce((n,g)=>n+g.rows.length,0);
    panel.querySelector(".count").textContent=`${total} / ${draft.chains.length}`;
    for(const group of groups){
      if(group.heading){
        const open=!folded.has(group.id);
        const b=row(group.name??loose(),icon(open?"down":"right"));
        const count=document.createElement("small");
        count.textContent=group.rows.length;
        b.append(count);
        b.className="group";
        b.ariaExpanded=String(open);
        b.onclick=()=>{
          if(open)folded.add(group.id);else folded.delete(group.id);
          const i=[...options.querySelectorAll(".group")].indexOf(b);
          draw();
          options.querySelectorAll(".group")[i].focus();
        };
        if(!open)continue;
      }
      for(const item of group.rows){
        const b=row(item.label);
        b.dataset.chain=item.id;
        b.disabled=item.disabled;
        if(item.disabled){
          const reason=document.createElement("small");
          reason.textContent=tr(item.id===source?"chain.self":"chain.cycle");
          b.lastElementChild.append(reason);
        }
        if(item.id===obj.target){
          b.setAttribute("aria-current","true");
          b.insertAdjacentHTML("beforeend",icon("check"));
        }
        b.onclick=()=>choose(item.id);
      }
    }
    if(!groups.length)options.innerHTML=`<p role="status">${htmlText("chain.noMatch")}</p>`;
  }
  function active(){
    return !signal.aborted&&anchor.isConnected&&!busy&&!unsupported&&!unresolved&&
      draft===original&&base===version&&revision===editRevision&&page===tab&&current()===owner&&
      (path?path.split(".").reduce((node,i)=>node?.actions?.[i],owner):owner)===obj;
  }
  async function choose(id){
    if(!active())return close();
    if(panel.ariaBusy==="true")return;
    if(obj.target===id)return close(true);
    panel.ariaBusy="true";
    error.textContent="";
    search.readOnly=true;
    options.inert=true;
    // Only a change needs a fresh disk revision. Never replace the live draft.
    let view;
    try{view=await api("config");}
    catch(e){
      if(!active())return close();
      panel.ariaBusy="false";
      search.readOnly=options.inert=false;
      error.textContent=tr("load.failed",{reason:e.message});
      search.focus();
      return;
    }
    if(!active())return close();
    if(!view.config||view.format!==format||view.revision!==version.revision||view.generation!==version.generation){
      unresolved="save.conflict";
      error.textContent=tr("save.noOverwrite",{refreshHint});
      cancel.focus();
      cancel.onclick=panel.oncancel=e=>{
        e.preventDefault();
        close(true);
        notice(()=>tr("save.noOverwrite",{refreshHint}));
        updateBar();
      };
      return;
    }
    if(!draft.chains.some(c=>c.id===id)||exclusions().has(id))return close(true);
    close();
    anchor.value=id;
    anchor.dispatchEvent(new Event("input",{bubbles:true}));
  }
  search.oninput=()=>{folded.clear();draw();options.scrollTop=0;};
  panel.onkeydown=e=>{
    if(e.isComposing||e.keyCode===229)return;
    if(e.key==="Tab"){
      if(e.shiftKey&&e.target===search){e.preventDefault();cancel.focus();}
      if(!e.shiftKey&&e.target===cancel){e.preventDefault();search.focus();}
      return;
    }
    if(e.key==="Escape"){e.preventDefault();cancel.click();return;}
    if(panel.ariaBusy==="true")return;
    if(e.key==="Enter"&&e.target===search){
      e.preventDefault();
      options.querySelector("[data-chain]:enabled")?.click();
    }
    if(e.key==="ArrowDown"||e.key==="ArrowUp"){
      e.preventDefault();
      const nodes=[search,...options.querySelectorAll("button:enabled")];
      nodes[(nodes.indexOf(e.target)+(e.key==="ArrowDown"?1:-1)+nodes.length)%nodes.length].focus();
    }
  };
  draw();
  panel.showModal();
  options.querySelector("[aria-current]")?.scrollIntoView({block:"nearest"});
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
  const attrs = `data-key="${key}" data-field="${id}" aria-label="${label}"`;
  // A single-line input would silently strip line breaks from learned OSC text.
  if(tab==="triggers"&&(key==="address"||key==="value"&&obj.type==="String")&&/[\r\n]/.test(obj[key])){
    return `<label>${compact?"":label}<textarea class="osc-lines" ${attrs} spellcheck="false">\n${esc(obj[key])}</textarea></label>`;
  }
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
  if(busy||unsupported||unresolved)closeChainPicker?.();
  dirty = OBS.secret.action !== "keep" || JSON.stringify(saved) !== JSON.stringify(draft);
  const message = dirty ? tr("save.dirty") : pending ? tr("save.pending") : tr("save.clean");
  if (dirty && ["save.applied","save.success"].includes(outcome)) outcome="";
  const result = unresolved || outcome ? tr(unresolved || outcome) : "";
  const label = note || (result && dirty ? `${result} · ${message}` : result) || (draft ? message : tr("save.unloaded"));
  const symbol = note && busy ? "busy" : unresolved ? (unresolved!=="save.conflict"?"unknown":"warning") :
    ["save.failed","save.failedApply","save.savedApplyFailed"].includes(outcome) ? "error" : dirty ? "edit" : pending ? "warning" : outcome ? "success" : "info";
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
  if(inputs.active())for(const id of ["refresh","discard","save","retry","inspect"])$("#"+id).disabled=true;
  main.inert = $("nav").inert = busy || unsupported;
}
function showDialog(heading, text, confirmLabel, onConfirm) {
  $("#question").innerHTML = icon(confirmLabel ? "warning" : "info") + esc(heading);
  $("#description").textContent = text;
  const cancel = $("dialog [value=cancel]");
  cancel.hidden = !confirmLabel;
  const ok = $("dialog [value=ok]");
  ok.disabled=false;
  const destructive=["common.delete","common.discard"].includes(confirmLabel);
  ok.className=destructive?"danger":confirmLabel?"primary":"";
  const symbol={"common.delete":"delete","common.discard":"discard","save.commit":"save","save.reapply":"reapply","save.fetchShort":"refresh"};
  ok.innerHTML=icon(!confirmLabel?"close":symbol[confirmLabel]||"choose")+esc(tr(confirmLabel||"dialog.close"));
  dialog.returnValue = "";
  dialog.onclose = () => { if (dialog.returnValue === "ok") onConfirm?.(); };
  dialog.showModal();
}
const L=HTTP.t;
const folderIcon=open=>`<svg aria-hidden="true" data-icon="${open?"folder-open":"folder"}" viewBox="0 0 24 24"><path d="${open?"m6 14 1.5-2.9A2 2 0 0 1 9.24 10H20a2 2 0 0 1 1.94 2.5l-1.54 6a2 2 0 0 1-1.95 1.5H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H18a2 2 0 0 1 2 2v2":"M10.3 20H4a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h3.98a2 2 0 0 1 1.69.9l.66 1.2A2 2 0 0 0 12 6h8a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2Z"}"/></svg>`;
const loose=()=>L("未所属","Unfiled");
const createLabel=(key,text)=>icon("plus")+(key==="folder"?folderIcon(false):icon(key))+`<span>${esc(text)}</span>`;
function creationButton(){
  return `<button class="create mini" data-action="new" ${tab==="triggers"&&!draft.chains.length?"disabled":""}>${createLabel(tab,tab==="chains"?"Chain":"Trigger")}</button>`;
}
function sidebar() {
  const chains = tab === "chains";
  const list=Lists.view(draft,tab),byId=new Map(),counts=new Map();
  draft[tab].forEach((item,i)=>{
    byId.set(item.id,{item,i});
    counts.set(display(item),(counts.get(display(item))??0)+1);
  });
  function label(id){
    const {item,i}=byId.get(id),name=display(item);
    return esc(counts.get(name)===1?name:chains?`#${i+1} · ${name}`:`${name} (#${id})`);
  }
  const entry=(id,cls,text,content)=>`<div class="entry ${cls}" data-row="${id}">
    <span class="list-grip" draggable="true" title="${L("移動","Move")}">${icon("grip")}</span>${content}
    <button class="plain list-menu" data-action="menu:${id}" aria-haspopup="menu" aria-expanded="false" aria-label="${L("操作","Actions")}: ${text}">⋯</button></div>`;
  const row=(id,child=false)=>{
    const {item}=byId.get(id);
    return entry(id,child?"child":"",label(id),`<button class="list-item" data-action="select:${id}" ${id===selected[tab]?"aria-current=true":""}>
      ${icon(chains ? tab : item.kind)}<span><b>${label(id)}</b><small>${chains
        ? esc(item.actions.length ? plural("actions",item.actions.length) : tr("sidebar.noActions"))
        : `${item.enabled ? tr("sidebar.enabled") : tr("sidebar.disabled")} · ${item.kind==="Keyboard" ? "Keyboard · "+esc(Keyboard.combination(item)) : item.kind==="MIDI" ? "MIDI · "+voices[item.message][0] : esc(item.address)}`}</small></span></button>`);
  };
  const group=f=>{
    const closed=folderView.closed(tab,f.id),active=closed&&f.items.includes(selected[tab]);
    return entry(f.id,"folder",esc(f.name),`<button class="list-item" data-action="fold:${f.id}" aria-expanded="${!closed}" ${active?'aria-current="true"':""}>
      ${icon(closed?"right":"down")}${folderIcon(!closed)}<span><b>${esc(f.name)}</b>${active?`<small>${L("選択中","Selected")} · ${label(selected[tab])}</small>`:""}</span><span class="count">${f.items.length}</span></button>`)
      +(closed?"":f.items.map(id=>row(id,true)).join(""));
  };
  return `<aside data-list="${tab}"><h2>${tabs[tab]} <span class="count">${draft[tab].length}</span></h2>
    <div class="list-tools">${creationButton()}<button class="mini create" data-action="folder">${createLabel("folder",L("フォルダ","Folder"))}</button>${chains?importButton():""}</div>
    <small role="status" class="folder-warning" ${folderView.failed()?"":"hidden"}>${L("開閉状態を読み込めないか、保存できていません。","Folder view unavailable or unsaved.")}</small>
    ${list.folders.map(group).join("")}${list.folders.length?`<div class="loose" data-row="">${loose()} · ${list.unfiled.length}</div>`:""}
    ${list.unfiled.map(id=>row(id)).join("")}${!draft[tab].length?`<small>${htmlText("sidebar.empty")}</small>`:""}</aside>`;
}
function refreshList(id,selector=".list-menu"){
  closeListMenu?.();
  cancelListDrag();
  editRevision++;
  $("aside").outerHTML=sidebar();
  updateBar();
  const focus=$(`[data-row="${id}"] ${selector}`)??$('[data-action="folder"]');
  focus?.focus({preventScroll:true});
  focus?.scrollIntoView({block:"nearest"});
}
function toggle(id,closed){
  folderView.set(tab,id,closed,base.revision);
}
function listDialog(heading){
  const d=document.createElement("dialog");
  d.className="organize";
  d.setAttribute("aria-label",heading);
  d.innerHTML=`<h2>${esc(heading)}</h2>`;
  document.body.append(d);
  d.onclose=()=>d.remove();
  return d;
}
function editFolder(f){
  const list=Lists.view(draft,tab),d=listDialog(f?L("名前を変更","Rename"):L("フォルダを作成","New folder"));
  d.insertAdjacentHTML("beforeend",`<form><label>${tabs[tab]} · ${L("フォルダ名","Folder name")}<input autofocus></label>
    <p role="alert"></p><div class="row"><button type="button">${tr("dialog.cancel")}</button><button class="primary">${f?L("変更","Rename"):L("作成","Create")}</button></div></form>`);
  const input=d.querySelector("input");
  input.value=f?.name??"";
  d.querySelector("button").onclick=()=>d.close();
  d.querySelector("form").onsubmit=e=>{
    e.preventDefault();
    const name=input.value.trim(),error=Lists.nameError(list,name,f?.id);
    if(error){
      d.querySelector("p").textContent=`${tabs[tab]} · #${f?list.folders.indexOf(f)+1:list.folders.length+1} · ${tr(error)}`;
      input.focus();return;
    }
    const id=f?.id??crypto.randomUUID();
    if(f)f.name=name;
    else list.folders.push({id,name,items:[]});
    Lists.put(draft,tab,list);
    d.close();refreshList(id);
  };
  d.showModal();input.select();
}
let closeListMenu;
function menu(id,anchor){
  const wasOpen=anchor.ariaExpanded==="true";
  closeListMenu?.();
  if(wasOpen)return;
  const list=Lists.view(draft,tab),src=Lists.locate(list,id),f=src.folder?src.rows[src.index]:null;
  const controller=new AbortController(),{signal}=controller;
  const panel=document.createElement("div");
  panel.className="list-popup";
  panel.tabIndex=-1;
  panel.setAttribute("role","menu");
  panel.setAttribute("aria-label",anchor.getAttribute("aria-label"));
  document.body.append(panel);
  anchor.ariaExpanded="true";
  const close=closeListMenu=(restore=false)=>{
    controller.abort();
    panel.remove();
    closeListMenu=null;
    anchor.ariaExpanded="false";
    if(restore)anchor.focus({preventScroll:true});
  };
  function position(){
    const r=anchor.getBoundingClientRect(),gap=5;
    const width=document.documentElement.clientWidth,height=document.documentElement.clientHeight;
    const w=panel.offsetWidth,h=panel.offsetHeight;
    let x=r.right+gap,y=r.top;
    if(x+w>width-gap){
      x=r.right-w;
      y=r.bottom+h+gap<=height-gap?r.bottom+gap:r.top-h-gap;
    }
    panel.style.left=`${Math.max(gap,Math.min(x,width-w-gap))}px`;
    panel.style.top=`${Math.max(gap,Math.min(y,height-h-gap))}px`;
  }
  const separator=()=>panel.insertAdjacentHTML("beforeend",'<hr role="separator">');
  function option(html,run,disabled=false){
    const b=document.createElement("button");
    b.setAttribute("role","menuitem");
    b.tabIndex=-1;b.innerHTML=html;b.disabled=disabled;
    if(run)b.onclick=()=>{
      if(!anchor.isConnected||busy||unsupported)return close();
      close(true);run();
    };
    panel.append(b);
    return b;
  }
  function focusFirst(){
    position();
    panel.scrollTop=0;
    (panel.querySelector("button:enabled:not([hidden])")??panel).focus({preventScroll:true});
  }
  let move,back;
  function destinations(){
    for(const el of panel.children)el.hidden=true;
    back=option(icon("right")+L("戻る","Back"));
    back.className="list-back";
    back.onclick=()=>{
      while(back.nextSibling)back.nextSibling.remove();
      back.remove();back=null;
      for(const el of panel.children)el.hidden=false;
      move.ariaExpanded="false";
      focusFirst();
    };
    move.ariaExpanded="true";
    separator();
    for(const dest of [...list.folders,{name:loose()}]){
      const current=src.parent===dest.id;
      const symbol=current?icon("check"):dest.id?folderIcon(false):icon("unmanage");
      option(`${symbol}<span>${esc(dest.name)}</span>`,()=>moveList(id,dest.id,"inside"),current);
    }
    focusFirst();
  }
  if(f){
    const chains=tab==="chains";
    option(createLabel(tab,chains?L("Chainを追加","Add Chain"):L("Triggerを追加","Add Trigger")),
      ()=>chains?addManually(tab,null,id):inputs.addTrigger(null,id),!chains&&!draft.chains.length);
    option(icon("edit")+L("名前を変更","Rename"),()=>editFolder(f));
  }else{
    move=option(folderIcon(false)+L("フォルダへ移動","Move to folder")+icon("right"),null,!list.folders.length);
    move.ariaExpanded="false";
    move.onclick=destinations;
  }
  separator();
  const step=(amount,side,text)=>{
    const other=src.rows[src.index+amount];
    option(text,()=>moveList(id,other.id??other,side),!other);
  };
  step(-1,"before",icon("moveUp")+L("上へ移動","Move up"));
  step(1,"after",icon("moveDown")+L("下へ移動","Move down"));
  if(f){
    separator();
    option(icon("trash")+L("フォルダを削除","Delete folder"),()=>showDialog(L("フォルダのみ削除","Delete folder only"),
      `${f.name} · ${f.items.length}\n${L("項目は削除されず、未所属の末尾に移ります。","Items will be kept and moved to the end of Unfiled.")}`,"common.delete",()=>{
        Lists.remove(draft,tab,id);refreshList(f.items[0]);
      })).className="danger";
  }
  panel.onkeydown=e=>{
    const items=[...panel.querySelectorAll("button:enabled:not([hidden])")];
    const i=items.indexOf(e.target);
    switch(e.key){
      case "Escape":close(true);break;
      case "Tab":close(true);return;
      case "ArrowRight":if(e.target===move)move.click();break;
      case "ArrowLeft":back?.click();break;
      case "Home":items[0]?.focus();break;
      case "End":items.at(-1)?.focus();break;
      case "ArrowUp":items.at(i<=0?-1:i-1)?.focus();break;
      case "ArrowDown":items[(i+1)%items.length]?.focus();break;
      default:return;
    }
    e.preventDefault();
  };
  const outside=e=>{if(!panel.contains(e.target)&&!anchor.contains(e.target))close();};
  document.addEventListener("pointerdown",outside,{capture:true,signal});
  document.addEventListener("focusin",outside,{signal});
  window.addEventListener("resize",position,{signal});
  window.addEventListener("scroll",()=>close(),{signal});
  focusFirst();
}
function moveList(id,target,side){
  if(!Lists.move(draft,tab,id,target,side))return;
  const parent=Lists.locate(Lists.view(draft,tab),id).parent;
  if(parent&&folderView.closed(tab,parent))toggle(parent,false);
  refreshList(id);
}
const importButton=()=>button("import",tr("file.import"),"import","plain file-import");
const argText = arg => arg.type === "String" ? `"${arg.value}"` : `${arg.type}: ${arg.value}`;
const actionTitle=a=>a.kind==="Stop All Chains"?tr("chain.stopOthers"):a.kind;
function summary(a) {
  if(a.kind==="HTTP Request")return HTTP.summary(a);
  if(a.kind==="Keyboard")return Keyboard.outputSummary(a);
  if(a.kind==="MIDI"&&a.message==="note_on_off"){
    const values=parameters(a).map(s=>`${s.name} ${s.v.source==="Fixed Value"?s.v.value:reference(s)}`);
    const output=a.output?draft.settings.midi.outputs.find(d=>d.id===a.output)?.name||tr("action.missingDevice"):tr("action.defaultOutput");
    return [sendVoices[a.message][0],...values,`${a.hold_ms} ms → ${output}`].join(" · ");
  }
  const linked=parameters(a).filter(s=>s.v.source!=="Fixed Value");
  if (linked.length) {
    const s=linked.find(s=>s.v.convert) || linked[0];
    const context=a.kind==="OSC" ? a.address : a.kind==="MIDI" ? voices[a.message][0] :
      a.kind==="OBS" ? a.input_name?.value ?? `${a.scene_name} ID ${a.scene_item_id}` : "";
    const policy=s.v.convert?.kind==="linear" ? " · "+(s.v.convert.out_of_range==="clamp"?"Clamp":"Error") : "";
    return `${s.name} · ${reference(s)}${policy}${linked.length>1?" ＋"+(linked.length-1):""}${context?" · "+context:""}${a.kind==="Loop"?` · ${plural("actions",a.actions.length)}`:""}`;
  }
  if (a.kind === "OBS") return OBS.summary(a);
  if (a.kind === "MIDI") return `${voices[a.message][0]} · ${midiFields(a.message).map(k=>`${fieldTitle(k)} ${a.values[k].value}`).join(" · ")} → ${a.output ? draft.settings.midi.outputs.find(d=>d.id===a.output)?.name || tr("action.missingDevice") : tr("action.defaultOutput")}`;
  if (a.kind === "Call Chain") {
    const target = draft.chains.find(c => c.id === a.target);
    return target ? title(target,draft.chains) : tr("action.chooseTarget");
  }
  if (a.kind === "Loop") return tr("action.loopSummary",{repetitions:plural("loop.repetitions",a.count.value),actions:plural("actions",a.actions.length)});
  if (a.kind === "Wait") {
    const time=waitTime(a.duration);
    return time?tr("wait.summary",{ms:a.duration.value,duration:time}):tr("wait.input",{ms:a.duration.value});
  }
  if (a.kind === "OSC") return `${a.address}  ${a.args.map(argText).join(", ")}${a.override ? ` → ${a.ip}:${a.port}` : ""}`;
  return tr("action.stopSummary");
}
function parameters(a) {
  if(a.kind==="HTTP Request")return HTTP.slots(a);
  const slot=(v,name,target,type,min,max,unit="")=>({v,name,target,type,min,max,unit});
  switch (a.kind) {
    case "OSC": return a.args.map((v,i)=>slot(v,tr("action.argument",{index:i+1}),{target:"osc"}));
    case "Wait": return [slot(a.duration,tr("action.duration"),{target:"wait"},"int32",1,3600000," ms")];
    case "Loop": return [slot(a.count,tr("action.repetitions"),{target:"loop"},"int32",1,10000,locale==="ja"?" 回":"")];
    case "MIDI": return midiFields(a.message).map(k=>slot(a.values[k],a.message==="note_on_off"&&k==="velocity"?"On Velocity":fieldTitle(k),
      {target:"midi",message:a.message,field:k},"int32",...sendLimits(k,a.message)));
    case "OBS":
      if (a.volume_db) {
        const mode=obsChoices[a.selected].params.mode;
        return [slot(a.volume_db,tr("action.volume"),{target:"volume_db",mode},"float32",...(mode==="absolute"?[-100,26]:[-126,126])," dB")];
      }
      if (a.muted) return [slot(a.muted,tr("action.mute"),{target:"muted"},"bool")];
      if (a.enabled) return [slot(a.enabled,tr("action.visibility"),{target:"enabled"},"bool")];
  }
  return [];
}
const indexScope=(a,parent)=>parent && ["OSC","MIDI","Wait","HTTP Request"].includes(a.kind) ? position(parent) : "";
function control(s,i,scope) {
  const {v,name,min,max}=s,linked=v.source!=="Fixed Value";
  const title=esc(linked ? tr("action.editSource",{field:name,reference:reference(s)}) :
    tr(scope?"action.setSourceWithIndex":"action.setSource",{field:name}));
  const attrs=`data-action="value:${i}" aria-label="${title}" title="${title}" aria-haspopup="dialog"`;
  let html="";
  if (linked) {
    const invalid=v.source==="Loop Index"&&!scope;
    html=`<button class="reference" ${attrs}><span>${esc(reference(s))}${invalid?tr("action.outsideLoop"):""}</span></button>`;
  } else {
    if (!s.type) html+=field(v,"type",tr("value.type",{name}),["Int32","Float32","String","Bool"],true);
    const options=v.type!=="Bool" ? null : s.target.target==="muted" ? [["True",tr("action.mute")],["False",tr("obs.unmute")]] :
      s.target.target==="enabled" ? [["True",tr("obs.show")],["False",tr("obs.hide")]] : ["True","False"];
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
    <div class="param-name">${esc(s.name)}${s.unit?(locale==="ja"?`（${s.unit.trim()}）`:` (${s.unit.trim()})`):""}${s.min==null?"":`<small>${htmlText("format.range",{min:s.min,max:s.max})}</small>`}</div>
    ${control(s,i,indexScope(a,parent))}
    ${a.kind==="Wait" && s.v.source==="Fixed Value" ? `<small class="wait-time">${waitTime(s.v)}</small>` : ""}</div>`).join("")}</div>`;
}
function argumentsEditor(item, isTrigger = false, parent = "") {
  const slots=isTrigger ? [] : parameters(item);
  return `<h3 class="rule">Arguments <span class="count">${item.args.length}</span></h3>
    ${item.args.map((arg,i) => `<div class="args${isTrigger?"":" value-row"}"><span class="number">${i+1}</span>
      ${!isTrigger ? control(slots[i],i,indexScope(item,parent)) :
        field(arg,"type",tr("osc.type"),["Int32","Float32","String","Bool"],true) +
        field(arg,"value",tr("osc.value"),arg.type === "Bool" ? ["True","False"] : null,true)}
      ${isTrigger ? "" : `<div class="arg-moves">
        ${tool(`argUp:${i}`,tr("osc.moveUp"),"moveUp",i === 0)}
        ${tool(`argDown:${i}`,tr("osc.moveDown"),"moveDown",i === item.args.length-1)}
      </div>`}
      ${tool(`removeArg:${i}`,tr("osc.removeArgument"),"trash")}</div>`).join("")}
    ${button("addArg",tr("osc.addArgument"),"plus","mini")}`;
}
const sendLimits=(k,message)=>k==="velocity"&&message==="note_on" ? [0,127] : limits(k);
function outputHint(a) {
  const m=draft.settings.midi,id=a.output||m.default_output_id;
  const d=m.outputs.find(x=>x.id===id);
  if(!d) return tr("midi.send.addOutput");
  if(!m.enabled) return tr("midi.send.disabled");
  const active=appliedSettings?.midi.outputs.find(x=>x.id===id);
  if(JSON.stringify(active?.binding)!==JSON.stringify(d.binding)) return tr("midi.send.bindingChanged");
  const state=runtime?.generation===base.generation && runtime.midi?.devices.find(x=>x.id===id)?.state_code;
  return state==="ready" ? tr("midi.send.outputReady") : tr("midi.send.offline",{state:state?midiState({state_code:state}):tr("midi.send.unchecked")});
}
const sendOptions = ["note_on","note_off","note_on_off","control_change","program_change",
  "pitch_bend","poly_pressure","channel_pressure"].map(id=>[id,sendVoices[id][0]]);
function sendEditor(a,parent) {
  const m=draft.settings.midi;
  const options=m.outputs.map((d,i)=>[d.id,`${i+1}. ${display(d)}`]);
  if(a.output && !options.some(([id])=>id===a.output)) options.push([a.output,tr("midi.send.removed")]);
  options.unshift(["",tr("midi.send.defaultOutput",{device:m.outputs.find(d=>d.id===m.default_output_id)?.name||tr("midi.send.unset")})]);
  return `<div class="fields">${field(a,"output",tr("midi.send.device"),options)}
    ${field(a,"message",tr("midi.send.message"),sendOptions)}</div>
    <p class="hint">${htmlText("midi.send.precedence")}<br><span id="midi-output-hint">${esc(outputHint(a))}</span></p>
    ${valueGrid(a,parent)}
    ${a.message==="note_on_off"?`<div class="fields">${field(a,"hold_ms",tr("midi.pair.hold"),null,false,'inputmode="numeric"')}</div>
    <p class="hold-hint" role="status">${esc(Keyboard.holdHint(a))}</p>
    <p class="hint">${htmlText("midi.pair.timing")}<br>${htmlText("midi.pair.fixed")}</p>
    <p class="hint">${htmlText("midi.pair.next")}</p>
    <details class="hint"><summary>${htmlText("midi.pair.more")}</summary>
      <p>${htmlText("midi.pair.stop")}</p>${htmlText("midi.pair.shared")}</details>`:
    `<p class="hint">${a.message==="note_on" ? tr("midi.send.zeroVelocity") : ""} ${htmlText("midi.send.apiSuccess")}</p>`}`;
}
function details(a, references, path) {
  const parent = parentPath(path);
  if (a.kind === "Keyboard") return Keyboard.editor(a,field);
  if (a.kind === "OBS") return OBS.editor(a,path,field,button,valueGrid(a,parent))+HTTP.policy(a,field);
  if(a.kind==="HTTP Request")return HTTP.editor(a,draft.settings.http,field,button,control,indexScope(a,parent));
  if(a.kind==="MIDI") return sendEditor(a,parent);
  if (a.kind === "Loop") {
    return `${valueGrid(a,parent)}
      <div class="loop-body"><h3>Loop ${position(path)} <span class="count">${a.actions.length}</span></h3>
      ${a.actions.map((child,i) => card(child,i,references,path)).join("") || `<p class="hint">${htmlText("loop.addHint")}</p>`}
      ${button(`add:${path}`,tr("loop.addAction"),"plus","add")}
      <p class="hint">${icon("loop")} ${htmlText("loop.end",{path:position(path)})}</p></div>`;
  }
  if (a.kind === "Call Chain") return chainField(a,references);
  if (a.kind === "Wait") return valueGrid(a,parent);
  if (a.kind !== "OSC") return `<p>${htmlText("action.stopWarning")}</p>`;
  return `<div class="osc-address">${field(a,"address","OSC Address")}
      ${button(`pick:${path}`,tr("osc.pick"),"search","mini")}</div>
    <p class="osc-hint">${esc(addressHint(a))}</p>` + argumentsEditor(a,false,parent) +
    field(a,"override",tr("osc.override")) +
    (a.override ? `<div class="fields">${field(a,"ip","IPv4")}${field(a,"port",tr("osc.port"))}</div>` :
      `<p class="hint">${htmlText("osc.destination",{ip:draft.settings.ip,port:draft.settings.destination})}</p>`);
}
function card(a,i,references,parent = "") {
  const path = childPath(parent,i);
  if (!translationRoot && a.kind === "Loop" && inside(expanded,path)) openLoops.add(a);
  const open = expanded === path || openLoops.has(a);
  const tile = ({"Wait":"wait","Stop All Chains":"stop","Call Chain":"call","Loop":"loop"})[a.kind] || "";
  return `<article class="card ${open ? "open" : ""} ${tile === "loop" ? "block" : ""}" data-index="${path}">
    <div class="card-head">
      <span class="handle" draggable="true" title="${htmlText("action.drag")}">${icon("grip")}</span>
      <span class="number">${position(path)}</span>
      <button data-action="expand:${path}" class="summary" aria-expanded="${open}">
        <span class="tile ${tile}">${icon(a.kind)}</span>
        <b>${esc(actionTitle(a))}</b><span class="detail${parameters(a).some(s=>s.v.source!=="Fixed Value")?" converted":""}">${esc(summary(a))}</span>
      </button>
      ${tool(`duplicate:${path}`,a.kind === "Loop" ? tr("action.duplicateLoop") : tr("action.duplicate"),"duplicate")}
      ${tool(`up:${path}`,tr("action.up"),"moveUp",i === 0)}
      ${tool(`down:${path}`,tr("action.down"),"moveDown",i === at(parent).actions.length-1)}
      ${tool(`expand:${path}`,open ? tr("action.collapse") : tr("action.expand"),open ? "up" : "down")}
    </div>
    ${open ? `<div class="editor">${details(a,references,path)}<div class="row rule">${button(`remove:${path}`,tr("common.delete"),"trash","plain danger")}
      ${parent || current().actions.some(x => x.kind === "Loop" && x !== a) ? button(`move:${path}`,tr("action.moveTo"),"move-to","mini") : ""}
      ${button(`expand:${path}`,tr("action.done"),null,"push")}</div></div>` : ""}
  </article>`;
}
function chainEditor(c) {
  const references = refs(c.id);
  const calls = callReferences();
  const callers = calls.get(c.id) || [];
  return `<div class="row"><h2>${icon("chain")}${htmlText("chain.edit")}</h2><span class="push"></span>${tool("export",tr("file.export"),"export")}${tool("delete",tr("chain.delete"),"trash")}</div>
    <div class="fields retrigger">${field(c,"name",tr("chain.name"))}${field(c,"mode",tr("chain.retrigger"),[
      ["Ignore",tr("chain.ignoreHint")],["Restart",tr("chain.restartHint")]
    ])}</div>
    <p class="hint">${htmlText("chain.retriggerScope")}</p>
    ${chainInputs(c,calls)}
    <h3 class="rule">Actions <span class="count">${c.actions.length}</span></h3>
    ${c.actions.map((a,i) => card(a,i,calls)).join("") || `<p class="empty">${htmlText("chain.emptyActions")}</p>`}
    ${button("add",tr("chain.addAction"),"plus","add")}
    ${callers.length ? `<div class="pills callers"><span class="hint">${htmlText("chain.callers",{count:callers.length})}</span>
      ${callers.map(site => button(`caller:${site.caller.id}:${site.path}`,esc(callSite(site)),"Call Chain")).join("")}</div>` : ""}
    <div class="pills"><span class="hint">${htmlText("chain.triggers",{count:references.length})}</span>
      <button data-action="addTrigger" class="mini create">${createLabel("triggers",tr("sidebar.addTrigger"))}</button></div>
    ${references.length ? `<div class="pills refs">${references.map(t => button(`ref:${t.id}`,t.enabled?esc(title(t,draft.triggers)):htmlText("chain.disabled",{name:title(t,draft.triggers)}),"triggers")).join("")}</div>` : ""}`;
}
const fieldTitle = key=>tr(`midi.field.${key}`);
const argumentHint = msg=>midiFields(msg).map((k,i)=>`${i+1}: ${fieldTitle(k)}`).join(" · ");
function chainInputs(c,calls) {
  const origins=new Set([c.id]);
  for (const id of origins) for(const {caller} of calls.get(id)??[]) origins.add(caller.id);
  const sources=draft.triggers.filter(t=>origins.has(t.target) && t.enabled);
  const messages=new Set(sources.filter(t=>t.kind==="MIDI").map(t=>t.message));
  const keyboard=sources.some(t=>t.kind==="Keyboard") ? `<p class="hint">${htmlText("chain.keyboardInputs")}</p>` : "";
  if(!messages.size) return keyboard;
  const list=[...messages].map(msg=>`${voices[msg][0]} → ${argumentHint(msg)}`).join("\n");
  return keyboard+`<div class="osc-hint">${esc([sources.length>1||origins.size>1?tr("chain.multipleSources"):"",tr("chain.midiInputs",{messages:list}),sources.some(t=>t.kind==="OSC")?tr("chain.oscInputs"):""].filter(Boolean).join("\n"))}</div>`;
}
function inputHint(t) {
  const m=draft.settings.midi;
  if(!m.inputs.length) return tr("midi.match.addInput");
  if(!m.enabled) return tr("midi.match.disabled");
  const d=m.inputs.find(d=>d.id===t.input);
  if(!d) return tr("midi.match.selectInput");
  const active=appliedSettings?.midi.inputs.find(x=>x.id===t.input);
  if(JSON.stringify(active?.binding)!==JSON.stringify(d.binding)) return tr("midi.match.bindingChanged");
  const state=runtime?.generation===base.generation && runtime?.midi?.devices.find(d=>d.id===t.input)?.state_code;
  return state==="ready" ? tr("midi.match.ready") : tr("midi.match.offline");
}
function midiTrigger(t) {
  const m=draft.settings.midi;
  const options=m.inputs.map((d,i)=>[d.id,`${i+1}. ${display(d)}`]);
  if(!m.inputs.some(d=>d.id===t.input)) options.unshift([t.input,t.input ? tr("midi.send.removed") : tr("midi.match.input")]);
  return `<div class="fields">${field(t,"input",tr("midi.match.device"),options)}
    ${field(t,"message",tr("midi.send.message"),Object.entries(voices).map(([id,[name]])=>[id,name]))}</div>
    <p class="hint" id="midi-trigger-hint">${inputHint(t)}</p>
    <h3 class="rule">${htmlText("midi.match.conditions")}</h3>
    <p class="hint">${htmlText("midi.match.rules")} ${t.message.startsWith("note_") ? tr("midi.match.zeroVelocity") : ""}</p>
    ${midiFields(t.message).map(k=>{
      const c=t.conditions[k], name=fieldTitle(k);
      return `<div class="fields midi-condition">${field(c,"op",`${name}（${limits(k).join("～")}）`,[["any",tr("midi.match.any")],["exact",tr("midi.match.exact")],["range",tr("midi.match.range")]])}
        ${c.op==="exact" ? field(c,"value",name+` ${tr("osc.value")}`) : c.op==="range" ? field(c,"min",name+` ${tr("midi.match.min")}`)+field(c,"max",name+` ${tr("midi.match.max")}`) : ""}</div>`;
    }).join("")}
    <div class="osc-hint">${htmlText("midi.match.arguments",{arguments:argumentHint(t.message)})}</div>`;
}
function keyboardTrigger(t){
  return `<h3 class="rule">${htmlText("keyboard.hotkey")}</h3>
    <div class="fields">${field(t,"key",tr("keyboard.mainKey"),Keyboard.keys)}
    <div class="pills">${Keyboard.modifiers.map(m=>`<label class="choice"><input type="checkbox" data-modifier="${m}" ${t.modifiers.includes(m)?"checked":""}>${Keyboard.label(m)}</label>`).join("")}</div></div>
    <div class="pills">${button("capture",tr("keyboard.capture"),"keyboard","primary")}<strong>${esc(Keyboard.combination(t))}</strong></div>
    <p class="hint">${Keyboard.reserved(t.key,t.modifiers)?tr("keyboard.reserved"):""}
    ${htmlText("keyboard.matching")}</p>

    <p class="hint">${htmlText("keyboard.caution")}</p>
    <div class="osc-hint">${htmlText("keyboard.noArguments")}</div>`;
}
function triggerEditor(t) {
  return `<div class="row"><h2>${icon(t.kind)}${htmlText("trigger.edit")}</h2><span class="push"></span>${tool("copyTrigger",tr("trigger.duplicate"),"duplicate")}${tool("delete",tr("trigger.delete"),"trash")}</div>
    ${field(t,"enabled",tr("trigger.enabled"))}${field(t,"name",tr("trigger.name"))}
    ${field(t,"kind",tr("trigger.type"),["OSC","MIDI","Keyboard"])}
    ${t.kind==="Keyboard" ? keyboardTrigger(t) : t.kind==="MIDI" ? midiTrigger(t) : `
    <div class="fields identity">${field(t,"address","OSC Address")}${field(t,"mode",tr("trigger.matchMode"),["Exact Match","Address Only"])}</div>
    ${t.mode === "Exact Match" ? argumentsEditor(t,true) : `<p class="hint">${htmlText("trigger.addressHint")}</p>`}`}
    <h3 class="rule">${htmlText("trigger.target")}</h3>${chainField(t)}`;
}
let ports = null;
const selections = new Map();
const portNames = new Map();
// Unsaved picker choices and post-apply manual requests are never serialized.
const picked = new Map();
let midiNote = "";

function portConflict(key,p,self) {
    if (p.registered && p.registered!==self) return tr("midi.port.registered");
    if (p.usedBy) return tr("midi.port.inUse");
    for (const [id,choice] of selections) if (id!==self && choice===p) return tr("midi.port.pending");
    if (!p.tokens[!self || self===key ? p.newId : self]) return tr("midi.port.stale");
    return "";
}
function portPicker(key,id,label,manualOnly=false) {
  const options = ports?.filter(p => p.input === (key==="inputs") && (!manualOnly || p.binding.kind==="manual")) ?? [];
  const placeholder = !ports ? tr("midi.port.beforeSearch",{label}) : options.length ? label : tr("midi.port.noMatches",{label});
  const self = manualOnly ? id.slice(5) : id;
  return `<select aria-label="${label}" data-port="${id}" ${options.length ? "" : "disabled"}>
    <option value="">${placeholder}</option>${options.map(p => {
      const conflict = portConflict(key,p,self);
      const reason = conflict || (p.usedBy ? tr("midi.port.refresh") : "");
      const disabled = conflict || (p.usedBy && p.usedBy!==self);
      if (!translationRoot && disabled && picked.get(id)===p.token) picked.delete(id);
      return `<option value="${esc(p.token)}" ${disabled ? "disabled" : picked.get(id)===p.token ? "selected" : ""}>${esc(p.name)} · ${p.binding.kind==="manual" ? tr("midi.port.manual") : tr("midi.port.auto")}${reason ? `（${reason}）` : ""}</option>`;
    }).join("")}</select>`;
}

function addPort(key) {
  const name = key==="inputs" ? tr("midi.port.input") : tr("midi.port.output");
  const snapshot = ports, version = searchNumber, owner=draft;
  if (!snapshot) return;
  const available = snapshot.some(p=>p.input===(key==="inputs") && !portConflict(key,p));
  showDialog(tr("midi.port.addDevice",{direction:name}),String(midiNote),available?"midi.port.addDraft":null,()=>{
    if (!available || owner!==draft || snapshot!==ports || searchNumber!==version || busy) return;
    picked.set(key,select.value);
    editMidi("register",key);
  });
  $("#description").insertAdjacentHTML("beforeend",portPicker(key,key,tr("midi.port.selectPort",{direction:name}))+
    `<p>${available?tr("midi.port.saveHint"):tr("midi.port.none")}</p>`);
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
      ${list.length>=16 ? tr("midi.port.limit") : button(`addPort:${key}`,tr(key==="inputs"?"midi.addInput":"midi.addOutput"),"plus","mini push")}</h4>
      ${!list.length ? `<p class="hint">${htmlText("midi.port.empty",{direction:title})}</p>` : ""}
      ${list.map((d,i)=>`<article class="midi-device" id="midi-${d.id}">
        <div class="midi-head"><strong>${esc(display(d))}</strong>
          <small>${d.binding.kind==="manual" ? tr("midi.port.manualConnection") : tr("midi.port.automaticConnection")}</small>
          <span class="midi-state"></span></div>
        <div class="midi-live"></div>
        ${key==="inputs"?routeFields(d,m.outputs,field):""}
        <details class="midi-edit"><summary>${icon("expand")}${icon("collapse")} ${htmlText("midi.port.edit")}</summary>
          <div class="midi-line">${field(d,"name",tr("midi.port.displayName"))}${button(`removePort:${key}:${i}`,tr("midi.port.remove"),"trash","mini danger")}</div>
          <div class="midi-binding"></div>
          <small>${htmlText("midi.port.editWarning")}</small>
        </details></article>`).join("")}</div>`;
  };
  return `<div id="midi-panel">
    <p class="hint">${htmlText("midi.saveHint")}</p>
    ${!m.inputs.length && !m.outputs.length ? `<p>${icon("info")} ${htmlText("midi.empty")}</p>`:""}
    <div class="midi-tools">${field(m,"enabled",tr("midi.enable"))}
      ${button("ports",tr("midi.search"),"search","mini push")}
      ${button("connections",tr("midi.refresh"),"refresh","mini")}
      ${button("category:Diagnostics",tr("midi.diagnostics"),"diagnostics","mini")}</div>
    ${migration?`<p class="hint">${htmlText("midi.migration")}</p>`:""}
    <div id="midi-note" role="status"></div><div id="midi-changes"></div>
    <div class="midi-groups">${group("inputs",tr("midi.port.input"))}${group("outputs",tr("midi.port.output"))}</div>
    <div class="midi-default">${icon("default-output")}
    ${field(m,"default_output_id",tr("midi.defaultOutput"),[["",tr("midi.send.unset")],...m.outputs.map((d,i)=>[d.id,`${i+1}. ${display(d)}`])])}</div>
    <p class="hint">${htmlText("midi.connectHint")}</p>
    <div id="loopback">
      <div class="midi-head">
        <h4>${icon("loopback")}${htmlText("loopback.title")}</h4>
        <span id="pair-state" role="status"></span>
      </div>
      <p class="hint">${htmlText("loopback.description")}</p>
      <div class="pair-diagram" role="img" aria-label="${htmlText("loopback.diagram")}">
        <div><img src="/about.png" alt="" width="22" height="22"><strong>ChainHub</strong>ChainHubInternal</div>
        ${icon("loopback")}
        <div>${icon("midi")}<strong>${htmlText("loopback.external")}</strong>ChainHubExternal</div>
      </div>
      <div id="pair-controls" aria-live="polite"></div>
      <p class="hint">${htmlText("loopback.immediate")}</p>
      <p class="hint">${htmlText("loopback.recreate")}</p>
    </div></div>`;
}

function connectionView(key,i,d,p,savedDevice,unsaved) {
  const m = draft.settings.midi, manual = d.binding.kind==="manual";
  const changed = JSON.stringify(savedDevice)!==JSON.stringify(d);
  const next = selections.get(d.id);
  const state = p?.state_code, known=knownMidi(state);
  const isolated=state==="quarantined";
  const waiting=["connecting","stopping"].includes(state);
  const active=state==="ready";
  const occupied=state==="occupied";
  const failed=occupied||["failed","watch_failed","access_denied","retry_wait"].includes(state);
  const ambiguous=state==="ambiguous";
  const label=!savedDevice&&!isolated?tr("midi.port.pending"):!p?tr(pending?"midi.state.pending":"midi.state.unknown"):midiState(p);
  const tone = isolated || failed ? "error" : active ? "ok" : waiting ? "wait" : "off";
  const el = $(`#midi-${d.id}`);
  el.querySelector("strong").textContent = display(d);
  const badge = el.querySelector(".midi-state");
  badge.className = `midi-state ${tone}`;
  badge.innerHTML = icon(isolated||failed?"error":active?"success":waiting?"waiting":!p?"unknown":state==="disabled"?"disabled":"warning")+" "+esc(label);
  const bindingChanged = !savedDevice || JSON.stringify(savedDevice.binding)!==JSON.stringify(d.binding);
  const instant = manual && !unsaved && !pending && !bindingChanged && (OBS.secret.action==="keep");
  const paused = d.binding.kind==="reselect";
  const binding=paused ? tr("midi.binding.paused") : manual ? tr("midi.port.manualConnection") : tr("midi.port.automaticConnection");
  el.querySelector(".midi-head small").textContent=bindingChanged?tr("midi.binding.afterApply",{binding}):binding;
  const matches = manual ? [] : ports?.filter(x=>x.input===(key==="inputs") &&
    x.registered===d.id) ?? [];
  const current = !bindingChanged && !pending ? p?.port : null;
  const name = paused ? tr("midi.binding.unselected") : manual ? next?.name ?? current ?? tr("midi.binding.chooseOnConnect") :
    (matches.length===1 ? matches[0].name : current ?? portNames.get(d.id) ?? tr("midi.binding.autoUnknown"));
  const edit = el.querySelector(".midi-binding");
  edit.innerHTML = `<div>${htmlText("midi.binding.port",{port:name})}</div>`;
  if (!isolated && (!p || known)) {
    edit.innerHTML += `<div class="midi-line">${portPicker(key,d.id,tr("midi.binding.selectOther"))}
      ${button(`choose:${key}:${i}`,tr("midi.binding.choose"),null,"mini",true)}</div>
      <small></small>`;
    const select = edit.querySelector("select");
    select.dataset.instant = instant && (!m.enabled || waiting || !p) ? "blocked" : String(instant);
    pickerAction(select);
  }
  let help = "", actions = "";
  if (isolated) help = tr("midi.help.quarantined",{state:label});
  else if (pending && !unsaved) help = tr("midi.help.pending");
  else if (!m.enabled) help = tr("midi.help.disabled");
  else if (bindingChanged || (next && !instant)) {
    help = next?.stale ? tr("midi.help.expired") :
      tr("midi.help.connectAfterApply");
  } else if (paused) help = tr("midi.help.reselect");
  else if (state==="safety_hold") help=tr("midi.help.hold");
  else if (state==="port_changed") help=tr("midi.help.changed");
  else if (state==="checking") help="";
  else if (state==="windows_wait") help=tr("midi.help.checkBluetooth");
  else if (state==="identity_missing") help=tr("midi.help.searchAgain");
  else if (!p) help = tr("midi.help.refresh");
  else if (waiting) help = tr("midi.help.busy");
  else if (state==="disabled") help = tr("midi.help.enable");
  else if (!known) help=tr("midi.help.refresh");
  else if (ambiguous) {
    help = tr("midi.help.ambiguous");
  } else if (manual && !active) {
    help = (occupied ? tr("midi.help.occupied") : failed ? tr("midi.help.failed") : "") +
      (ports ? tr("midi.help.reuse") : tr("midi.help.manual"));
    actions = `<div class="midi-line">${portPicker(key,`live-${d.id}`,tr("midi.help.livePort"),true)}
      ${button(`manualPort:${key}:${i}`,instant ? tr("midi.help.connect") : tr("midi.help.afterApply"),"connect","mini primary",true)}</div>
      <small>${instant ? tr("midi.help.instant") : tr("midi.help.unsaved")}</small>`;
  } else if (!active) {
    help = occupied ? tr("midi.help.closeOther") :
      failed ? tr("midi.help.failedRetry") : tr("midi.help.absent");
    if (state==="watch_failed") help = p.bluetooth ?
      tr("midi.help.bluetoothWatch") :
      tr("midi.help.unavailable",{direction:key==="inputs" ? tr("midi.port.input") : tr("midi.port.output")});
    if (state==="retry_wait") help += ` ${tr("midi.help.retry")}`;
    if (state==="access_denied") help = tr("midi.help.permission");
    if (p.retry && !unsaved && !pending && OBS.secret.action==="keep")
      actions = `<div class="midi-line">${button(`retryPort:${key}:${i}`,tr("midi.help.reconnect"),"reconnect","mini")}<small>${htmlText("midi.help.immediate")}</small></div>`;
  }
  const body = el.querySelector(".midi-live");
  body.innerHTML = `${active ? `<div class="midi-port">${htmlText("midi.help.activePort",{port:p.port ?? tr("midi.help.unnamed")})}</div>` : ""}
    ${bindingChanged || next ? `<div class="midi-port">${next?.stale ? tr("midi.help.previous") : active ? tr("midi.help.next") : tr("midi.help.selected")}：${esc(name)}</div>` : ""}
    ${changed ? `<small class="midi-pending">${htmlText("midi.help.dirty")}</small>` : ""}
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
    btn.textContent = tr("midi.help.blocked");
    row.nextElementSibling.textContent = tr("midi.help.conditions");
    return;
  }
  const immediate = select.dataset.instant==="true" && port?.binding.kind==="manual";
  btn.innerHTML = immediate ? icon("connect")+tr("midi.help.once") : icon("select-device")+tr("midi.binding.choose");
  row.nextElementSibling.textContent = !ports ? tr("midi.help.searchFirst") :
    immediate ? tr("midi.help.switchManual") :
    tr("midi.help.changePort");
}

let appliedTriggers=[],appliedChains=[];
function midiStatus() {
  if (!$("#midi-panel")) return;
  const m = draft.settings.midi;
  const snapshot = runtime?.generation === base?.generation ? runtime?.midi : null;
  const live = snapshot?.busy ? null : snapshot;
  const unsaved = JSON.stringify(saved)!==JSON.stringify(draft);
  $("#midi-note").textContent = midiNote;
  const info = [];
  if (snapshot?.busy) info.push(tr("midi.status.busy"));
  else if (!live) info.push(runtime ? tr("midi.status.changed")+refreshHint : tr("midi.status.unavailableHint"));
  if (pending) info.push(tr("midi.status.pending"));
  if (unsaved) info.push(tr("midi.status.dirty"));
  if (live?.isolated) info.push(tr("midi.status.quarantined"));
  if (live && (live.trigger_lost || live.action_rejected || live.forward || live.unknown ||
      live.devices.some(p=>p.lost || p.failed || p.driver_errors)))
    info.push(tr("midi.status.errors"));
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
  $("#midi-diagnostics div").innerHTML = live ? `${htmlText("midi.stats.ownership",{generation:live.generation,owners:live.owners,isolated:live.isolated})}<br>${htmlText("midi.stats.triggers",{peak:live.trigger_peak,lostEvents:live.trigger_lost,lostRoots:live.roots_lost})}`+
    ` ${tr("midi.stats.queues",{rejected:live.action_rejected,forwardDrops:live.forward,unknown:live.unknown})}`+live.devices.map(p=>{
      const d = appliedSettings && [...appliedSettings.midi.inputs,...appliedSettings.midi.outputs].find(x=>x.id===p.id);
      return `<p>${esc(d?.name ?? p.id)}（${esc(d?.binding.kind ?? tr("common.unknown"))}） · ${esc(midiState(p))}${p.error ? ` · WinRT ${esc(p.error)}` : ""}
        ${p.connection ? `<br>${htmlText("midi.stats.connection",{generation:p.connection,metric:p.thru?tr("midi.stats.received"):tr("midi.stats.sent"),successes:p.ok,failures:p.failed,drops:p.lost,unsupported:p.unsupported})}` : ""}
        ${p.thru ? `<br>${htmlText("midi.stats.reservations",{reservations:p.input_used==null?tr("loopback.portUnknown"):`${p.input_used} / ${p.input_limit}`,peak:p.connection?p.peak:tr("loopback.portUnknown")})}` : ` ${tr("midi.stats.fifo",{peak:p.peak})}`}
        ${p.stale_input!=null?`<br>${htmlText("midi.stats.invalid",{sysex:p.sysex,undefinedCount:p.undefined,invalid:p.invalid,driverErrors:p.driver_errors,stale:p.stale_input})}`:""}
        ${p.thru?`<br>${htmlText("midi.stats.routing",{matched:p.thru.matched,sent:p.thru.sent,suppressed:p.thru.suppressed})}
        <br>${htmlText("midi.stats.drops",{offline:p.thru.offline,full:p.thru.full,failed:p.thru.failed,stale:p.thru.stale,cycle:p.thru.cycle,unknown:p.thru.unknown})}`:""}</p>`;
    }).join("") : snapshot?.busy ? tr("midi.status.diagnosticBusy") : tr("midi.state.unknown");
}
async function connectPort(id,token) {
  await api("midi/connect",JSON.stringify({format:"midi_v6",...base,id,token}));
}
async function editMidi(action,key,index) {
  if (action==="addPort" && ports) return addPort(key);
  if (action==="ports" && (selections.size || picked.size) &&
      !confirm(tr("midi.search.invalidate"))) return;
  const adding=action==="addPort";
  if (adding) action="ports";
  const m = draft.settings.midi;
  const d = m[key]?.[index];
  busy = true;
  updateBar();
  midiNote = "";
  try {
    if (action==="ports") {
      $("#midi-note").textContent = tr("midi.search.searching");
      const number = ++searchNumber;
      const ids = list=>list.map(d=>d.id);
      {
        ports=null;
        picked.clear();
        for (const p of selections.values()) p.stale=true;
      }
      const found = await api("midi/devices",JSON.stringify({format:"midi_v6",base,inputs:ids(m.inputs),outputs:ids(m.outputs)}));
      if (number!==searchNumber || m!==draft.settings.midi) return;
      ports=portLabels(found);
      picked.clear();
      for (const p of selections.values()) p.stale = true;
      const counts={inputs:ports.filter(p=>p.input).length,outputs:ports.filter(p=>!p.input).length};
      const {warning,warning_code}=ports[0]??{};
      midiNote = {toString:()=>tr("midi.search.results",counts)+(warning?" "+tr("midi.search.partial",{reason:discovery(warning_code,warning)}):"")};
    } else if (action==="retryPort") {
      await connectPort(d.id);
      midiNote = {toString:()=>tr("midi.search.reconnectRequested")};
    } else if (action==="removePort") {
      if (m.default_output_id===d.id) m.default_output_id="";
      picked.delete(d.id);
      picked.delete(`live-${d.id}`);
      portNames.delete(d.id);
      selections.delete(d.id);
      m[key].splice(index,1);
      midiNote = {toString:()=>tr("midi.search.remove",{name:display(d)})};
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
        midiNote={toString:()=>tr("midi.search.connectRequested")};
        await status();
        return;
      }
      device.binding = {kind:p.binding.kind,token:p.tokens[device.id]};
      if (p.binding.kind==="manual") portNames.delete(device.id);
      else portNames.set(device.id,p.name);
      if (!d) m[key].push(device);
      selections.delete(device.id);
      selections.set(device.id,p);
      if (!midiNote) {
        const same=JSON.stringify(saved)===JSON.stringify(draft),port=p.name;
        midiNote={toString:()=>same?tr("midi.search.unchanged"):tr("midi.search.selected",{port})};
      }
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
    midiNote={toString:()=>tr("midi.search.error",{reason:e.message})};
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
  const allowed=current && v.tools==="ready" && v.result==="complete" && v.managementGeneration && v.requestId;
  const expected=allowed && (v.owned===true && v.availability==="available"?"remove":
    v.owned===false && v.availability==="held"?"releaseAbsent":
    v.owned===false && v.availability==="absent"?"create":null);
  const action = expected && !pairTask && v.nextAction===expected ? expected : "";
  const reason=describe(v?.detail,v?.reason);
  const label = pairTask || (v?.tools==="missing" ? tr("loopback.toolsMissing") : v?.tools==="unavailable" ? tr("loopback.toolsUnavailable") : v?.message ? tr("loopback.held") : v && !current ? tr("loopback.changed") :
    ({available:tr("loopback.available"),external:tr("loopback.externalPair"),absent:tr("loopback.absent"),held:tr("loopback.held")})[v?.availability] || tr("loopback.unknown"));
  const offer = v?.registration;
  const m = draft.settings.midi;
  const supplement = action==="remove" && offer && (offer.existing ? !m.default_output_id :
    !m.outputs.some(d=>d.id===offer.newId || selections.get(d.id)?.standard));
  const badge=$("#pair-state");
  badge.textContent=label;
  badge.className=pairTask ? "wait" : v?.message || (v && !current) || v?.availability==="held" ||
    ["missing","unavailable"].includes(v?.tools) ? "warning" : v?.availability==="available" ? "ok" : "";
  panel.innerHTML = `<div class="midi-head">
    ${action==="create" ? button("pair:create",tr("loopback.create"),"plus") : ""}
    ${supplement ? button("pair:register",tr("loopback.supplement"),"plus","mini") : ""}
    ${action==="remove" ? button("pair:remove",tr("loopback.delete"),"trash","mini danger") : ""}
    ${action==="releaseAbsent" ? button("pair:releaseAbsent",tr("loopback.removeRecord"),"unmanage","mini") : ""}
    ${v && v.tools!=="ready" ? `<a href="https://github.com/microsoft/MIDI/releases" rel="noopener noreferrer" target="_blank">${icon("external-link")} ${htmlText("loopback.download")}</a>` : ""}
    ${button("pair:refresh",tr("loopback.refresh"),"refresh","mini push",!!pairTask)}</div>
    ${pairNote ? `<p>${htmlText(pairNote)}</p>` : ""}
    ${reason ? `<p>${esc(reason)}</p>` : ""}
    ${v?.tools==="missing"?`<p>${htmlText("loopback.toolsRequired")}</p>`:""}`;
  const detail=(id,choices)=>Object.hasOwn(choices,id)?tr(choices[id]):id??tr("loopback.portUnknown");
  $("#pair-detail").textContent=tr("loopback.details",{
    availability:detail(v?.availability,{available:"midi.status.available",external:"midi.status.external",absent:"midi.status.absent",held:"midi.status.held"}),
    tools:detail(v?.tools,{ready:"midi.status.ready",missing:"midi.status.missing",unavailable:"midi.status.unavailable"}),reason});
}
function supplementPair(m,offer) {
  if (!offer) return "loopback.supplementFailed";
  let d = m.outputs.find(x=>x.id===offer.existing || x.id===offer.newId || selections.get(x.id)?.standard);
  if (!d) {
    if (offer.existing || m.outputs.length>=16 || m.outputs.some(x=>x.binding.token))
      return "loopback.pending";
    d={id:offer.newId,name:offer.name,binding:{kind:"auto",token:offer.token}};
    m.outputs.push(d);
    selections.set(d.id,{standard:true,name:offer.name,newId:d.id,tokens:{[d.id]:offer.token}});
    portNames.set(d.id,d.name);
  }
  if (!m.default_output_id) m.default_output_id=d.id;
  return "loopback.added";
}
async function managePair(action) {
  if (pairTask || busy || !draft) return;
  const original=draft, start=JSON.stringify(draft), version=++pairSerial, anchor=base;
  const unchanged=()=>!busy && !unresolved && tab==="settings" && category==="MIDI" && original===draft && anchor===base && start===JSON.stringify(draft) && version===pairSerial;
  const edited=()=>pending || JSON.stringify(saved)!==JSON.stringify(draft) || OBS.secret.action!=="keep";
  const run=async (path,body)=>{
    let result=await api("loopback"+path,body && JSON.stringify(body));
    if (result.stage==="startup") {pairTask=tr("loopback.startup");showPair();}
    const end=performance.now()+45000;
    while (result.result==="running" && performance.now()<end) {
      await new Promise(resolve=>setTimeout(resolve,300));
      result=await api("loopback?operationId="+result.operationId);
    }
    if (result.result==="running") throw new Error(tr("loopback.checkLater"));
    return result;
  };
  const req=v=>({...anchor,managementGeneration:v.managementGeneration,requestId:v.requestId});
  pairNote="";
  pairTask=action==="create"?tr("loopback.creating"):action==="refresh"?tr("loopback.checking"):tr(action==="releaseAbsent"?"loopback.checkRecordRemoval":"loopback.checkDeletion");
  showPair();
  try {
    if (action==="refresh") pairView=await run("?refresh=1");
    else if (action==="create" || action==="register") {
      if (action==="create") pairView=await run("/create",{...req(pairView),editVersion:version});
      if (unchanged() && pairView.owned && pairView.revision===anchor.revision && pairView.generation===anchor.generation) {
        pairNote=supplementPair(draft.settings.midi,pairView.registration);
        render();
      } else pairNote="loopback.changedView";
    } else {
      if (edited()) {pairNote="loopback.requireClean";return;}
      const body={mode:action,dirty:false};
      const ticket=await run("/remove",{...req(pairView),...body,step:"prepare"});
      if (unchanged() && !edited() && ticket.confirmationToken &&
          confirm(tr(action==="releaseAbsent"?"loopback.confirmRecordRemoval":"loopback.confirmDeletion",{endpoints:ticket.endpoints.join(" / "),association:ticket.association || tr("loopback.recordOnly"),impact:tr(action==="releaseAbsent"?"loopback.reason.removeRecord":"loopback.reason.deleteImpact")}))) {
        pairTask=tr(action==="releaseAbsent"?"loopback.removingRecord":"loopback.deleting");showPair();
        await run("/remove",{...req(ticket),...body,step:"confirm",confirmationToken:ticket.confirmationToken});
      }
      pairView=await run("?refresh=1");
    }
  } catch(e) {
    pairView={message:e.message,reason:e.reason??e.message,detail:e.detail,tools:e.tools};
  } finally {
    pairTask="";
    showPair();
  }
}
let signInView, signInBusy=false, signInError="";
const signInActions = ()=>({
  off:[tr("startup.off"),"register",tr("startup.register")],
  registered:[tr("startup.registered"),"remove",tr("startup.unregister")],
  moved:[tr("startup.moved"),"replace",tr("startup.replace")]
});
function showSignIn() {
  const panel=$("#sign-in");
  if (!panel) return;
  const view=signInView, actions=signInActions(), choice=Object.hasOwn(actions,view?.state)?actions[view.state]:null;
  const text=signInBusy?tr("loopback.checking"):(signInError && signInError()) || choice?.[0] ||
    (view ? tr("startup.unverified") : tr("midi.state.unknown"));
  panel.innerHTML=`<strong>${htmlText("startup.signIn")}</strong><span>${esc(text)}</span>
    ${choice&&!signInBusy?button("signIn:"+choice[1],choice[2],null,"mini"):""}
    ${button("signIn:refresh",tr("loopback.refresh"),"refresh","mini",signInBusy)}
    ${view?.state==="moved"?`<small>${htmlText("startup.current",{current:view.previous.join(" · ")})}</small>`:""}`;
}
async function signIn(action) {
  if (signInBusy) return;
  const view=signInView;
  if (action!=="refresh" && signInActions()[view?.state]?.[1]!==action) return;
  if (action==="replace" && !confirm(tr("startup.confirm",{current:view.previous.join(" · "),proposed:view.current.join(" · ")}))) return;
  signInBusy=true;
  signInView=null;
  signInError="";
  showSignIn();
  try {
    signInView=await api("sign-in",action==="refresh"?undefined:JSON.stringify({action,token:view.token}));
  } catch(e) {
    signInError=()=>e.error==="busy"?tr("startup.busy"):
      e.error?e.message:tr("startup.failed");
  } finally {
    signInBusy=false;
    showSignIn();
  }
}
const categories = {General:"settings",OSC:"osc",OBS:"obs",HTTP:"connect",MIDI:"midi",Keyboard:"keyboard",Diagnostics:"diagnostics"};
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
    <h3 class="rule">${htmlText("settings.startup")}</h3>
    <div id="sign-in" class="midi-line" role="status"></div>
    <p class="hint">${htmlText("settings.startupHint")}</p>
    </section>${heading("OSC")}<h3 class="rule">OSC Receive</h3>
    <div class="fields">${field(s,"receive",tr("settings.interface"),["Local Only","All Interfaces"])}${field(s,"port",tr("settings.receivePort"))}</div>
    <p class="hint">${s.receive === "Local Only" ? tr("settings.localHint") : tr("settings.allHint")}</p>
    <h3 class="rule">OSC Destination</h3>
    <div class="fields">${field(s,"ip",tr("settings.ip"))}${field(s,"destination",tr("settings.port"))}</div>
    <p class="hint">${htmlText("settings.defaultHint")}</p>
    </section>${heading("OBS")}
    ${!s.obs.enabled?`<p class="hint">${icon("info")} ${htmlText("settings.obsHint")}</p>`:""}
    ${OBS.settings(s.obs,field,icon)}
    </section>${heading("HTTP")}${HTTP.settings(draft,field,button)}
    </section>${heading("MIDI")}${midiEditor(s.midi)}
    </section>${heading("Keyboard")}
    ${field(s,"output",tr("output.allow"))}
    <p class="hint">${htmlText("output.foreground")}</p>
    <p id="output-difference" hidden></p>
    <p class="osc-hint" role="status" id="output-state">${esc(Keyboard.outputState(runtime?.keyboard?.output))}</p>
    <div class="pills">${button("releaseKeys",tr("output.release"),"keyboard","danger")}${button("refreshKeys",tr("settings.refresh"),"refresh","mini")}</div>
    <p class="hint">${htmlText("output.releaseHint")}</p>
    <p id="output-recovery" role="alert" hidden>${htmlText("output.recovery")}</p>
    </section>${heading("Diagnostics")}
    <div class="row rule">${button("connections",tr("settings.refresh"),"refresh","mini")}${button("category:MIDI",tr("settings.midiBack"),"choose","mini")}</div>
    <p class="diagnostics" id="runtime-detail"></p>
    <details id="http-diagnostics"><summary>HTTP</summary><p></p></details>
    <details id="midi-diagnostics"><summary>${htmlText("settings.midiDetails")}</summary><div></div></details>
    <details id="pair-diagnostics"><summary>${htmlText("settings.loopbackDetails")}</summary><p id="pair-detail"></p></details>
    <h3 class="rule">${icon("keyboard")} Keyboard</h3>
    <p class="hint">${htmlText("settings.keyboardHint")}</p>
    <p class="osc-hint" id="keyboard-state"></p>
    <details class="diagnostics" id="keyboard-diagnostics"><summary>${htmlText("settings.keyboardDetails")}</summary><div id="keyboard-detail"></div></details>
    <p class="hint">${htmlText("settings.monitoring")}</p>
    <p class="hint">${htmlText("settings.downgrade")}</p>
    <h3 class="rule">Logging</h3><p class="hint">${htmlText("settings.logHint")}</p>${field(s,"log",tr("settings.logLevel"),["Normal","Debug"])}</section>`;
}
function obsStatus() {
  if($("#http-health")){
    $("#http-health").textContent=HTTP.health(runtime?.http);
    HTTP.profileStatus(draft.settings.http,saved.settings.http,appliedSettings?.http,runtime?.generation===base.generation);
    $("#http-diagnostics p").textContent=HTTP.health(runtime?.http,true);
  }
  const keyboard=$("#keyboard-state");
  if(keyboard) {
    $("#runtime-detail").textContent=runtime ? tr("settings.summary",{received:runtime.received,invalid:runtime.invalid,obs:OBS.diagnostic(runtime),log:runtime.log_error || tr("settings.ok"),dropped:runtime.log_drops,generation:runtime.generation ?? tr("midi.state.pending")}) : tr("midi.state.unknown");
    keyboard.textContent=Keyboard.diagnostic(runtime?.keyboard);
    outputStatus();
  }
  midiStatus();
  if (tab === "settings" && draft) OBS.refresh(draft.settings.obs,saved.settings.obs,appliedSettings?.obs,credential,activeCredential,runtime,base);
}
function render(note) {
  closeChainPicker?.();
  closeListMenu?.();
  cancelListDrag();
  endDrag();
  for (const el of main.querySelectorAll(".settings details")) {
    const id = el.id || (el.matches(".midi-edit") && el.closest(".midi-device").id);
    if (id) folds.set(id,el.open);
  }
  bindings = [];
  $("nav").innerHTML = Object.entries(tabs).map(([id,name]) =>
    `<button data-tab="${id}" ${tab === id ? "aria-current=page" : ""}>${icon(id)}${name}</button>`).join("");
  main.innerHTML=editorMarkup();
  if (tab === "settings") {
    selectCategory(category);
    if (settingsError) {
      const {obj,field,error}=settingsError;
      const index=bindings.findIndex(b=>b.obj===obj && b.key===field);
      const input=$(`[data-field="${index}"]`);
      if (input) markError(input,error);
    }
  }
  finishRender(note);
}
function editorMarkup(){
    if(tab==="monitor")return inputs.markup();
    if(tab==="settings")return settingsEditor(draft.settings);
    const chains = tab==="chains";
    if (!draft[tab].length) {
      const hint = chains ? "empty.actions" : draft.chains.length ? "empty.triggers" : "empty.prerequisite";
      return `${sidebar()}<section><h2>${icon(tab)}${htmlText(chains?"chain.empty":"trigger.empty")}</h2><p>${htmlText(hint)}</p></section>`;
    }
    const item = current() ?? draft[tab][0];
    selected[tab] = item.id;
    const editor = chains ? chainEditor(item) : triggerEditor(item);
    return `${sidebar()}<section>${editor}</section>`;
}
function finishRender(note){
  inputs.attach();
  HTTP.attach();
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
  inputs.leave();
  if(page==="monitor")notice();
  if (page==="settings" && id) category=id;
  tab = page;
  if (id && page!=="settings") selected[tab] = id;
  if(id&&Object.hasOwn(selected,page)){
    const parent=Lists.locate(Lists.view(draft,page),id).parent;
    if(parent&&folderView.closed(page,parent))toggle(parent,false);
  }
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
    const scope = p => p ? `Loop ${position(p)}` : tr("move.outside");
    return showDialog(tr("move.scopeChange"),
      `${tr("move.reference",{before:scope(source),after:scope(parent)})}
` +
      (parent ? tr("move.destinationIndex") : tr("move.invalid")),"move.confirm",apply);
  }
  apply();
}
function moveDialog(from) {
  const source = parentPath(from);
  const levels = height(at(from));
  showDialog(tr("move.select"),tr("move.append"));
  const destination = (path,label) => {
    if (path === source || inside(path,from)) return;
    const option = document.createElement("button");
    option.textContent = label;
    option.disabled = !canInsert(from,path,at(path).actions.length,levels);
    if (option.disabled) option.textContent += tr("move.tooDeep");
    option.onclick = () => {
      dialog.close();
      move(from,path,at(path).actions.length);
    };
    $("#description").append(option);
  };
  destination("",tr("move.root"));
  for (const {action,path} of walk(current())) {
    if (action.kind === "Loop") destination(path,`Loop ${position(path)} · ${summary(action)}`);
  }
}
function addAction(parent = "") {
  showDialog(tr("chain.addAction"),"",null);
  for (const action of [osc("/",fixed()),obs(),request(),midiAction(),keyAction(),wait("500"),stop(),callChain(),loop()]) {
    const option = document.createElement("button");
    option.innerHTML = icon(action.kind) + esc(actionTitle(action));
    if (action.kind === "Loop" && depth(parent) >= maxDepth) {
      option.disabled = true;
      option.append(tr("move.maxDepth"));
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
  if(tab==="monitor")return;
  if(e.target.closest("[data-http-secret]"))return;
  if(e.target.dataset.volume){
    const card=e.target.closest(".card");
    HTTP.changed(at(card.dataset.index),null,"",e.target,render);
    updateBar();return;
  }
  if(e.target.dataset.key==="display"){
    if(!selectLayout(e.target.value)){e.target.value=Keyboard.layout.display;return;}
    redraw();
    return;
  }
  outcome="";
  if(e.target.dataset.mask){
    const a=at(e.target.closest(".card").dataset.index),mask=Number(e.target.dataset.mask);
    a.modifiers=e.target.checked?a.modifiers|mask:a.modifiers&~mask;
    render();
    cardAt(expanded).querySelector(`[data-mask="${mask}"]`)?.focus({preventScroll:true});
    return;
  }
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
  const card = e.target.closest(".card");
  if(card && obj.kind==="MIDI" && key==="message")changeMidiMessage(obj,e.target.value);
  else obj[key] = e.target.type === "checkbox" ? e.target.checked : e.target.value;
  if(tab==="settings")HTTP.profileChanged(draft.settings.http,obj,key,e.target);
  if(e.target.closest(".http-editor"))HTTP.changed(at(e.target.closest(".card").dataset.index),obj,key,e.target,render);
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
    if (i>=0) $('.midi-default select').options[i+1].text = `${i+1}. ${display(obj)}`;
    if (i>=0) document.querySelectorAll('.route [data-key="output_id"]').forEach(s=>s.options[i+1].text=`${i+1}. ${display(obj)}`);
  }
  if (obj === draft.settings.obs || obj === OBS.secret) {
    OBS.invalidate();
    obsStatus();
  }
  if(card&&obj.kind==="Keyboard"&&key==="message")Keyboard.changeOperation(obj);
  if (card && at(card.dataset.index).kind === "OBS") {
    if (key === "selected") {
      const path = card.dataset.index;
      at(parentPath(path)).actions[lastIndex(path)] = obs(obj.selected,obj);
    } else OBS.changed(at(card.dataset.index),obj,key);
  }
  if (key === "type") obj.value = ({Int32:"1",Float32:"1.0",String:"",Bool:"True"})[obj.type];
  if(e.target.matches(".chain-target")){
    // Keep the other controls (including pending input and text selection) live.
    const id=e.target.dataset.field;
    e.target.closest(".chain-field").outerHTML=chainField(obj,card?callReferences():null,id);
    if(card)card.querySelector(".detail").textContent=summary(obj);
    updateBar();
    $(`[data-field="${id}"]`).focus({preventScroll:true});
  } else if (e.target.tagName === "SELECT" || e.target.type === "checkbox") {
    const id = e.target.dataset.field;
    render();
    $(`[data-field="${id}"]`)?.focus({preventScroll:true});
  } else {
    if (tab !== "settings") $("aside").outerHTML = sidebar();
    const path = e.target.closest(".card")?.dataset.index;
    if (path) {
      const action=at(path);
      if(key==="hold_ms")card.querySelector(".hold-hint").textContent=Keyboard.holdHint(action);
      card.querySelector(".detail").textContent=summary(action);
      if (action.kind==="Wait") card.querySelector(".wait-time").textContent=waitTime(action.duration);
    }
    if (path && key === "address") cardAt(path).querySelector(".osc-hint").textContent = addressHint(obj);
    updateBar();
    midiStatus();
  }
};
function appendChains(result) {
  const next={...draft,chains:[...draft.chains],list_layout:structuredClone(draft.list_layout)};
  Lists.append(next,"chains",result.chains.slice(draft.chains.length));
  checkRequest(next,format,base,OBS.intent());
  const oldLayout=draft.list_layout;
  const before={chains:draft.chains,id:selected.chains,expanded,bindings,outcome,dirty,allowed:draft.settings.http.profiles.map(p=>p.allowed)};
  const nodes=[...main.childNodes];
  try {
    draft.chains=result.chains;
    if(next.list_layout)draft.list_layout=next.list_layout;
    for(const p of draft.settings.http.profiles)if(result.revoke?.has(p.id))p.allowed=false;
    selected.chains=result.root;
    expanded="";
    bindings=[];
    outcome="";
    main.innerHTML=editorMarkup();
    updateBar();
  } catch(e) {
    draft.chains=before.chains;
    if(oldLayout)draft.list_layout=oldLayout;else delete draft.list_layout;
    draft.settings.http.profiles.forEach((p,i)=>p.allowed=before.allowed[i]);
    selected.chains=before.id;
    ({expanded,bindings,outcome,dirty}=before);
    main.replaceChildren(...nodes);
    updateBar();
    throw e;
  }
}

let fileOperation=0, editRevision=0;
main.addEventListener("input",()=>editRevision++);
function fileAction(importing) {
  if(unresolved)return notice(()=>tr("save.verifyFirst"));
  const blocked=()=>busy||unsupported||unresolved||dragging||signInBusy||pairTask||
    OBS.probing()||Keyboard.capturing()||tab!=="chains";
  if(blocked()||$("dialog[open]"))return;
  const original=draft, generation=base, root=selected.chains, state=JSON.stringify(draft);
  const operation=++fileOperation, revision=editRevision;
  const current=()=>operation===fileOperation&&revision===editRevision&&!blocked()&&
    original===draft&&generation===base&&root===selected.chains&&state===JSON.stringify(draft);
  const start=file=>transfer({
    file,draft:original,root,version:productInfo?.version,dirty,icon,current,applied:appliedSettings?.output,
    hint:output=>outputHint({output}),add:appendChains,
    done:count=>{
      notice(()=>count?plural("file.added",count):tr("file.download"));
      if(count)main.querySelector(".list-item[aria-current]")?.focus({preventScroll:true});
    }
  });
  if(!importing)return start();
  const picker=$("#chain-file");
  picker.value="";
  picker.onchange=()=>{
    const file=picker.files[0];
    picker.value="";
    picker.onchange=null;
    if(file&&operation===fileOperation&&!$("dialog[open]"))start(file);
  };
  picker.oncancel=()=>{picker.onchange=null;};
  picker.click();
}

function addManually(collection, target,folder) {
  const item = collection === "chains" ? chain(crypto.randomUUID(),tr("name.chain")) : newTrigger(draft.chains,target);
  if (!item) return showDialog(tr("trigger.noTarget"),tr("trigger.prerequisite"));
  Lists.append(draft,collection,[item],folder);
  navigate(collection,item.id);
  const name = $('main input[type=text],main input:not([type])');
  name.focus();
  name.select();
}
main.onclick = e => {
  const target = e.target.closest("[data-action]");
  if (!target) return;
  const [action,id,position] = target.dataset.action.split(":");
  if(action==="chooseChain")return openChainPicker(target);
  if(action.startsWith("http")){
    const h=draft.settings.http,p=h.profiles[id];
    if(action==="httpSettings")return navigate("settings","HTTP");
    if(action==="httpNew"){
      h.profiles.push(HTTP.profile());render();main.querySelector(".http-profile:last-of-type [data-key=name]")?.focus();return;
    }
    if(action==="httpDelete")return showDialog(HTTP.t("プロファイルを削除","Delete profile"),p.name,"common.delete",()=>{
      HTTP.clearSecrets(p.id);h.profiles.splice(Number(id),1);render();
    });
    if(action==="httpTest")return HTTP.probe(p);
    return HTTP.action(action,id,at(target.closest(".card").dataset.index),h,render);
  }
  if (action==="category") {
    selectCategory(id);
    if (!target.dataset.category) $(`[data-category="${id}"]`).focus();
    return;
  }
  if (unresolved && (action==="pair" && id!=="refresh" || ["manualPort","choose","retryPort"].includes(action))) {
    return notice(()=>tr("save.verifyFirst"));
  }
  if (action==="pair") return managePair(id);
  if (action==="signIn") return signIn(id);
  const i = Number(id), item = tab === "settings" ? null : current();
  if (["addPort","ports","connections","register","choose","manualPort","removePort","retryPort"].includes(action)) return editMidi(action,id,position);
  switch (action) {
    case "folder":return editFolder();
    case "menu":return menu(id,target);
    case "fold":toggle(id,target.getAttribute("aria-expanded")==="true");return refreshList(id,".list-item");
    case "releaseKeys": return releaseKeys();
    case "refreshKeys": return status();
    case "import":return fileAction(true);
    case "export":return fileAction(false);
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
        if(a.kind==="HTTP Request")HTTP.setOperation(a,null);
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
        if (change.confirmation) showDialog(tr("osc.changeType"),change.confirmation,"osc.confirm",() => finish(change.apply));
        else finish(change.apply);
      });
    case "select": return navigate(tab,id);
    case "copyTrigger": {
      const copy={...structuredClone(item),id:crypto.randomUUID(),name:tr("name.copy",{name:item.name}),enabled:false};
      Lists.append(draft,"triggers",[copy]);
      return navigate("triggers",copy.id);
    }
    case "ref": return navigate("triggers",id);
    case "target": return navigate("chains",id);
    case "caller": return navigate("chains",id,position);
    case "addTrigger": return inputs.addTrigger(item.id);
    case "new": return tab==="triggers" ? inputs.addTrigger() : addManually("chains");
    case "delete":
      if (tab === "chains") {
        const sources = [
          ...refs(item.id).map(t => tr(t.enabled?"deletion.trigger":"deletion.disabledTrigger",{name:title(t,draft.triggers)})),
          ...(callReferences().get(item.id) || []).map(site => tr("deletion.chain",{callSite:callSite(site)}))
        ];
        if (sources.length) return showDialog(tr("deletion.inUse"),`${tr("deletion.references")}\n` + sources.join("\n"));
      }
      return showDialog(tr("deletion.confirm"),tr("deletion.question",{name:display(item)}),"common.delete",() => {
        Lists.remove(draft,tab,item.id);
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
      if (at(id).actions?.length) return showDialog(tr("deletion.loop"),tr("deletion.loopWarning"),"common.delete",remove);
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
let listDrag;
function showListGuides(d){
  const list=d.row.closest("aside");
  const rows=list.querySelectorAll(d.folder?".entry.folder":".entry:not(.folder)");
  d.row.classList.add("drag-source");
  d.guides=new Set();
  d.before=new Map();
  d.after=new Map();
  d.tails=new Map();
  // Share a boundary between adjacent siblings. The two gaps touching
  // the source would leave it in place, so neither gets a guide.
  function boundary(prev,next){
    if(prev===d.row||next===d.row)return;
    const guide=document.createElement("span");
    guide.className="drop-zone";
    guide.setAttribute("aria-hidden","true");
    // A folder ends after its visible children, just before the next
    // heading (or Unfiled). Item groups end at their last visible row.
    const anchor=next||(d.folder&&list.querySelector(".loose"));
    if(!anchor)guide.classList.add("list-end");
    (anchor||prev).append(guide);
    d.guides.add(guide);
    if(prev)d.after.set(prev,guide);
    if(next)d.before.set(next,guide);
  }
  let prev;
  for(const row of rows){
    if(d.folder){
      let end=row;
      while(end.nextElementSibling?.matches(".entry.child"))end=end.nextElementSibling;
      if(end!==row)d.tails.set(end,row);
    }
    if(!d.folder&&prev&&prev.nextElementSibling!==row){
      boundary(prev,null);
      prev=null;
    }
    boundary(prev,row);
    prev=row;
  }
  boundary(prev,null);
}
function clearListTarget(d){
  d.zone?.classList.remove("inside");
  d.active?.classList.remove("drop-active");
  d.active=d.zone=null;
}
function cancelListDrag(focus=false){
  const d=listDrag;
  if(!d)return;
  listDrag=null;
  cancelAnimationFrame(d.frame);
  clearListTarget(d);
  d.row.classList.remove("drag-source");
  for(const guide of d.guides)guide.remove();
  if(focus)d.row.querySelector(".list-menu")?.focus({preventScroll:true});
}
function pointList(d){
  clearListTarget(d);
  if(!d.row.isConnected||d.page!==tab||d.revision!==editRevision||busy||unsupported)return;
  const hit=document.elementFromPoint(d.x,d.y)?.closest("aside[data-list] [data-row]");
  if(!hit||hit.closest("aside")!==d.row.closest("aside"))return;
  // An expanded folder ends at its last visible child, not at the heading.
  const row=d.tails.get(hit)??hit;
  const r=row.getBoundingClientRect();
  let side=d.y<r.top+r.height/2?"before":"after";
  if(!d.folder&&row.matches(".folder,.loose"))side="inside";
  if(d.folder&&row.nextElementSibling?.matches(".entry.child"))side=hit===row?"before":"after";
  if(!Lists.move(draft,tab,d.id,row.dataset.row,side,false))return;
  d.zone=row;d.side=side;
  if(side==="inside")row.classList.add("inside");
  else{
    d.active=d[side].get(row);
    d.active?.classList.add("drop-active");
  }
}
function scrollList(now){
  const d=listDrag;
  if(!d)return;
  d.frame=0;
  const {left,right}=d.row.closest("aside")?.getBoundingClientRect()??{};
  const bottom=$("footer").getBoundingClientRect().top,edge=Math.min(72,bottom/3);
  const distance=Math.min(d.y,bottom-d.y);
  if(left==null||d.x<left||d.x>right||distance<0||distance>=edge)return;
  const speed=(d.y<edge?-1:1)*(100+660*(1-distance/edge)**2);
  if(atScrollLimit(speed))return;
  window.scrollBy(0,speed*Math.min(40,now-d.last)/1000);
  d.last=now;
  pointList(d);
  d.frame=requestAnimationFrame(scrollList);
}
document.addEventListener("dragover",e=>{
  const d=listDrag;
  if(!d)return;
  e.preventDefault();
  d.x=e.clientX;d.y=e.clientY;
  pointList(d);
  e.dataTransfer.dropEffect=d.zone?"move":"none";
  if(!d.frame){d.last=performance.now();d.frame=requestAnimationFrame(scrollList);}
});
document.addEventListener("drop",e=>{
  const d=listDrag;
  if(!d)return;
  e.preventDefault();
  const {zone,side}=d;
  d.x=e.clientX;d.y=e.clientY;pointList(d);
  const ok=zone&&zone===d.zone&&side===d.side&&e.dataTransfer.getData("application/x-chainhub-list")===d.id;
  cancelListDrag(!ok);
  if(ok)moveList(d.id,zone.dataset.row,side);
});
document.addEventListener("dragend",()=>cancelListDrag(true));
document.addEventListener("keydown",e=>{if(e.key==="Escape")cancelListDrag(true);});
document.addEventListener("dragleave",e=>{
  if(!e.relatedTarget&&listDrag){
    cancelAnimationFrame(listDrag.frame);listDrag.frame=0;
    clearListTarget(listDrag);
  }
});
main.ondragstart = e => {
  if(dragging||listDrag){e.preventDefault();return;}
  if(e.target.closest(".list-grip")){
    const row=e.target.closest("[data-row]");
    listDrag={row,page:tab,revision:editRevision,id:row.dataset.row,folder:row.matches(".folder")};
    e.dataTransfer.effectAllowed="move";
    e.dataTransfer.setData("application/x-chainhub-list",listDrag.id);
    showListGuides(listDrag);
    return;
  }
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
    const scope = parent ? `Loop ${position(parent)}` : tr("move.root");
    const slot = !length ? tr("insert.here") : !i ? tr("insert.first") : i === length ? tr("insert.last") :
      tr("insert.between",{before:position(childPath(parent,i-1)),after:position(path)});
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
  folderView.discard();
  clearInputError();
  outcome="";
  portNames.clear();
  selections.clear();
  picked.clear();
  midiNote = "";
  OBS.resetSecret();
  HTTP.clearSecrets();
  draft = structuredClone(saved);
  for (const key of Object.keys(selected)) {
    if (!draft[key].some(x => x.id === selected[key])) selected[key] = draft[key][0]?.id;
  }
  navigate(tab);
}

let noticeText=()=>"";
function notice(value = "") {
  noticeText=typeof value==="function"?value:()=>value;
  const message=noticeText();
  $("#notice").textContent = message;
  $("#notice").hidden = !message;
  if (message) window.scrollTo(0,0);
}

const diskLabels = ()=>new Map([
  ["unread",tr("disk.unread")],["validated",tr("disk.validated")],["saved",tr("disk.saved")],
  ["read failed",tr("disk.readFailed")],["read or validation failed",tr("disk.invalid")],["save failed",tr("disk.saveFailed")]
]);
let refreshHint = tr("save.copyEdits");
let statusNumber = 0, editionRequest = 0, editionTimer, lastEdition = "", productInfo;
let update={serial:0}, checking=false;
const updateChannel=typeof BroadcastChannel==="function"?new BroadcastChannel("chainhub-update"):null;
function alignUpdateTip(){
  const about=$("#about");
  if(about.dataset.tip)about.dataset.align=about.getBoundingClientRect().left<innerWidth/2?"start":"end";
}
$("#about").addEventListener("pointerenter",alignUpdateTip);
$("#about").addEventListener("focus",alignUpdateTip);
window.addEventListener("resize",alignUpdateTip);
function showUpdate(){
  const pending=checking||update.checking;
  const current=pending||update.error?null:update.current;
  const available=current?.result==="available";
  const about=$("#about");
  $("#update-badge").hidden=!available;
  if(available){
    about.dataset.tip=tr("update.tip");
    alignUpdateTip();
    about.setAttribute("aria-label","About · "+about.dataset.tip);
  }else{
    delete about.dataset.tip;
    delete about.dataset.align;
    about.removeAttribute("aria-label");
  }
  const result=$("#update-result");
  if(!result)return;
  $("#update-now").disabled=!!pending||update.error==="unconfirmed";
  const past=!pending&&!current&&update.previous;
  const record=current||past;
  const state=pending?"checking":update.error?"failed":current?.result||(past?"previous":"unchecked");
  const time=record?new Date(record.checked*1000).toLocaleString(locale,{timeZone:"Asia/Tokyo"}):"";
  const upToDate=state==="current";
  result.innerHTML=`<strong${upToDate?' class="up-to-date"':""}>${upToDate?icon("check")+" ":""}${htmlText("update."+state)}</strong>`+
    (update.error||past?`<p>${htmlText(update.error==="busy"?"update.busy":update.error==="unconfirmed"?"update.restart":"update.unknown")}</p>`:"")+
    (past&&update.error?`<strong>${htmlText("update.previous")}</strong>`:"")+
    `${htmlText(past?"update.last":"update.latest")}: ${esc(record?.latest??"—")}`+
    (record?`<p class="hint">${htmlText("update.time")} ${esc(time)} JST</p>`:"")+
    (available?`<div class="row"><a href="https://shimez.booth.pm/items/9451683" target="_blank" rel="noopener noreferrer">BOOTH ${icon("external-link")}</a>
      <a href="https://github.com/shimez/ChainHub/blob/main/CHANGELOG.md" target="_blank" rel="noopener noreferrer">${htmlText("update.notes")} ${icon("external-link")}</a></div>`:"");
}
function acceptUpdate(view){
  if(view.serial<update.serial||view.serial===update.serial&&view.checking&&!update.checking)return;
  update=view;
  showUpdate();
}
async function readUpdate(){
  try{acceptUpdate(await api("update/status"));}catch{/* Keep the last local state. */}
}
// Other pages only invalidate local state. Never trust a message as a release.
if(updateChannel)updateChannel.onmessage=readUpdate;
async function checkUpdate(reason){
  if(checking)return;
  checking=true;
  showUpdate();
  try{
    const response=api("update/check",JSON.stringify({reason}));
    updateChannel?.postMessage(null);
    acceptUpdate(await response);
  }catch{
    update={serial:update.serial,error:"failed",previous:update.current||update.previous};
  }finally{
    checking=false;
    showUpdate();
    updateChannel?.postMessage(null);
  }
}
$("#about").onclick=()=>{
  showDialog("ChainHub", "");
  $("#description").innerHTML=`<div class="product"><img src="/about.png" width="80" height="80" alt="">
    <div>${productInfo ? `<strong>${esc(productInfo.edition)}</strong>
    <div>${htmlText("about.version",{version:productInfo.version})}</div><small>${htmlText("about.commit",{commit:productInfo.revision})}</small>` : tr("about.unknown")}
    <a href="https://github.com/shimez/ChainHub" target="_blank" rel="noopener noreferrer">${htmlText("about.project")} ${icon("external-link")}</a></div></div>`+
    `<div id="update-result" role="status"></div><p class="hint">${htmlText("update.explain")}<br>${htmlText("update.privacy")}</p>`+
    `<button class="mini" id="update-now">${htmlText("update.check")}</button>`;
  $("#update-now").onclick=()=>checkUpdate("manual");
  showUpdate();
  readUpdate();
};
function midiSummary(m,settings) {
  if (m?.busy) return tr("status.midi.busy");
  if (!m) return tr("status.midi.unknown");
  if (m.isolated) return tr("status.midi.quarantined");
  if (!settings) return tr("status.midi.changed");
  if (!settings.midi.enabled) return tr("status.midi.disabled");
  if (!m.devices.length) return tr("status.midi.none");
  return m.devices.every(p=>p.state_code==="ready") ? tr("status.midi.connected") :
    tr("status.midi.disconnected");
}
let editionText=()=>{$("#edition").textContent=tr("status.editionLoading");};
function showEdition(s, rechecked = false) {
  clearTimeout(editionTimer);
  const label = $("#edition"), note = $("#trial-note");
  note.hidden = true;
  if (!s || !["Trial Edition","Full Edition"].includes(s.edition)) {
    editionText=()=>{label.textContent = lastEdition ? tr("edition.stale",{edition:lastEdition}) : tr("edition.unknown");};
    editionText();
    return;
  }
  lastEdition = `${s.version} · ${s.edition} · ${s.revision}`;
  productInfo = {version:s.version,edition:s.edition,revision:s.revision};
  editionText=()=>{label.textContent=lastEdition;};
  editionText();
  if (s.edition === "Full Edition") return;
  if (s.expired === true && s.remaining_ms === 0) {
    editionText=()=>{
      label.textContent=lastEdition+" · "+tr("trial.timeLeft");
      note.textContent=[tr(s.clock_fault?"trial.clockFault":"trial.expired"),tr("trial.restrictions")].join(locale==="ja"?"":" ");
    };
    editionText();
    note.hidden = false;
    return;
  }
  if (s.expired !== false || !Number.isSafeInteger(s.remaining_ms) || s.remaining_ms <= 0) {
    editionText=()=>{label.textContent=lastEdition+" · "+tr("trial.unavailable");};editionText();
    return;
  }
  const end = performance.now() + s.remaining_ms;
  function tick() {
    if (document.hidden) return;
    const left = end - performance.now();
    if (left <= 0) {
      if (rechecked) {editionText=()=>{label.textContent = tr("trial.refresh",{edition:lastEdition});};editionText();}
      else syncEdition(true);
      return;
    }
    const seconds = Math.ceil(left / 1000);
    const pad = n => String(n).padStart(2,"0");
    editionText=()=>{label.textContent = tr("trial.remaining",{edition:lastEdition,minutes:pad(Math.floor(seconds / 60)),seconds:pad(seconds % 60)});};
    editionText();
    editionTimer = setTimeout(tick, Math.ceil(left - (seconds - 1) * 1000));
  }
  tick();
}
// Display only. Syncing the clock must not cancel an open status dialog request.
async function syncEdition(rechecked = false) {
  const number = ++editionRequest;
  $("#edition").textContent = tr("status.editionLoading");
  $("#trial-note").hidden = true;
  const s = await api("status").catch(() => null);
  if (number === editionRequest) showEdition(s, rechecked);
}
document.addEventListener("visibilitychange", () => {
  clearTimeout(editionTimer);
  if (!document.hidden) syncEdition();
});
function outputStatus(){
  const output=runtime?.keyboard?.output;
  const d=output?.detail;
  $("#output-state").textContent=Keyboard.outputState(output);
  const applied=output?.enabled??appliedSettings?.output;
  const difference=$("#output-difference");
  difference.hidden=draft.settings.output===saved.settings.output&&saved.settings.output===applied;
  difference.textContent=difference.hidden?"":tr("output.draft",{
    draft:draft.settings.output?"On":"Off",saved:saved.settings.output?"On":"Off"
  });
  $("#output-recovery").hidden=output?.release!=="unconfirmed";
  $("#keyboard-detail").textContent=Keyboard.diagnostic(runtime?.keyboard,true)+" · "+Keyboard.outputState(output)+
    (output?` · ${tr("output.ready",{ready:output.ready?"On":"Off"})} · ${tr("status.generation",{generation:output.generation})}`:"")+
    (d?` · ${tr("output.detail",{remaining:d.remaining,attempts:d.up_attempts,request:d.request??"—",run:d.run??"—",reason:d.last_error??"—"})}`:"");
}
async function releaseKeys(){
  try{
    const result=await api("keyboard/release","{}");
    if(!result.accepted)throw new Error();
    notice(()=>tr("output.accepted"));
    for(let i=0;i<5;i++){
      const s=await status();
      if(!s)break;
      if(s.keyboard.output.release!=="releasing"){
        notice(()=>Keyboard.outputState(s.keyboard.output));
        return;
      }
      await new Promise(resolve=>setTimeout(resolve,150));
    }
    notice(()=>tr("output.recovery"));
  }catch{notice(()=>tr("output.recovery"));}
}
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
    button.classList.toggle("fault", !s.receiving || !!s.log_error || !!s.http?.suppressed);
    const reception = s.receiving ? tr("status.receiving") : tr("status.stopped");
    button.innerHTML = `${icon("osc")}${reception} <small>${esc(address)}</small>${icon("diagnostics")} ${htmlText("status.details")}`;
    const phase=describe(s.phase_detail,s.phase);
    if (details) {
      showDialog(tr("status.title"), [
      `${reception} ${address}`, s.busy ? tr("status.busy") : "",
      !s.receiving ? tr("status.receiveHelp") : "",
      pending ? tr("status.pending") : "",
      midiSummary(s.midi,settings),
      OBS.diagnostic(s),
      s.http?.suppressed ? HTTP.health(s.http) : "",
      Keyboard.diagnostic(s.keyboard),
      Keyboard.outputState(s.keyboard?.output),
      tr("status.running",{count:s.active}),
      s.log_error || s.log_drops ? tr("status.logWarning") : "",
      s.midi?.action_error ? tr("status.midiWarning") : "",
      base && s.generation !== base.generation ? tr("status.changed",{refreshHint}) : ""
      ].filter(Boolean).join("\n"));
      const more=document.createElement("details");
      more.className="diagnostics";
      more.innerHTML=`<summary>${htmlText("status.diagnostics")}</summary>`;
      more.append([
      phase, Keyboard.diagnostic(s.keyboard,true),
      `HTTP: ${HTTP.health(s.http,true)}`,
      s.midi?.action_error ? tr("status.midiAction",{reason:describe(s.midi.action_detail,s.midi.action_error)}) : "",
      tr("status.received",{received:s.received,invalid:s.invalid}),
      tr(s.log_dropping?"status.logDropping":"status.log",{state:s.log_error||tr("settings.ok"),drops:s.log_drops}),
      tr("status.disk",{result:diskLabels().get(s.disk_result) || s.disk_result}),
      s.generation ? tr("status.generation",{generation:s.generation}) : tr("status.inactive"),
      ].filter(Boolean).join("\n"));
      $("#description").append(more);
    }
    return s;
  } catch (e) {
    if (number !== statusNumber) return;
    if (edition === editionRequest) showEdition(null);
    runtime = null;
    obsStatus();
    button.textContent = tr("status.failed");
    button.classList.add("fault");
    if (details) showDialog(tr("status.failed"),e.message);
  }
}

async function load() {
  busy = true;
  outcome="";
  updateBar(tr("load.fetching"));
  try {
    // Never bind an older draft to a new revision on a partial decode failure.
    unsupported = true;
    const view = await api("config");
    if (!view.config) throw new Error(tr("load.fixFile",{reason:describe(view.disk_detail,view.disk_error)}));
    if (view.format !== format) throw new Error(tr("load.unsupported"));
    const disk = decode(view.config);
    const applied = view.applied && decode(view.applied);
    ++searchNumber;ports=null;migration=view.migration;
    unsupported = false;
    unresolved="";
    saved = disk;
    await folderView.load(saved);
    base = {generation:view.generation, revision:view.revision};
    pairView=null;pairNote="";
    appliedSettings = applied?.settings;
    appliedTriggers = applied?.triggers ?? [];
    appliedChains = applied?.chains ?? [];
    credential = view.credential;
    activeCredential = view.applied_credential;
    await status();
    pending = view.pending;
    resetDraft();
    notice(pending ? ()=>tr("load.pending") : "");
  } catch (e) {
    if (!draft) main.textContent = tr("load.retry");
    notice(()=>tr("load.failed",{reason:e.message}) + (unsupported ? `\n${tr("load.readOnly")}` : ""));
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
function inputIssue(item, key, message, names, code) {
  const issue = (field,reason,obj = item) => ({obj,field,reason});
  const port = tr("validation.port");
  const ip = tr("validation.ipv4");
  if (item.kind === "OBS") return OBS.issue(item,key);
  if(item.kind==="MIDI" && item.values) {
    const [k,part]=key.split(".");
    if(k==="output") return issue("output",tr("validation.output"));
    if(k==="hold_ms")return issue(k,tr("output.invalid"));
    if(item.values[k]) return issue(part,part==="source" ? tr("validation.insideLoop") : part==="index" ? tr("validation.argumentNumber") : tr("validation.integer",{range:sendLimits(k,item.message).join("～")}),item.values[k]);
  }
  if(item.kind==="MIDI" && key.startsWith("match.")){
    const [,k,part]=key.split(".");
    if(k==="input_id") return issue("input",tr("validation.input"));
    const c=item.conditions[k];
    if(c) return issue(part || (c.op==="range" ? "min" : "value"),tr("validation.range",{range:limits(k).join("～")}),c);
  }
  if (item === draft.settings.obs) return issue(key,key === "port" ? port : ip);
  switch (key) {
    case "name": return issue("name",tr("validation.name"));
    case "address":
    case "match.address": return issue("address",tr("validation.address"));
    case "receive.port":
    case "destination_override.port": return issue("port",port);
    case "default_destination.port": return issue("destination",port);
    case "default_destination.ip":
    case "destination_override.ip": return issue("ip",ip);
    case "actions":
      if (item.kind === "Loop") return issue("add",tr("validation.loop"));
      break;
    case "chain_id": {
      if (code==="validation.cycle") return issue("target",tr("validation.cycle"));
      if (code==="validation.depth") return issue("target",tr("validation.depth"));
      const label = item.kind === "Call Chain" ? tr("validation.called") : tr("trigger.target");
      return issue("target",item.target ? tr("validation.missingTarget",{target:label}) : tr("validation.selectTarget",{target:label}));
    }
    case "match":
      if(item.kind==="Keyboard")return {
        ...issue("key",names.length ? tr("validation.duplicateHotkey",{triggers:joinNames(names)}) : message),
        duplicate:names.length>0
      };
      if (code==="validation.duplicate_trigger") return {
        ...issue(item.kind==="MIDI" ? "message" : "address",tr("validation.duplicateTrigger",{triggers:joinNames(names)})),
        duplicate:true
      };
  }
  const arg = /^(?:match\.)?arguments\[(\d+)\]\.(.+)$/.exec(key);
  const source = /^(count|duration_ms)\.(.+)$/.exec(key);
  const value = arg ? item.args?.[arg[1]] : source && (item.count || item.duration);
  if (!value) return;
  const part = (arg || source)[2];
  const problem = (field,reason) => ({...issue(field,reason,value),argument:arg && Number(arg[1])+1});
  if (part === "index") return problem("index",tr("validation.inputArgument"));
  if (part === "source" && value.source === "Loop Index")
    return problem("source",tr("validation.loopIndex"));
  if (part !== "value" && part !== "value.value") return;
  if (item.kind === "Wait") return problem("value",tr("validation.wait"));
  if (item.kind === "Loop") return problem("value",tr("validation.count"));
  const reasons = {
    Int32:tr("validation.int32"),
    Float32:tr("validation.float32"),
    String:tr("validation.string"),
    Bool:tr("validation.bool")
  };
  if (reasons[value.type]) return problem("value",reasons[value.type]);
}

function validationError(e) {
  clearInputError();
  const names = draft.triggers.filter(t => e.related_triggers?.includes(t.id)).map(t => title(t,draft.triggers));
  const fallback = () => notice(()=>tr("validation.error",{path:e.path,reason:e.message}) + (names.length ? `
${tr("validation.related",{triggers:joinNames(names)})}` : ""));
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
      notice(()=>`Action ${position(path)} · ${e.message}`);
      const edit=cardAt(path).querySelector(`[data-action="value:${slot}"]`);
      edit.focus();
      edit.click();
      return;
    }
  }
  const issue=()=>inputIssue(item,match ? match[4] : e.path.slice(4),e.message,names,e.detail?.code);
  const problem=issue();
  if (!problem) {
    if (match) navigate(page,owner.id,path);
    else navigate("settings",e.path.startsWith("obs.")?"OBS":"OSC");
    return fallback();
  }
  navigate(page,match ? owner.id : e.path.startsWith("obs.") ? "OBS" : "OSC",path);
  const id = bindings.findIndex(b => b.obj === problem.obj && b.key === problem.field);
  const control = problem.field === "add" ? $(`[data-action="add:${path}"]`) : $(`[data-field="${id}"]`);
  if (!control) return fallback();
  notice();
  const location = [match ? title(owner,draft[page]) : "Settings"];
  if (path) location.push(`Action ${position(path)}`);
  if (problem.argument) location.push(tr("action.argument",{index:problem.argument}));
  location.push(control.getAttribute("aria-label") || control.textContent);
  const error = document.createElement("p");
  error.id = "input-error";
  error.className = "call-error";
  error.setAttribute("role","alert");
  if (problem.duplicate) error.dataset.duplicate = "";
  error.localize=()=>{
    if(problem.argument)location[location.length-2]=tr("action.argument",{index:problem.argument});
    location[location.length-1]=control.getAttribute("aria-label")||control.textContent;
    error.textContent=location.join(" · ")+(locale==="ja"?"：":": ")+(issue()?.reason??problem.reason);
  };
  error.localize();
  if (!match) settingsError={...problem,error};
  markError(control,error);
  control.scrollIntoView({block:"center"});
}
function markError(control,error) {
  control.closest(".card,section").classList.add("invalid");
  control.setAttribute("aria-invalid","true");
  control.setAttribute("aria-describedby",error.id);
  (control.closest(".args,.fields,.osc-address,.param-grid") || control.closest("label") || control).after(error);
}

async function submit(retry,confirmed) {
  if (busy || unresolved || unsupported) return;
  outcome="";
  clearInputError();
  busy = true;
  updateBar(retry ? tr("save.applying") : tr("save.validating"));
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
      const document=encode(draft);
      change = {format,base,config:HTTP.envelope(draft,document)};
      const review=await api("config/validate",JSON.stringify({...change,secret:OBS.intent()}));
      if(!await HTTP.confirm(draft,review))return;
      change.config=HTTP.envelope(draft,document,review);
      if(confirmed)change.confirm_keyboard=true;
      updateBar(tr("save.saving"));
    }
    let result;
    sentPassword = !retry && OBS.secret.action === "replace";
    try {
      const sent=retry ? api("config/reapply",JSON.stringify({format,base,confirm_keyboard:confirmed})) : OBS.post("config/apply",change,api);
      if(!retry){HTTP.clearSecrets();change=null;}
      result=await sent;
      if (result.error!==null || result.saved!==!retry || !Number.isSafeInteger(result.applied_generation)) throw new Error(tr("save.noResponse"));
    } catch (e) {
      if (!e.error || e.error === "outcome_unknown") {
        unresolved=retry ? "save.applyUnknown" : "save.unknown";
        notice(()=>tr("save.noRetry",{outcome:tr(unresolved),refreshHint}));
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
      unresolved=retry ? "save.applyUnknown" : "save.unknown";
      notice(()=>tr("save.unconfirmed",{outcome:tr(unresolved),refreshHint}));
      return;
    }
    if (result.saved) {
      {
        draft.settings.midi=published.settings.midi;
        draft.settings.keyboard=published.settings.keyboard;
        draft.settings.http=published.settings.http;
        ++searchNumber; ports=null; migration=false;
      }
      if(published.list_layout)draft.list_layout=published.list_layout;
      else delete draft.list_layout;
      saved = structuredClone(draft);
      base.revision = result.revision;
      await folderView.saved(saved,base.revision);
      if (OBS.secret.action !== "keep") credential = OBS.secret.action === "replace" ? "set" : "unset";
      OBS.resetSecret();
    }
    pending = result.applied_generation === null;
    pairView=null;pairNote="";
    midiNote = "";
    picked.clear();
    if (pending) {
      outcome=retry ? "save.failedApply" : "save.savedApplyFailed";
      selections.clear();
      notice(()=>tr("save.fixApply",{outcome:retry ? tr("save.reapplyFailed") : tr("save.partial"),reason:result.message}));
    } else {
      base.generation = result.applied_generation;
      appliedSettings = saved.settings;
      appliedTriggers = saved.triggers;
      appliedChains = saved.chains;
      activeCredential = credential;
      notice();
      selections.clear();
      outcome = retry ? "save.applied" : "save.success";
    }
    render();
  } catch (e) {
    switch (e.error) {
      case "validation":
        if(e.path?.startsWith("list_layout")){
          const [,page,index]=/^list_layout\.(chains|triggers)(?:\.folders\[(\d+)\])?/.exec(e.path)??[];
          if(page)navigate(page);
          notice(()=>`${tabs[page]??e.path} ${index!=null?"#"+(+index+1):""} · ${e.path}: ${e.message}`);
          break;
        }
        if(e.path?.startsWith("http")){navigate("settings","HTTP");notice(()=>HTTP.t("HTTPのURL、認証情報、送信許可、MIDI入力の自動識別を確認してください。","Check HTTP URL, credentials, permissions and automatic MIDI identification."));}
        else if (e.path?.startsWith("midi")) {navigate("settings","MIDI");notice(()=>`${e.path}：${e.message}`);}
        else if (e.path) validationError(e); else notice(()=>tr("save.inputError",{reason:e.message}));
        break;
      case "conflict": unresolved="save.conflict";notice(()=>tr("save.noOverwrite",{refreshHint})); break;
      case "selection": navigate("settings","MIDI");notice(()=>e.message);break;
      case "busy": notice(()=>tr("save.busy")); break;
      case "save": outcome="save.failed";notice(()=>tr("save.failedReason",{reason:e.message})); break;
      case "read": notice(()=>tr("save.readFailed",{reason:e.message})); break;
      default: notice(()=>tr("save.operationFailed",{reason:e.message}));
    }
  } finally {
    if (sentPassword && OBS.secret.action === "replace") {const prior=noticeText;notice(()=>tr("save.secretCleared",{notice:prior()}));}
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
  updateBar(tr("save.inspecting"));
  try {
    const view=await api("config");
    if (!view.config || view.format!==format || typeof view.pending!=="boolean" ||
        typeof view.revision!=="string" || !Number.isSafeInteger(view.generation)) throw new Error();
    showDialog(tr("save.inspect"),[
      tr("save.disk",{result:view.revision===base.revision?tr("save.unchanged"):tr("save.changed")}),
      tr("save.generation",{previous:base.generation??tr("save.none"),current:view.generation??tr("save.none")}),
      view.pending?tr("save.pending"):tr("save.matches"),
      tr("save.unresolved"),refreshHint
    ].join("\n"));
  } catch {
    showDialog(tr("save.inspectFailed"),tr("save.preserved"));
  } finally { busy=false;updateBar(); }
};
$("#refresh").onclick = () => dirty || unresolved ?
  showDialog(tr("save.fetch"),tr("save.fetchWarning"),"save.fetchShort",load) : load();
$("#discard").onclick = () => showDialog(tr("save.discard"),tr("save.discardWarning"),"common.discard",() => {
  notice();
  load();
});
function staticLabels(){
  $("nav").setAttribute("aria-label",tr("header.navigation"));
  $("#status").title=tr("header.statusHint");
$("#refresh").innerHTML=icon("refresh")+tr("save.fetch");
$("#save").innerHTML = icon("save") + tr("save.commit");
$("#discard").innerHTML=icon("discard")+tr("save.discard");
$("#retry").innerHTML=icon("reapply")+tr("save.reapplySaved");
$("#inspect").innerHTML=icon("refresh")+tr("save.inspect");
$("dialog [value=cancel]").innerHTML=icon("close")+tr("dialog.cancel");
}
new ResizeObserver(([entry])=>{
  document.documentElement.style.setProperty("--bar-height",`${entry.target.offsetHeight+16}px`);
}).observe($("footer"));
function applyWarning() {
  const m = appliedSettings?.midi;
  const next=(pending && !dirty ? saved : draft).settings.midi;
  const manual = m?.enabled && ["inputs","outputs"].some(k=>m[k].some(d=>d.binding.kind==="manual" &&
    (!next.enabled || !next[k].some(x=>x.id===d.id && x.binding.kind==="manual"))));
  const usesPair=actions=>actions.some(a=>a.kind==="MIDI"&&a.message==="note_on_off"||a.kind==="Loop"&&usesPair(a.actions));
  const extension=draft.list_layout||draft.chains.some(c=>usesPair(c.actions));
  return tr("save.stopWarning") +
    (extension?`\n${L("フォルダ・独自の表示順・MIDI Note On → Off を含む設定は1.5.1で読み込めません。旧版へ戻す場合に備え、変更前の設定と関連ファイルを別の場所に退避してください。","ChainHub 1.5.1 cannot load folders, custom list order or MIDI Note On → Off. Keep a separate copy of the previous configuration and related files to restore that version.")}`:"")+
    (manual ? `\n${tr("save.disconnectWarning")}` : "");
}
function confirmApply(retry){
  const candidate=()=>JSON.stringify([base,retry?saved:draft,OBS.intent()]);
  const snapshot=candidate(),model=retry?saved:draft;
  const {enabling,network,compatibility,warnings}=Keyboard.applyNotices(model,saved,appliedSettings);
  showDialog(tr(retry?"save.reapplySaved":"save.confirm"),applyWarning(),retry?"save.reapply":"save.commit",()=>{
    if(snapshot!==candidate())return notice(()=>tr("output.changed"));
    submit(retry,enabling);
  });
  const description=$("#description");
  if(network)warnings.add(tr("output.network"));
  if(enabling||network){
    const block=document.createElement("div");
    block.className="apply-keys";
    if(enabling)block.innerHTML=`<strong>${htmlText("output.permission")}</strong>${htmlText("output.confirm")}`;
    for(const warning of warnings){
      block.insertAdjacentHTML("beforeend",`<div class="apply-risk">${icon("warning")}<span>${esc(warning)}</span></div>`);
    }
    description.append(block);
  }
  if(enabling){
    const ok=$("dialog [value=ok]");
    description.querySelector(".apply-keys").insertAdjacentHTML("beforeend",
      `<label class="choice"><input type="checkbox">${htmlText("output.allow")}</label>`);
    ok.disabled=true;
    description.querySelector("input").onchange=e=>ok.disabled=!e.target.checked;
  }
  if(compatibility){
    description.insertAdjacentHTML("beforeend",`<div class="apply-compat"><strong>${icon("warning")}${htmlText("output.compatTitle")}</strong>${htmlText("output.compat")}</div>`);
  }
}
$("#save").onclick = () => confirmApply(false);
$("#retry").onclick = () => confirmApply(true);
window.addEventListener("beforeunload", e => {
  if (dirty || busy) {
    e.preventDefault();
    e.returnValue = true;
  }
});
// Use the same templates to compute labels, without replacing the live form,
// serializing inputs, dispatching events or re-running navigation handlers.
function translateTree(live,translated){
  if(live.nodeType!==translated.nodeType||live.nodeName!==translated.nodeName)return;
  if(live.nodeType===Node.TEXT_NODE){
    if(live.data!==translated.data)live.data=translated.data;
    return;
  }
  if(live.matches("svg,textarea,input[type=password]"))return;
  for(const name of ["title","aria-label","placeholder","aria-description","alt"]){
    if(translated.hasAttribute(name))live.setAttribute(name,translated.getAttribute(name));
  }
  if(live.matches(".route-info"))live.dataset.view=translated.dataset.view;
  const nodes=[...live.childNodes].filter(n=>n.id!=="input-error"&&n.type!=="password");
  translated.childNodes.forEach((child,i)=>{if(nodes[i])translateTree(nodes[i],child);});
}
function redraw(){
  closeChainPicker?.();
  const anchor=[...main.querySelectorAll(".card,.settings h3,.midi-device")].find(n=>{
    const r=n.getBoundingClientRect();
    return r.bottom>0&&r.top<innerHeight;
  });
  const scroll=[...main.querySelectorAll("*")].filter(n=>n.scrollTop||n.scrollLeft).map(n=>[n,n.scrollTop,n.scrollLeft]);
  const top=anchor?.getBoundingClientRect().top;
  staticLabels();
  showUpdate();
  refreshHint=tr("save.copyEdits");
  refreshChoices();
  editionText();
  OBS.localizePassword();
  $("#notice").textContent=noticeText();
  if(runtime){
    const status=$("#status"),address=status.querySelector("small")?.textContent||"";
    status.innerHTML=icon("osc")+htmlText(runtime.receiving?"status.receiving":"status.stopped")+` <small>${esc(address)}</small>`+icon("diagnostics")+" "+htmlText("status.details");
  }else $("#status").textContent=tr("status.failed");
  if(!draft){main.textContent=tr("load.retry");updateBar();return;}
  inputs.localize();
  if(tab==="monitor"){render();return;}
  const target=document.createElement("main"), original=bindings;
  try{
    translationRoot=target;
    bindings=[];
    target.innerHTML=editorMarkup();
    midiStatus();
    showPair();
    showSignIn();
  }finally{translationRoot=null;bindings=original;}
  translateTree(main,target);
  if(tab==="settings")obsStatus();
  for(const select of main.querySelectorAll('select[data-key="display"]'))select.value=Keyboard.layout.display;
  if(tab==="settings"){
    $("#runtime-detail").textContent=runtime?tr("settings.summary",{received:runtime.received,invalid:runtime.invalid,obs:OBS.diagnostic(runtime),log:runtime.log_error||tr("settings.ok"),dropped:runtime.log_drops,generation:runtime.generation??tr("midi.state.pending")}):tr("midi.state.unknown");
    $("#keyboard-state").textContent=Keyboard.diagnostic(runtime?.keyboard);
    outputStatus();
    OBS.refresh(draft.settings.obs,saved.settings.obs,appliedSettings?.obs,credential,activeCredential,runtime,base);
  }
  $("#input-error")?.localize?.();
  updateBar();
  requestAnimationFrame(()=>{
    for(const [n,y,x] of scroll)if(n.isConnected){n.scrollTop=y;n.scrollLeft=x;}
    if(anchor?.isConnected)window.scrollBy(0,anchor.getBoundingClientRect().top-top);
  });
}
const inputs=inputTools({
  icon,updateBar,notice,addManually:(target,folder)=>addManually("triggers",target,folder),
  context:()=>({base,draft,target:selected.chains,appliedSettings,appliedChains,blocked:busy||unsupported||!!unresolved}),
  insert(item,folder){
    Lists.append(draft,"triggers",[item],folder);
    navigate("triggers",item.id);
    const similar=draft.triggers.filter(t=>t!==item&&t.kind===item.kind&&(
      t.kind==="OSC"?oscOverlap(t,item):t.kind==="Keyboard"?Keyboard.combination(t)===Keyboard.combination(item):
      t.input===item.input&&t.message===item.message&&Object.entries(item.conditions).every(([k,c])=>{
        const other=t.conditions[k];
        return c.op==="any"||other.op==="any"||(other.op==="exact"?+other.value===+c.value:+other.min<=+c.value&&+c.value<=+other.max);
      })));
    notice(()=>tr("im.draft")+(similar.length?" "+tr("im.overlap",{name:display(similar[0])}):""));
  }
});
function oscOverlap(t,item){
  if(t.address!==item.address)return false;
  if(t.mode==="Address Only")return true;
  return t.args.length===item.args.length&&t.args.every(({type,value},i)=>{
    const other=item.args[i];
    if(type!==other.type)return false;
    if(type==="Float32")return Math.fround(value)===Math.fround(other.value);
    if(type==="Int32")return Number(value)===Number(other.value);
    return value===other.value;
  });
}
const selectLayout=mount(icon,()=>busy||dragging||listDrag||signInBusy||pairTask||OBS.probing()||Keyboard.capturing(),redraw);
staticLabels();
$("#status").textContent=tr("header.loading");
$("#edition").textContent=tr("edition.unknown");
main.textContent=tr("header.configLoading");
load().then(()=>checkUpdate("open"));
