import {test} from "node:test";
import assert from "node:assert/strict";
import {readChain,writeChain,keyAction,validHold} from "../src/webui/config.js";
import {outputSummary,layout,changeOperation,shortcut} from "../src/webui/keyboard.js";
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
