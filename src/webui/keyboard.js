import {tr, htmlText} from "./i18n.js";
import {outputApi,validHold} from "./config.js";
import {layout} from "./language.js";
export {layout};

const series=(n,f)=>Array.from({length:n},(_,i)=>f(i));
const media={233:"Volume Up",234:"Volume Down",226:"Mute",205:"Play/Pause",181:"Next",182:"Previous",183:"Stop"};
const names={};
function block(start,labels){labels.forEach((s,i)=>names[start+i]=s);}
block(4,Array.from("ABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890"));
block(40,["Enter","Esc","Backspace","Tab","Space","-",["^","="],["@","["],["[","]"],"US Backslash",["]","Non-US #"],";",[":","'"]]);
block(54,[",",".","/"]);
block(58,series(11,i=>`F${i+1}`));
block(73,["Insert","Home","Page Up","Delete","End","Page Down","Right","Left","Down","Up"]);
block(84,["KP /","KP *","KP -","KP +","KP Enter",...series(10,i=>`KP ${(i+1)%10}`),"KP Decimal"]);
names[101]="Menu";
block(104,series(12,i=>`F${i+13}`));
const masks=["L Ctrl","L Shift","L Alt","L Win","R Ctrl","R Shift","R Alt","R Win"];
const operations=["key_down","key_up","key_down_up","consumer","release_all"];
export function changeOperation(a){
  if(!a.message.startsWith("key_"))a.usage="104";
  if(a.message!=="consumer")a.consumer="233";
  if(!["key_down","key_down_up"].includes(a.message))a.modifiers=0;
  if(a.message!=="key_down_up")a.hold_ms="0";
}
export function shortcut(a){
  if(!["key_down","key_down_up"].includes(a.message))return "";
  const m=a.modifiers|(a.modifiers>>4),u=Number(a.usage);
  if(((m&8)&&[15,24].includes(u))||((m&5)===5&&u===76))return tr("output.blocked");
  if(m&8)return tr("output.win");
  if(((m&4)&&[43,61].includes(u))||((m&5)&&u===41))return tr("output.system");
  return "";
}
export function applyNotices(model,saved,applied){
  const enabling=model.settings.output&&(!saved.settings.output||!applied?.output);
  const network=model.settings.output&&model.settings.receive==="All Interfaces"&&
    (enabling||saved.settings.receive==="Local Only"||applied?.receive==="Local Only");
  const has=actions=>actions.some(a=>a.kind==="Keyboard"||a.kind==="Loop"&&has(a.actions));
  const incompatible=m=>m.settings.output||m.chains.some(c=>has(c.actions));
  const compatibility=incompatible(model)&&!incompatible(saved);
  const warnings=new Set();
  function collect(actions){
    for(const a of actions){
      if(a.kind==="Loop")collect(a.actions);
      if(a.kind==="Keyboard"){
        const warning=shortcut(a);
        if(warning)warnings.add(warning);
      }
    }
  }
  if(enabling)for(const c of model.chains)collect(c.actions);
  return {enabling,network,compatibility,warnings};
}
const labelFor=u=>Array.isArray(names[u])?names[u][Number(layout.display==="ASCII")]:names[u];
export function outputSummary(a){
  const op=tr("output."+a.message);
  if(a.message==="release_all")return op;
  if(a.message==="consumer")return `${op} · ${media[a.consumer]}`;
  const mods=a.message==="key_up"?[]:masks.filter((_,i)=>a.modifiers&(1<<i));
  return `${op} · ${[...mods,labelFor(a.usage)].join(" + ")}${a.message==="key_down_up"?` · ${a.hold_ms} ms`:""}`;
}
export function holdHint(a){
  return !validHold(a.hold_ms)?tr("output.invalid"):Number(a.hold_ms)>=60000?tr("output.long"):"";
}
export function editor(a,field){
  const op=a.message, tap=op==="key_down_up",mods=tap||op==="key_down";
  let html=field(a,"message",tr("output.operation"),operations.map(op=>[op,tr("output."+op)]));
  if(op==="release_all")return html+`<p>${htmlText("output.releaseHint")}</p>`;
  if(op==="consumer")html+=field(a,"consumer","Consumer",Object.entries(media));
  else html+=`<div class="fields">${field(layout,"display",tr("output.layout"),["JIS","ASCII"])}
    ${field(a,"usage",tr("keyboard.mainKey"),Object.keys(names).map(u=>[u,`${labelFor(u)} · ${u}`]))}</div>`;
  if(mods)html+=`<div class="pills">${masks.map((m,i)=>`<label class="choice"><input type="checkbox" data-mask="${1<<i}" ${a.modifiers&(1<<i)?"checked":""}>${m}</label>`).join("")}</div>`;
  if(tap)html+=field(a,"hold_ms",tr("output.hold"),null,false,'inputmode="numeric"')+`<p class="hold-hint" role="status">${holdHint(a)}</p>`;
  if(op==="key_down")html+=`<p>${htmlText("output.down")}</p>`;
  if(shortcut(a))html+=`<p role="alert">${shortcut(a)}</p>`;
  return html;
}
export function outputState(o){
  if(!o)return tr("keyboard.unknown");
  const state={idle:"output.idle",releasing:"output.releasing",released:"output.released",unconfirmed:"output.unconfirmed"};
  const key=o.release==="unconfirmed"||o.release==="releasing"?state[o.release]:
    o.held?"output.held":state[o.release];
  return tr("output.state",{enabled:o.enabled?"On":"Off",held:o.held,state:tr(key||"common.unknown")});
}
export const keys=[
  ...series(26,i=>String.fromCharCode(65+i)),...series(10,i=>`Digit${i}`),
  ...series(24,i=>`F${i+1}`).filter(k=>k!=="F12"),
  ...series(10,i=>`Num${i}`),"NumAdd","NumSubtract","NumMultiply","NumDivide","NumDecimal",
  "Space","Tab","Enter","Backspace","Escape","Left","Right","Up","Down","Home","End",
  "PageUp","PageDown","Insert","Delete"
];
export const modifiers=["ctrl","alt","shift"];
export const label=m=>m[0].toUpperCase()+m.slice(1);
export const combination=t=>[...t.modifiers.map(label),t.key].join(" + ");
export function reserved(key,mods) {
  const alt=mods.includes("alt"),ctrl=mods.includes("ctrl");
  return (key==="Delete"&&ctrl&&alt)||(key==="Tab"&&alt)||(key==="Escape"&&(ctrl||alt));
}
const num={Add:"+",Subtract:"-",Multiply:"*",Divide:"/",Decimal:"."};
export function candidate(e) {
  if(e.metaKey||e.isComposing||e.repeat||e.getModifierState?.("AltGraph")) return;
  const {code,key}=e;
  const mods=modifiers.filter(m=>e[m+"Key"]);
  let main;
  if(/^Key[A-Z]$/.test(code)&&code.slice(3)===key.toUpperCase()) main=code.slice(3);
  else if(/^Digit\d$/.test(code)&&code.slice(5)===key) main=code;
  else if(code.startsWith("Numpad")){
    const tail=code.slice(6);
    if(tail==="Enter"&&key==="Enter") main="Enter";
    else if(/^\d$/.test(tail)&&key===tail || num[tail]===key) main="Num"+tail;
  } else if(code==="Space"&&key===" ") main="Space";
  else if(code===key) main=code.replace(/^Arrow/,"");
  if(keys.includes(main)&&!reserved(main,mods)) return {key:main,modifiers:mods};
}

export function diagnostic(k,details=false) {
  const states={off:tr("keyboard.off"),empty:tr("keyboard.empty"),synchronizing:tr("keyboard.synchronizing"),
    registered:tr("keyboard.registered"),
    registering:tr("keyboard.capturing"),unavailable:tr("keyboard.unavailable"),
    release_unconfirmed:tr("keyboard.releasePending")};
  if (!k) return tr("keyboard.unknown");
  const label=tr("keyboard.status",{state:states[k.state]??tr("common.unknown")});
  return details ? tr("keyboard.details",{status:label,count:k.count,saturated:k.saturated}) :
    label+(k.saturated ? ` ${tr("keyboard.drops")}` : "");
}

// No key data crosses this boundary. The server owns the single pause lease.
export async function capture(generation,apply,notice){
  const box=document.createElement("dialog");
  box.innerHTML=`<h2>${htmlText("keyboard.captureTitle")}</h2>
    <p class="hint">${htmlText("keyboard.captureWarning")}</p>
    <p tabindex="-1" class="osc-hint" role="status">${htmlText("keyboard.pausing")}</p>
    <button class="arm" disabled>${htmlText("output.arm")}</button>
    <div class="row"><button class="primary" disabled>${htmlText("keyboard.useDraft")}</button><button class="plain">${htmlText("dialog.cancel")}</button></div>`;
  const pad=box.querySelector("[role=status]");
  const [arm,ok,cancel]=box.querySelectorAll("button");
  const until=performance.now()+29500;
  let lease,held,choice,closed=false,aborted=false;
  const attempt=++serial;
  const send=async data=>{
    ++pendingCapture;
    try{return await outputApi("keyboard/capture",JSON.stringify(data));}
    finally{--pendingCapture;}
  };
  const valid=()=>attempt===serial&&!aborted&&performance.now()<until&&document.hasFocus()&&!document.hidden;
  const dismiss=()=>{box.close();box.remove();};
  const abort=()=>{aborted=true;if(closed)dismiss();else finish(false);};
  const timer=setTimeout(abort,29500);
  const listeners=new AbortController();
  for(const type of ["blur","pagehide","offline"])window.addEventListener(type,abort,{signal:listeners.signal});
  document.addEventListener("visibilitychange",abort,{signal:listeners.signal});
  async function finish(confirm){
    if(closed)return;
    closed=true;
    ok.disabled=true;
    arm.onclick=arm.onkeyup=pad.onkeydown=pad.onkeyup=null;
    pad.textContent=tr("keyboard.finishing");
    if(!confirm)dismiss();
    try {
      if(lease){
        const result=await send({action:"end",token:lease});
        if(confirm&&result.ended&&choice&&valid())apply(choice);
      }
    } catch {
      notice(tr("keyboard.ended"));
    } finally {
      if(confirm)dismiss();
      clearTimeout(timer);
      listeners.abort();
    }
  }
  document.body.append(box);
  box.showModal();
  cancel.onclick=abort;
  box.oncancel=abort;
  ok.onclick=()=>finish(true);
  try{
    const result=await send({action:"begin",generation});
    if(closed){await send({action:"end",token:result.token});return;}
    lease=result.token;
    if(!valid())return abort();
    arm.disabled=false;
    pad.textContent=tr("output.arm");
    arm.focus();
    const start=()=>{
      if(!valid()||closed)return abort();
      arm.hidden=true;
      pad.textContent=tr("keyboard.instructions");
      pad.focus();
      listen(performance.now());
    };
    // Wait for a separate gesture after grant, including the activation key's Up.
    arm.onclick=e=>{if(e.detail>0)start();};
    arm.onkeyup=e=>{if(e.key==="Enter"||e.key===" "){e.preventDefault();start();}};
  }catch(e){
    abort();
    notice(tr("keyboard.captureFailed",{reason:e.message}));
  }
  function listen(armed){
    pad.onblur=()=>{if(!choice&&!closed)abort();};
    pad.onkeydown=e=>{
      if(!valid())return abort();
      if(e.timeStamp<=armed||e.isTrusted===false||held||choice||e.repeat||["Shift","Control","Alt"].includes(e.key))return;
      const next=candidate(e);
      if(!next){pad.textContent=tr("keyboard.unsupported");return;}
      held={code:e.code,next};
      pad.textContent=tr("keyboard.release");
    };
    pad.onkeyup=e=>{
      if(e.timeStamp<=armed||e.isTrusted===false||!held||held.code!==e.code||!valid())return;
      choice=held.next;
      held=null;
      pad.textContent=combination(choice);
      ok.disabled=false;
    };
  }
}
let serial=0;
let pendingCapture=0;
export const capturing=()=>pendingCapture>0;
