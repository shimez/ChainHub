import test from "node:test";
import assert from "node:assert/strict";
import * as F from "../src/webui/folders.js";
test("chain picker follows draft order and keeps global numbers, including excluded names",()=>{
  const chains=["Live","Live","カメラ😀","Live",""].map((name,id)=>({name,id:String(id)}));
  const d={chains,list_layout:{chains:{folders:[
    {id:"f",name:"Studio",items:["3","2","0"]},{id:"e",name:"Empty",items:[]}
  ],unfiled:["4","1"]}}};
  const display=c=>c.name||"Untitled";
  const refs=new Map([["0",[{caller:chains[2]}]],["2",[{caller:chains[1]}]],["1",[{caller:chains[2]}]]]);
  const call=F.chainChoices(d,display,"0",F.ancestors("0",refs));
  assert.deepEqual(call("").map(g=>g.rows.map(r=>r.id)),[["3","2","0"],["4","1"]]);
  assert.deepEqual(call(" lIVe ").flatMap(g=>g.rows.map(r=>[r.label,r.disabled])),[["#4 · Live",false],["#1 · Live",true],["#2 · Live",true]]);
  assert.deepEqual(call("studio")[0].rows.map(r=>r.disabled),[false,true,true]);
  assert.equal(call("ラ😀")[0].rows[0].id,"2");
  assert.equal(call("untitled")[0].rows[0].id,"4");
  for(const q of ["Empty","Unfiled","[.*","ﾒﾗ"])assert.deepEqual(call(q),[]);
  const all=F.chainChoices(d,display)("");
  assert.equal(all.flatMap(g=>g.rows).length,5);
  assert(all.every(g=>g.rows.every(r=>!r.disabled)));
  chains[3].name="<new>";
  F.move(d,"chains","3",undefined,"inside");
  assert.equal(F.chainChoices(d,display)("<new>")[0].rows[0].id,"3");
  assert.deepEqual(chains.map(c=>c.id),["0","1","2","3","4"]);
});
test("chain picker handles empty, single and large unfiled lists",()=>{
  for(const n of [0,1,50,100]){
    const d={chains:Array.from({length:n},(_,i)=>({id:String(i),name:`Chain ${i}`}))};
    const find=F.chainChoices(d,c=>c.name);
    assert.equal(find("").flatMap(g=>g.rows).length,n);
    assert.equal(find("Chain 99").length,Number(n===100));
    if(n)assert.equal(find("")[0].heading,false);
    if(n===1)assert.equal(F.chainChoices(d,c=>c.name,"0")("")[0].rows[0].disabled,true);
  }
});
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
