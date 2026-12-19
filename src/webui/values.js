import {tr, htmlText, locale} from "./i18n.js";
import {describe} from "./messages.js";
import {preview} from "./config.js";

export const variableIcon='<svg aria-hidden="true" viewBox="0 0 24 24"><path d="M6 3Q-1 12 6 21M18 3Q25 12 18 21M9 9L15 15M15 9L9 15"/></svg>';
const types={int32:"Int32",float32:"Float32",bool:"Bool"};
const modes=()=>({cast:tr("conversion.cast"),linear:tr("conversion.linear"),bool:tr("conversion.bool")});
const numeric=["int32","float32"];

export function waitTime({source,value}) {
  if (source!=="Fixed Value" || !/^[1-9]\d{0,6}$/.test(value)) return "";
  const ms=Number(value);
  if (ms>3600000) return "";
  const hours=Math.floor(ms/3600000);
  const minutes=Math.floor(ms/60000)%60;
  const seconds=(ms%60000)/1000;
  return [hours&&tr("wait.hours",{hours}),minutes&&tr("wait.minutes",{minutes}),seconds&&tr("wait.seconds",{seconds})].filter(Boolean).join(locale==="ja"?"":" ");
}

export function reference({v,unit}) {
  if (v.source==="Loop Index") return v.source;
  const f=v.convert;
  if (!f) return tr("value.argument",{index:v.index});
  const head=`#${v.index} · `;
  if (f.kind==="linear") return head+tr("value.linear",{inMin:f.in_min,inMax:f.in_max,outStart:f.out_start,outEnd:f.out_end,unit:unit??""});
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
  const options=[["Input Argument",tr("value.input")],...(scope?[["Loop Index","Loop Index"]]:[]),["Fixed Value",tr("value.fixed")]];
  const allowed=s.type==="bool" ? ["bool"] : s.type ? ["cast","linear"] : Object.keys(modes());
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
    const mode=select("kind",tr("value.conversion"),f?.kind||"",[["",tr("value.none")],...allowed.map(k=>[k,modes()[k]])]);
    if (!f) return `<div class="conv"><div class="types">${mode}<small>${s.type?htmlText("value.requires",{type:types[s.type]}):htmlText("value.passthrough")}</small></div></div>`;
    let html=`<div class="types">${mode}${select("from",tr("value.from"),f.from,inputs(s,f.kind))}
      <i>→</i>${select("to",tr("value.to"),f.to,outputs(s,f))}</div>`;
    if (f.kind==="linear") {
      html+=`<div class="range-map"><div class="pair">
        ${box("in_min",tr("value.min"),f.in_min)}<i>→</i>${box("out_start",tr("value.start")+s.unit,f.out_start)}
        ${box("in_max",tr("value.max"),f.in_max)}<i>→</i>${box("out_end",tr("value.end")+s.unit,f.out_end)}</div>
        <div class="curve"><svg viewBox="0 0 140 66" aria-label="${htmlText("value.direction")}"><path d="M8 5V58H133M8 31H133M70 5V58" stroke="#385063" stroke-width="1"/><g></g></svg>
        <button class="mini" data-swap>${htmlText("value.reverse")}</button></div></div>
        <div class="policy">${select("out_of_range",tr("value.outside"),f.out_of_range||"error",[["error",tr("value.error")],["clamp",tr("value.clamp")]])}
        <small>${f.out_of_range==="clamp"?tr("value.clampHint"):tr("value.errorHint")}</small></div>`;
    }
    if (f.kind==="bool") html+=`<div class="bool-test">
      ${select("test",tr("value.condition"),f.test,[["nonzero",tr("value.nonzero")],["at_least",tr("value.atLeast")]])}
      ${f.test==="at_least"?box("threshold",tr("value.threshold"),f.threshold):`<small>${htmlText("value.boolHint")}</small>`}</div>`;
    trial??=f.from==="bool"?"true":f.from==="float32"?"0.5":"64";
    return `<div class="conv active">${html}<div class="example"><strong>${htmlText("value.preview")}</strong>
      ${f.from==="bool"?select("sample",tr("value.sample"),trial,["true","false"]):box("sample",tr("value.sample"),trial)}
      <i>→</i><output aria-live="polite"></output></div>
      <small class="note">${f.from==="bool"?tr("value.boolean"):f.to==="int32"?tr("value.rounding"):f.to==="float32"?tr("value.float"):""}
      ${s.min!=null?tr("value.range",{min:s.min,max:s.max,unit:s.unit}):""} ${htmlText("value.precision")}</small></div>`;
  }
  function draw(focus) {
    dialog.innerHTML=`<div class="source-top"><h2 id="param-title">${variableIcon}${esc(action)} · ${esc(s.name)}</h2><small>${htmlText("value.edit")}</small></div>
      <div class="pick-source"><div class="segments" role="group" aria-label="${htmlText("value.source")}">${options.map(([id,label])=>
        `<button data-kind="${id}" aria-pressed="${id===source}">${label}</button>`).join("")}</div>
      ${source==="Input Argument"?box("index",tr("value.index"),index):""}</div>
      ${source==="Input Argument"?settings():source==="Loop Index"?
        `<p class="hint">${scope?tr("value.iteration",{path:scope}):tr("value.invalid")}</p>`:
        `<p class="hint">${htmlText("value.clear")}</p>`}
      <div role="alert" class="fxerror" hidden></div>
      <div class="row end"><button class="push cancel">${htmlText("dialog.cancel")}</button><button class="primary commit">${source==="Fixed Value"?tr("value.useFixed"):tr("value.confirm")}</button></div>`;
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
      return invalid("index",tr("value.invalidIndex"));
    if (!f) return;
    apply.disabled=true;
    try {
      const {result,failure,failure_detail,clamped}=await preview(s.target,f,trial);
      if (serial!==request) return;
      apply.disabled=false;
      graph(!failure);
      if (failure) {
        out.className="failed";
        field("sample").setAttribute("aria-invalid","true");
        out.textContent=describe(failure_detail,failure);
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
