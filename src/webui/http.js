import {locale,escapeText as esc,tr} from "./i18n.js";
import {fixed,httpApi} from "./config.js";
import {operations,percent,localFile,numeric,identify,selection} from "./http-catalog.js";

export const t=(ja,en)=>locale==="ja"?ja:en;
const local=pair=>pair[locale==="ja"?0:1];
const title=op=>`${op.app.app} · ${local(op.name)}`;
const label=()=>t("接続先プロファイル","Destination profile");
const stopLabel=()=>t("通信・操作失敗時にChainを停止する","Stop chain on failure");
export const policy=(a,field)=>`<div class="http-policy">${field(a,"stop",stopLabel())}
  ${a.stop?"":`<p class="hint">${t("結果不明でも次へ進みます。相手側で操作済みの可能性があります。","Continues even if the result is unknown. The operation may already have taken effect.")}</p>`}</div>`;
const expanded=new WeakSet();
const manual=new WeakSet();
const displayed=a=>manual.has(a)?undefined:identify(a);
export function summary(a){const op=displayed(a);return op?title(op):`${a.method} ${a.path}`;}
export function setOperation(a,op){
  delete a.invalidVolume;
  delete a.invalidParameter;
  if(!op){manual.add(a);expanded.add(a);return;}
  const {method,path}=op.app.defaults;
  Object.assign(a,{method,path,headers:[],query:[],bodyKind:"none",body:undefined});
  for(const [name,raw] of Object.entries(op.query)){
    const p=op.parameters.find(x=>x.name===name);
    const value=p?fixed(p.localOnly?"String":"Int32",p.encode?percent(p.default):String(p.default)):fixed("String",raw);
    a.query.push({name,value});
  }
  manual.delete(a);expanded.delete(a);
}
function picker(a,render){
  const d=document.createElement("dialog");
  d.className="osc-picker http-picker";
  d.setAttribute("aria-labelledby","http-list-title");
  d.innerHTML=`<h2 id="http-list-title">HTTP Request · ${tr("osc.pick")}</h2>
    <input type="search" autocomplete="off" aria-label="${t("検索","Search")}" placeholder="${t("アプリ名・操作名","App or operation")}">
    <div class="picker-results http-results"></div>
    <div class="row"><button>${t("手動で編集","Edit manually")}</button><button class="push">${tr("dialog.cancel")}</button></div>`;
  document.body.append(d);
  const input=d.querySelector("input"),list=d.querySelector(".http-results");
  const apply=op=>{setOperation(a,op);d.close();render();};
  const choose=op=>{
    if(!op)return apply(null);
    const plan=selection(a,op);
    if(plan==="keep"){
      d.close();
      if(manual.has(a)&&identify(a)){manual.delete(a);render();}
      return;
    }
    if(plan==="apply")return apply(op);
    const confirm=document.createElement("dialog");
    confirm.className="http-overwrite";
    confirm.setAttribute("aria-labelledby","http-overwrite-title");
    confirm.innerHTML=`<h2 id="http-overwrite-title">${tr("http.overwrite")}</h2>
      <strong>${esc(title(op))}</strong><p>${tr("http.overwriteHint")}</p>
      <div class="row"><button class="push cancel" autofocus>${tr("dialog.cancel")}</button>
      <button class="primary">${tr("http.replace")}</button></div>`;
    document.body.append(confirm);
    confirm.onclose=()=>confirm.remove();
    confirm.oncancel=()=>d.close();
    confirm.querySelector(".cancel").onclick=()=>{confirm.close();d.close();};
    confirm.querySelector(".primary").onclick=()=>{confirm.close();apply(op);};
    confirm.showModal();
  };
  d.querySelector(".row button").onclick=()=>choose(null);
  d.querySelector(".push").onclick=()=>d.close();
  input.oninput=()=>{
    const words=input.value.toLowerCase().trim().split(/\s+/);
    list.replaceChildren();list.scrollTop=0;
    for(const op of operations){
      const keys=[op.app.app,...op.name,...op.keywords].join(" ").toLowerCase();
      if(!words.every(w=>keys.includes(w)))continue;
      const b=document.createElement("button");
      b.innerHTML=`<b>${esc(local(op.name))}</b><span>${esc(op.app.app)}</span>`;
      b.onclick=()=>choose(op);list.append(b);
    }
    if(!list.childElementCount)list.textContent=t("一致する操作がありません","No matching operation");
  };
  d.onclose=()=>d.remove();input.oninput();d.showModal();input.focus();
}
export function slots(a){
  const result=[];
  function add(v,name){result.push({v,name,target:{target:"osc"},unit:""});}
  a.query.forEach((q,i)=>add(q.value,`Query ${i+1}`));
  function visit(n){
    if(n.nodeType==="value")add(n.value,`JSON ${result.length-a.query.length+1}`);
    n.children?.forEach(visit);
  }
  if(a.bodyKind==="json")visit(a.body);
  if(a.bodyKind==="text")add(a.body,"Body");
  return result;
}
const node=(nodeType="value")=>nodeType==="value"?{nodeType,value:fixed("String","")}:
  nodeType==="null"?{nodeType}:{nodeType,children:[]};
function tree(n,field,button,source,path="root",object=false,depth=1){
  const options=[["value",t("値","Value")],["null","null"],["object","Object"],["array","Array"]];
  return `<div class="http-node"><div class="fields">${object?field(n,"name",t("キー","Key")):""}
    ${field(n,"nodeType",t("種類","Type"),options)}
    ${depth>1?button("httpRemove:"+path,tr("common.delete"),"trash","mini"):""}</div>
    ${n.value?source():n.children?n.children.map((c,i)=>tree(c,field,button,source,path+"."+i,n.nodeType==="object",depth+1)).join("")+
      button("httpAdd:"+path,t("要素を追加","Add element"),"plus","mini",depth>=16):""}</div>`;
}
export function editor(a,h,field,button,control,scope){
  const op=displayed(a),p=op?.parameters[0],v=a.query[1]?.value;
  let basic="";
  if(p?.encode){
    const f=v.convert;
    basic=`<div class="fields"><label>${t("入力方法","Input")}<select data-volume="mode">
      <option value="fixed">${t("固定値","Fixed")}</option>${p.presets.map((x,i)=>`<option value="${i}" ${f&&x.hi===Number(f.in_max)?"selected":""}>${local(x.label)}</option>`).join("")}
      ${f&&!p.presets.some(x=>x.hi===Number(f.in_max))?`<option selected disabled>${t("カスタム","Custom")}</option>`:""}</select></label>
      ${f?field(v,"index",t("受信引数番号","Argument number"))+field(f,"in_min",t("入力最小","Input min"))+field(f,"in_max",t("入力最大","Input max")):
        `<label>${local(p.label)} (%)<input data-volume="percent" type="number" required min="0" max="100" step="1" value="${Math.round(v.value*100/256)}"></label>`}</div>`;
  }else if(p)basic=field(v,"value",`${local(p.label)} (${p.unit})`,null,false,p.localOnly?'placeholder="file:///C:/Media/clip.mp4"':`type="number" required min="0" max="${p.max}"`);
  let i=0;
  const params=slots(a),source=()=>control(params[i],i++,scope);
  const options=[["",t("選択してください","Choose a profile")],...h.profiles.map(x=>[x.id,x.name])];
  return `<div class="http-editor">
    <div class="fields">${field(a,"profile",label(),options)}${button("httpSettings","Settings → HTTP","connect","mini")}</div>
    <div class="row osc-address"><strong data-operation>${esc(op?title(op):t("手動設定","Manual request"))}</strong>${button("httpPick",tr("osc.pick"),"search","mini")}</div>
    ${op?`<div class="http-basic"><p class="hint">${esc(local(op.description))}</p>${basic}</div>`:""}
    <p class="call-error http-invalid" ${a.invalidParameter||a.invalidVolume?"":"hidden"}>${t("入力範囲・ファイルURIを確認してください。","Check the range or file URI.")}</p>
    ${policy(a,field)}
    <details class="http-advanced" ${expanded.has(a)||!op?"open":""}><summary>${t("詳細設定","Advanced")} · ${a.method}</summary>
    <div class="fields">${field(a,"method",t("メソッド","Method"),["GET","POST","PUT","PATCH","DELETE"])}${field(a,"path",t("パス","Path"))}</div>
    ${button("httpURL",t("URLから取り込む","Paste URL"),"import","mini")}
    <h3>Query</h3>${a.query.map((q,j)=>`<div class="http-row">${field(q,"name",t("名前","Name"))}${source()}${button("httpRemove:query."+j,tr("common.delete"),"trash","mini")}</div>`).join("")}
    ${button("httpAdd:query",t("クエリを追加","Add query"),"plus","mini",a.query.length>=32)}
    <h3>${t("追加ヘッダー","Additional headers")}</h3>
    ${a.headers.map((line,j)=>`<div class="http-row">${field(line,"name",t("名前","Name"))}${field(line,"value",t("値","Value"))}${button("httpRemove:headers."+j,tr("common.delete"),"trash","mini")}</div>`).join("")}
    ${button("httpAdd:headers",t("ヘッダーを追加","Add header"),"plus","mini",a.headers.length>=32)}
    <p class="hint">${t("認証情報は Settings → HTTP にのみ入力してください。","Enter credentials only in Settings → HTTP.")}</p>
    ${a.method==="GET"?"":field(a,"bodyKind","Body",[["none",t("なし","None")],["json","JSON"],["text",t("テキスト","Text")]])}
    ${a.bodyKind==="json"?tree(a.body,field,button,source):a.bodyKind==="text"?source():""}
    ${field(a,"timeout",t("タイムアウト (ms)","Timeout (ms)"),null,false,'type="number" min="100" max="10000"')}
    </details></div>`;
}
function adjust(a,key,obj){
  if(key==="method"&&a.method==="GET")a.bodyKind="none";
  if(key==="bodyKind"||key==="method"&&a.method==="GET")a.body=a.bodyKind==="json"?node("object"):a.bodyKind==="text"?fixed("String",""):undefined;
  if(key==="nodeType"){delete obj.value;delete obj.children;Object.assign(obj,node(obj.nodeType));}
}
export function changed(a,obj,key,input,render){
  const error=input.closest(".http-editor").querySelector(".http-invalid");
  error.hidden=true;
  const mode=input.dataset.volume;
  if(mode){
    const p=identify(a).parameters[0],v=a.query[1].value;
    if(mode==="percent"){
      if(!numeric(input.value,100)){error.hidden=false;input.reportValidity();a.invalidVolume=true;return;}
      delete a.invalidVolume;
      v.value=percent(input.value);
      input.closest(".http-editor").querySelectorAll(".http-row")[1].querySelector('[data-key=value]').value=v.value;
      return;
    }
    delete a.invalidVolume;
    const x=p.presets[input.value];
    a.query[1].value=x?{...fixed(),source:"Input Argument",index:String(x.argument),convert:{kind:"linear",from:x.hi===1?"float32":"int32",to:"int32",in_min:String(x.lo),in_max:String(x.hi),out_start:"0",out_end:"256"}}:fixed("Int32","128");
    render();return;
  }
  adjust(a,key,obj);
  if(input.closest(".http-advanced")){
    manual.add(a);expanded.add(a);
    delete a.invalidVolume;
    delete a.invalidParameter;
    const box=input.closest(".http-editor");
    box.querySelector("[data-operation]").textContent=t("手動設定","Manual request");
    box.querySelector(".http-basic")?.setAttribute("hidden","");
  }else if(key==="value"&&a.query[1]?.value===obj){
    if(input.type==="number"?!numeric(obj.value,86400):!localFile(obj.value)){a.invalidParameter=true;error.hidden=false;}
    else delete a.invalidParameter;
    const value=input.closest(".http-editor").querySelectorAll(".http-row")[1]?.querySelector("[data-key=value]");
    if(value)value.value=obj.value;
  }
}
export function action(name,id,a,h,render){
  if(name==="httpPick")return picker(a,render);
  if(name==="httpURL"){
    const s=prompt(t("同じ接続先のURLを入力（パスとクエリを置換）","Enter a URL on this profile to replace the path and query"));
    if(!s)return;
    const origin=h.profiles.find(p=>p.id===a.profile)?.origin;
    try{
      if(!origin||!s.startsWith(origin+"/")||/[\x00-\x20\\#]/.test(s))throw Error();
      const [path,...rest]=s.slice(origin.length).split("?");
      if(path.includes("%")||path.includes("//")||path.split("/").some(p=>p==="."||p===".."))throw Error();
      const decode=x=>decodeURIComponent(x.replaceAll("+"," "));
      const query=rest.join("?")?rest.join("?").split("&").map(pair=>{
        const [k,...v]=pair.split("=");return {name:decode(k),value:fixed("String",decode(v.join("=")))};
      }):[];
      if(query.length>32)throw Error();
      Object.assign(a,{path,query});
    }catch{return alert(t("URLを確認してください。接続先の変更は Settings → HTTP で行います。","Check the URL. Change the destination in Settings → HTTP."));}
  }else{
    const [group,...indices]=id.split(".");
    const remove=name==="httpRemove",i=remove?Number(indices.pop()):0;
    const parent=group==="root"?indices.reduce((n,k)=>n.children[k],a.body):null;
    const items=parent?parent.children:a[group];
    if(remove)items.splice(i,1);
    else if(parent)items.push({...node(),...(parent.nodeType==="object"?{name:""}:{})});
    else items.push({name:"",value:group==="query"?fixed("String",""):""});
  }
  delete a.invalidParameter;delete a.invalidVolume;
  manual.add(a);expanded.add(a);render();
}

const passwords=new Map(), probes=new WeakMap(), profileRows=new WeakMap();
export function clearSecrets(id){
  for(const [key,input] of passwords)if(!id||id===key){input.value="";passwords.delete(key);}
}
export function attach(){
  for(const el of document.querySelectorAll("[data-http-secret]")){
    const id=el.dataset.httpSecret;
    if(!passwords.has(id)){
      const input=document.createElement("input");
      input.type="password";input.autocomplete="new-password";input.spellcheck=false;
      passwords.set(id,input);
    }
    el.append(passwords.get(id));
  }
}
export function profile(){
  return {id:crypto.randomUUID(),name:"",origin:"http://127.0.0.1:8080",authKind:"none",username:"",header:"X-API-Key",stored:false,allowed:false,secretMode:"delete"};
}
function* actions(list){for(const a of list){yield a;if(a.kind==="Loop")yield* actions(a.actions);}}
function references(d,id){
  const chains=new Set(),calls=[],ops=[];
  for(const c of d.chains)for(const a of actions(c.actions)){
    if(a.kind==="HTTP Request"&&a.profile===id){
      chains.add(c.id);ops.push(`${c.name}: ${summary(a)}${a.stop?"":" · OFF"}`);
    }
    if(a.kind==="Call Chain")calls.push([c.id,a.target]);
  }
  let size;
  do{size=chains.size;for(const [parent,child] of calls)if(chains.has(child))chains.add(parent);}while(size!==chains.size);
  const triggers=d.triggers.filter(x=>x.enabled&&chains.has(x.target));
  const manual=triggers.some(x=>x.kind==="MIDI"&&["manual","reselect"].includes(d.settings.midi.inputs.find(m=>m.id===x.input)?.binding.kind));
  return {ops,triggers,manual};
}
const manualHint=()=>t("手動選択のMIDI機器は差し替えを識別できないため許可を保存できません。自動識別できる入力に変更するか、該当Triggerまたはこの送信許可をオフにしてください。","Manual MIDI selections cannot be identified after reassignment. Use an automatically identified input, disable the trigger or turn off this profile’s permission.");
const credentials=()=>t("認証情報","Credentials");
const authName=k=>({none:t("なし","None"),basic:"Basic",bearer:"Bearer",api_key:"API Key"})[k];
export function settings(d,field,button){
  const h=d.settings.http;
  return `${field(h,"enabled",t("HTTP出力を有効にする","Enable HTTP output"))}
    <p class="hint">${t("このPCの 127.0.0.1 とポート番号を指定します。出力には接続先ごとの許可も必要です。","Use 127.0.0.1 and a port on this PC. Each destination also needs permission.")}</p>
    <p id="http-health" role="status"></p>
    ${h.profiles.map((p,i)=>{
      const refs=references(d,p.id);
      return `<div class="http-profile" data-profile="${i}">
        <div class="row"><h3>${t("接続先","Profile")} ${i+1} <span class="count">${tr("obs.editing")}</span></h3>${button("httpDelete:"+i,tr("common.delete"),"trash","mini push",!!refs.ops.length)}</div>
        ${h.enabled?field(p,"allowed",t("この接続先への送信を許可","Allow requests to this profile")):""}
        <div class="fields">${field(p,"name",t("表示名","Name"))}${field(p,"origin",t("接続先URL","Base URL"))}</div>
        <div class="fields">${field(p,"authKind",t("認証方式","Authentication"),["none","basic","bearer","api_key"].map(k=>[k,authName(k)]))}
        ${p.authKind==="basic"?field(p,"username",t("ユーザー名（空欄可）","Username (optional)")):p.authKind==="api_key"?field(p,"header",t("ヘッダー名","Header name")):""}
        ${p.authKind==="none"?"":field(p,"secretMode",credentials(),[
          ["keep",tr("credential.keep"),!p.stored],["replace",tr("obs.replace")],["delete",tr("credential.remove")]])}</div>
        ${p.secretMode==="replace"?`<label data-http-secret="${p.id}">${t("新しい認証情報（保存要求の送信後に消去）","New credentials (cleared after submission)")}</label>`:""}
        ${p.stored&&p.secretMode==="keep"?`<p class="hint">${t("URLや認証条件を変更する場合は、認証情報を再設定または削除してください。","If you change the URL or authentication settings, enter the credentials again or select Remove.")}</p>`:""}
        <div class="row">${button("httpTest:"+i,tr("obs.test"),"connect","mini")}
          <small>${t("TCP／TLS接続のみ。認証や操作は行いません。","TCP/TLS only. No authentication or operation is sent.")}</small></div>
        <p class="http-probe" role="status"></p>
        <div class="obs-status http-status"></div>
        ${refs.manual?`<p class="call-error">${manualHint()}</p>`:""}
        <details id="http-refs-${p.id}"><summary>${t("参照元","References")} · ${refs.ops.length}</summary>${esc([...refs.ops,...refs.triggers.map(x=>`${x.kind} · ${x.name}`)].join("\n"))}</details></div>`;
    }).join("")}
    ${button("httpNew",t("プロファイルを追加","Add profile"),"plus","mini",h.profiles.length>=16)}`;
}
export function profileStatus(h,saved,active,current){
  const info=(settings,id)=>{
    const p=settings?.profiles.find(x=>x.id===id);
    if(!p)return tr("save.none");
    const state=p.authKind==="none"?"":` · ${credentials()}: ${tr(p.stored?"obs.configured":"obs.passwordUnset")}`;
    return `${p.origin} · ${authName(p.authKind)}${state} · ${t("送信許可","Permission")} ${p.allowed?"ON":"OFF"}`;
  };
  h.profiles.forEach((p,i)=>{
    const el=document.querySelector(`[data-profile="${i}"]`);
    if(!el)return;
    profileRows.set(p,el);
    el.querySelector(".http-status").textContent=tr("obs.endpoints",{
      saved:info(saved,p.id),active:current?info(active,p.id):tr("obs.stale"),diagnostic:""
    }).trimEnd();
    refreshProbe(p,el);
  });
}
function refreshProbe(p,el){
  const state=probes.get(p)?.state;
  const result=({ok:t("TCP／TLS接続成功","TCP/TLS connection succeeded"),
    failed:t("接続できません。URL・ポート・証明書を確認してください。","Connection failed. Check URL, port and certificate."),
    denied:t("管理用ポートは使用できません。","Management port is reserved."),full:t("通信中です。後で再試行してください。","Busy. Try again later.")})[state];
  el.querySelector('[data-action^="httpTest:"]').disabled=state==="busy";
  el.querySelector(".http-probe").textContent=result?tr("obs.result",{endpoint:p.origin,result}):
    tr(state==="busy"?"obs.testing":"obs.untested");
}
export async function probe(p){
  if(probes.get(p)?.state==="busy")return;
  const origin=p.origin;
  const job={state:"busy"};
  const update=()=>{
    const el=profileRows.get(p);
    if(el?.isConnected)refreshProbe(p,el);
  };
  probes.set(p,job);update();
  let state="failed";
  try{
    const r=await httpApi("http/probe",JSON.stringify({origin}));
    if(r.connected)state="ok";
    else if(r.reason==="Permission")state="denied";
    else if(r.reason==="Busy")state="full";
  }catch{/* Display only a local message. */}
  if(p.origin===origin&&probes.get(p)===job){
    job.state=state;update();
  }
}
export function profileChanged(h,obj,key,el){
  if(obj===h&&!h.enabled)for(const p of h.profiles)p.allowed=false;
  if(!h.profiles.includes(obj))return;
  if(key==="authKind")obj.secretMode=obj.authKind==="none"?"delete":"replace";
  if(key==="authKind"||key==="secretMode")clearSecrets(obj.id);
  if(key==="origin"){probes.delete(obj);refreshProbe(obj,el.closest(".http-profile"));}
}
export function health(state,detail=false){
  if(!state)return "HTTP —";
  const issue=state.suppressed?t("HTTP受付を停止しています。処理が戻らない場合は設定を保存し、ChainHubを再起動してください。","HTTP requests are blocked. If this persists, save your settings and restart ChainHub."):
    state.active?t("通信中","In progress"):t("待機中","Idle");
  const last=state.last;
  const reason=last?.status??last?.code??({Permission:t("許可・認証情報を確認","Check permission and credential"),Busy:t("混雑","Busy"),Timeout:t("期限超過","Timeout"),Tls:"TLS",Connect:t("接続失敗","Connection failed"),Transport:t("通信断","Disconnected"),Size:t("サイズ超過","Size limit"),Invalid:t("不正な要求または応答","Invalid request or response"),Internal:t("内部異常","Internal error")})[last?.reason];
  return `${issue}${last?` · ${t("前回","Last")}: ${reason??"—"} (${last.ms} ms)`:""}${detail?` · ${t("使用枠","Slots")} ${state.active}/4 · ${t("回収遅延","Overdue")} ${state.overdue} · ${t("隔離","Quarantine")} ${state.quarantined?"ON":"OFF"}`:""}`;
}
export function envelope(d,document,review){
  const h=d.settings.http;
  const profiles=h.profiles.map(p=>{
    if(p.allowed&&references(d,p.id).manual)throw Error(manualHint());
    const action=p.secretMode,credential={action};
    if(action==="replace"){
      const s=passwords.get(p.id)?.value;
      if(!s)throw Error(t("新しい認証情報を入力してください。","Enter new credentials."));
      credential.password=review?s:"preview";
    }
    return {id:p.id,credential,allow:p.allowed,confirm:review?.confirm.includes(p.id)??false};
  });
  for(const c of d.chains)for(const a of actions(c.actions)){
    if(a.kind!=="HTTP Request")continue;
    if(a.invalidParameter)throw Error(t("再生位置（0～86400秒）またはローカルファイルURIを確認してください。","Check the seek position (0–86400 seconds) or local file URI."));
    if(a.invalidVolume)throw Error(t("音量は0～100の整数で指定してください。","Enter an integer volume from 0 to 100."));
    if(!h.profiles.some(p=>p.id===a.profile))throw Error(t("HTTP Request の接続先を選択してください。","Choose a profile for HTTP Request."));
    if(a.query[0]?.value?.value==="in_play"&&displayed(a)&&!localFile(a.query[1].value.value))throw Error(t("ローカルファイルURIを指定してください。","Enter a local file URI."));
  }
  return {document,edits:{profiles,enable:review?.enable??false}};
}
export async function confirm(d,review){
  if(!Array.isArray(review.confirm))throw Error(tr("load.unsupported"));
  if(!review.enable&&!review.confirm.length&&!review.compatibility)return true;
  const el=document.createElement("dialog"),permission=review.enable||review.confirm.length;
  const lines=review.confirm.map(id=>{
    const p=d.settings.http.profiles.find(x=>x.id===id),refs=references(d,id);
    return `<h3>${esc(p.name)} · ${esc(p.origin)} · ${authName(p.authKind)}</h3>
      <div>${esc([...refs.ops,...refs.triggers.map(x=>`${x.kind} · ${x.name}`)].join("\n"))}</div>`;
  }).join("");
  el.className="http-confirm";
  el.innerHTML=`<h2>${permission?t("HTTP出力の確認","Confirm HTTP output"):t("設定の互換性","Configuration compatibility")}</h2>
    ${permission?`<p>${t("TriggerからこのPCのアプリを操作できます。送信済みの操作は停止しても取り消せません。","Triggers can control applications on this PC. Stopping a chain cannot undo requests already sent.")}</p>${lines}`:""}
    ${review.compatibility?`<div class="apply-compat">${t("この設定は旧版で開けません。保存前の原本を退避します。","Older versions cannot read this configuration. A backup is made before saving.")}</div>`:""}
    <div class="row"><button class="push">${tr("dialog.cancel")}</button><button class="primary">${permission?t("許可して保存","Allow and save"):tr("save.commit")}</button></div>`;
  document.body.append(el);
  return new Promise(resolve=>{
    el.onclose=()=>{el.remove();resolve(el.returnValue==="ok");};
    el.querySelector(".push").onclick=()=>el.close();
    el.querySelector(".primary").onclick=()=>el.close("ok");
    el.showModal();
  });
}
