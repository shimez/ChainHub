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
  const states={off:"無効",empty:"有効な登録なし（監視停止中）",synchronizing:"同期中",
    registered:"登録済み・入力待機中",
    registering:"登録操作中",unavailable:"利用不能（設定を再適用してください）",
    release_unconfirmed:"解放未確認（重複起動を防止中）。しばらく待って状態を更新してください。"};
  if (!k) return "Keyboard：状態未取得";
  const label=`Keyboard：${states[k.state]??"不明"}`;
  return details ? `${label} · 適用中 ${k.count} 件 · 待ち行列満杯による破棄 ${k.saturated} 件` :
    label+(k.saturated ? " · 入力の欠落あり。入力頻度を確認してください。" : "");
}

// No key data crosses this boundary. The server owns the single pause lease.
export async function capture(generation,apply,notice){
  const box=document.createElement("dialog");
  box.innerHTML=`<h2>ホットキーを直接登録</h2>
    <p class="hint">登録中は Keyboard Trigger の受付だけを最大30秒間停止します。通常入力と他アプリのショートカットは有効です。</p>
    <p tabindex="0" class="osc-hint" role="status">受付停止を確認中…</p>
    <div class="row"><button class="primary" disabled>編集案に反映</button><button class="plain">取消</button></div>`;
  const pad=box.querySelector("[role=status]");
  const [ok,cancel]=box.querySelectorAll("button");
  const until=performance.now()+29500;
  let lease,held,choice,closed=false,aborted=false;
  const attempt=++serial;
  const send=data=>keyboardApi("keyboard/capture",JSON.stringify(data));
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
    pad.textContent="登録を終了しています…";
    if(!confirm)dismiss();
    try {
      if(lease){
        const result=await send({action:"end",token:lease});
        if(confirm&&result.ended&&choice&&valid())apply(choice);
      }
    } catch {
      notice("登録を終了しました。通信断や期限切れの場合は設定を確認してください。受付停止は最長30秒です。");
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
    pad.textContent="修飾キーを先に押し、主キーを押して離してください。";
    pad.focus();
    pad.onblur=()=>{if(!choice&&!closed)abort();};
    pad.onkeydown=e=>{
      if(!valid())return abort();
      if(held||choice||e.repeat||["Shift","Control","Alt"].includes(e.key))return;
      const next=candidate(e);
      if(!next){pad.textContent="未対応または判別できない入力です。手動選択を利用してください。";return;}
      held={code:e.code,next};
      pad.textContent="主キーを離してください。";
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
    notice(`直接登録を開始できませんでした：${e.message}`);
  }
}
let serial=0;
