import {locale,escapeText as esc,tr} from "./i18n.js";

const l=(ja,en)=>locale==="ja"?ja:en;
const kinds={osc:"OSC",midi:"MIDI",through:"Pass Through",obs:"OBS",http:"HTTP",keyboard:"Keyboard"};
const directions=["both","in","out"];
const labels=["IN + OUT","IN","OUT"];
const results={
  received:["受信","Received"],api_ok:["送信API成功","Send API OK"],released:["解除完了","Released"],
  response_ok:["成功応答","Success response"],response_error:["失敗応答","Error response"],
  transport:["通信失敗","Transport failure"],timeout:["タイムアウト","Timeout"],busy:["Busy","Busy"],
  cancel_unsent:["取消・未送信","Cancelled · unsent"],cancel_unknown:["取消・結果不明","Cancelled · unknown"],
  protected:["保護拒否","Protected"],denied:["許可なし","Denied"],unknown:["結果不明","Unknown"]
};
const stages={unsent:["未送信","Unsent"],started:["処理開始","Started"],api_returned:["API復帰","API returned"],
  responded:["応答あり","Responded"],unknown:["不明","Unknown"]};
const operations={tap:"Tap",up:"Key Up",down:"Key Down",consumer:"Consumer",release_all:"Release All",
  hold_release:["保持解除","Hold release"],emergency_release:["緊急解除","Emergency release"],
  focus_release:["フォーカス変更時の解除","Focus release"],trial_release:["体験期限による解除","Trial release"],recovery:["回復処理","Recovery"]};
const title=x=>Array.isArray(x)?l(...x):x??"—";
const tm=end=>{
  const n=Math.max(0,Math.ceil((end-performance.now())/1000));
  return [Math.floor(n/60),n%60].map(i=>String(i).padStart(2,"0")).join(":");
};
const hex=bytes=>bytes?.map(n=>n.toString(16).toUpperCase().padStart(2,"0")).join(" ")??"—";
function midi(bytes){
  if(!bytes?.length||bytes[0]>=240)return hex(bytes);
  const [s,a,b]=bytes,op=s>>4;
  const name=["Note Off","Note On","Poly Pressure","CC","Program","Pressure","Pitch Bend"][op-8];
  const val=op===14?a+(b<<7)-8192:b==null?a:`${a} ${op===11?"=":"/"} ${b}`;
  return `Ch ${(s&15)+1} · ${name} ${val}`+(op===9&&b===0?" → Note Off":"");
}
export function matches(r,f){
  return (!f.dir||f.dir===r.dir)&&(!f.kind||f.kind===r.kind)&&(!f.chain||r.path?.some(p=>p.chain===f.chain))&&
    (!f.port||f.port===(r.kind==="through"?r.source:r.kind==="midi"&&r.dir==="IN"?r.port:null))&&
    (f.related==null||f.related===r.input);
}
export function monitorView({icon,time,safe,keyText,start,change,leave,copy}){
  const modal=document.createElement("dialog");
  modal.className="monitor-dialog";modal.setAttribute("aria-labelledby","dt");document.body.append(modal);
  const narrow=matchMedia("(max-width:650px)");
  let root,session,scope=0,consent=false,notice="",foreign=false,filter={},shown=[],buttons=new Map();
  let selected=null,copyIds=null,layout="",warning="";
  const get=id=>root.querySelector("#"+id);
  const btn=(id,name,symbol="",cls="mini")=>`<button id="${id}" class="${cls}">${icon(symbol)}${name}</button>`;
  const segments=(id,val)=>`<div class="seg">${labels.map((name,i)=>`<button id="${id}${i}" aria-pressed="${val===i}">${name}</button>`).join("")}</div>`;
  const select=(id,name,values)=>`<label>${name}<select id="${id}"><option value="">${l("すべて","All")}</option>${values.map(([v,n])=>`<option value="${esc(v)}" ${filter[id]===v?"selected":""}>${esc(safe(n))}</option>`).join("")}</select></label>`;
  const chain=id=>session.appliedChains.find(c=>c.id===id)?.name??"—";
  const input=id=>session.appliedSettings?.midi.inputs.find(p=>p.id===id)?.name??"—";
  function cells(r){
    let msg,peer=r.name??"—";
    switch(r.kind){
      case "osc":{
        const args=r.arguments?.map(a=>`${({int32:"i",float32:"f",string:"s",bool:"b"})[a.type]??a.type} ${JSON.stringify(a.value)}`)??[];
        msg=[r.address??"—",...args].join(" · ");peer=r.peer??"—";
        if(r.truncated)msg=l("［切り詰め］ ","[truncated] ")+msg;
        break;
      }
      case "keyboard":peer=r.dir==="IN"?"Keyboard":"Windows";msg=r.dir==="IN"?keyText(r)+(r.down?" ↓":" ↑"):title(operations[r.operation]);break;
      case "http":peer=r.profile?`P${r.profile}`:"—";msg=r.method;break;
      case "obs":msg=r.operation;break;
      case "through":peer=`${input(r.source)} → ${peer}`;msg=midi(r.bytes);break;
      case "midi":msg=midi(r.bytes);break;
    }
    if(["obs","http"].includes(r.kind)&&r.value!=null)msg+=` · ${r.value}`;
    return [time(r.timestamp_ms),(r.dir==="IN"?"↓ ":"↑ ")+r.dir,kinds[r.kind],safe(msg),safe(peer),
      safe(r.root_name??(r.kind==="through"?"Pass Through":"—")),title(results[r.result])];
  }
  function close(){
    selected=copyIds=null;
    if(modal.open)modal.close();
    modal.replaceChildren();
  }
  modal.oncancel=e=>{e.preventDefault();close()};
  function show(name,pairs=[],note=""){
    close();
    modal.innerHTML=`<h2 id="dt">${name}</h2><dl></dl><p></p><div class="strip" id="bottom">${btn("close",l("閉じる","Close"),"","push")}</div>`;
    for(const pair of pairs)pair.forEach((value,i)=>{
      const el=document.createElement(i?"dd":"dt");el.textContent=safe(value??"—");modal.querySelector("dl").append(el);
    });
    modal.querySelector("p").textContent=note;
    modal.querySelector("#close").onclick=close;
    modal.showModal();
    return modal.querySelector("#bottom");
  }
  function details(r){
    if(!session.rows.includes(r)||r.expires<=performance.now())return;
    const v=cells(r),path=r.path??[],out=r.dir==="OUT";
    const pairs=[[l("経路","Route"),`${r.dir} · ${v[2]} · ${v[4]}`],[l("内容","Content"),v[3]],[l("結果","Result"),v[6]],
      [l("送信段階","Send stage"),title(stages[r.stage])],[l("入力ID","Input ID"),r.input==null?"—":"I"+r.input],
      [l("実行ID","Run ID"),r.run==null?"—":"R"+r.run],[l("操作ID","Operation ID"),r.op==null?"—":"O"+r.op],
      ["Chain / Action",path.map(p=>`${chain(p.chain)} · ${p.pc}`).join(" › ")||v[5]],
      ["Loop",path.filter(p=>p.iteration!=null).map(p=>`${p.pc} · #${p.iteration}`).join(" › ")||"—"],
      ["Call Chain",path.filter((p,i)=>i&&p.chain!==path[i-1].chain).length?path.filter((p,i)=>!i||p.chain!==path[i-1].chain).map(p=>chain(p.chain)).join(" → "):"—"],
      [l("操作開始","Started"),r.started_ms==null?"—":time(r.started_ms)],[out?l("結果確定","Completed"):l("受信","Received"),v[0]]];
    if(r.elapsed_ms!=null)pairs.push([l("経過","Elapsed"),r.elapsed_ms+" ms"]);
    if(r.original_bytes!=null)pairs.push(["OSC",`${r.payload_bytes} / ${r.original_bytes} bytes · ${r.types??"—"}`]);
    if(r.bytes)pairs.push(["MIDI",hex(r.bytes)]);
    if(r.connection!=null)pairs.push([l("接続世代","Connection generation"),r.connection]);
    if(r.generation!=null)pairs.push([l("設定世代","Configuration generation"),r.generation]);
    if(r.origin==="system")pairs.push([l("由来","Origin"),l("システム","System")]);
    const note=r.result==="api_ok"?l("相手側での処理は未確認です。","Processing at the destination is unconfirmed."):
      r.result==="timeout"&&r.stage!=="unsent"?l("送信先の処理結果は不明です。","Destination outcome unknown."):
      r.kind==="http"?l("HTTP応答はアプリの処理効果を保証しません。","HTTP status does not verify application effects."):"";
    const bottom=show(l("イベント詳細","Event details"),pairs,note);
    selected=r.seq;
    if(r.input==null)return;
    bottom.insertAdjacentHTML("afterbegin",btn("link",l("関連する入出力を表示","Show Related I/O"),"chain","primary"));
    modal.querySelector("#link").onclick=()=>{close();filter={related:r.input};filters()};
  }
  function stats(){
    const s=session.stats??{};
    show(l("履歴の内訳","History breakdown"),[[l("表示中","Shown"),shown.length],[l("フィルターで非表示","Filtered out"),session.rows.length-shown.length],
      [l("上書き","Overwritten"),s.overwritten??0],[l("収集欠落","Missed at capture"),s.lost??0],[l("取得不能","Unavailable at read"),session.gaps],
      [l("収集方向の対象外","Outside capture scope"),s.excluded??0]],
      l("上書きと取得不能は重なる場合があります。履歴の欠落は通信の欠落を意味しません。対象外の通信は後から表示できません。","Overwritten and unavailable events may overlap. Missing history does not imply lost traffic. Events outside capture scope cannot be recovered."));
  }
  function copyText(rows){
    const data=rows.filter(r=>r.kind!=="keyboard");
    if(!data.length)return;
    const bottom=show(l("コピー用テキスト","Copy text"),[],l("Keyboardを除外。Ctrl+Cでコピーします。","Keyboard excluded. Press Ctrl+C to copy."));
    copyIds=new Set(data.map(r=>r.seq));
    const area=document.createElement("textarea");area.readOnly=true;bottom.before(area);
    area.value=data.map(r=>JSON.stringify(cells(r))).join("\n");area.select();
  }
  // Clone only static markup. No user data or listeners in the templates.
  const templates=new Map();
  function line(r){
    if(!templates.has(r.kind)){
      const symbol=({through:"loopback",http:"external-link"})[r.kind]??r.kind;
      const button=document.createElement("button");button.className="line";
      button.innerHTML=`<time></time><b></b><b class="type">${icon(symbol)}<span></span></b><span class="msg"></span><span class="peer"></span><span class="chain"></span><span></span>${icon("collapse")}`;
      templates.set(r.kind,button);
    }
    const b=templates.get(r.kind).cloneNode(true);b.dataset.seq=r.seq;
    const color=r.result==="received"?"": ["api_ok","response_ok","released"].includes(r.result)?"good":"warn";
    b.children[1].className=r.dir==="IN"?"in":"out";
    if(r.truncated)b.children[3].classList.add("long");
    b.children[6].className="result "+color;
    cells(r).forEach((v,i)=>(i===2?b.children[i].lastElementChild:b.children[i]).textContent=v);
    b.onclick=()=>details(r);
    return b;
  }
  function list(){
    const s=session,box=get("rows"),valid=new Set(s.rows.map(r=>r.seq));
    if(selected!=null&&!valid.has(selected)||copyIds&&[...copyIds].some(id=>!valid.has(id)))close();
    shown=s.rows.filter(r=>matches(r,filter));
    const next=new Map(),fragment=document.createDocumentFragment();
    for(const r of shown){
      let b=buttons.get(r.seq);
      if(!b){b=line(r);fragment.append(b)}
      next.set(r.seq,b);
    }
    // A delta can only prepend new rows. Filter changes rebuild in seq order.
    if(fragment.childElementCount===shown.length&&shown.length)box.replaceChildren();
    else for(const [id,b] of buttons)if(!next.has(id))b.remove();
    buttons=next;
    if(!shown.length){
      const message=s.rows.length?l("表示条件に一致する履歴がありません。","No matching events."):l("イベントを待っています。","Waiting for events.");
      if(box.textContent!==message)box.innerHTML=`<div id="empty">${message}</div>`;
    }
    else{get("empty")?.remove();if(fragment.childElementCount)box.prepend(fragment)}
    const counts=get("counts"),p=s.stats??{},warn=p.lost||s.gaps?"gap":p.overwritten?"over":"normal";
    if(warning!==warn){
      warning=warn;
      counts.innerHTML="<span></span>"+btn("stats",warn==="gap"?l("⚠ 欠落・取得不能","⚠ Missing events"):warn==="over"?l("⚠ 上書きあり","⚠ Overwritten"):l("内訳","Details"),"",warn==="normal"?"mini":"warning");
      get("stats").onclick=stats;
    }
    const count=`${l("表示","Shown")} ${shown.length} / ${s.rows.length}`;
    if(counts.firstChild.textContent!==count)counts.firstChild.textContent=count;
    get("copy").disabled=s.phase!=="live"||!!s.copy||!shown.some(r=>r.kind!=="keyboard");
  }
  function fit(){
    const box=root?.isConnected&&get("timeline");
    if(box&&session?.lease)box.style.setProperty("--offset",Math.ceil(box.getBoundingClientRect().top+scrollY)+"px");
  }
  const observer=new ResizeObserver(fit);
  function filters(){
    const f=get("filters"),s=session;
    s.copy=null;
    const choices=select("kind",l("種別","Type"),Object.entries(kinds).filter(([k])=>k!=="keyboard"||s.keyEnd))+
      select("chain","Chain",s.appliedChains.map(c=>[c.id,c.name]))+
      select("port",l("MIDI入力","MIDI in"),(s.appliedSettings?.midi.inputs??[]).map(p=>[p.id,p.name]));
    const n=["kind","chain","port"].filter(k=>filter[k]).length;
    f.innerHTML=`<strong>${l("表示","Show")}</strong>`+(scope?`<div class="seg">${labels[scope]}</div>`:segments("show",["","IN","OUT"].indexOf(filter.dir||"")))+
      (narrow.matches?btn("moreBtn",l("条件","Filters")+(n?" · "+n:"")):`<div class="strip" id="choices">${choices}</div>`)+
      (filter.related!=null?btn("linkTag",l("関連入出力 ×","Related I/O ×")):"")+
      (filter.related!=null||n||filter.dir?btn("reset",l("解除","Reset"),"discard","plain"):"");
    function bind(parent){
      for(const k of ["kind","chain","port"])parent.querySelector("#"+k).onchange=e=>{
        filter[k]=e.target.value;filters();
        if(parent===f)get(k)?.focus({preventScroll:true});
      };
    }
    if(narrow.matches)get("moreBtn").onclick=()=>{
      const bottom=show(l("表示条件","Display filters"));
      bottom.insertAdjacentHTML("beforebegin",`<div id="more">${choices}</div>`);bind(modal);
    };else bind(f);
    if(!scope)for(const [i,dir] of ["","IN","OUT"].entries())get("show"+i).onclick=()=>{filter.dir=dir;filters();get("show"+i).focus()};
    const tag=get("linkTag");
    if(tag){
      tag.title=l("関連入出力フィルターを解除","Clear Related I/O Filter");tag.setAttribute("aria-label",tag.title);
      tag.onclick=()=>{delete filter.related;filters()};
    }
    if(get("reset"))get("reset").onclick=()=>{filter={};filters()};
    get("rows").replaceChildren();buttons.clear();list();
  }
  function tick(){
    const s=session;
    if(!s?.lease)return;
    const state=(s.paused?l("休止中","Paused"):l("● 監視中","● Live"))+" · "+tm(s.deadline);
    const keys=s.keyEnd?tm(s.keyEnd):s.keysExpired?l("期限切れ","Expired"):"OFF";
    if(get("state").textContent!==state)get("state").textContent=state;
    if(get("keytime").textContent!==keys)get("keytime").textContent=keys;
  }
  function render(s,force=false){
    session=s;
    const key=[locale,s?.phase,s?.paused,foreign&&!s,notice,scope,s?.keysExpired].join("/");
    if(!force&&layout===key){if(s?.lease)list();return}
    layout=key;close();buttons.clear();warning="";shown=[];
    const active=!!s?.lease,capture=l("収集","Capture");
    get("history").hidden=!active;
    get("session").innerHTML=`<h2 id="heading">${icon("diagnostics")}Monitor</h2><strong id="state" class="${s?.paused?"paused":""}"></strong>`;
    get("controls").replaceChildren();
    if(!active){
      for(const k of ["filters","counts","rows","columns"])get(k).replaceChildren();
      get("copy").onclick=null;
      get("state").textContent=s?tr("im.prepare"):foreign?l("他タブが使用中","In use elsewhere"):notice?tr("im."+notice):tr("im.idle");
      if(s||foreign)return;
      get("controls").innerHTML=`<div class="strip"><b>${capture}</b>${segments("capture",scope)}<label class="choice"><input id="key" type="checkbox" ${consent?"checked":""}>${l("Keyboardも収集","Include Keyboard")}</label>${btn("start",l("監視開始","Start"),"input","primary push")}</div>
        <p>${l("OSCの文字列は原文で表示します。Keyboardは60秒間のみ、コピー対象外です。","OSC strings appear as sent. Keyboard expires after 60 s and is excluded from copies.")}</p>
        <p>${l("合計100件・100 KiB・60秒まで。終了・離脱で消去します。","Up to 100 events · 100 KiB · 60 s total. Cleared on end or exit.")}</p><p class="im-scope" ${consent?"":"hidden"}>${tr("im.scope")}</p>`;
      for(let i=0;i<3;i++)get("capture"+i).onclick=()=>{scope=i;render(null);get("capture"+i).focus()};
      get("key").onchange=e=>{consent=e.target.checked;root.querySelector(".im-scope").hidden=!consent};
      get("start").onclick=()=>start(root,{keys:consent,direction:directions[scope]});
      return;
    }
    get("session").insertAdjacentHTML("beforeend",`<div class="strip" id="scope"><span>${capture} <b>${labels[scope]}</b></span><span>Keyboard <b id="keytime"></b></span></div><div class="strip" id="ops">${btn("pause",s.paused?l("再開","Resume"):l("休止","Pause"),"wait")}${btn("clear",l("クリア","Clear"),"delete")}${btn("end",l("終了","End"),"stop","danger")}</div>`);
    get("pause").disabled=get("clear").disabled=s.phase!=="live";
    get("pause").onclick=()=>change(s,s.paused?"resume":"pause");
    get("clear").onclick=()=>change(s,"clear");get("end").onclick=leave;
    get("copy").innerHTML=icon("duplicate")+l("表示行をコピー","Copy visible");
    get("copy").onclick=()=>{copy(s,shown);get("copy").disabled=true};
    get("columns").innerHTML=[l("時刻","Time"),l("方向","Dir."),l("種別","Type"),l("内容","Content"),l("入出力先","Endpoint"),"Chain",l("結果","Result")].map(x=>`<span>${x}</span>`).join("");
    tick();filters();fit();
  }
  narrow.onchange=()=>{if(session?.lease){close();filters()}};
  return {
    markup:()=>`<section class="im" id="input-monitor"><div id="session" class="strip"></div><div id="controls"></div><div id="history" hidden>
      <div id="filters" class="strip"></div><div id="summary" class="strip"><div id="counts" class="strip"></div><button class="mini push" id="copy"></button></div>
      <div class="im-list" id="timeline" tabindex="0" aria-labelledby="heading"><div class="line im-head" id="columns"></div><div id="rows"></div></div></div></section>`,
    attach(node,s){
      observer.disconnect();root=node;
      if(!root){consent=false;scope=0;notice="";return}
      observer.observe(get("filters"));observer.observe(get("summary"));observer.observe(document.querySelector("header"));
      render(s,true);
    },
    foreign(value){foreign=value;if(!session&&root?.isConnected)render(null)},
    reset(reason){scope=0;consent=false;filter={};notice=reason??"";foreign=false;session=null;close();shown=[];buttons.clear();layout="";if(root?.isConnected)render(null)},
    clear(){delete filter.related;close()},
    expire(){delete filter.related;if(filter.kind==="keyboard")delete filter.kind;close()},
    render,tick,copyText
  };
}
