import {test} from "node:test";
import assert from "node:assert/strict";
import {readChain,writeChain,keyAction,validHold} from "../src/webui/config.js";
import {outputSummary,outputState,layout,changeOperation,shortcut,applyNotices} from "../src/webui/keyboard.js";
import {setLocale} from "../src/webui/i18n.js";
test("permission, network exposure and first incompatible save are independent",()=>{
  const model=(output,all=false)=>({settings:{output,receive:all?"All Interfaces":"Local Only"},chains:[]});
  const off=model(false),on=model(true),wide=model(false,true),both=model(true,true);
  for(const [next,saved,active,expected] of [
    [off,off,off,[false,false,false]],
    [on,off,off,[true,false,true]],
    [both,wide,wide,[true,true,true]],
    [both,on,on,[false,true,false]],
    [both,both,on,[false,true,false]],
    [both,both,both,[false,false,false]],
    [on,on,off,[true,false,false]],
    [both,both,wide,[true,true,false]],
    [wide,on,on,[false,false,false]],
    [on,both,both,[false,false,false]]
  ]){
    const {enabling,network,compatibility}=applyNotices(next,saved,active.settings);
    assert.deepEqual([enabling,network,compatibility],expected);
  }
  const key={...keyAction(),usage:"61",modifiers:4};
  const nested={...off,chains:[{actions:[{kind:"Loop",actions:[key,key]}]}]};
  assert.equal(applyNotices(nested,off,off.settings).compatibility,true);
  const notice=applyNotices({...nested,settings:on.settings},nested,off.settings);
  assert.equal(notice.compatibility,false);
  assert.deepEqual([...notice.warnings],[shortcut(key)]);
});
test("labels follow UI locale until explicitly chosen; shared labels do not edit actions",()=>{
  const a={...keyAction(),usage:"47"}, b={...a};
  const model={id:"c",name:"C",mode:"Ignore",actions:[a,b]};
  const before=JSON.stringify(writeChain(model));
  setLocale("en");
  assert.equal(layout.display,"ASCII");
  assert.match(outputSummary(a),/\[/);
  setLocale("ja");
  assert.equal(layout.display,"JIS");
  layout.display="ASCII";
  setLocale("en");setLocale("ja");
  assert.match(outputSummary(b),/\[/);
  assert.equal(JSON.stringify(writeChain(model)),before);
  layout.display="JIS";
});
test("live holds supersede the last release, but not an unconfirmed release",()=>{
  setLocale("en");
  const output={enabled:true,held:2,release:"released"};
  assert.match(outputState(output),/Held: 2 · Holding keys/);
  assert.match(outputState({...output,release:"unconfirmed"}),/Release unconfirmed/);
  assert.match(outputState({...output,release:"releasing"}),/Releasing keys/);
  setLocale("ja");
});
test("keyboard actions: exact operation shapes inside Loop",()=>{
  const ops=[
    {message:"key_down",usage:4,modifiers:255},{message:"key_up",usage:4},
    {message:"key_down_up",usage:104,hold_ms:86400000,modifiers:0},
    {message:"consumer",usage:233},{message:"release_all"}
  ].map(a=>({kind:"keyboard",...a}));
  const wire={id:"c",name:"C",retrigger:"ignore",actions:[{kind:"loop",count:{source:"fixed",value:{type:"int32",value:2}},actions:ops}]};
  assert.deepEqual(JSON.parse(JSON.stringify(writeChain(readChain(wire)))),wire);
  for(const invalid of ["","-0","1e3","01"," 1","86400001","1.5"])assert(!validHold(invalid));
  const a={...keyAction(),usage:"47"};
  assert.match(outputSummary(a),/@/);
  layout.display="ASCII";
  assert.match(outputSummary(a),/\[/);
  assert.equal(a.usage,"47");
  Object.assign(a,{usage:"61",modifiers:4,hold_ms:"40"});
  assert(shortcut(a));
  a.message="key_up";changeOperation(a);
  assert.deepEqual([a.usage,a.modifiers,a.hold_ms],["61",0,"0"]);
  a.message="consumer";changeOperation(a);
  assert.equal(a.usage,"104");
});
