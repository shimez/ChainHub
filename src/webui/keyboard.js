import {tr, htmlText} from "./i18n.js";
import {keyboardApi} from "./config.js";

const series=(n,f)=>Array.from({length:n},(_,i)=>f(i));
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
    <p tabindex="0" class="osc-hint" role="status">${htmlText("keyboard.pausing")}</p>
    <div class="row"><button class="primary" disabled>${htmlText("keyboard.useDraft")}</button><button class="plain">${htmlText("dialog.cancel")}</button></div>`;
  const pad=box.querySelector("[role=status]");
  const [ok,cancel]=box.querySelectorAll("button");
  const until=performance.now()+29500;
  let lease,held,choice,closed=false,aborted=false;
  const attempt=++serial;
  const send=async data=>{
    ++pendingCapture;
    try{return await keyboardApi("keyboard/capture",JSON.stringify(data));}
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
    pad.onkeydown=pad.onkeyup=null;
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
    pad.textContent=tr("keyboard.instructions");
    pad.focus();
    pad.onblur=()=>{if(!choice&&!closed)abort();};
    pad.onkeydown=e=>{
      if(!valid())return abort();
      if(held||choice||e.repeat||["Shift","Control","Alt"].includes(e.key))return;
      const next=candidate(e);
      if(!next){pad.textContent=tr("keyboard.unsupported");return;}
      held={code:e.code,next};
      pad.textContent=tr("keyboard.release");
    };
    pad.onkeyup=e=>{
      if(!held||held.code!==e.code||!valid())return;
      choice=held.next;
      held=null;
      pad.textContent=combination(choice);
      ok.disabled=false;
    };
  }catch(e){
    abort();
    notice(tr("keyboard.captureFailed",{reason:e.message}));
  }
}
let serial=0;
let pendingCapture=0;
export const capturing=()=>pendingCapture>0;
