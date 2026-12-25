import {test} from "node:test";
import assert from "node:assert/strict";
import {portable,checkedModel,prepare} from "../src/webui/chain-file.js";
import {request,chain,loop,fixed,obs,readChain,writeChain,callChain,midiAction,parseWire} from "../src/webui/config.js";

const wire=x=>parseWire(JSON.stringify(x));
function draft(){
  const a=request();
  a.profile="local";
  a.method="PATCH";
  a.stop=false;
  a.query=[{name:"command",value:fixed("String","in_play")},{name:"input",value:fixed("String","file:///D:/private.mp4")}];
  a.bodyKind="json";
  a.body={nodeType:"object",children:[{name:"items",nodeType:"array",children:[
    {nodeType:"null"},{nodeType:"value",value:{source:"Loop Index"}},
    {nodeType:"value",value:fixed("String","private-text")}
  ]}]};
  return {chains:[chain("root","A",[callChain("leaf")]),chain("leaf","B",[loop(undefined,[a]),midiAction("note_on","local-midi")])],
    settings:{http:{enabled:true,profiles:[{id:"local",name:"private",origin:"http://127.0.0.1:4567",allowed:true,authKind:"basic",username:"user"}]},
      midi:{inputs:[],outputs:[{id:"local-midi",name:"Pad"}]}},triggers:[{id:"trigger",target:"root"}]};
}
test("HTTP v3: Call, Loop, JSON, explicit MIDI and HTTP assignment, excluded values",()=>{
  const d=draft(),before=structuredClone(d);
  const out=wire(portable(d,"root","1.2.1",(_,k)=>k==="command"));
  assert.equal(out.format_version,3);
  assert.doesNotMatch(JSON.stringify(out),/private|127\.0|local-midi|username|allowed|"trigger/);
  const m=checkedModel(out),names=["A2","B2"];
  const ports=new Map([[m.slots[0].id,"local-midi"]]),profiles=new Map([[m.profiles[0].id,"local"]]);
  const values=["file:///C:/Media/sample.mp4","public"];
  assert.throws(()=>prepare(d,m,names,ports));
  assert.throws(()=>prepare(d,m,names,new Map(),profiles,values));
  assert.throws(()=>prepare(d,m,names,ports,profiles,["https://example.org","public"]));
  assert.throws(()=>prepare(d,m,names,ports,profiles,values.slice(0,1)));
  const result=prepare(d,m,names,ports,profiles,values);
  assert.deepEqual(d,before);
  const [parent,child]=result.chains.slice(2);
  assert.equal(parent.actions[0].target,child.id);
  assert(result.revoke.has("local"));
  const a=child.actions[0].actions[0];
  assert.equal(a.stop,false);
  assert.equal(a.profile,"local");
  assert.equal(a.query[1].value.value,values[0]);
  assert.equal(a.body.children[0].children[2].value.value,values[1]);
  assert.deepEqual(wire(writeChain(readChain(wire(writeChain(child))))),wire(writeChain(child)));
});
test("OBS: absent policy defaults on, OFF alone requires v3 and survives cloning",()=>{
  const d=draft(),a=obs();
  a.scene_name.value="Main";
  d.chains=[chain("root","A",[a])];
  const out=wire(portable(d,"root","1.2.1"));
  assert.equal(out.format_version,1);
  assert.equal(checkedModel(out).chains[0].actions[0].stop,true);
  a.stop=false;
  const copy=wire(portable(structuredClone(d),"root","1.2.1"));
  assert.equal(copy.format_version,3);
  assert.deepEqual(copy.http_profiles,[]);
  assert.equal(checkedModel(copy).chains[0].actions[0].stop,false);
  assert.equal(obs("1",a).stop,false);
});
