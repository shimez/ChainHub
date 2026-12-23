import {test} from "node:test";
import assert from "node:assert/strict";
import {keys, candidate, reserved, capture, diagnostic} from "../src/webui/keyboard.js";
import {api,outputApi as keyboardApi,decode,encode} from "../src/webui/config.js";

test("legacy boolean round trips with rows, resets on last deletion and first addition",()=>{
  for(const enabled of [true,false]){
    const config={keyboard:{enabled},chains:[],midi:{},obs:{port:4455},log_mode:"normal",
      osc:{receive:{port:9000},default_destination:{port:9001}},
      triggers:[{enabled:!enabled,match:{mode:"keyboard",key:"K",modifiers:[]}}]};
    const draft=decode(config);
    assert.equal(encode(draft).keyboard.enabled,enabled);
    assert.equal(encode(draft).triggers[0].enabled,!enabled);
    const row=draft.triggers.pop();
    assert.equal(encode(draft).keyboard.enabled,false);
    const empty=decode({...config,triggers:[]});
    empty.triggers.push(row);
    assert.equal(encode(empty).keyboard.enabled,false);
    assert.equal(config.keyboard.enabled,enabled);
  }
});

test("keyboard status keeps warnings visible without exposing counters by default",()=>{
  const live={state:"registered",count:7,saturated:0};
  assert.match(diagnostic(live),/待機/);
  assert.doesNotMatch(diagnostic(live),/\d/);
  assert.match(diagnostic({...live,saturated:12}),/欠落/);
  assert.match(diagnostic({...live,saturated:12},true),/7 件.*12 件/);
  assert.match(diagnostic({...live,state:"release_unconfirmed"}),/解放未確認/);
  assert.match(diagnostic(null,true),/未取得/);
});

test("keyboard manual table and direct registration ambiguity",()=>{
  assert.equal(new Set(keys).size,89);
  for(let i=13;i<=24;i++){
    const key=`F${i}`;
    assert.deepEqual(candidate({code:key,key}),{key,modifiers:[]});
  }
  for(const key of ["Win","F12","NumLock","AltGraph"])assert(!keys.includes(key));
  for(const [code,key,main] of [["KeyA","a","A"],["Digit0","0","Digit0"],["Numpad1","1","Num1"],
    ["NumpadEnter","Enter","Enter"],["ArrowLeft","ArrowLeft","Left"],["F24","F24","F24"]]){
    assert.deepEqual(candidate({code,key,ctrlKey:true}),{key:main,modifiers:["ctrl"]});
  }
  for(const e of [{key:"z"},{repeat:true},{metaKey:true},{isComposing:true},{getModifierState:()=>true},
    {code:"Digit2",key:"@"},{code:"Numpad0",key:"Insert"},{code:"F12",key:"F12"}]){
    assert.equal(candidate({code:"KeyA",key:"a",...e}),undefined);
  }
  assert(reserved("Escape",["shift","ctrl"]));
  assert(reserved("Tab",["alt"]));
  assert(reserved("Delete",["ctrl","alt"]));
});
test("legacy caller does not advertise capability; missing echo or keyboard blocks new UI",async()=>{
  globalThis.sessionStorage={getItem:()=>"mock"};
  let cap,echo=false,config={};
  globalThis.fetch=async(_,options)=>{
    cap=options.headers["X-ChainHub-Keyboard"];
    return Response.json({config},{headers:echo?{"X-ChainHub-Keyboard":"keyboard_v2"}:{}});
  };
  await api("config");
  assert.equal(cap,undefined);
  await assert.rejects(keyboardApi("config"),/対応/);
  assert.equal(cap,"keyboard_v2");
  echo=true;
  await assert.rejects(keyboardApi("config"),/欠落/);
  config.keyboard={enabled:false};
  await assert.rejects(keyboardApi("config"),/欠落/);
  config.keyboard_output={enabled:false};
  assert.deepEqual((await keyboardApi("config")).config,config);
});

test("capture: no input before ack, late end, cancel, disconnect, timeout and privacy",async()=>{
  const sent=[],applied=[];
  let box,pad,arm,ok,cancel,expire;
  globalThis.window=new EventTarget();
  globalThis.document=Object.assign(new EventTarget(),{
    hidden:false,hasFocus:()=>true,body:{append(){}},
    createElement(){
      pad={focus(){}};
      ok={disabled:true};
      cancel={};
      arm={focus(){}};
      box={showModal(){},close(){},remove(){},querySelector:()=>pad,querySelectorAll:()=>[arm,ok,cancel]};
      return box;
    }
  });
  globalThis.sessionStorage={getItem:()=>"mock"};
  const native=globalThis.setTimeout;
  globalThis.setTimeout=(fn,n)=>{assert.equal(n,29500);expire=fn;};
  let begin,end;
  const deferred=()=>Promise.withResolvers();
  const reply=data=>Response.json(data,{headers:{"X-ChainHub-Keyboard":"keyboard_v2"}});
  globalThis.fetch=async(url,options)=>{
    assert.equal(url,"/api/keyboard/capture");
    const body=JSON.parse(options.body);
    sent.push(body);
    if(body.action==="begin"){
      assert.deepEqual(body,{action:"begin",generation:3});
      await begin.promise;
      return reply({token:"mock-lease"});
    }
    assert.deepEqual(body,{action:"end",token:"mock-lease"});
    await end.promise;
    return reply({ended:true});
  };
  try{
    for(const mode of ["early","cancel","blur","offline","pagehide","timeout","late","success"]){
      begin=deferred();end=deferred();
      const pending=capture(3,x=>applied.push(x),()=>{});
      assert(!pad.onkeydown);
      if(mode==="early")cancel.onclick();
      begin.resolve();
      if(mode==="early"){
        end.resolve();
        await pending;
        continue;
      }
      await pending;
      assert(!pad.onkeydown);
      arm.onclick({detail:1});
      pad.onkeydown({code:"Unidentified",key:"synthetic-private-marker"});
      assert(!pad.textContent.includes("synthetic-private-marker"));
      const event={code:"KeyM",key:"m",ctrlKey:true};
      pad.onkeydown({...event,timeStamp:0});
      pad.onkeyup(event);
      assert(ok.disabled);
      pad.onkeydown(event);
      assert(ok.disabled);
      pad.onkeyup(event);
      assert(!ok.disabled);
      if(mode==="cancel")cancel.onclick();
      else if(mode==="timeout")expire();
      else if(["blur","offline","pagehide"].includes(mode))window.dispatchEvent(new Event(mode));
      else {
        const done=ok.onclick();
        if(mode==="late")expire();
        end.resolve();
        await done;
      }
      end.resolve();
      await new Promise(resolve=>setImmediate(resolve));
      if(mode!=="success")assert.equal(applied.length,0);
    }
    assert.deepEqual(applied,[{key:"M",modifiers:["ctrl"]}]);
    assert.equal(sent.length,16);
  }finally{globalThis.setTimeout=native;}
});
