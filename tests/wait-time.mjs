import {test} from "node:test";
import assert from "node:assert/strict";
import {wait} from "../src/webui/config.js";
import {waitTime} from "../src/webui/values.js";

test("fixed Wait retains millisecond precision and omits zero units",()=>{
  for (const [ms,label] of [
    ["1","0.001秒"],["10","0.01秒"],["500","0.5秒"],["1000","1秒"],
    ["59999","59.999秒"],["60000","1分"],["60001","1分0.001秒"],
    ["61005","1分1.005秒"],["123400","2分3.4秒"],["3599999","59分59.999秒"],
    ["3600000","1時間"]
  ]) {
    const duration=Object.freeze(wait(ms).duration);
    assert.equal(waitTime(duration),label,ms);
  }
});

test("no time hint for invalid or dynamic Wait",()=>{
  for (const ms of [""," ","0","-1","01","1.5","1e3","abc","3600001","99999999"]) {
    assert.equal(waitTime(wait(ms).duration),"",ms);
  }
  for (const source of ["Input Argument","Loop Index"]) {
    assert.equal(waitTime({...wait("500").duration,source}),"");
  }
});
