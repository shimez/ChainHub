import {tr, htmlText, languages, locale} from "./i18n.js";
import {voices} from "./config.js";
import {midiState} from "./messages.js";
export const modes=[["off","Off"],["full","Full Pass Through"],["filtered","Filtered Pass Through"]];
const label=mode=>modes.find(([key])=>key===mode)?.[1] || "Off";
const enabled=(list,id)=>list.filter(t=>t.enabled && t.kind==="MIDI" && t.input===id);
function summary(t) {
  const message=Object.hasOwn(voices,t.message)?voices[t.message][0]:t.message;
  const conditions=Object.entries(t.conditions).map(([name,c])=>{
    const key=`midi.field.${name}`;
    const field=Object.hasOwn(languages[locale],key)?tr(key):name;
    return `${field} ${c.op==="any"?"Any":c.op==="exact"?c.value:`${c.min}–${c.max}`}`;
  });
  return [t.name,message,...conditions].join(" · ");
}

// Compare reachable channel/note pairs, not the number of Note triggers.
function interval(c,min,max) {
  if (!c || c.op==="any") return [min,max];
  const [a,b]=c.op==="exact"?[c.value,c.value]:[c.min,c.max];
  return [Math.max(min,Number(a)),Math.min(max,Number(b))];
}
export function asymmetric(triggers) {
  const pairs=new Uint8Array(16*128);
  for (const t of triggers) {
    const on=t.message==="note_on";
    if (!on && t.message!=="note_off") continue;
    const c=t.conditions;
    const [low,high]=interval(on?c.velocity:c.release_velocity,on?1:0,127);
    if (!(low<=high)) continue;
    const [first,last]=interval(c.channel,1,16), [start,end]=interval(c.note,0,127);
    for (let i=first;i<=last;i++) for (let n=start;n<=end;n++) pairs[(i-1)*128+n]|=on?1:2;
  }
  return pairs.some(v=>v===1||v===2);
}

export function routeFields(d,outputs,field) {
  const route=d.route;
  const choices=[["",tr("route.select")],...outputs.map((o,i)=>[o.id,`${i+1}. ${o.name}`])];
  if (route.output_id&&!outputs.some(o=>o.id===route.output_id)) choices.push([route.output_id,tr("route.removed")]);
  return `<div class="route"><div class="midi-line">${field(route,"mode","Pass Through",modes)}
    ${route.mode==="off"?"":field(route,"output_id",tr("route.destination"),choices)}</div><div class="route-info" role="status"></div></div>`;
}
export function routeInfo(d,outputs,triggers,active,live,esc,appliedTriggers=[]) {
  const r=d.route, a=active?.inputs.find(x=>x.id===d.id)?.route;
  const dest=outputs.find(x=>x.id===r.output_id);
  const p=id=>live?.devices.find(x=>x.id===id);
  const info=p(d.id), out=p(r.output_id);
  const changed=!a||a.mode!==r.mode||a.output_id!==r.output_id;
  const lines=[];
  const tests=enabled(triggers,d.id);
  const oldTests=enabled(appliedTriggers,d.id);
  if (changed) {
    const old=active?.outputs.find(o=>o.id===a?.output_id);
    lines.push(`<div class="midi-pending">${htmlText(old?"route.draftDestination":"route.draft",{mode:a?label(a.mode):tr("sidebar.empty"),destination:old?.name})}</div>`);
  } else lines.push(`<small>${htmlText("route.active",{mode:label(r.mode)})}</small>`);
  if (info?.cycle) lines.push(`<div class="call-error">${htmlText("route.suspended",{path:info.cycle})}</div>`);
  if (a?.mode==="filtered" && (changed || JSON.stringify(tests)!==JSON.stringify(oldTests)))
    lines.push(`<details><summary>${htmlText("route.rules",{count:oldTests.length})}</summary>${oldTests.map(t=>`<div>${esc(summary(t))}</div>`).join("")}</details>`);
  if (r.mode!=="off") {
    const filtered=r.mode==="filtered";
    if (!dest) lines.push(`<div class="call-error">${htmlText("route.invalid")}</div>`);
    else if (!live) lines.push(`<small>${htmlText("route.unchecked")}</small>`);
    else lines.push(`<div class="route-link">${htmlText("route.endpoints",{input:midiState(info),output:midiState(out)})}</div>`);
    lines.push(`<p class="hint">${filtered?tr("route.filter",{count:tests.length}):tr("route.forward")} ${htmlText("route.evaluation")}</p>`);
    if (filtered&&tests.length) lines.push(`<details><summary>${htmlText("route.suppress")}</summary>${tests.map(t=>`<div>${esc(summary(t))}</div>`).join("")}</details>`);
    if (filtered&&asymmetric(tests)) lines.push(`<div class="midi-pending">${htmlText("route.noteWarning")}</div>`);
    lines.push(`<small>${htmlText("route.sysex")}</small>
      <details><summary>${htmlText("route.externalCycle")}</summary>${htmlText("route.cycleHint")}</details>`);
  }
  return lines.join("");
}
