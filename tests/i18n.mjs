import test from "node:test";
import assert from "node:assert/strict";
import {languages,preferred,setLocale,tr,htmlText,plural,joinNames,escapeText} from "../src/webui/i18n.js";
import {entries} from "../src/webui/osc-catalog.js";
import {search} from "../src/webui/osc-picker.js";
import {waitTime} from "../src/webui/values.js";
import {knownMidi,midiState,describe,portLabels} from "../src/webui/messages.js";
import {obsChoices,refreshChoices,voices,midiFields,midiMatch,encode,decode} from "../src/webui/config.js";
import {routeInfo} from "../src/webui/routes.js";

test("MP-C2 only disambiguates duplicate names within one direction",()=>{
  const ports=["Studio","MIDIIN2 (Studio)","Studio","Studio"].map((name,i)=>
    Object.freeze({name,input:i!==2,index:i+11,token:String(i)}));
  assert.deepEqual(portLabels(ports.slice(0,3)),ports.slice(0,3));
  const labels=portLabels(ports);
  assert.deepEqual(labels.map(p=>p.name),["Studio (1/2)","MIDIIN2 (Studio)","Studio","Studio (2/2)"]);
  assert.deepEqual(labels.map(p=>p.token),ports.map(p=>p.token));
  for(const lang of ["ja","en"]){
    setLocale(lang);
    const codes=["checking","safety_hold","port_changed","reconnect_wait","identity_missing","ready"];
    assert.ok(codes.every(knownMidi));
    assert.equal(new Set(codes.map(state_code=>midiState({state_code}))).size,codes.length);
  }
});

test("localized list separators preserve names, order and punctuation",()=>{
  const names=Object.freeze(["A、B","C, D","A、B"]);
  for(const lang of ["ja","en","ja"]){
    setLocale(lang);
    assert.equal(joinNames([]),"");
    assert.equal(joinNames([names[0]]),"A、B");
    assert.equal(joinNames(names),lang==="ja"?"A、B、C, D、A、B":"A、B, C, D, A、B");
  }
});

test("both filtered route lists use MIDI editor labels without editing wire values",()=>{
  const input={id:"in",route:{mode:"filtered",output_id:"out"}};
  const active={inputs:[input]},outputs=[{id:"out",name:"out"}];
  const settings={midi:{...active,outputs},obs:{port:"4455"},port:"9000",destination:"9001",log:"Normal"};
  assert.equal(Object.keys(voices).length,7);
  const fields=new Set();
  for(const lang of ["ja","en"]){
    setLocale(lang);
    for(const message of Object.keys(voices)){
      for(const [i,part] of [{op:"any"},{op:"exact",value:"2"},{op:"range",min:"1",max:"5"}].entries()){
        const conditions=midiMatch(message);
        for(const key of midiFields(message)){
          fields.add(key);
          conditions[key]=part;
        }
        const t={id:"t",kind:"MIDI",enabled:true,input:"in",name:"<A、B>",message,conditions};
        const draft={settings,chains:[],triggers:[t]};
        const before=JSON.stringify(encode(draft));
        const html=routeInfo(input,outputs,[t],active,null,escapeText,[{...t,name:"Old"}]);
        const detail=[voices[message][0],...midiFields(message).map(k=>`${tr("midi.field."+k)} ${["Any","2","1–5"][i]}`)].join(" · ");
        for(const name of ["Old","&lt;A、B&gt;"])assert.ok(html.includes(`${name} · ${detail}</div>`));
        assert.equal(JSON.stringify(encode(draft)),before);
        const saved=JSON.parse(before);
        assert.equal(saved.triggers[0].match.message,message);
        assert.deepEqual(decode(saved).triggers[0].conditions,conditions);
      }
    }
    const unknown={kind:"MIDI",enabled:true,input:"in",name:"Raw",message:"constructor",
      conditions:{"<future>":{op:"any"},channel:{op:"exact",value:"1"},bend:{op:"range",min:"-8192",max:"8191"}}};
    assert.match(routeInfo(input,outputs,[unknown],active,null,escapeText),
      /Raw · constructor · &lt;future&gt; Any · Channel 1 · Bend -8192–8191/);
  }
  assert.equal(fields.size,9);
});

test("first preferred language only, including invalid tags",()=>{
  for(const tag of ["ja","JA-jp","ja-Jpan-JP"])assert.equal(preferred({languages:[tag]}),"ja");
  for(const tag of ["fr","en-GB","not a tag","",undefined])assert.equal(preferred({languages:[tag,"ja"]}),"en");
  assert.equal(preferred({languages:[],language:"ja"}),"ja");
  assert.equal(preferred({get languages(){throw Error()}}),"en");
});
test("dictionary parity, plain text, substitution and fallback",()=>{
  const {ja,en}=languages;
  assert.equal(Object.keys(ja).length,1546);
  assert.equal(ja["chain.self"],"自己参照");
  assert.equal(en["chain.select"],"Select an Action Chain");
  assert.equal(ja["update.current"],"最新版を使用しています");
  assert.equal(en["update.privacy"],"No settings or usage data are sent.");
  assert.equal(ja["update.tip"],"新しいバージョンがあります");
  assert.equal(en["update.tip"],"A new version is available");
  for(const key of ["midi.pair.timing","midi.pair.next","midi.pair.shared"])assert.ok(key in ja);
  assert.ok(!("empty.goChains" in ja));
  for(const key of ["im.keysLeft","im.copied","im.copyFailed"])assert.ok(!(key in ja));
  assert.deepEqual(Object.keys(ja).sort(),Object.keys(en).sort());
  const names=s=>[...new Set(s.match(/\{\w+\}/g))].sort();
  for(const [key,text] of Object.entries(ja)){
    assert.deepEqual(names(text),names(en[key]),key);
    for(const value of [text,en[key]]){
      assert.ok(value.trim(),key);
      assert.doesNotMatch(value,/<\/?[a-z][^>]*>|javascript:|\{p\d+\}/i,key);
    }
  }
  setLocale("en");
  assert.equal(tr("name.copy",{name:"{name}"}),"Copy of {name}");
  assert.equal(htmlText("name.copy",{name:'<&">'}),"Copy of &lt;&amp;&quot;&gt;");
  assert.match(tr("missing.key"),/\[missing.key\]/);
  assert.match(tr("name.copy"),/name.copy:name/);
  assert.deepEqual([0,1,2].map(n=>plural("actions",n)),["0 Actions","1 Action","2 Actions"]);
});
test("English Wait precision and bounds",()=>{
  setLocale("en");
  for(const [value,text] of [[1500,"1.5 s"],[60000,"1 min"],[61005,"1 min 1.005 s"],[3600000,"1 h"],[1,"0.001 s"],[0,""],["01",""],[3600001,""]]){
    assert.equal(waitTime({source:"Fixed Value",value:String(value)}),text);
    assert.equal(waitTime({source:"Input Argument",value:String(value)}),"");
  }
});
test("OSC category identity, both languages searchable; OBS choices keep the same wire data",()=>{
  assert.equal(new Set(entries.map(e=>e.category)).size,11);
  assert.equal(new Set(entries.map(e=>e.address)).size,112);
  const wire=()=>obsChoices.map(({label,...data})=>data);
  const first=wire();
  assert.equal(first.length,31);
  for(const l of ["ja","en"]){
    setLocale(l);refreshChoices();assert.deepEqual(wire(),first);
    const labels=entries.map(e=>[e.label,e.note,e.address]);
    setLocale(l==="ja"?"en":"ja");
    entries.forEach((e,i)=>{
      for(const term of labels[i].filter(Boolean))assert.ok(search(term,e.category).includes(e),e.address);
    });
  }
});
test("unknown states do not authorize; external text is preserved",()=>{
  setLocale("en");
  for(const state_code of ["toString",undefined,"new_state"]){
    assert.equal(knownMidi(state_code),false);
    assert.match(midiState({state_code,state:"原文"}),/原文/);
  }
  assert.match(describe({outcome:"unknown",reason:{code:"obs.status",args:{code:600}}},"operation=X"),/Outcome unknown.*600[\s\S]*operation=X/);
});
