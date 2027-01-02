import {test} from "node:test";
import assert from "node:assert/strict";
import {checkedModel,portable,prepare,namesFor,filename,checkRequest,inspectFile} from "../src/webui/chain-file.js";
import {chain,osc,loop,callChain,wait,midiAction,changeMidiMessage,sendVoices,fixed,readChain,writeChain,parseWire,obsChoices,obs,encode} from "../src/webui/config.js";
import {setLocale} from "../src/webui/i18n.js";

const wire=x=>parseWire(JSON.stringify(x));
const notes=["note_on","note_off","note_on_off"];
for(const from of notes)for(const to of notes)if(from!==to){
  test(`MIDI ${from} -> ${to}: compatible values, defaults and wire keys`,()=>{
    for(const output of ["","out-original"])for(const dynamic of [false,true]){
      const a=midiAction(from,output), initial=midiAction(to,output);
      for(const [i,v] of Object.values(a.values).entries()){
        if(dynamic)Object.assign(v,{source:"Input Argument",index:String(i+1),
          convert:{kind:"linear",from:"float32",to:"int32",in_min:"0",in_max:"1",out_start:"1",out_end:"16",out_of_range:"clamp"}});
        else v.value=["16","127","91"][i];
      }
      if("hold_ms" in a)a.hold_ms="86400000";
      const old=structuredClone(a.values);
      changeMidiMessage(a,to);
      initial.values.channel=old.channel;
      initial.values.note=old.note;
      if(old.velocity&&initial.values.velocity)initial.values.velocity=old.velocity;
      assert.deepEqual(a,initial);
      if(to==="note_off")assert.deepEqual(a.values.release_velocity,fixed("Int32","0"));
      const encoded=wire(writeChain(chain("a","A",[a])));
      assert.deepEqual(wire(writeChain(readChain(encoded))),encoded);
    }
  });
}
test("MIDI retains invalid zero for validation, discards hold and allows off edits",()=>{
  const a=midiAction();
  a.values.velocity.value="0";
  changeMidiMessage(a,"note_on_off");
  assert.equal(a.values.velocity.value,"0");
  a.hold_ms="321";
  changeMidiMessage(a,"note_off");
  a.values.release_velocity.value="127";
  assert.equal(wire(writeChain(chain("a","A",[a]))).actions[0].release_velocity.value.value,127);
  changeMidiMessage(a,"note_on_off");
  assert.deepEqual(a,midiAction("note_on_off"));
});
test("MIDI all other transitions still use generator defaults with original channel and output",()=>{
  for(const from of Object.keys(sendVoices))for(const to of Object.keys(sendVoices)){
    if(from===to||notes.includes(from)&&notes.includes(to))continue;
    const a=midiAction(from,"port",fixed("Int32","8"));
    for(const [k,v] of Object.entries(a.values))if(k!=="channel")v.value="37";
    changeMidiMessage(a,to);
    assert.deepEqual(a,midiAction(to,"port",fixed("Int32","8")));
  }
});
function fixture(){
  const port="out-original",destination={id:port,name:"Same",binding:{path:"OS-PRIVATE"}};
  const a=chain("a","A",[callChain("b"),loop(undefined,[callChain("c"),callChain("b")])],"Restart");
  const b=chain("b","B",[callChain("c"),midiAction("note_on",port)]);
  const c=chain("c","C",[midiAction("note_on",port),midiAction(),wait("10")]);
  return {chains:[a,b,c,chain("orphan","Exclude",[callChain("dangling")])],
    triggers:[{id:"trigger",target:"loose",name:"Private",kind:"OSC",mode:"Address Only"}],
    settings:{keyboard:{enabled:false},obs:{port:"4455",password:"SECRET"},port:"8000",destination:"9000",log:"Normal",
      midi:{inputs:[{id:"input"}],outputs:[destination],default_output_id:port}}};
}
test("pair in a reachable dependency selects v4 only for roots that reach it",()=>{
  const d=fixture(), pair=midiAction("note_on_off","out-original");
  pair.hold_ms="250";
  d.chains[1].actions.push(loop(undefined,[pair]));
  const x=wire(portable(d,"a","1.5.1"));
  d.list_layout={chains:{folders:[{id:"f1",name:"private folder",items:["a"]},{id:"f2",name:"other",items:["b"]}],unfiled:["orphan","c"]}};
  const classified=wire(portable(d,"a","1.5.1"));
  assert.notEqual(classified.root_chain_id,x.root_chain_id);
  const canonical=file=>{
    const ids=new Map();
    return JSON.stringify(file).replace(/[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}/g,id=>{
      if(!ids.has(id))ids.set(id,ids.size);
      return `id${ids.get(id)}`;
    });
  };
  assert.equal(canonical(classified),canonical(x));
  assert.equal(x.format_version,4);
  assert.deepEqual(x.http_profiles,[]);
  assert.equal(checkedModel(x).chains[1].actions[2].actions[0].hold_ms,"250");
  assert.equal(portable(d,"c","1.5.1").format_version,1);
  assert.throws(()=>checkedModel({...x,format_version:3}));
});
test("single root and shared DAG in a Loop use only fresh file-local keys",()=>{
  const d=fixture(), snapshot=structuredClone(d);
  const x=portable(d,"a","1.0.1");
  const [a,b,c]=x.chains;
  assert.equal(x.chains.length,3);
  assert.equal(x.root_chain_id,a.id);
  assert.equal(a.retrigger,"restart");
  assert.equal(a.actions[0].chain_id,b.id);
  assert.deepEqual(a.actions[1].actions.map(y=>y.chain_id),[c.id,b.id]);
  assert.equal(b.actions[0].chain_id,c.id);
  assert.equal(x.midi_outputs.length,1);
  assert.equal(c.actions[0].output.output_id,x.midi_outputs[0].id);
  assert.deepEqual(c.actions[1].output,{mode:"default"});
  assert.doesNotMatch(JSON.stringify(x),/out-original|OS-PRIVATE|SECRET|Private|Exclude|triggers|settings|binding/);
  assert.deepEqual(d,snapshot);
  assert.throws(()=>portable(d,"orphan","1.0.1"));
  d.chains[0].actions=[];
  assert.equal(portable(d,"a","1.0.1").chains.length,1);
});
test("repeat import, no accidental repair, no automatic MIDI assignment",()=>{
  const d=fixture(), model=checkedModel(wire(portable(d,"a","1.0.1")));
  const old=structuredClone(d), names=namesFor(model.chains,d.chains);
  const add=pick=>prepare(d,model,names,pick);
  assert.throws(()=>add(new Map()));
  assert.throws(()=>add(new Map([[model.slots[0].id,"input"]])));
  const gen=crypto.randomUUID;
  let r;
  try {
    const collision=["a","loose","dangling",model.root,"out-original","new1","new1","new2","new3"];
    crypto.randomUUID=()=>collision.shift();
    r=add(new Map([[model.slots[0].id,""]]));
    assert.equal(r.root,"new1");
    assert.equal(r.chains[4].actions[0].target,"new2");
    assert.equal(r.chains[4].actions[1].actions[0].target,"new3");
    assert.equal(r.chains[5].actions[1].output,"");
    crypto.randomUUID=()=>"loose";
    assert.throws(()=>add(new Map()));
  }finally{crypto.randomUUID=gen;}
  assert.deepEqual(d,old);
  d.chains=r.chains;
  const again=prepare(d,model,namesFor(model.chains,d.chains),new Map([[model.slots[0].id,"out-original"]]));
  assert.equal(again.chains[7].name,"A (3)");
  assert.equal(again.chains[8].actions[1].output,"out-original");
  assert.equal(new Set(again.chains.map(c=>c.id)).size,10);
  d.settings.midi.default_output_id="";
  assert.throws(()=>add(new Map([[model.slots[0].id,"out-original"]])));
});
test("CIO-R02 UTF-8 exact cap, overflow, reserved original names and double digits",()=>{
  const rows=(...names)=>names.map(name=>({name}));
  assert.deepEqual(namesFor(rows("A","A (2)","A"),rows(" A ")),["A (3)","A (2)","A (4)"]);
  for(const unit of ["a","あ","🎹"]){
    const text=unit.repeat(Math.floor(16379/Buffer.byteLength(unit)));
    for(const extra of [0,1]){
      const base=text+"x".repeat(16379-Buffer.byteLength(text)+extra);
      const existing=rows(base,...Array.from({length:8},(_,i)=>base+` (${i+2})`));
      const before=structuredClone(existing);
      if(extra)assert.throws(()=>namesFor(rows("ok",base),existing),/16,384/);
      else assert.equal(namesFor(rows(base),existing)[0],base+" (10)");
      assert.deepEqual(existing,before);
    }
  }
});
test("Float32, signed zero, integer tokens, conversions and OBS presets survive both directions",()=>{
  const a=osc("/safe",fixed("Float32","-0"),fixed("Float32","1.1754944e-38"),fixed("Int32","-2147483648"),
    {...fixed(),source:"Input Argument",index:"18446744073709551615",convert:{kind:"linear",from:"float32",to:"int32",in_min:"-0",in_max:"1",out_start:"0",out_end:"1",out_of_range:"clamp"}});
  Object.assign(a,{override:true,ip:"192.0.2.1",port:"9000"});
  const d=fixture();
  d.chains[0].actions=[a,...obsChoices.map((_,i)=>{
    const o=obs(String(i));
    if("scene_item_id" in o)Object.assign(o,{scene_name:"Scene",scene_item_id:"9007199254740991"});
    return o;
  })];
  const x=wire(portable(d,"a","1.0.1")), m=checkedModel(x);
  assert.equal(m.chains[0].actions.length,32);
  assert.deepEqual(m.chains.map(c=>wire(writeChain(c))),x.chains);
  assert.equal(m.chains[0].actions[0].args[3].index,"18446744073709551615");
  assert.equal(m.chains[0].actions[0].args[0].value,"-0");
  x.chains[0].actions[0].unexpected=1;
  assert.throws(()=>checkedModel(x));
});
test("safe Windows filename and aggregate validate request limit",()=>{
  for(const n of ["..","con.txt","nul","LPT1","COM¹.ext","aux .txt"])assert.equal(filename(n),"Action-Chain.chainhub.json");
  assert.equal(filename("A/:?*\u202e."),"A_____.chainhub.json");
  assert.equal(filename("a".repeat(79)+"🎹"),"a".repeat(79)+".chainhub.json");
  const d=fixture(), secret={action:"keep"};
  checkRequest(d,"midi_v6",{},secret);
  const bytes=Buffer.byteLength(JSON.stringify({format:"midi_v6",base:{},config:encode(d),secret}));
  d.chains[0].name+="a".repeat(2097152-bytes);
  checkRequest(d,"midi_v6",{},secret);
  d.chains[0].name+="a";
  assert.throws(()=>checkRequest(d,"midi_v6",{},secret),/2 MiB/);
});
test("16 identical labels, default tracking, explicit merge, removed output and selection ticket",()=>{
  const d=fixture(), m=d.settings.midi;
  m.outputs=Array.from({length:16},(_,i)=>({id:`d${i}`,name:"Same",binding:{kind:"manual"},token:"TICKET"}));
  m.default_output_id="d0";
  d.chains[0].actions=m.outputs.map(o=>midiAction("note_off",o.id));
  d.chains[0].actions.push(midiAction());
  const x=portable(d,"a","1.0.1");
  assert.equal(x.midi_outputs.length,16);
  assert.doesNotMatch(JSON.stringify(x),/TICKET/);
  const model=checkedModel(wire(x)), picks=new Map(model.slots.map((s,i)=>[s.id,i?"d0":""]));
  const add=()=>prepare(d,model,["A (2)"],picks);
  const r=add().chains.at(-1);
  assert.deepEqual(r.actions.map(a=>a.output),["",...Array(15).fill("d0"),""]);
  m.default_output_id="d1";
  assert.equal(r.actions[1].output,"d0");
  assert.equal(writeChain(r).actions[0].output.mode,"default");
  assert.equal(m.outputs[0].token,"TICKET");
  m.outputs.shift();
  assert.throws(add);
  model.chains[0].actions.pop();
  m.default_output_id="";
  for(const key of picks.keys())picks.set(key,"d1");
  assert.equal(add().chains.at(-1).actions.length,16);
  m.outputs=[];
  assert.throws(add);
});
test("diamond: unsaved shared leaf appears once; unrelated invalid edits stay local",()=>{
  const d=fixture();
  d.chains.push(chain("leaf","Leaf",[wait("42")]));
  d.chains[1].actions=[callChain("leaf")];
  d.chains[2].actions=[loop(undefined,[callChain("leaf")])];
  d.chains[3].actions.push(wait("invalid"));
  d.chains[4].actions[0].duration.value="128";
  const x=wire(portable(d,"a","1.0.1"));
  assert.equal(x.chains.length,4);
  assert.equal(x.chains[3].actions[0].duration_ms.value.value,128);
  const model=checkedModel(x);
  const [a,b,c,last]=prepare(d,model,namesFor(model.chains,d.chains),new Map()).chains.slice(-4);
  assert.equal(a.actions[0].target,b.id);
  assert.equal(b.actions[0].target,last.id);
  assert.equal(c.actions[0].actions[0].target,last.id);
});
test("unchanged bytes to inspector, failures cannot become success",async()=>{
  setLocale("en");
  const input=new TextEncoder().encode('{"x":1,"x":2}').buffer;
  const signal=new AbortController().signal;
  const old=fetch;
  globalThis.sessionStorage={getItem:()=>"test"};
  try{
    let calls=0;
    globalThis.fetch=async(url,o)=>{
      calls++;
      assert.equal(url,"/api/chain-file/inspect");
      assert.equal(o.body,input);
      assert.equal(o.headers["X-ChainHub-Keyboard"],"keyboard_v2");
      assert.equal(o.headers["X-ChainHub-HTTP"],"http_v1");
      assert.equal(o.headers["X-ChainHub-Pair"],"pair_v1");
      assert.equal(o.headers["X-ChainHub-Layout"],"layout_v1");
      return Response.json({error:"chain_file",code:"duplicate_key"},{status:422,headers:{"X-ChainHub-Layout":"layout_v1","X-ChainHub-Keyboard":"keyboard_v2","X-ChainHub-HTTP":"http_v1","X-ChainHub-Pair":"pair_v1"}});
    };
    await assert.rejects(inspectFile(input,signal),/JSON/);
    await assert.rejects(inspectFile(new ArrayBuffer(524289),signal),/512/);
    assert.equal(calls,1);
    globalThis.fetch=async()=>Response.json({valid:true});
    await assert.rejects(inspectFile(input,signal));
  }finally{globalThis.fetch=old;delete globalThis.sessionStorage;}
});
test("only reachable Keyboard requires v2; no permission in file",()=>{
  const d=fixture(),release={kind:"Keyboard",message:"release_all"};
  d.settings.output=true;
  d.chains[3].actions=[release];
  const exportRoot=()=>wire(portable(d,"a","1.1.1"));
  const old=exportRoot();
  assert.equal(old.format_version,1);
  assert.throws(()=>checkedModel({...old,format_version:2}));
  d.chains[2].actions.push(loop(undefined,[release]));
  const next=exportRoot();
  assert.equal(next.format_version,2);
  assert(!JSON.stringify(next).includes("keyboard_output"));
  assert.equal(checkedModel(next).chains.length,3);
  assert.throws(()=>checkedModel({...next,format_version:1}));
});
