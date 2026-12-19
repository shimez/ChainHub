import assert from "node:assert/strict";
import test from "node:test";
import {setLocale,tr} from "../src/webui/i18n.js";
import {describe,apiMessage} from "../src/webui/messages.js";

const raw='原文 <img src=x onerror="alert(1)"> {code} [phase.error:reason]';
const start={code:"phase.starting"};
const error=reason=>({code:"phase.error",args:{reason}});
const generation=value=>({code:"phase.receiving",args:{generation:value}});
const depth=value=>({code:"validation.depth",args:{maxDepth:value,path:"A → B"}});
const number=(code,value)=>({code,args:{code:value}});
const max="18446744073709551615";

for(const locale of ["ja","en"]){
  const check=(name,fn)=>test(`${locale}: ${name}`,()=>{
    setLocale(locale);
    const fallback=`${tr("diagnostic.unknown")}\n${tr("diagnostic.raw")}: ${raw}`;
    fn((detail,closeCode)=>assert.equal(describe(detail,raw,closeCode),fallback,JSON.stringify(detail)));
  });

  check("unknown, missing and malformed details fall back once",reject=>{
    for(const d of [null,{},[],{code:"future"},{code:"__proto__"},{code:["phase.starting"]},
      {code:"phase.error"},{code:"phase.error",args:null},{code:"phase.starting",args:[]},
      {code:"validation.depth",args:{maxDepth:16}},{code:"disk.obsolete",args:{path:42}},
      {code:"midi.release_pending",args:{ports:"0"}},{code:"phase.starting",args:{reason:"x"}},
      {reason:start,outcome:"future"},{reason:start,chain:1},{reason:{code:"future"},outcome:"unknown"},
      {chain:"A",reason:error({code:"future"})}])reject(d);
    assert.equal(describe(null,null),"");
    assert.equal(describe(error(null),""),tr("diagnostic.unknown"));
    assert.equal(apiMessage("config/validate",{detail:depth("invalid"),message:raw}),describe(null,raw));
  });
  check("generation and request are exact unsigned decimal strings",reject=>{
    for(const n of ["0","1","9007199254740993",max]){
      assert.equal(describe(generation(n),raw),tr("phase.receiving",{generation:n}));
      assert.equal(describe({code:"phase.preparing",args:{phase:start,request:n}},raw),
        tr("phase.preparing",{phase:tr("phase.starting"),request:n}));
    }
    for(const n of [null,1,-1,true,"","-1","+1","01","1.0","1e3","1 "," 1","１","18446744073709551616","1".repeat(21)]){
      reject(generation(n));
      reject({code:"phase.preparing",args:{phase:"text",request:n}});
    }
  });
  check("safe depth integer and uppercase eight-digit WinRT code",reject=>{
    for(const n of [1,16,Number.MAX_SAFE_INTEGER])
      assert.equal(describe(depth(n),raw),tr("validation.reason.depth",{maxDepth:n,path:"A → B"}));
    for(const n of ["invalid","16",null,false,-1,0,1.5,NaN,Infinity,Number.MAX_SAFE_INTEGER+1])reject(depth(n));
    for(const code of ["00000000","80070005","FFFFFFFF"])
      assert.equal(describe(number("midi.send_failed",code),raw),tr("midi.reason.sendFailed",{code}));
    for(const code of [12345678,"ABCDEF0","012345678","0x000000","abcdefff","0000000G"])reject(number("midi.send_failed",code));
  });
  check("u16 Close and u32 RequestStatus; only Close permits an omitted code",reject=>{
    for(const [id,limit,key] of [["obs.close",65535,"obs.failure.close"],["obs.status",4294967295,"obs.failure.status"]]){
      for(const n of [0,limit]){
        const text=describe(number(id,n),raw);
        assert.ok(text.includes(String(n))&&!text.includes(raw));
        assert.ok(text.startsWith(tr(key,{code:n,reason:""}).trim()));
      }
      for(const n of [-1,limit+1,1.5,"600",null,true,Infinity])reject(number(id,n),4009);
      reject({code:id});
    }
    reject({code:"obs.status"},600);
    reject({code:"obs.close"},65536);
    for(const n of [0,4009,65535])for(const detail of [{code:"obs.close"},{code:"obs.close",args:{}}])
      assert.equal(describe(detail,raw,n),describe(number("obs.close",n),raw));
  });
  check("root, child, cause; external text stays literal",reject=>{
    const translated=reason=>tr("phase.error",{reason});
    assert.equal(describe(error(error(start)),raw),translated(translated(tr("phase.starting"))));
    assert.equal(describe(error(raw),raw),translated(raw));
    assert.equal(describe(error(error(error(raw))),raw),translated(translated(translated(raw))));
    assert.equal(describe({code:"phase.phase_save_failed",args:{phase:"phase.starting",reason:raw}},raw),
      tr("phase.phaseSaveFailed",{phase:"phase.starting",reason:raw}));
    for(const d of [error(error(error(start))),error({code:"unknown"}),error(generation("-1")),
      error(error(depth("16"))),error(false),error({reason:start}),error([]),
      {code:"phase.phase_save_failed",args:{phase:start,reason:error({code:"unknown"})}}])reject(d);
    const suffix=`\n${tr("diagnostic.raw")}: ${raw}`;
    assert.equal(describe({reason:start},raw),tr("phase.starting")+suffix);
    assert.equal(describe({chain:"A",reason:start},raw),tr("midi.actionDetail",{chain:"A",reason:tr("phase.starting")})+suffix);
  });
}
