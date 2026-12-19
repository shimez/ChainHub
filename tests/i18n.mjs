import test from "node:test";
import assert from "node:assert/strict";
import {languages,preferred,setLocale,tr,htmlText,plural} from "../src/webui/i18n.js";
import {entries} from "../src/webui/osc-catalog.js";
import {search} from "../src/webui/osc-picker.js";
import {waitTime} from "../src/webui/values.js";
import {knownMidi,midiState,describe} from "../src/webui/messages.js";
import {obsChoices,refreshChoices} from "../src/webui/config.js";

test("first preferred language only, including invalid tags",()=>{
  for(const tag of ["ja","JA-jp","ja-Jpan-JP"])assert.equal(preferred({languages:[tag]}),"ja");
  for(const tag of ["fr","en-GB","not a tag","",undefined])assert.equal(preferred({languages:[tag,"ja"]}),"en");
  assert.equal(preferred({languages:[],language:"ja"}),"ja");
  assert.equal(preferred({get languages(){throw Error()}}),"en");
});
test("dictionary parity, plain text, substitution and fallback",()=>{
  const {ja,en}=languages;
  assert.equal(Object.keys(ja).length,1362);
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
