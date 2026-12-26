import test from "node:test";
import assert from "node:assert/strict";
import {learned} from "../src/webui/inputs.js";
import {voices} from "../src/webui/config.js";

test("Learn preserves the entire typed OSC condition in order",()=>{
  const args=[["int32",-2147483648],["float32",-0],["string","x\n<y>"],["bool",false],["bool",true]];
  const row=learned({kind:"osc",address:"/sample",arguments:args.map(([type,value])=>({type,value}))});
  assert.equal(row.mode,"Exact Match");
  assert.equal(row.enabled,false);
  assert.equal(row.target,"");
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
    assert.equal(row.enabled,false);
    assert.equal(row.target,"");
    for(const [k,c] of Object.entries(row.conditions)){
      const value=k==="channel"?"2":["note","controller"].includes(k)?"7":null;
      assert.deepEqual(c,value?{op:"exact",value}:{op:"any"});
    }
  }
});
test("Learn accepts only supported keyboard combinations",()=>{
  const key=(key,modifiers)=>learned({kind:"keyboard",key,modifiers});
  assert.deepEqual(key("F6",5).modifiers,["ctrl","shift"]);
  assert.equal(key("F6",1).enabled,false);
  assert.equal(key("F6",1).target,"");
  for(const [vk,bits] of [["Ctrl",1],["F12",0],["Tab",2],["F6",8]])assert.throws(()=>key(vk,bits));
});
