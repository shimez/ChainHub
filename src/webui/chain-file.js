import {readChain,writeChain,parseWire,encode,obsChoices,sendVoices,fixed} from "./config.js";
import {tr,plural,escapeText as esc,locale} from "./i18n.js";
import {outputSummary,shortcut} from "./keyboard.js";
import {publicValues} from "./http-catalog.js";

const limit=524288, utf8=new TextEncoder(), format="chainhub.action-chains";
const size=text=>utf8.encode(text).byteLength;
const fail=(key,path="")=>{throw new FileError(key,path);};
class FileError extends Error {
  constructor(key,path) {
    super(tr(key)+(path?`\n${path}`:""));
  }
}
const controls=/[\u0000-\u001f\u007f-\u009f\u061c\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/gu;
const visible=s=>s.replace(controls,c=>`\\u${c.charCodeAt(0).toString(16).padStart(4,"0")}`);
export function filename(name) {
  let stem=name.replace(controls,"_").replace(/[<>:"/\\|?*]/g,"_").replace(/[. ]+$/,"").slice(0,80)
    .replace(/[\ud800-\udbff]$/,"").replace(/[. ]+$/,"");
  if(!stem.trim() || /^(?:con|prn|aux|nul|conin\$|conout\$|(?:com|lpt)[0-9¹²³]) *(?:\.|$)/i.test(stem))
    stem="Action-Chain";
  return stem+".chainhub.json";
}

function* walk(c,prefix="") {
  for(const [i,a] of c.actions.entries()){
    const position=prefix+(i+1);
    yield [a,position];
    if(a.kind==="Loop")yield* walk(a,position+".");
  }
}

// Reserve unresolved references too: adding a definition must never repair
// an unrelated, incomplete Call or Trigger in the existing draft.
function allocator(draft,extra=[]) {
  const m=draft.settings.midi;
  const reserved=new Set([...extra,m.default_output_id]);
  for(const p of draft.settings.http?.profiles??[])reserved.add(p.id);
  for(const d of [...m.inputs,...m.outputs]) {
    reserved.add(d.id);
    reserved.add(d.route?.output_id);
  }
  for(const t of draft.triggers){reserved.add(t.id);reserved.add(t.target);reserved.add(t.input);}
  for(const c of draft.chains){
    reserved.add(c.id);
    for(const [a] of walk(c)){
      if(a.kind==="Call Chain")reserved.add(a.target);
      if(a.kind==="MIDI")reserved.add(a.output);
      if(a.kind==="HTTP Request")reserved.add(a.profile);
    }
  }
  return ()=>{
    for(let i=0;i<16;i++){
      const id=crypto.randomUUID();
      if(!reserved.has(id)){reserved.add(id);return id;}
    }
    fail("file.id");
  };
}

const text=(ja,en)=>locale==="ja"?ja:en;
function* parameters(a){
  for(const q of a.query)yield [q.name,q.value];
  function* visit(n,path){
    if(n.value)yield [path,n.value];
    for(const [i,c] of (n.children??[]).entries())yield* visit(c,`${path}.${c.name??i}`);
  }
  if(a.bodyKind==="json")yield* visit(a.body,"JSON");
  if(a.bodyKind==="text")yield ["Body",a.body];
}
export function portable(draft,root,version,share=()=>false) {
  if(!version)fail("file.version");
  const byId=new Map(draft.chains.map(c=>[c.id,c]));
  if(byId.size!==draft.chains.length)fail("file.id");
  const next=allocator(draft), ids=new Map([[root,next()]]), slots=new Map(), chains=[];
  let format_version=1;
  const profiles=new Map();
  // Map iteration includes newly discovered definitions, even for shared DAGs.
  for(const [id,local] of ids){
    const c=byId.get(id);
    if(!c)fail("file.call");
    const copy=structuredClone(c);
    copy.id=local;
    for(const [a,pos] of walk(copy)){
      if(a.kind==="Keyboard")format_version=Math.max(format_version,2);
      if(a.kind==="MIDI"&&a.message==="note_on_off")format_version=4;
      if(a.kind==="OBS"&&a.stop===false)format_version=Math.max(format_version,3);
      const where=`#${chains.length+1} · Action ${pos}`;
      if(a.kind==="HTTP Request"){
        format_version=Math.max(format_version,3);
        const p=draft.settings.http.profiles.find(x=>x.id===a.profile);
        if(!p||a.invalidVolume||a.invalidParameter)fail("file.invalid",where);
        if(!profiles.has(p.id))profiles.set(p.id,{id:next(),name:String.fromCharCode(65+profiles.size),auth_kind:p.authKind});
        a.profile=profiles.get(p.id).id;
        const catalog=publicValues(a);
        for(const [name,v] of parameters(a)){
          if(v.source!=="Fixed Value"||v.type!=="String")continue;
          if(catalog.has(v))continue;
          const value=v.value.trim();
          const local=/^file:|^\/|^.:|\\/i.test(value);
          if(local||!share(where,name,v.value))v.rebind=local?"local_file":"text";
        }
      }
      if(a.kind==="Call Chain"){
        if(!byId.has(a.target))fail("file.call",where);
        if(!ids.has(a.target))ids.set(a.target,next());
        a.target=ids.get(a.target);
      }
      if(a.kind==="MIDI" && a.output){
        const device=draft.settings.midi.outputs.find(d=>d.id===a.output);
        if(!device)fail("file.output",where);
        if(!slots.has(a.output))slots.set(a.output,{id:next(),name:device.name});
        a.output=slots.get(a.output).id;
      }
    }
    chains.push(writeChain(copy));
  }
  return {format,format_version,product_version:version,root_chain_id:ids.get(root),
    chains,midi_outputs:[...slots.values()],...(format_version>=3?{http_profiles:[...profiles.values()]}:{})};
}

function same(x,y) {
  if(Object.is(x,y))return true;
  if(!x||!y||typeof x!=="object"||typeof y!=="object"||Array.isArray(x)!==Array.isArray(y))return false;
  const keys=Object.keys(x);
  return keys.length===Object.keys(y).length && keys.every(k=>Object.hasOwn(y,k)&&same(x[k],y[k]));
}

// Only call on the successful response of the authenticated inspector.
export function checkedModel(wire) {
  const v3=wire?.format_version>=3;
  if(wire?.format!==format||![1,2,3,4].includes(wire.format_version)||Object.keys(wire).length!==(v3?7:6)||v3&&!Array.isArray(wire.http_profiles)||
      typeof wire.product_version!=="string"||!Array.isArray(wire.midi_outputs)||
      !wire.chains?.some(c=>c.id===wire.root_chain_id))fail("file.response");
  const chains=wire.chains.map(readChain);
  const hasKeys=chains.some(c=>Array.from(walk(c)).some(([a])=>a.kind==="Keyboard"));
  const needsV3=chains.some(c=>Array.from(walk(c)).some(([a])=>a.kind==="HTTP Request"||a.kind==="OBS"&&a.stop===false));
  const needsV4=chains.some(c=>Array.from(walk(c)).some(([a])=>a.kind==="MIDI"&&a.message==="note_on_off"));
  if(wire.format_version!==(needsV4?4:needsV3?3:hasKeys?2:1))fail("file.response");
  if(!same(wire.chains,parseWire(JSON.stringify(chains.map(writeChain)))))fail("decode.precision");
  return {chains,root:wire.root_chain_id,slots:wire.midi_outputs,profiles:wire.http_profiles??[]};
}

function location(path) {
  const m=/^chains\[(\d+)\]/.exec(path);
  if(!m)return "";
  const pos=Array.from(path.matchAll(/\.actions\[(\d+)\]/g),x=>Number(x[1])+1);
  return `#${Number(m[1])+1}`+(pos.length?` · Action ${pos.join(".")}`:"");
}
const errors=new Map([
  ["format","file.format"],["format_version","file.format"],["missing_call","file.call"],
  ["cycle","file.cycle"],["busy","file.busy"],["timeout","file.network"],["receive","file.network"],
  ...["size","normalized_size"].map(k=>[k,"file.size"]),
  ...["chains","actions","outputs","json_depth","values","string_size","loop_depth","call_depth"].map(k=>[k,"file.limit"]),
  ...["utf8","json","duplicate_key"].map(k=>[k,"file.json"])
]);
export async function inspectFile(bytes,signal) {
  if(bytes.byteLength>limit)fail("file.size");
  const response=await fetch("/api/chain-file/inspect",{
    method:"POST",body:bytes,signal:AbortSignal.any([signal,AbortSignal.timeout(12000)]),
    headers:{"X-ChainHub-Layout":"layout_v1","X-ChainHub-Pair":"pair_v1","X-ChainHub-HTTP":"http_v1","X-ChainHub-Keyboard":"keyboard_v2","Content-Type":"application/json",Authorization:`Bearer ${sessionStorage.getItem("chainhub-session")}`},
    credentials:"omit",redirect:"error",cache:"no-store"
  });
  if([401,403].includes(response.status))fail("api.authentication");
  if(response.status===413)fail("file.size");
  if(response.headers.get("X-ChainHub-Pair")!=="pair_v1")fail("api.format");
  if(response.headers.get("X-ChainHub-Layout")!=="layout_v1")fail("api.format");
  if(response.headers.get("X-ChainHub-HTTP")!=="http_v1")fail("api.format");
  if(response.headers.get("X-ChainHub-Keyboard")!=="keyboard_v2")fail("api.keyboardSupport");
  if(response.status!==200){
    const e=await response.json().catch(()=>null);
    if(e?.error!=="chain_file")fail("file.network");
    fail(errors.get(e.code)??"file.invalid",location(e.path||""));
  }
  const data=await response.arrayBuffer();
  if(data.byteLength>limit || response.headers.get("content-type")!=="application/json")fail("file.response");
  try {
    return {data,model:checkedModel(parseWire(new TextDecoder("utf-8",{fatal:true}).decode(data)))};
  }catch(e){if(e instanceof FileError)throw e;fail("file.response");}
}

export function namesFor(chains,existing) {
  const used=new Set(existing.map(c=>c.name.trim()));
  const original=new Set(chains.map(c=>c.name.trim()));
  return chains.map(({name},i)=>{
    let result=name;
    if(used.has(name.trim())){
      let n=2;
      do {result=`${name.trim()} (${n++})`;}while(used.has(result)||original.has(result));
    }
    if(size(result)>16384)fail("file.renamed",`#${i+1}`);
    used.add(result.trim());
    return result;
  });
}
function output(midi,key) {
  if(key===undefined)return;
  return midi.outputs.find(d=>d.id===(key||midi.default_output_id));
}
export function prepare(draft,model,names,picks,http=new Map(),values=[]) {
  const {chains,slots,root}=model;
  const next=allocator(draft,[...chains,...slots,...model.profiles??[]].map(c=>c.id));
  const revoke=new Set();
  let param=0;
  const ids=new Map(chains.map(c=>[c.id,next()]));
  const additions=structuredClone(chains);
  for(const [i,c] of additions.entries()){
    c.id=ids.get(c.id);
    c.name=names[i];
    const original=walk(chains[i]);
    for(const [a] of walk(c)){
      const [before]=original.next().value;
      if(a.kind==="HTTP Request"){
        const id=http.get(a.profile);
        if(!draft.settings.http.profiles.some(p=>p.id===id))fail("file.invalid");
        revoke.add(id);a.profile=id;
        for(const [,v] of parameters(a))if(v.rebind){
          const value=values[param++];
          if(!validReplacement(v.rebind,value))fail("file.invalid");
          delete v.rebind;Object.assign(v,fixed("String",value));
        }
      }
      if(a.kind==="Call Chain"){
        if(!ids.has(a.target))fail("file.call");
        a.target=ids.get(a.target);
        if(a.target!==ids.get(before.target))fail("file.call");
      }
      if(a.kind==="MIDI"){
        const key=before.output?picks.get(before.output):"";
        if(!output(draft.settings.midi,key))fail("file.output");
        a.output=key;
      }
    }
  }
  const merged=draft.chains.concat(additions);
  return {chains:merged,root:ids.get(root),revoke};
}
const validReplacement=(kind,v)=>typeof v==="string"&&!!v.trim()&&(kind!=="local_file"||/^file:\/\/\/[a-z]:\/[^\\?#\s]+$/i.test(v));
export function checkRequest(draft,format,base,secret) {
  const request={format,base,config:encode(draft),secret};
  if(size(JSON.stringify(request))>2097152)fail("api.size");
}

const safe=value=>`<bdi>${esc(visible(String(value)))}</bdi>`;
const list=(label,items)=>items.length?
  `<details><summary>${esc(label)} · ${items.length}</summary><ul>${items.map(x=>`<li>${x}</li>`).join("")}</ul></details>`:"";
const warn=text=>`<p class="file-warning">${esc(text)}</p>`;

function inventory(model) {
  const slots=new Map(model.slots.map(s=>[s.id,[]])), overrides=new Map(), obs=[], args=[], stops=[];
  const numbers=new Map(model.chains.map((c,i)=>[c.id,i+1])), actions=[];
  let variableLoop=false;
  let oscDefault=0;
  slots.set("",[]);
  for(const [i,c] of model.chains.entries()){
    for(const [a,pos] of walk(c)){
      const where=`#${i+1} · ${pos}`;
      const detail=a.kind==="Call Chain"?` → #${numbers.get(a.target)}`:
        a.kind==="OSC"?` · ${safe(a.address)}`:
        a.kind==="MIDI"?` · ${sendVoices[a.message][0]}${a.message==="note_on_off"?` · ${a.hold_ms} ms`:""}`:
        a.kind==="Wait"&&a.duration.source==="Fixed Value"?` · ${safe(a.duration.value)} ms`:
        a.kind==="Loop"&&a.count.source==="Fixed Value"?` × ${safe(a.count.value)}`:"";
      actions.push(`${where} · ${esc(a.kind==="Stop All Chains"?tr("chain.stopOthers"):a.kind)}${detail}`);
      function source(v,type,field) {
        if(v.source!=="Input Argument")return;
        const from=v.convert?.from??type;
        const spec=v.convert?`${from} → ${v.convert.to}`:from;
        args.push({index:v.index,value:`${safe(tr("action.argument",{index:v.index}))} · ${esc(spec)} — ${where} · ${esc(field)}`});
      }
      switch(a.kind){
        case "Wait":source(a.duration,"Int32","Wait");break;
        case "Loop":
          variableLoop ||= a.count.source!=="Fixed Value";
          source(a.count,"Int32","Loop");break;
        case "Stop All Chains":stops.push(where);break;
        case "MIDI":
          slots.get(a.output).push(where);
          for(const [k,v] of Object.entries(a.values))source(v,"Int32",`MIDI ${tr("midi.field."+k)}`);
          break;
        case "OSC":
          if(a.override){
            const key=`${a.ip}:${a.port}`;
            if(!overrides.has(key))overrides.set(key,[]);
            overrides.get(key).push(where);
          }else oscDefault++;
          a.args.forEach((v,k)=>source(v,"Int32 / Float32 / String / Bool",`OSC ${k+1}`));
          break;
        case "OBS": {
          const choice=obsChoices[a.selected];
          const target=a.scene_item_id!==undefined?`${a.scene_name} · ID ${a.scene_item_id}`:
            (a.input_name??a.scene_name)?.value;
          const dynamic=(a.muted??a.enabled)?.source==="Input Argument";
          const label=dynamic?(a.muted?tr("file.mute"):tr("obs.operation.item",{
            container:tr("obs.operation."+choice.params.container_type),operation:tr("file.visibility")
          })):choice.label;
          const db=a.volume_db?.source==="Fixed Value"?` · ${safe(a.volume_db.value)} dB`:"";
          obs.push(`${where} · ${esc(label)}${target?` · ${safe(target)}`:""}${db}`);
          for(const [k,type] of Object.entries(choice.sources))source(a[k],type,`OBS ${label}`);
          break;
        }
      }
    }
  }
  args.sort((a,b)=>a.index.length-b.index.length || a.index.localeCompare(b.index));
  return {slots,overrides,obs,args,oscDefault,stops,actions,variableLoop};
}

function preview(model,names,importing,midi,dirty,applied,outputDraft) {
  const info=inventory(model), {slots,overrides,obs,args,oscDefault,stops}=info;
  const lines=model.chains.map((c,i)=>`#${i+1}　${safe(c.name)}${names[i]!==c.name?` → <strong>${safe(names[i])}</strong>`:""}`);
  const root=model.chains.findIndex(c=>c.id===model.root);
  const defaultDevice=output(midi,"");
  let html=`<small>${tr("file.root")} · ${plural("file.total",lines.length)}</small>
    <div class="file-root">${lines[root]}</div>`;
  const deps=lines.filter((_,i)=>i!==root);
  if(deps.length)html+=`<div class="hint">${tr("file.children")}</div><div class="file-names">${deps.map(s=>`<div>${s}</div>`).join("")}</div>`;
  if(!importing)html+=`<p>${safe(filename(names[root]))}</p>`;
  html+=list("Actions",info.actions);
  const keys=[];
  for(const [i,c] of model.chains.entries())for(const [a,pos] of walk(c)){
    if(a.kind!=="Keyboard")continue;
    const notes=[];
    if(a.message==="key_down")notes.push(tr("output.down"));
    if(a.message==="key_down_up"&&Number(a.hold_ms)>=60000)notes.push(tr("output.long"));
    if(shortcut(a))notes.push(shortcut(a));
    if(a.message==="release_all")notes.push(tr("output.releaseHint"));
    keys.push(`<div>#${i+1} · ${pos} · ${esc(outputSummary(a))} ${esc(notes.join(" "))}</div>`);
  }
  if(keys.length){
    html+=`<h3>Keyboard · ${keys.length}</h3>`+keys.join("")+warn(tr("output.caution"));
    if(importing)html+=`<label class="choice"><input type="checkbox" class="file-ack file-keys">${esc(tr("file.keys",{applied:applied==null?"?":applied?"On":"Off",draft:outputDraft?"On":"Off"}))}</label>`;
  }
  if(info.variableLoop)html+=warn(tr("file.variableLoop"));
  if(!importing && dirty)html+=warn(tr("file.unsaved"));
  if(slots.get("").length) {
    html+=`<h3>MIDI · ${tr("action.defaultOutput")}</h3>${plural("file.uses",slots.get("").length)}`;
    if(importing && defaultDevice)html+=` → ${safe(defaultDevice.name)}`;
    if(!defaultDevice)html+=warn(tr(importing?"file.defaultMissing":"file.noDefault"));
  }
  if(model.slots.length){
    html+=`<h3>${tr(importing?"file.assign":"file.ports")}</h3>`;
    const options=importing?`<option value="">${tr("file.choose")}</option>
      <option value="default" ${defaultDevice?"":"disabled"}>${tr("action.defaultOutput")}${defaultDevice?" · "+esc(visible(defaultDevice.name)):""}</option>`+
      midi.outputs.map((d,i)=>`<option value="${i}">#${i+1} · ${esc(visible(d.name))}</option>`).join(""):"";
    for(const [i,s] of model.slots.entries()){
      const sites=slots.get(s.id);
      html+=`<div class="file-slot"><label>${i+1}. ${safe(s.name)}
        ${importing?`<select data-slot="${i}">${options}</select>`:""}</label>
        <details><summary>${plural("file.uses",sites.length)}</summary>${sites.join(" / ")}</details></div>`;
    }
    if(importing&&!midi.outputs.length)html+=warn(tr("midi.send.addOutput"));
  }
  if(importing)html+='<div class="file-state" role="status"></div>';
  if(oscDefault)html+=`<p class="hint">${tr("file.oscDefault")}</p>`;
  if(overrides.size){
    html+=`<h3>OSC · ${esc(tr("osc.override"))}</h3>`;
    for(const [dest,uses] of overrides)html+=`<details><summary>${safe(dest)} · ${plural("file.uses",uses.length)}</summary>${uses.join(" / ")}</details>`;
    if(importing)html+=`<label class="choice"><input type="checkbox" class="file-ack">${tr("file.ack")}</label>`;
  }
  if(obs.length)html+=list(tr("file.obs"),obs);
  if(args.length)html+=list(tr("file.arguments"),args.map(a=>a.value));
  if(stops.length)html+=warn(tr("file.stop",{sites:stops.join(" / ")}));
  return {html:html+`<p class="hint">${tr(importing?"file.apply":"file.private")}</p>`,needsDefault:!!slots.get("").length};
}

function download(data,name) {
  const a=document.createElement("a");
  const url=URL.createObjectURL(new Blob([data],{type:"application/json"}));
  const release=()=>{
    URL.revokeObjectURL(url);
    window.removeEventListener("pagehide",release);
  };
  try {
    a.href=url;
    a.download=filename(name);
    a.click();
  } finally {
    window.addEventListener("pagehide",release,{once:true});
    setTimeout(release,1000);
  }
}

// Each operation owns its modal and its signal. Closing it invalidates even
// an in-flight File.arrayBuffer() that the browser cannot abort.
export async function transferV2({file,draft,root,version,dirty,icon,current,hint,add,done,applied}) {
  const importing=!!file, controller=new AbortController(), {signal}=controller;
  const modal=document.createElement("dialog");
  modal.className="chain-file";
  modal.setAttribute("aria-labelledby","file-title");
  const verb=importing?"import":"export";
  modal.innerHTML=`<h2 id="file-title" tabindex="-1">${icon(verb)}${tr("file."+verb)}</h2>
    <div class="file-content" tabindex="0">${tr("file.checking")}</div>
    <div class="row"><button class="push file-cancel">${icon("close")}${tr("dialog.cancel")}</button>
    <button class="primary file-ok" hidden>${icon(importing?"add":"export")}${tr(importing?"file.add":"file.export")}</button></div>`;
  const q=s=>modal.querySelector(s), body=q(".file-content"), ok=q(".file-ok"), cancel=q(".file-cancel");
  const close=()=>{
    controller.abort();
    modal.close();
    modal.remove();
  };
  modal.oncancel=e=>{e.preventDefault();close();};
  cancel.onclick=close;
  function check() {
    if(!modal.open || signal.aborted || !current())fail("file.changed");
  }
  function error(e) {
    if(!modal.open)return;
    ok.hidden=true;
    ok.onclick=null;
    q("h2").textContent=tr(importing?"file.importFailed":"file.exportFailed");
    body.textContent=(e instanceof FileError?e.message:
      e instanceof TypeError||e?.name==="TimeoutError"?tr("file.network"):tr("file.invalid"))+
      (importing?"\n"+tr("file.unchanged"):"");
    body.setAttribute("role","alert");
    cancel.textContent=tr("dialog.close");
    cancel.focus();
  }
  document.body.append(modal);
  modal.showModal();
  q("h2").focus();
  try {
    check();
    if(file?.size>limit)fail("file.size");
    const strings=[];
    const wire=importing?null:portable(draft,root,version,(site,name,value)=>{strings.push({site,name,value});return false;});
    const bytes=importing?await file.arrayBuffer():utf8.encode(JSON.stringify(wire));
    check();
    const {data,model}=await inspectFile(bytes,signal);
    check();
    const names=importing?namesFor(model.chains,draft.chains):model.chains.map(c=>c.name);
    const midi=draft.settings.midi;
    const {html,needsDefault}=preview(model,names,importing,midi,dirty,applied,draft.settings.output);
    body.innerHTML=html;
    const http=new Map(),profiles=draft.settings.http?.profiles??[];
    let extra="";
    for(const [i,s] of model.profiles.entries()){
      extra+=`<h3>HTTP · ${safe(s.name)} (${safe(s.auth_kind)})</h3>`;
      if(importing)extra+=`<label>${text("接続先を再割当","Assign destination")}<select data-profile-slot="${i}"><option value="">${text("プロファイルを選択","Choose a profile")}</option>${profiles.map(p=>`<option value="${esc(p.id)}">${esc(p.name)} · ${esc(p.origin)} · ${esc(p.authKind)}</option>`).join("")}</select></label>`;
    }
    for(const [i,c] of model.chains.entries())for(const [a,pos] of walk(c)){
      if(a.stop===false)extra+=warn(`#${i+1} · ${pos} ${a.kind} · ${text("通常失敗時も続行","Continue on failure")}`);
      if(a.kind!=="HTTP Request")continue;
      const slot=model.profiles.find(x=>x.id===a.profile);
      extra+=`<p>#${i+1} · ${pos} · ${safe(slot.name)} → ${safe(a.method)} ${safe(a.path)}</p>`;
      for(const h of a.headers)extra+=`<div>${safe(h.name)}: ${safe(h.value)}</div>`;
      for(const [key,v] of parameters(a)){
        const name=v.rebind==="local_file"?text("ローカルファイルURI","Local file URI"):text("再入力","Re-enter");
        if(v.rebind)extra+=importing?`<label>${safe(key)} · ${name}<input data-rebind="${v.rebind}" autocomplete="off" required></label>`:
          `<p>${safe(key)} · ${name} (${text("除外","Excluded")})</p>`;
        else extra+=`<div>${safe(key)} · ${safe(v.source==="Fixed Value"?v.value:v.source)}</div>`;
      }
    }
    if(!importing&&strings.length){
      extra+=warn(text("入力した文字列は既定で除外します。公開できる値だけ選んでください。","Entered strings are excluded by default. Select only public values."));
      for(const [i,s] of strings.entries())extra+=`<label class="choice"><input type="checkbox" data-share="${i}">${safe(s.site)} · ${safe(s.name)}: ${safe(s.value)}</label>`;
    }
    if(model.profiles.length)extra+=`<label class="choice"><input type="checkbox" class="file-ack">${text(
      importing?"接続先と操作を確認しました。割当先は未許可になります。":"共有するパス・ヘッダー・値に秘密情報がないことを確認しました。",
      importing?"I reviewed the destinations and operations. Assigned profiles will lose permission.":"I checked that the shared paths, headers and values contain no secrets.")}</label>`;
    body.insertAdjacentHTML("beforeend",extra);
    ok.hidden=false;
    const picks=new Map();
    function update() {
      ok.disabled=!!q(".file-ack:not(:checked)");
      if(!importing)return;
      http.clear();
      for(const el of body.querySelectorAll("[data-profile-slot]"))if(el.value)http.set(model.profiles[el.dataset.profileSlot].id,el.value);
      ok.disabled||=http.size!==model.profiles.length||[...body.querySelectorAll("[data-rebind]")].some(el=>!validReplacement(el.dataset.rebind,el.value));
      picks.clear();
      for(const el of body.querySelectorAll("select[data-slot]")){
        if(!el.value)continue;
        const key=el.value==="default"?"":midi.outputs[Number(el.value)]?.id;
        if(output(midi,key))picks.set(model.slots[el.dataset.slot].id,key);
      }
      const targets=[...picks.values()];
      if(needsDefault)targets.push("");
      const ids=targets.map(k=>output(midi,k)?.id).filter(Boolean);
      const notes=new Set(ids.map(id=>`#${midi.outputs.findIndex(d=>d.id===id)+1} · ${hint(id)}`));
      if(ids.length!==new Set(ids).size)notes.add(tr("file.shared"));
      if(picks.size!==model.slots.length)notes.add(tr("file.required"));
      q(".file-state").textContent=[...notes].join("\n");
      ok.disabled||=picks.size!==model.slots.length || ids.length!==targets.length;
    }
    body.oninput=e=>{
      if(e.target.matches("[data-share],[data-profile-slot],[data-rebind]"))for(const x of body.querySelectorAll(".file-ack"))x.checked=false;
      update();
    };
    body.onchange=update;
    update();
    ok.onclick=async()=>{
      try {
        check();
        update();
        if(ok.disabled)return;
        ok.disabled=true;
        if(importing)add(prepare(draft,model,names,picks,http,[...body.querySelectorAll("[data-rebind]")].map(el=>el.value)));
        else {
          let output=data;
          if(q("[data-share]:checked")){
            let i=0;
            const reviewed=portable(draft,root,version,()=>q(`[data-share="${i++}"]`).checked);
            body.inert=true;
            output=(await inspectFile(utf8.encode(JSON.stringify(reviewed)),signal)).data;
            check();
          }
          download(output,model.chains.find(c=>c.id===model.root).name);
        }
        close();
        done(importing?model.chains.length:0);
      }catch(e){error(e);}
    };
  }catch(e){error(e);}
}
