import {tr,locale,escapeText as esc} from "./i18n.js";
import {httpApi as api,trigger,midiMatch,voices,readValue} from "./config.js";
import {keys,modifiers,reserved} from "./keyboard.js";
import {monitorView} from "./monitor.js";

const t=(key,args)=>tr(`im.${key}`,args);
const now=()=>performance.now();
const send=body=>api("inputs/session",JSON.stringify(body));
const names={osc:"OSC",midi:"MIDI",keyboard:"Keyboard"};
const mods=bits=>modifiers.filter((_,i)=>bits&(1<<i));
const safe=s=>String(s).replace(/[\x00-\x1f\x7f-\x9f\u2028-\u202e\u2066-\u2069]/g,c=>
  ({'\n':'\\n','\r':'\\r','\t':'\\t'})[c]??`\\u${c.charCodeAt(0).toString(16).padStart(4,"0")}`);
const time=ms=>{
  const d=new Date(ms);
  return [d.getHours(),d.getMinutes(),d.getSeconds()].map(x=>String(x).padStart(2,"0")).join(":")+"."+String(d.getMilliseconds()).padStart(3,"0");
};
const keyText=r=>[...["Ctrl","Alt","Shift","Win"].filter((_,i)=>r.modifiers&(1<<i)),r.key]
  .filter((s,i,a)=>a.indexOf(s)===i).join(" + ");
function message(r,learn){
  if(r.kind==="keyboard")return keyText(r)+(learn?"":r.down?" ↓":" ↑");
  if(r.kind==="osc"){
    const args=r.arguments?.map(a=>`${learn?readValue(a).type:a.type} ${JSON.stringify(a.value)}`);
    if(learn&&!args?.length)return `${r.address} · ()`;
    return [r.address,...args??[],r.truncated?t("short"):""].filter(Boolean).join(" · ");
  }
  if(r.message==="system")return "System · "+r.bytes.map(n=>n.toString(16).toUpperCase().padStart(2,"0")).join(" ");
  const [title,...fields]=voices[r.message];
  return [`Ch ${r.channel}`,title,...fields.map(k=>{
    const n=k==="note"||k==="controller"?r.number:learn?"Any":r.value;
    return `${tr("midi.field."+k)} ${n}`;
  })].join(" · ");
}
export function validTriggerSource(source,ctx){
  return source.draft===ctx.draft && source.base===ctx.base && source.target===ctx.target &&
    ctx.draft.chains.some(c=>c.id===source.target);
}
export function newTrigger(chains,target){
  if(!target||!chains.some(chain=>chain.id===target))return null;
  return trigger(crypto.randomUUID(),tr("name.trigger"),"/",target);
}
export function learned(c,chains,target){
  const initial=newTrigger(chains,target);
  if(!initial)throw Error();
  if(c.kind==="osc"&&c.address?.startsWith("/")&&!c.truncated&&Array.isArray(c.arguments)){
    const args=c.arguments.map(a=>{
      const v=a.value;
      if(!(a.type==="int32"&&Number.isInteger(v)&&v>=-2147483648&&v<=2147483647||
          a.type==="float32"&&Number.isFinite(v)&&Number.isFinite(Math.fround(v))||
          a.type==="string"&&typeof v==="string"&&!v.includes("\0")||
          a.type==="bool"&&typeof v==="boolean"))throw Error();
      return readValue(a);
    });
    return {...initial,address:c.address,mode:"Exact Match",args};
  }
  const {id,name,enabled}=initial;
  const item={id,name,enabled,target,kind:names[c.kind]};
  if(c.kind==="keyboard"){
    const m=mods(c.modifiers);
    if(keys.includes(c.key)&&c.modifiers>=0&&c.modifiers<8&&!reserved(c.key,m))return {...item,key:c.key,modifiers:m};
  }
  if(c.kind==="midi"&&Object.hasOwn(voices,c.message)){
    const conditions=midiMatch(c.message);
    for(const key of ["channel","note","controller"])if(conditions[key])
      conditions[key]={op:"exact",value:String(key==="channel"?c.channel:c.number)};
    return {...item,input:c.port,message:c.message,conditions};
  }
  throw Error();
}

export function inputTools({icon,context,insert,addManually,updateBar,notice}){
  const banner=document.querySelector("#input-status");
  const dialog=document.createElement("dialog");
  dialog.className="im im-learn";
  dialog.setAttribute("aria-labelledby","im-title");
  document.body.append(dialog);
  let owner=null,publicState=null,watchId=0,watchTimer,readyUntil=0;
  const view=monitorView({icon,time,safe,keyText,start,change,leave,copy});
  const current=s=>owner===s&&!document.hidden;
  const endpoint=()=>api("inputs/status");
  function announce(){
    const p=publicState;
    const text=[
      p?.starts_paused&&!dialog.open?t("warning"):p?.mode==="monitor"&&!owner?t("other"):"",
      p?.osc==="error"?t("error"):p?.osc==="resync"?t("resync"):now()<readyUntil?t("ready"):""
    ].filter(Boolean).join(" ");
    if(banner.textContent!==text)banner.textContent=text;
    banner.hidden=!text;
  }
  function publish(p){
    if(p?.osc==="ready"&&["error","resync"].includes(publicState?.osc))readyUntil=now()+3000;
    publicState=p;
    view.foreign(!!p?.active&&!owner);
    announce();
  }
  async function watch(){
    const id=++watchId;
    clearTimeout(watchTimer);
    if(document.hidden)return;
    try{
      const p=await endpoint();
      if(id!==watchId)return;
      publish(p);
      const s=owner;
      if(s?.phase==="live"&&s.lease.session!==p.base)stop(s,"stale");
    }catch{
      if(id===watchId&&owner&&!owner.learn)stop(owner,"failed");
      else if(id===watchId&&publicState?.active)banner.textContent=t("failed");
    }finally{
      if(id===watchId&&!document.hidden)watchTimer=setTimeout(watch,publicState?.osc==="resync"?300:1800);
    }
  }
  const ports=()=>context().appliedSettings?.midi.inputs??[];
  const source=r=>r.kind==="osc"?r.peer:r.kind==="keyboard"?t("local"):
    `${ports().findIndex(p=>p.id===r.port)+1}. ${r.name}`;
  const btn=(id,key,symbol,cls="")=>`<button type="button" data-im="${id}" class="${cls}">${icon(symbol)}${t(key)}</button>`;
  function fields(learn){
    return `<div class="fields">
      <label>${t("type")}<select data-im="type"><option value="all">${t(learn?"auto":"all")}</option>
      ${Object.entries(names).map(([v,n])=>`<option value="${v}">${n}</option>`).join("")}</select></label>
      <label>${t("port")}<select data-im="port"><option value="">${t("ports")}</option>
      ${ports().map((p,i)=>`<option value="${esc(p.id)}">${i+1}. ${esc(safe(p.name))}</option>`).join("")}</select></label></div>
      <label class="choice"><input type="checkbox" data-im="keys">${t("keys")} <strong data-im="countdown"></strong></label>`;
  }
  function scope(){
    return `
      <p class="im-scope" data-im="scope" hidden>${t("scope")}</p>`;
  }
  function target(s){
    const types=s.type==="all"?["OSC","MIDI",...(s.keyEnd?["Keyboard"]:[])]:[names[s.type]];
    const name=s.port?ports().find(p=>p.id===s.port)?.name:t("ports");
    const port=types.includes("MIDI")?(locale==="ja"?`（${name}）`:` (${name})`):"";
    return t("target",{types:types.join(" / "),port});
  }
  const el=(root,id)=>root.querySelector(`[data-im="${id}"]`);
  const visible=(r,s)=>(s.type==="all"||r.kind===s.type)&&(r.kind!=="midi"||!s.port||r.port===s.port);
  function options(root){
    const type=el(root,"type"),port=el(root,"port"),key=el(root,"keys");
    const live=!!owner;
    type.disabled=live;
    port.disabled=type.disabled||!["all","midi"].includes(type.value)||!ports().length;
    if(type.value!=="all")key.checked=type.value==="keyboard";
    key.disabled=live||type.value!=="all";
    el(root,"scope").hidden=!key.checked;
  }
  function attach(){
    const root=document.querySelector("#input-monitor");
    if(root&&owner&&!owner.learn)owner.root=root;
    view.attach(root,owner?.learn?null:owner);
  }
  // A Chain shortcut stays on the original editor until insertion succeeds.
  let sourceChain=null;
  let destination;
  function addTrigger(chainId,folder){
    const ctx=context();
    if(owner||dialog.open||!ctx.draft.chains.length)return;
    destination=folder;
    sourceChain=chainId ? {target:chainId,draft:ctx.draft,base:ctx.base} : null;
    dialog.innerHTML=`<div class="row"><h2 id="im-title">${icon("plus")}${tr("sidebar.addTrigger")}</h2><strong class="push" data-im="timer"></strong></div>
      <p class="im-warning" data-im="warning"></p><div data-im="options">${fields(true)}</div>
      <p class="hint im-target" data-im="target" hidden></p>${scope()}
      <strong data-im="state" role="status"></strong><div class="im-events" data-im="rows"></div>
      <small data-im="stats"></small><p class="hint" data-im="feedback"></p>
      <div class="row rule">${btn("cancel","ended","close")}${btn("retry","retry","refresh")}
      ${btn("manual","manual","plus","push")}${btn("detect","detect","input","primary")}${btn("use","use","choose","primary push")}</div>`;
    el(dialog,"cancel").textContent=tr("dialog.cancel");
    dialog.oncancel=e=>{e.preventDefault();leave()};
    bind(dialog);paint(dialog);dialog.showModal();
  }
  function bind(root){
    options(root);
    root.onchange=e=>{
      if(root===dialog&&e.target===el(root,"type"))el(root,"keys").checked=false;
      options(root);
    };
    root.onclick=e=>{
      const b=e.target.closest("button");
      if(!b||b.disabled||b.hidden||root===dialog&&!dialog.open)return;
      const s=owner;
      switch(b.dataset.im){
        case "manual":{
          if(s||document.hidden)return;
          const ctx=context();
          if(sourceChain&&!validTriggerSource(sourceChain,ctx))return stop(null,"stale");
          if(!ctx.draft.chains.length)return;
          leave();
          return addManually(ctx.target,destination);
        }
        case "detect":
          if(sourceChain&&!validTriggerSource(sourceChain,context()))return stop(s,"stale");
          return start(root);
        case "cancel":return leave();
        case "retry":return change(s,"retry");
        case "use":return choose(s);
        case "pick":s.selected=Number(b.dataset.id);paint(root);
      }
    };
  }
  function displayRows(s,items){
    const box=el(s.root,"rows");
    if(!items.length){
      box.textContent=t("operate");
      return;
    }
    {
      // Preserve button identity, scroll and focus while samples coalesce.
      if(!box.childElementCount)box.replaceChildren();
      const valid=new Set(items.map(r=>String(r.id)));
      for(const b of [...box.children])if(!valid.has(b.dataset.id))b.remove();
      for(const r of items){
        let b=box.querySelector(`[data-id="${r.id}"]`);
        if(!b){
          b=document.createElement("button");b.className="list-item";b.dataset.im="pick";b.dataset.id=r.id;
          b.innerHTML=icon(r.kind)+"<span><b></b><small></small></span>";box.append(b);
        }
        if(s.selected===r.id)b.setAttribute("aria-current","true");
        else b.removeAttribute("aria-current");
        b.querySelector("b").textContent=safe(message(r,true));
        b.querySelector("small").textContent=`${names[r.kind]} · ${safe(source(r))} · ×${r.count}`;
      }
    }
  }
  function paint(root){
    if(root!==dialog)return view.render(owner);
    const s=owner,learn=root===dialog,live=s?.phase==="live",items=live?s.rows.filter(r=>visible(r,s)):[];
    options(root);
    if(learn){
      const started=!!s?.lease;
      el(root,"options").hidden=started;
      el(root,"target").hidden=!started;
      if(started)el(root,"target").textContent=safe(target(s));
      el(root,"warning").textContent=t(started?"warning":"beforeDetection");
      el(root,"detect").disabled=context().blocked;
      el(root,"manual").hidden=el(root,"detect").hidden=!!s;
      el(root,"use").hidden=el(root,"retry").hidden=!s;
      el(root,"use").disabled=!live||!items.some(r=>r.id===s.selected);
      el(root,"retry").disabled=!live;
    }
    const state=!s?learn?"":"idle":!live?s.phase:learn?items.length?"choose":"wait":s.paused?"paused":s.rows.length?"live":"wait";
    el(root,"state").textContent=state?t(state):"";
    const stats=s?.stats??{};
    el(root,"stats").textContent=live?[
      learn?`${items.length} / 16`:t("count",{visible:items.length,total:s.rows.length}),
      ...["overwritten","lost","excluded"].filter(k=>stats[k]).map(k=>t(k,{n:stats[k]})),
      items.length===16&&learn||stats.overflow?t("full"):""
    ].filter(Boolean).join(" · "):"";
    if(live)displayRows(s,items);
    else el(root,"rows").textContent=learn||s?"":t("guide");
    if(!s)el(root,"countdown").textContent="";
  }
  function prune(s){
    const n=now(),before=s.rows.length;
    const expired=s.learn&&s.keyEnd>0&&s.keyEnd<=n;
    if(expired){
      s.keyEnd=0;
      el(s.root,"keys").checked=false;
      options(s.root);
    }
    const allowKeys=s.learn?s.keyEnd>n:s.keys;
    if(expired||s.rows.some(r=>r.expires<=n||r.kind==="keyboard"&&!allowKeys))
      s.rows=s.rows.filter(r=>r.expires>n&&(r.kind!=="keyboard"||allowKeys));
    if(s.learn&&s.selected==null)s.selected=s.rows[0]?.id;
    return expired||before!==s.rows.length;
  }
  function tick(s){
    if(!current(s))return;
    if(now()>=s.deadline||now()>=s.ttl||context().base!==s.base)return stop(s,"expired");
    if(prune(s))paint(s.root);
    if(!s.learn)return view.tick();
    const seconds=end=>Math.ceil((end-now())/1000);
    el(s.root,"timer").textContent=t("left",{seconds:seconds(s.deadline)});
  }
  const command=(s,body)=>send({...s.lease,number:++s.number,...body});
  const update=(s,action)=>command(s,{op:"update",action});
  async function start(root,options){
    if(owner||document.hidden)return;
    const learn=root===dialog,keys=learn?el(root,"keys").checked:options.keys;
    if(learn&&(context().blocked||!context().draft.chains.length))return leave();
    const s=owner={root,learn,phase:"prepare",type:learn?el(root,"type").value:"all",port:learn&&!el(root,"port").disabled?el(root,"port").value:"",
      rows:[],number:0,cursor:0,epoch:0,gaps:0,direction:options?.direction,...context()};
    if(learn)el(root,"feedback").textContent="";
    updateBar();paint(root);
    try{
      const state=await endpoint();
      if(!current(s))return;
      if(state.active)return stop(s,"conflict");
      const at=now();
      const x=await send({op:"start",mode:learn?"learn":"monitor",generation:s.base.generation,base:state.base,
         request_id:crypto.randomUUID(),keys,direction:s.direction,source:learn?s.type:"all",port:learn&&s.port?s.port:null});
      s.lease={token:x.token,session:x.session};
      if(!current(s))return update(s,"leave").catch(()=>{});
      if(x.inputs.base!==x.session||x.inputs.starts_paused!==learn||!x.inputs.active||context().base!==s.base||
         !learn&&(x.contract!=="monitor_v2"||s.direction!==x.direction))throw Error();
      if(x.keys_ms!==(keys?x.limit_ms:0))throw Error();
      Object.assign(s,{phase:"live",sub:x.subscription,deadline:at+x.limit_ms,ttl:at+x.ttl_ms,keys,keyEnd:learn&&keys?at+x.keys_ms:0,beat:at+1600});
      publish(x.inputs);watch();
      s.timer=setInterval(()=>tick(s),80);
      paint(s.root);tick(s);poll(s);
    }catch(e){if(current(s))stop(s,e.error==="busy"?"conflict":"failed")}
  }
  async function poll(s){
    if(!current(s)||s.phase==="closing")return;
    const epoch=s.epoch;
    try{
      if(s.phase!=="live")return;
      if(now()>=s.beat){
        const at=now(),x=await update(s,"heartbeat");
        if(!current(s)||epoch!==s.epoch)return;
        if(x.session!==s.lease.session||x.number!==s.number||now()>=s.ttl||now()>=s.deadline)throw Error();
        s.ttl=at+x.ttl_ms;s.beat=at+1600;
        if(!s.learn&&s.keys!==(x.keys_ms>0))throw Error();
        if(s.keyEnd)s.keyEnd=Math.min(s.keyEnd,at+x.keys_ms);
      }
      const copy=s.copy;
      if(s.paused&&!copy)return;
      const at=now(),p=await command(s,{op:"read",subscription:s.sub,cursor:copy?0:s.cursor,copy:!!copy});
      if(!current(s)||s.epoch!==epoch)return;
      if(p.session!==s.lease.session||p.subscription!==s.sub||p.paused!==!!s.paused||p.cursor<s.cursor||now()>=s.ttl||now()>=s.deadline||
         context().base!==s.base||!s.learn&&(p.direction!==s.direction||p.contract!=="monitor_v2"))throw Error();
      if(!s.learn&&s.keys!==(p.keys_ms>0))throw Error();
      if(s.keyEnd)s.keyEnd=Math.min(s.keyEnd,at+p.keys_ms);
      if(copy){
        if(prune(s))paint(s.root);
        if(s.copy!==copy)return;
        s.copy=null;
        const expiry=new Map(s.rows.map(r=>[r.seq,r.expires]));
        const rows=JSON.parse(p.text).filter(r=>copy.has(r.seq)&&expiry.has(r.seq)&&
          (r.kind!=="keyboard"||s.keys)&&at+r.remaining_ms>now());
        // Ctrl+C may precede the next expiry tick after the page has stalled.
        const until=Math.min(...rows.map(r=>Math.min(expiry.get(r.seq),at+r.remaining_ms)));
        const valid=()=>current(s)&&s.epoch===epoch&&context().base===s.base&&
          now()<Math.min(s.deadline,s.ttl,until);
        if(valid())view.copyText(rows,valid);
        paint(s.root);return;
      }
      if(!p.rows.length&&s.stats&&p.cursor===s.cursor&&p.oldest===s.oldest&&Object.keys(s.stats).every(k=>p[k]===s.stats[k])){
        s.idle=true;return;
      }
      s.idle=false;
      s.stats={lost:p.lost,overwritten:p.overwritten,excluded:p.excluded,overflow:p.overflow};
      s.oldest=p.oldest;
      if(!s.learn){
        // A zero cursor can also follow an empty page or Clear. Only the
        // first snapshot is exempt from read gaps, even if its cursor is 0.
        if(s.readOnce)s.gaps+=s.cursor?p.unavailable:p.cursor-p.rows.length;
        s.readOnce=true;
        for(const row of p.rows)row.expires=at+Math.min(row.remaining_ms,60000);
        s.rows=p.rows.concat(p.oldest==null||p.rows.length===100?[]:s.rows.filter(r=>r.seq>=p.oldest)).slice(0,100);
        s.cursor=p.cursor;
        prune(s);paint(s.root);return;
      }
      s.cursor=p.cursor;
      s.rows=s.rows.filter(r=>p.oldest!==null&&r.seq>=p.oldest);
      for(const row of p.rows){
        const r={...row,expires:at+Math.min(row.remaining_ms,60000)};
        const i=s.rows.findIndex(x=>x.id===r.id);
        if(i<0)s.rows.push(r);else s.rows[i]=r;
      }
      let bytes=0;
      s.rows=s.rows.filter((r,i)=>i<(s.learn?16:100)&&(bytes+=r.payload_bytes)<=102400);
      prune(s);paint(s.root);
    }catch(e){
      if(current(s)&&epoch===s.epoch&&e.error!=="rate")stop(s,"failed");
    }finally{
      if(current(s)&&s.phase!=="closing")s.poll=setTimeout(()=>poll(s),s.learn?105:s.paused||s.idle?200:150);
    }
  }
  async function change(s,action){
    if(!current(s)||s.phase!=="live")return;
    const epoch=++s.epoch;
    s.phase="prepare";s.copy=null;
    if(action==="clear"){view.clear();s.gaps=0;s.stats=null;s.readOnce=true}
    if(action==="retry"||action==="clear"){s.rows=[];s.selected=null}
    paint(s.root);
    try{
      const p=await update(s,action);
      if(!current(s)||epoch!==s.epoch)return;
      if(context().base!==s.base||now()>=s.deadline||now()>=s.ttl||
         !(p.subscription>s.sub)||!(p.cursor>=s.cursor))throw Error();
      s.sub=p.subscription;s.paused=p.paused;s.phase="live";
      if(action==="clear"||action==="retry"){s.cursor=p.cursor;s.stats=null}
      paint(s.root);
    }catch{if(current(s))stop(s,"failed")}
  }
  function copy(s,items){
    if(current(s)&&!s.learn&&s.phase==="live")s.copy=new Set(items.map(r=>r.seq));
  }
  function stop(s,reason){
    if(s!==owner)return;
    owner=null;
    if(s){
      clearInterval(s.timer);clearTimeout(s.poll);s.rows=[];s.epoch++;
      if(s.lease&&!s.ended)update(s,"leave").catch(()=>{});
    }
    if(dialog.open){sourceChain=null;dialog.close();dialog.replaceChildren()}
    if(s&&!s.learn){
      s.copy=null;view.reset(reason);
    }else if(reason)notice(()=>t(reason));
    updateBar();watch();
  }
  function leave(){if(owner||dialog.open)stop(owner)}
  async function choose(s){
    if(!current(s)||s.phase!=="live")return;
    prune(s);
    const id=s.selected;
    if(!s.rows.some(r=>r.id===id))return;
    s.phase="closing";s.epoch++;s.rows=[];clearTimeout(s.poll);paint(s.root);
    try{
      const generation=s.base.generation;
      const x=await command(s,{op:"choose",subscription:s.sub,generation,id});
      if(!current(s))return;
      if(!x.ended||x.session!==s.lease.session||x.number!==s.number||x.subscription!==s.sub||x.id!==id||x.inputs.base!==x.session+1)throw Error();
      s.ended=true;publish(x.inputs);watch();
      const c=x.condition;
      const midi=c.kind==="midi"?{port:c.port,connection:c.connection,serial:c.serial}:null;
      for(;;){
        if(!current(s))return;
        const p=await send({op:"ready",base:x.inputs.base,generation,midi});
        if(!current(s))return;
        if(p.base!==x.inputs.base||publicState?.base>x.inputs.base||p.active||p.starts_paused||p.osc==="error")throw Error();
        publish(p);
        if(p.osc==="ready")break;
        await new Promise(resolve=>setTimeout(resolve,150));
      }
      // A delayed recovery reply may have crossed another tab's session.
      const latest=await endpoint();
      if(!current(s))return;
      if(latest.base!==x.inputs.base||latest.active||latest.starts_paused||latest.osc!=="ready")throw Error();
      const ctx=context();
      if(ctx.blocked||!ctx.draft.chains.length||ctx.base!==s.base||ctx.draft!==s.draft||now()>=s.deadline||now()>=s.ttl)throw Error();
      if(sourceChain&&!validTriggerSource(sourceChain,ctx))throw Error();
      if(midi){
        const device=m=>m.inputs.find(i=>i.id===midi.port);
        const edited=ctx.draft.settings.midi;
        if(!edited.enabled||!device(edited)||JSON.stringify(device(edited))!==JSON.stringify(device(ctx.appliedSettings.midi)))throw Error();
      }
      const item=learned(c,ctx.draft.chains,ctx.target);
      const folder=s.root===dialog?destination:undefined;
      stop(s);insert(item,folder);
    }catch{if(current(s))stop(s,"stale")}
  }
  document.addEventListener("visibilitychange",()=>{if(document.hidden)leave();watch()});
  window.addEventListener("pagehide",()=>{leave();clearTimeout(watchTimer);watchId++});
  window.addEventListener("pageshow",watch);
  watch();
  return {active:()=>!!owner,addTrigger,markup:view.markup,attach,leave,localize:announce};
}
