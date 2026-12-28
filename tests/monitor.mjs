import test from "node:test";
import assert from "node:assert/strict";
import {readFileSync} from "node:fs";
import {matches} from "../src/webui/monitor.js";

test("Monitor copy and history labels are independent of Learn's time limit",()=>{
  for(const [lang,label] of [["ja","表示内容をコピー"],["en","Copy Displayed Events"]]){
    const dict=JSON.parse(readFileSync(new URL(`../src/webui/${lang}.json`,import.meta.url)));
    assert.equal(dict["im.copy"],label);
    assert.match(dict["im.keys"],/60/);
    assert.match(dict["im.limits"],/100.*100 KiB.*60/);
    assert.doesNotMatch(dict["im.limits"],/keyboard/i);
    assert.ok(dict["im.scope"]);
  }
});

test("Keyboard selection includes related outputs and intersects display filters",()=>{
  const rows=[
    {input:7,kind:"keyboard",dir:"IN"},
    {input:7,kind:"keyboard",dir:"OUT",path:[{chain:"stage"}]},
    {input:7,kind:"osc",dir:"OUT",path:[{chain:"stage"}]},
    {input:8,kind:"keyboard",dir:"IN"}
  ];
  const select=f=>rows.flatMap((r,i)=>matches(r,f)?[i]:[]);
  assert.deepEqual(select({kind:"keyboard"}),[0,1,3]);
  assert.deepEqual(select({related:7}),[0,1,2]);
  assert.deepEqual(select({related:7,kind:"keyboard",dir:"OUT",chain:"stage"}),[1]);
  assert.deepEqual(select({related:7,port:"in"}),[]);
});

test("Related I/O matches one input including through, independent of payload and time",()=>{
  const a={kind:"midi",dir:"IN",port:"fader",input:1};
  const rows=[a,{...a,input:2},{kind:"through",dir:"OUT",input:1,source:"fader",port:"bus"},
    {dir:"OUT",kind:"osc",input:1,path:[{chain:"root"},{chain:"leaf"}]},
    {dir:"OUT",kind:"keyboard",input:null}];
  const select=opts=>rows.filter(r=>matches(r,opts)).map(r=>rows.indexOf(r));
  assert.deepEqual(select({related:1}),[0,2,3]);
  assert.deepEqual(select({related:1,dir:"OUT",chain:"leaf"}),[3]);
  assert.deepEqual(select({related:1,port:"fader"}),[0,2]);
  assert.deepEqual(select({related:1,port:"bus"}),[]);
  assert.deepEqual(select({related:2,kind:"through"}),[]);
  assert.deepEqual(select({dir:"OUT",chain:"root"}),[3]);
  assert.deepEqual(select({related:3}),[]);
});
