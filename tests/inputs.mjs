import test from "node:test";
import assert from "node:assert/strict";
import {learned as fromInput,newTrigger,validTriggerSource} from "../src/webui/inputs.js";
import {voices} from "../src/webui/config.js";

const chains=[{id:"first"},{id:"draft"}];
const learned=c=>fromInput(c,chains,"draft");
test("Chain shortcut pins the draft, base and target ID across detection",()=>{
  const draft={chains:chains.map(c=>({...c,name:"Same"}))};
  const source={draft,base:{generation:1},target:"draft"};
  draft.chains.reverse();
  assert.ok(validTriggerSource(source,{...source}));
  for(const change of [{target:"first"},{base:{...source.base}},{draft:structuredClone(draft)}]){
    assert.ok(!validTriggerSource(source,{...source,...change}));
  }
  draft.chains.shift();
  assert.ok(!validTriggerSource(source,{...source}));
});
test("Manual and learned triggers share a current target and enabled defaults",()=>{
  const samples=[{kind:"osc",address:"/x",arguments:[]},{kind:"keyboard",key:"F6",modifiers:1},{kind:"midi",message:"note_on",port:"input",channel:2,number:7}];
  for(const list of [chains.slice(0,1),chains]){
    const target=list.at(-1).id,manual=newTrigger(list,target);
    for(const c of samples){
      const item=fromInput(c,list,target);
      assert.equal(item.name,manual.name);
      assert.equal(item.enabled,manual.enabled);
      assert.equal(item.target,manual.target);
      assert.notEqual(item.id,manual.id);
      if(c.kind!=="osc")assert(!("args" in item||"address" in item));
    }
  }
  for(const [list,target] of [[[],"draft"],[chains,""],[chains,undefined],[chains.slice(0,1),"draft"]]){
    assert.equal(newTrigger(list,target),null);
    for(const c of samples)assert.throws(()=>fromInput(c,list,target));
  }
});

test("Learn preserves the entire typed OSC condition in order",()=>{
  const args=[["int32",-2147483648],["float32",-0],["string","x\n<y>"],["bool",false],["bool",true]];
  const row=learned({kind:"osc",address:"/sample",arguments:args.map(([type,value])=>({type,value}))});
  assert.equal(row.mode,"Exact Match");
  assert.equal(row.enabled,true);
  assert.equal(row.target,"draft");
  assert.deepEqual(row.args.map(v=>[v.type,v.value]),[["Int32","-2147483648"],["Float32","-0"],["String","x\n<y>"],["Bool","False"],["Bool","True"]]);
  assert.equal(row.address,"/sample");
});
test("A complete empty OSC argument list is distinct from missing or unsupported data",()=>{
  const osc={kind:"osc",address:"/empty"};
  const empty=learned({...osc,arguments:[]});
  assert.equal(empty.mode,"Exact Match");
  assert.deepEqual(empty.args,[]);
  for(const extra of [{},{arguments:null},{arguments:[],truncated:true},...[
    ["blob","data"],["int32",2147483648],["float32",Infinity],["string","x\0y"],["bool",1]
  ].map(([type,value])=>({arguments:[{type,value}]}))])assert.throws(()=>learned({...osc,...extra}));
});
test("Learn fixes MIDI channel and note or controller only",()=>{
  for(const message of Object.keys(voices)){
    const row=learned({kind:"midi",message,port:"input",channel:2,number:7,value:44});
    assert.equal(row.input,"input");
    assert.equal(row.enabled,true);
    assert.equal(row.target,"draft");
    for(const [k,c] of Object.entries(row.conditions)){
      const value=k==="channel"?"2":["note","controller"].includes(k)?"7":null;
      assert.deepEqual(c,value?{op:"exact",value}:{op:"any"});
    }
  }
});
test("Learn accepts only supported keyboard combinations",()=>{
  const key=(key,modifiers)=>learned({kind:"keyboard",key,modifiers});
  assert.deepEqual(key("F6",5).modifiers,["ctrl","shift"]);
  assert.equal(key("F6",1).enabled,true);
  assert.equal(key("F6",1).target,"draft");
  for(const [vk,bits] of [["Ctrl",1],["F12",0],["Tab",2],["F6",8]])assert.throws(()=>key(vk,bits));
});
