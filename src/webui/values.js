import {preview} from "./config.js";

export const variableIcon='<svg aria-hidden="true" viewBox="0 0 24 24"><path d="M6 3Q-1 12 6 21M18 3Q25 12 18 21M9 9L15 15M15 9L9 15"/></svg>';
const types={int32:"Int32",float32:"Float32",bool:"Bool"};
const modes={cast:"Cast · 型変換",linear:"Linear · 範囲変換",bool:"Bool · 条件判定"};
const numeric=["int32","float32"];

export function waitTime({source,value}) {
  if (source!=="Fixed Value" || !/^[1-9]\d{0,6}$/.test(value)) return "";
  const ms=Number(value);
  if (ms>3600000) return "";
  const hours=Math.floor(ms/3600000);
  const minutes=Math.floor(ms/60000)%60;
  const seconds=(ms%60000)/1000;
  return (hours?`${hours}時間`:"")+(minutes?`${minutes}分`:"")+(seconds?`${seconds}秒`:"");
}

export function reference({v,unit}) {
  if (v.source==="Loop Index") return v.source;
  const f=v.convert;
  if (!f) return `入力引数 #${v.index}`;
  const head=`#${v.index} · `;
  if (f.kind==="linear") return head+`Linear ${f.in_min}～${f.in_max} → ${f.out_start}～${f.out_end}${unit}`;
  if (f.kind==="bool") return head+"Bool "+(f.test==="nonzero"?"≠ 0":`≥ ${f.threshold}`);
  return head+`Cast ${types[f.from]} → ${types[f.to]}`;
}

const inputs=(s,kind)=>kind==="cast" ? Object.keys(types).filter(t=>t!==s.type) : numeric;
const outputs=(s,f)=>s.type ? [s.type] : f.kind==="bool" ? ["bool"] : numeric.filter(t=>f.kind!=="cast" || t!==f.from);
function initial(s,kind) {
  if (!kind) return;
  const f={kind,from:inputs(s,kind)[0]};
  f.to=outputs(s,f)[0];
  if (kind==="linear") {
    const [a,b]=({volume_db:[-60,0],loop:[1,8],wait:[50,2000]})[s.target.target] || [s.min??0,s.max??1];
    Object.assign(f,{to:s.type||"float32",in_min:"0",in_max:"127",out_start:String(a),out_end:String(b)});
  }
  if (kind==="bool") f.test="nonzero";
  return f;
}

// The trial and all in-progress edits belong to this dialog, not the draft.
export function editValue(s,action,scope,esc,commit) {
  const dialog=document.createElement("dialog");
  dialog.className="source-dialog";
  dialog.setAttribute("aria-labelledby","param-title");
  const q=selector=>dialog.querySelector(selector);
  const field=key=>q(`[data-fx="${key}"]`);
  const options=[["Input Argument","入力引数"],...(scope?[["Loop Index","Loop Index"]]:[]),["Fixed Value","固定値"]];
  const allowed=s.type==="bool" ? ["bool"] : s.type ? ["cast","linear"] : Object.keys(modes);
  let source=s.v.source==="Fixed Value" ? "Input Argument" : s.v.source;
  let index=s.v.index, f=structuredClone(s.v.convert), trial, serial=0;
  function select(key,title,value,choices) {
    return `<label>${title}<select data-fx="${key}" aria-label="${title}" ${choices.length===1?"disabled":""}>
      ${choices.map(option=>{
        const [k,name]=Array.isArray(option)?option:[option,types[option]||option];
        return `<option value="${k}" ${k===value?"selected":""}>${name}</option>`;
      }).join("")}</select></label>`;
  }
  const box=(key,title,value)=>`<label>${title}<input aria-label="${title}" data-fx="${key}" autocomplete="off" value="${esc(value)}"></label>`;
  function settings() {
    const mode=select("kind","値変換",f?.kind||"",[["","変換なし"],...allowed.map(k=>[k,modes[k]])]);
    if (!f) return `<div class="conv"><div class="types">${mode}<small>引数をそのまま使用${s.type?` · ${types[s.type]} が必要`:""}</small></div></div>`;
    let html=`<div class="types">${mode}${select("from","入力型",f.from,inputs(s,f.kind))}
      <i>→</i>${select("to","出力型",f.to,outputs(s,f))}</div>`;
    if (f.kind==="linear") {
      html+=`<div class="range-map"><div class="pair">
        ${box("in_min","入力の最小値",f.in_min)}<i>→</i>${box("out_start","出力の始点"+s.unit,f.out_start)}
        ${box("in_max","入力の最大値",f.in_max)}<i>→</i>${box("out_end","出力の終点"+s.unit,f.out_end)}</div>
        <div class="curve"><svg viewBox="0 0 140 66" aria-label="変換方向"><path d="M8 5V58H133M8 31H133M70 5V58" stroke="#385063" stroke-width="1"/><g></g></svg>
        <button class="mini" data-swap>⇅ 出力を反転</button></div></div>
        <div class="policy">${select("out_of_range","入力範囲外の動作",f.out_of_range||"error",[["error","Error · 失敗"],["clamp","Clamp · 端に固定"]])}
        <small>${f.out_of_range==="clamp"?"入力を最小値・最大値に収めてから変換します。":"範囲外なら送信・実行せず、起点 Chain を終了します。"}</small></div>`;
    }
    if (f.kind==="bool") html+=`<div class="bool-test">
      ${select("test","true になる条件",f.test,[["nonzero","非ゼロ · 0 以外"],["at_least","閾値以上 · ≥"]])}
      ${f.test==="at_least"?box("threshold","閾値（同じ値を含む）",f.threshold):"<small>0 のときだけ false になります。</small>"}</div>`;
    trial??=f.from==="bool"?"true":f.from==="float32"?"0.5":"64";
    return `<div class="conv active">${html}<div class="example"><strong>プレビュー</strong>
      ${f.from==="bool"?select("sample","仮入力",trial,["true","false"]):box("sample","仮入力",trial)}
      <i>→</i><output aria-live="polite"></output></div>
      <small class="note">${f.from==="bool"?"false → 0、true → 1。":f.to==="int32"?"最も近い整数へ丸めます（±1.5 → ±2）。":f.to==="float32"?"Float32 の精度に丸めます。":""}
      ${s.min!=null?`許容範囲：${s.min}～${s.max}${s.unit}。`:""} 入力型が異なる場合は失敗します。</small></div>`;
  }
  function draw(focus) {
    dialog.innerHTML=`<div class="source-top"><h2 id="param-title">${variableIcon}${esc(action)} · ${esc(s.name)}</h2><small>値の指定</small></div>
      <div class="pick-source"><div class="segments" role="group" aria-label="指定方法">${options.map(([id,label])=>
        `<button data-kind="${id}" aria-pressed="${id===source}">${label}</button>`).join("")}</div>
      ${source==="Input Argument"?box("index","参照番号",index):""}</div>
      ${source==="Input Argument"?settings():source==="Loop Index"?
        `<p class="hint">${scope?`Loop ${scope} の現在の反復番号を使います（1 始まり）。`:"参照範囲外です。指定方法を変更してください。"}</p>`:
        `<p class="hint">動的指定を解除し、元の入力欄で値を直接編集します。</p>`}
      <div role="alert" class="fxerror" hidden></div>
      <div class="row end"><button class="push cancel">取消</button><button class="primary commit">${source==="Fixed Value"?"固定値に戻す":"決定"}</button></div>`;
    update();
    if (focus) q(focus)?.focus({preventScroll:true});
  }
  // Only draw the normalized direction here; the result comes from Rust.
  function graph(success) {
    const g=q(".curve g");
    if (!g) return;
    const sign=Math.sign(Number(f.out_end)-Number(f.out_start)), y=31+23*sign;
    g.innerHTML=`<path d="M9 ${y}L131 ${62-y}"/><circle cx="9" cy="${y}" r="3"/><circle cx="131" cy="${62-y}" r="3"/>`;
    const t=Math.max(0,Math.min(1,(Number(trial)-Number(f.in_min))/(Number(f.in_max)-Number(f.in_min))));
    if (success && Number.isFinite(t)) g.innerHTML+=`<circle class="point" cx="${9+122*t}" cy="${31+23*sign*(1-2*t)}" r="5"/>`;
  }
  async function update() {
    const request=++serial,apply=q(".commit"),error=q(".fxerror"),out=q("output");
    apply.disabled=source==="Loop Index"&&!scope;
    error.hidden=true;
    q("[aria-invalid]")?.removeAttribute("aria-invalid");
    if (source!=="Input Argument") return;
    if (out) {out.textContent="—";out.className="";}
    if (q(".curve g")) q(".curve g").replaceChildren();
    function invalid(key,message) {
      apply.disabled=true;
      field(key)?.setAttribute("aria-invalid","true");
      error.textContent=message;
      error.hidden=false;
    }
    if (!/^[1-9]\d*$/.test(index)||index.length>20||BigInt(index)>18446744073709551615n)
      return invalid("index","参照番号は 1 以上の整数で指定してください。");
    if (!f) return;
    apply.disabled=true;
    try {
      const {result,failure,clamped}=await preview(s.target,f,trial);
      if (serial!==request) return;
      apply.disabled=false;
      graph(!failure);
      if (failure) {
        out.className="failed";
        field("sample").setAttribute("aria-invalid","true");
        out.textContent=failure;
      } else {
        out.textContent=`${result.value}${s.unit}${clamped?" · Clamp":""}`;
        out.title=types[result.type];
      }
    } catch(e) {
      if (serial===request) invalid(e.path?.split(".").pop(),e.message);
    }
  }
  dialog.oninput=e=>{
    const key=e.target.dataset.fx,val=e.target.value;
    if (key==="index") index=val;
    else if (key==="sample") trial=val;
    else if (key==="kind") {f=initial(s,val);trial=undefined;}
    else {
      f[key]=val;
      if (key==="from") {
        trial=undefined;
        if (!outputs(s,f).includes(f.to)) f.to=outputs(s,f)[0];
      }
      if (key==="test") {
        if (val==="at_least") f.threshold="64";
        else delete f.threshold;
      }
    }
    if (["from","to","kind","test","out_of_range"].includes(key)) draw(`[data-fx="${key}"]`);
    else update();
  };
  dialog.onclick=e=>{
    const b=e.target.closest("button");
    if (!b) return;
    if (b.dataset.kind) {source=b.dataset.kind;draw("[aria-pressed=true]");}
    else if (b.hasAttribute("data-swap")) {
      [f.out_start,f.out_end]=[f.out_end,f.out_start];
      draw("[data-swap]");
    } else if (b.classList.contains("cancel")) dialog.close();
    else if (b.classList.contains("commit") && !b.disabled) {
      s.v.source=source;
      if (source==="Input Argument") s.v.index=index;
      if (source==="Input Argument" && f) s.v.convert=f;
      else delete s.v.convert;
      dialog.close();
      commit();
    }
  };
  dialog.onclose=()=>{serial++;dialog.remove();};
  document.body.append(dialog);
  draw();
  dialog.showModal();
}
