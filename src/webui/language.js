import {locale,preferred,setLocale,tr,escapeText} from "./i18n.js";

let etag, problem="", saving=false, composing=false;
let manualLayout, lastField="language";
export const layout={
  get display(){return manualLayout??(locale==="ja"?"JIS":"ASCII");},
  set display(value){if(["JIS","ASCII"].includes(value))manualLayout=value;}
};
async function request(body,ms=3000) {
  const r=await fetch("/api/ui/language",{
    method:body?"POST":"GET",body:body&&JSON.stringify(body),
    headers:{Authorization:`Bearer ${sessionStorage.getItem("chainhub-session")}`,"Content-Type":"application/json"},
    credentials:"omit",cache:"no-store",redirect:"error",signal:AbortSignal.timeout(ms)
  });
  return response(r);
}
async function response(r){
  const data=await r.json();
  if(!r.ok) throw Object.assign(new Error(),{code:data.error});
  if(data.layout!==undefined&&!["JIS","ASCII"].includes(data.layout))throw Error();
  if(!(data.language===null&&data.etag===null&&data.layout===undefined)&&
     !((["ja","en"].includes(data.language)||(data.language===null&&data.layout))&&typeof data.etag==="string"&&/^[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}$/.test(data.etag))) throw Error();
  return data;
}
async function read(ms) {
  const state=await request(undefined,ms);
  etag=state.etag;
  return state;
}
export async function initialize(initial) {
  setLocale(preferred(navigator));
  try {
    const {language:saved,etag:tag,layout:selected}=await response(await initial);
    manualLayout=selected;
    etag=tag;
    if(saved)setLocale(saved);
  } catch(e) {problem=e.code==="storage_invalid"?"storageInvalid":"readFailed";}
}
export function mount(icon,blocked,redraw) {
  const q=s=>document.querySelector(s), button=q("#lang"), menu=q("#opts"), note=q("#language-note");
  const choices=[...menu.querySelectorAll("button")],retry=note.querySelector("button");
  function toggle(open){
    menu.hidden=!open;
    button.setAttribute("aria-expanded",String(open));
  }
  function paint(){
    document.documentElement.lang=locale;
    document.title=tr("header.title");
    const language=tr(`language.${locale}`);
    button.innerHTML=icon("language")+`<span lang="${locale}">${escapeText(language)}</span>`+icon("expand");
    button.setAttribute("aria-label",tr("language.optionLabel",{language}));
    for(const b of choices)b.setAttribute("aria-pressed",String(b.dataset.l===locale));
    note.hidden=!problem;
    note.querySelector("span").textContent=problem?tr(`language.${problem}`):"";
    retry.hidden=!["unknown","writeFailed","readFailed","conflict"].includes(problem);
    retry.textContent=tr(problem==="writeFailed"?"language.retry":"language.check");
    retry.disabled=saving;
    button.setAttribute("aria-disabled",String(saving));
  }
  async function persist(check=false){
    const previous=etag, field=lastField, value=field==="layout"?manualLayout:locale;
    saving=true;
    paint();
    try {
      if(check||etag===undefined) {
        const current=await read();
        problem=current[field]===value?"":"conflict";
      } else {
        const saved=await request({[field]:value,etag});
        if(saved[field]!==value||saved.etag===previous)throw Error();
        etag=saved.etag;
        problem="";
      }
    } catch(e) {
      if(e.code==="storage_invalid") problem="storageInvalid";
      else if(e.code==="unavailable"&&!check&&etag!==undefined)problem="writeFailed";
      else {
        const conflict=e.code==="conflict";
        etag=undefined;
        problem=conflict?"conflict":"unknown";
        if(!check)try {
          const current=await read();
          if(!conflict&&current[field]===value&&etag!==previous)problem="";
        } catch { /* Keep indeterminate. Never retry a write automatically. */ }
      }
    } finally {saving=false;paint();}
  }
  const locked=()=>saving||composing||blocked()||!!q("dialog[open]");
  let previous;
  button.onpointerdown=()=>{
    const el=document.activeElement;
    previous=el?.closest("main")?el:null;
  };
  button.onkeydown=()=>{previous=null;};
  button.onclick=()=>{
    if(locked()){
      toggle(false);
      button.title=tr("language.deferred");
      return;
    }
    button.removeAttribute("title");
    toggle(menu.hidden);
    if(!menu.hidden)choices.find(b=>b.dataset.l===locale).focus();
  };
  retry.onclick=()=>{if(!locked())persist(problem!=="writeFailed");};
  for(const b of choices)b.onclick=e=>{
    toggle(false);
    if(locked())return;
    button.focus({preventScroll:true});
    setLocale(b.dataset.l);
    lastField="language";
    paint();
    redraw();
    if(e.detail&&previous?.isConnected)previous.focus({preventScroll:true});
    previous=null;
    persist();
  };
  document.addEventListener("compositionstart",()=>{composing=true;toggle(false);});
  document.addEventListener("compositionend",()=>{composing=false;});
  document.addEventListener("keydown",e=>{
    if(menu.hidden)return;
    if(e.key==="Escape"){toggle(false);button.focus();}
    if(["ArrowDown","ArrowUp"].includes(e.key)){
      e.preventDefault();choices.find(b=>b!==document.activeElement).focus();
    }
  });
  for(const event of ["pointerdown","focusin"])document.addEventListener(event,e=>{
    if(!e.target.closest("#language"))toggle(false);
  });
  paint();
  return value=>{
    if(locked())return false;
    layout.display=value;
    lastField="layout";
    persist();
    return true;
  };
}
