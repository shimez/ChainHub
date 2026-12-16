// Run with node --test tests/osc-picker.mjs (Node 22.7+).
import {test} from "node:test";
import assert from "node:assert/strict";
import {entries} from "../src/webui/osc-catalog.js";
import {addressHint, search, selection} from "../src/webui/osc-picker.js";
import {fixed, osc, encode, decode, chain} from "../src/webui/config.js";
const singles = entries.filter(e => e.args.length === 1);
const multi = entries.filter(e => e.args.length > 1);

test("catalog coverage and combined filters", () => {
  assert.equal(singles.length,87);
  assert.equal(entries.length,112);
  assert.equal(new Set(entries.map(e => e.address)).size,112);
  assert.equal(new Set(entries.map(e => e.group)).size,11);
  for (const [type,count] of Object.entries({Int32:34,Float32:27,Bool:23,String:3})) {
    assert.equal(singles.filter(e => e.args[0].type === type).length,count);
  }
  assert.deepEqual(search("撮影","カメラ").map(e => e.address),["/usercamera/Capture","/usercamera/CaptureDelayed"]);
  assert.equal(search("/USERCAMERA/Zoom")[0].label,"ズーム");
  assert.equal(search("ジャンプ","基本操作")[0].address,"/input/Jump");
  assert.equal(search("非線形")[0].address,"/usercamera/FlySpeed");
  assert.equal(search("非線形","基本操作").length,0);
  assert.equal(addressHint(osc("/input/jump")),"");
});

test("new arguments and confirmed type resets round-trip through the editor", () => {
  const actions = [];
  for (const entry of singles) {
    const {type} = entry.args[0];
    const value = {Int32:"0",Float32:"0",Bool:"False",String:""}[type];
    for (const action of [osc(),osc("/old",type === "Int32" ? fixed("String","old") : fixed("Int32","42"))]) {
      const before = structuredClone(action);
      const change = selection(action,entry);
      assert.deepEqual(action,before);
      assert.equal(Boolean(change.confirmation),before.args.length === 1);
      change.apply();
      assert.equal(action.address,entry.address);
      assert.deepEqual(action.args,[fixed(type,value)]);
      actions.push(action);
    }
  }
  const draft = {chains:[chain("id","test",actions)],triggers:[],
    settings:{receive:"Local Only",port:"9001",ip:"127.0.0.1",destination:"9000",log:"Normal",
      midi:{enabled:false,inputs:[],outputs:[],default_output_id:""},
      obs:{enabled:false,ip:"127.0.0.1",port:"4455"}}};
  const config = JSON.parse(JSON.stringify(encode(draft)));
  assert.deepEqual(decode(config).chains[0].actions,actions);
});

test("selection preserves matching values, references, argument order and destination", () => {
  const input = {...fixed(),source:"Input Argument",index:"7"};
  const index = {...fixed(),source:"Loop Index"};
  const [zoom] = search("/usercamera/Zoom");
  for (const args of [[fixed("Float32","21.50")],[input],[index],[fixed(),input,index,fixed("String","x")]]) {
    const action = {...osc("/old",...args),override:true,ip:"192.0.2.1",port:"9100"};
    const before = structuredClone(action);
    const change = selection(action,zoom);
    assert.ok(!change.confirmation);
    change.apply();
    assert.deepEqual(action,{...before,address:zoom.address});
    assert.equal(addressHint(action).includes("注意："),args.length === 1 && args[0] === index);
  }
});

test("multi-argument input addresses and initial values", () => {
  assert.equal(search("通知音","チャット")[0].address,"/chatbox/input");
  assert.equal(search("左眼","トラッキング").length,2);
  const eyes = {CenterPitchYaw:[0,0],CenterPitchYawDist:[0,0,1],CenterVec:[0,0,1],
    CenterVecFull:[0,0,1],LeftRightPitchYaw:[0,0,0,0],LeftRightVec:[0,0,1,0,0,1]};
  assert.equal(multi.length,25);
  for (const entry of multi) {
    const action = osc();
    selection(action,entry).apply();
    if (entry.address === "/chatbox/input") {
      assert.deepEqual(action.args,[fixed("String",""),fixed("Bool","False")]);
      assert.deepEqual(entry.args.map(a=>[a.type,!!a.omitted]),[["String",false],["Bool",false],["Bool",true]]);
      assert.match(addressHint(action),/省略時 true/);
    } else {
      const eye = entry.address.startsWith("/tracking/eye/");
      if (!eye) {
        assert.match(entry.address,/^\/tracking\/trackers\/([1-8]|head)\/(position|rotation)$/);
        assert.deepEqual(entry.args.map(a=>a.name),["X","Y","Z"]);
      }
      const expected = eye ? eyes[entry.address.split("/").pop()] : [0,0,0];
      assert.deepEqual(action.args,expected.map(n=>fixed("Float32",String(n))));
      assert.ok(entry.args.every(a=>!a.omitted));
    }
  }
});

test("chat accepts two or three fixed arguments and requires opt-in to discard references", () => {
  const [chat] = search("/chatbox/input");
  const text = fixed("String","挨拶"), send = fixed("Bool","True");
  for (const args of [[text,send],[text,send,fixed("Bool","False")]]) {
    const action = osc("/old",...args);
    const change = selection(action,chat);
    assert.ok(!change.confirmation);
    change.apply();
    assert.deepEqual(action,osc(chat.address,...args));
  }
  for (const args of [[text],[send,text],[text,send,fixed()], [text,send,send,send],
      [{...fixed(),source:"Input Argument",index:"3"},{...fixed(),source:"Loop Index"}]]) {
    const action = {...osc("/old",...args),override:true,port:"12345"};
    const before = structuredClone(action);
    const change = selection(action,chat);
    assert.match(change.confirmation,/破棄/);
    assert.deepEqual(action,before);
    change.apply();
    assert.deepEqual(action,{...before,address:chat.address});
    change.replace();
    assert.deepEqual(action,{...before,address:chat.address,args:[fixed("String",""),fixed("Bool","False")]});
  }
});
