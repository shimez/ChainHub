import test from "node:test";
import assert from "node:assert/strict";
import * as F from "../src/webui/folders.js";
for(const key of ["chains","triggers"])test(`${key}: layout never sorts the execution array`,()=>{
  const d={chains:[],triggers:[]};
  F.append(d,key,[{id:"a",enabled:false},{id:"b",enabled:true}]);
  assert.ok(!d.list_layout);
  const list=F.view(d,key);
  list.folders.push({name:"One",id:"x",items:[]},{name:"Two",id:"y",items:[]});
  F.put(d,key,list);
  const original=structuredClone(d[key]);
  assert.ok(F.move(d,key,"y","x","before"));
  assert.ok(F.move(d,key,"a","x","inside"));
  for(const target of ["a","unknown","y"])assert.equal(F.move(d,key,"a",target,"before"),false);
  F.remove(d,key,"x");F.remove(d,key,"y");
  assert.deepEqual(F.view(d,key).unfiled,["b","a"]);
  assert.deepEqual(d[key],original);
  assert.ok(F.move(d,key,"b","a","after"));
  assert.ok(!d.list_layout);
  list.folders.push({name:"One",id:"x",items:[]});
  F.put(d,key,list);
  F.append(d,key,[{id:"c"}],"x");
  F.append(d,key,[{id:"d"},{id:"e"}]);
  assert.deepEqual(list.folders[0].items,["c"]);
  assert.deepEqual(list.unfiled,["a","b","d","e"]);
  F.remove(d,key,"c");
  assert.deepEqual(list.folders[0].items,[]);
});
test("J2 scalar and exact name comparison",()=>{
  const list={folders:[{id:"x",name:"A"},{id:"y",name:"é"}]};
  for(const n of ["a","Ａ","e\u0301","😀".repeat(64)])assert.equal(F.nameError(list,n),undefined);
  for(const n of [""," ","\u0001","x\u0085","\ud800","😀".repeat(65),"A","é"])assert.ok(F.nameError(list,n));
  assert.equal(F.nameError(list,"A","x"),undefined);
});
test("etag conflict preserves peer changes; unsaved IDs stay local",async()=>{
  const saved={list_layout:{chains:{folders:[{id:"a"},{id:"b"}]}}};
  let store={etag:null,chains:[],triggers:[]},writes=0;
  const p=F.preferences(async(_,body)=>{
    if(!body)return store;
    if(!writes++){store={...store,chains:["b"],etag:"peer"};throw {error:"conflict"};}
    return store=JSON.parse(body);
  },()=>{});
  await p.load(saved);
  await p.set("chains","z",true,"r");
  assert.equal(writes,0);
  p.discard();assert.equal(p.closed("chains","z"),false);
  await p.set("chains","a",true,"r");
  assert.deepEqual(store.chains,["b","a"]);
});
