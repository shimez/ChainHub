import {test} from "node:test";
import assert from "node:assert/strict";
import {portable,checkedModel,prepare} from "../src/webui/chain-file.js";
import {request,chain,loop,fixed,obs,readChain,writeChain,callChain,midiAction,parseWire} from "../src/webui/config.js";
import {operations,selection,identify} from "../src/webui/http-catalog.js";
import {setOperation,summary} from "../src/webui/http.js";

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
test("v4 wins in either order, rebinds HTTP and MIDI and revokes permission",()=>{
  for(const reverse of [false,true]){
    const d=draft(), a=obs();
    a.stop=false;
    const leaf=d.chains[1].actions;
    leaf.push(a,{kind:"Keyboard",message:"release_all"},midiAction("note_on_off","local-midi"));
    if(reverse)leaf.reverse();
    const out=wire(portable(d,"root","1.5.1",(_,k)=>k==="command"));
    assert.equal(out.format_version,4);
    assert.equal(out.http_profiles.length,1);
    assert.doesNotMatch(JSON.stringify(out),/private|127\.0|local-midi|username|allowed|"trigger/);
    const m=checkedModel(out);
    const result=prepare(d,m,["A2","B2"],new Map([[m.slots[0].id,"local-midi"]]),new Map([[m.profiles[0].id,"local"]]),["file:///C:/Media/sample.mp4","public"]);
    assert(result.revoke.has("local"));
    assert.equal(result.chains[2].actions[0].target,result.chains[3].id);
    assert.equal(result.chains[3].actions.find(x=>x.message==="note_on_off").output,"local-midi");
  }
});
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

function withCatalog(op){
  const d=draft();
  const a={...request(),profile:"local",timeout:"876",stop:false};
  setOperation(a,op);
  d.chains=[chain("root","A",[a])];
  const exported=()=>wire(portable(d,"root","1.2.1"));
  return {a,exported,d};
}
const volume=operations.find(o=>o.query.command==="volume");
test("catalog: all nine official commands travel without moving credentials, grants or local files",()=>{
  assert.equal(operations.length,9);
  for(const op of operations){
    const {a,d,exported}=withCatalog(op);
    const file=op.query.command==="in_play";
    if(file)a.query[1].value.value="file:///C:/private.mp4";
    assert.equal(identify(a),op);
    assert.equal(selection(a,op),"keep");
    const out=exported();
    assert.doesNotMatch(JSON.stringify(out),/private|127\.0|username|allowed|secret_dpapi|approvals/);
    const m=checkedModel(out),slots=new Map([[m.profiles[0].id,"local"]]);
    if(file)assert.throws(()=>prepare(d,m,["copy"],new Map(),slots));
    const added=prepare(d,m,["copy"],new Map(),slots,file?["file:///C:/new.mp4"]:[]);
    const b=added.chains.at(-1).actions[0];
    assert.equal(b.query[0].value.value,op.query.command);
    assert.equal(identify(b),op);
    assert.equal(b.timeout,"876");
    assert.equal(b.stop,false);
    assert(added.revoke.has("local"));
  }
});
test("catalog: edited requests, extra fields, spoofed identifiers, and user text remain private by default",()=>{
  for(const edit of [
    a=>a.method="POST",a=>a.path="/other",a=>a.headers.push({name:"X-Test",value:"abc"}),
    a=>a.query.reverse(),a=>a.query.push(structuredClone(a.query[0])),
    a=>a.query[0].name="other",a=>a.query[0].value.value="private-command",
    a=>a.query[1].value=fixed("String","private-input"),
    a=>{a.bodyKind="text";a.body=fixed("String","private-body");}
  ]){
    const {a,exported}=withCatalog(volume);
    edit(a);a.catalog=volume.id;
    assert.equal(identify(a),undefined);
    const out=exported(),command=out.chains[0].actions[0].query.find(q=>q.value.rebind);
    assert.equal(command.value.rebind,"text");
    assert.doesNotMatch(JSON.stringify(out),/private-|\"value\":\"volume\"/);
  }
});
test("catalog: changing operation asks before losing input; custom sources survive re-selection",()=>{
  const a=request();
  a.timeout="499";a.profile="local";a.stop=false;
  assert.equal(selection(a,volume),"apply");
  for(const patch of [{path:"/test"},{method:"DELETE"},{headers:[{}]},{bodyKind:"json"},{query:[{}]}]){
    assert.equal(selection({...a,...patch},volume),"confirm");
  }
  setOperation(a,volume);
  a.query[1].value={source:"Input Argument",index:"7",convert:{kind:"linear",from:"int32",to:"int32",
    in_min:"0",in_max:"127",out_start:"0",out_end:"256",out_of_range:"clamp"}};
  const before=structuredClone(a);
  assert.equal(selection(a,volume),"keep");
  assert.equal(selection(a,operations[0]),"confirm");
  assert.deepEqual(a,before);
  a.query[1].value={source:"Loop Index"};
  assert.equal(selection(a,volume),"keep");
  assert.equal(summary(a),"GET /requests/status.json");
  setOperation(a,operations[0]);
  assert.deepEqual([a.profile,a.timeout,a.stop],["local","499",false]);
});
