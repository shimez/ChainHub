import test from "node:test";
import assert from "node:assert/strict";
import {matches} from "../src/webui/monitor.js";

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
