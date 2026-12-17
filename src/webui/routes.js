export const modes=[["off","Off"],["full","Full Pass Through"],["filtered","Filtered Pass Through"]];
const label=mode=>modes.find(([key])=>key===mode)?.[1] || "Off";
const enabled=(list,id)=>list.filter(t=>t.enabled && t.kind==="MIDI" && t.input===id);
function summary(t) {
  const conditions=Object.entries(t.conditions).map(([name,c])=>
    `${name} ${c.op==="any"?"Any":c.op==="exact"?c.value:`${c.min}–${c.max}`}`);
  return [t.name,t.message,...conditions].join(" · ");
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
  const choices=[["","出力を選択"],...outputs.map((o,i)=>[o.id,`${i+1}. ${o.name}`])];
  if (route.output_id&&!outputs.some(o=>o.id===route.output_id)) choices.push([route.output_id,"登録が削除されました"]);
  return `<div class="route"><div class="midi-line">${field(route,"mode","Pass Through",modes)}
    ${route.mode==="off"?"":field(route,"output_id","転送先",choices)}</div><div class="route-info" role="status"></div></div>`;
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
    lines.push(`<div class="midi-pending">編集中 · 現在の適用設定：${a?label(a.mode):"未登録"}${old?" → "+esc(old.name):""}</div>`);
  } else lines.push(`<small>適用済み · ${label(r.mode)}</small>`);
  if (info?.cycle) lines.push(`<div class="call-error">循環のため適用中の転送を休止：${esc(info.cycle)}</div>`);
  if (a?.mode==="filtered" && (changed || JSON.stringify(tests)!==JSON.stringify(oldTests)))
    lines.push(`<details><summary>現在の抑止条件（${oldTests.length}件）</summary>${oldTests.map(t=>`<div>${esc(summary(t))}</div>`).join("")}</details>`);
  if (r.mode!=="off") {
    const filtered=r.mode==="filtered";
    if (!dest) lines.push('<div class="call-error">登録済みの出力を選択してください。</div>');
    else if (!live) lines.push("<small>接続状態は未確認です。</small>");
    else lines.push(`<div class="route-link">入力：${esc(info?.state||"未接続")} → 出力：${esc(out?.state||"未接続")}</div>`);
    lines.push(`<p class="hint">${filtered?`有効なMIDI Trigger（${tests.length}件）に一致したメッセージだけを抑止します。`:"Trigger 一致の有無にかかわらず転送します。"}Chain の起動判定は継続します。</p>`);
    if (filtered&&tests.length) lines.push(`<details><summary>抑止する Trigger（編集内容）</summary>${tests.map(t=>`<div>${esc(summary(t))}</div>`).join("")}</details>`);
    if (filtered&&asymmetric(tests)) lines.push(`<div class="midi-pending">Note On／Offの転送条件が非対称です。転送先で発音が継続する可能性があります。</div>`);
    lines.push(`<small>SysEx は対象外。System Reset 等の短文も転送します。発音の自動補完はありません。</small>
      <details><summary>外部経路の循環は検出できません</summary>入力に戻る配線を避けてください。同じ出力への他の入力や MIDI Action も受付順で合流します。Note の警告は同じ Channel・Note で片側だけに条件がある場合が対象です。Velocity の部分差は検出しません。</details>`);
  }
  return lines.join("");
}
