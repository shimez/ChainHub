import {tr} from "./i18n.js";
import {apiMessage} from "./messages.js";
// The editor keeps incomplete input as text. Only the core decides whether
// a candidate is valid. Preserve integer tokens (including large OSC indices)
// and Float32 spelling rather than rounding them through a JS Number.
const types = { int32:"Int32", float32:"Float32", string:"String", bool:"Bool" };
const label = s => s[0].toUpperCase() + s.slice(1);
const text = n => Object.is(n, -0) ? "-0" : String(n);

export const fixed = (type = "Int32", value = "1") => ({ source:"Fixed Value", type, value, index:"1" });
export const osc = (address = "/", ...args) => ({
  kind:"OSC", address, args, override:false, ip:"127.0.0.1", port:"9000"
});
export const wait = ms => ({ kind:"Wait", duration:fixed("Int32", ms) });
export const stop = () => ({ kind:"Stop All Chains" });
export const keyAction = () => ({kind:"Keyboard",message:"key_down_up",usage:"104",consumer:"233",modifiers:0,hold_ms:"0"});
export const validHold = s => /^(0|[1-9]\d{0,7})$/.test(s) && Number(s)<=86400000;
export const callChain = (target = "") => ({ kind:"Call Chain", target });
export const loop = (count = fixed("Int32","2"), actions = []) => ({ kind:"Loop", count, actions });

// A choice is the fixed part of the wire shape plus its editable sources.
// The two Boolean presets share a single stored operation.
export const obsChoices = [];
export function refreshChoices(){
  obsChoices.length=0;
function choice(label,operation,params = {},sources = {},preset) {
  obsChoices.push({label,operation,params,sources,preset});
}
choice(tr("obs.operation.switchScene"),"set_current_program_scene",{},{scene_name:"String"});
for (const [container_type,title] of [["scene",tr("obs.operation.scene")],["group",tr("obs.operation.group")]]) {
  for (const [mode,label,preset] of [["set",tr("obs.operation.show"),"True"],["set",tr("obs.operation.hide"),"False"],["toggle","Toggle"]])
    choice(tr("obs.operation.item",{container:title,operation:label}),"set_scene_item_visibility",{container_type,mode},preset ? {enabled:"Bool"} : {},preset);
}
const input = {input_name:"String"};
choice(tr("obs.operation.mute"),"set_input_mute",{},{...input,muted:"Bool"},"True");
choice(tr("obs.operation.unmute"),"set_input_mute",{},{...input,muted:"Bool"},"False");
choice(tr("obs.operation.toggleMute"),"toggle_input_mute",{},input);
for (const mode of ["absolute","relative"])
  choice(tr("obs.operation.volume",{mode:mode === "absolute" ? tr("obs.operation.absolute") : tr("obs.operation.relative")}),"set_input_volume",{mode},{...input,volume_db:"Float32"});
for (const media_action of ["restart","stop","pause","play","next","previous"])
  choice(tr(`obs.media.${media_action}`),"trigger_media_input_action",{media_action},input);
for (const [key,title,verbs] of [
  ["stream",tr("obs.operation.stream"),["start","stop"]],["record",tr("obs.operation.record"),["start","stop","pause","resume"]],
  ["virtual_cam",tr("obs.operation.virtualCamera"),["start","stop","toggle"]],["replay_buffer",tr("obs.operation.replay"),["start","stop","toggle","save"]]
]) for (const verb of verbs) {
  const name = {start:tr("obs.operation.start"),stop:tr("obs.operation.stop"),pause:tr("obs.operation.pause"),resume:tr("obs.operation.resume"),toggle:"Toggle",save:tr("obs.operation.save")}[verb];
  choice(tr("obs.operation.output",{target:title,operation:name}),`${verb}_${key}`);
}
}
refreshChoices();
export function obs(selected = "0", previous = {}) {
  const {params,sources,preset} = obsChoices[selected];
  const item = {kind:"OBS",selected,stop:previous.stop??true};
  if (params.container_type) {
    item.scene_name = typeof previous.scene_name === "string" ? previous.scene_name : "";
    item.scene_item_id = previous.scene_item_id ?? "";
  }
  for (const [key,type] of Object.entries(sources)) {
    item[key] = type !== "Bool" && previous[key]?.type === type ? previous[key] :
      fixed(type,type === "Bool" ? preset : type === "Float32" ? "0" : "");
  }
  return item;
}
function readObs(a) {
  const state = a.enabled || a.muted;
  const index = obsChoices.findIndex(c => c.operation === a.operation &&
    Object.entries(c.params).every(([key,v]) => a[key] === v) &&
    (!c.preset || c.preset === (state.value?.value === false ? "False" : "True")));
  if (index < 0) throw new Error(tr("decode.obsOperation"));
  const item = obs(String(index));
  item.stop=a.stop_on_failure??true;
  if (a.container_type) Object.assign(item,{scene_name:a.scene_name,scene_item_id:String(a.scene_item_id)});
  for (const key of Object.keys(obsChoices[index].sources)) {
    const v = a[key];
    if (item[key].type === "String" && v.source !== "fixed") throw new Error(tr("decode.fixedName"));
    item[key] = readSource(v,item[key]);
  }
  return item;
}
function writeObs(a) {
  const {operation,params,sources} = obsChoices[a.selected];
  const result = {kind:"obs",operation,...params};
  if(a.stop===false)result.stop_on_failure=false;
  if (params.container_type) Object.assign(result,{scene_name:a.scene_name,scene_item_id:numeric(a.scene_item_id)});
  for (const key of Object.keys(sources)) result[key] = writeSource(a[key]);
  return result;
}
export const chain = (id, name, actions = [], mode = "Ignore") => ({ id, name, actions, mode });
export const trigger = (id, name, address, target, enabled = true) => ({
  id, name, address, target, enabled, kind:"OSC", mode:"Exact Match", args:[fixed()]
});
export const voices = {
  note_on:["Note On","note","velocity"],
  note_off:["Note Off","note","release_velocity"],
  control_change:["Control Change","controller","value"],
  program_change:["Program Change","program"],
  pitch_bend:["Pitch Bend","bend"],
  poly_pressure:["Polyphonic Key Pressure","note","pressure"],
  channel_pressure:["Channel Pressure","pressure"]
};
export const sendVoices={...voices,note_on_off:["Note On → Off","note","velocity"]};
export const midiFields = message => ["channel",...sendVoices[message].slice(1)];
export function midiAction(message="note_on",output="",channel=fixed()) {
  const values=Object.fromEntries(midiFields(message).map(k=>[k,k==="channel" ? channel :
    fixed("Int32",({note:"60",velocity:"100",controller:"1"})[k] ?? "0")]));
  return {kind:"MIDI",message,output,values,...(message==="note_on_off"?{hold_ms:"0"}:{})};
}
const noteMessages=new Set(["note_on","note_off","note_on_off"]);
export function changeMidiMessage(action,message) {
  if(action.message===message)return;
  const next=midiAction(message,action.output,action.values.channel);
  if(noteMessages.has(action.message)&&noteMessages.has(message)){
    next.values.note=action.values.note;
    if(next.values.velocity&&action.values.velocity)next.values.velocity=action.values.velocity;
  }
  delete action.hold_ms;
  Object.assign(action,next);
}
export const limits = key => key==="bend" ? [-8192,8191] : key==="channel" ? [1,16] : [key==="velocity" ? 1 : 0,127];
export function midiMatch(message,from={}) {
  return Object.fromEntries(midiFields(message).map(key=>{
    const c=from[key] ?? {op:"any"};
    return [key,Object.fromEntries(Object.entries(c).map(([k,v])=>[k,String(v)]))];
  }));
}
function writeMidi(t) {
  const m={mode:"midi",input_id:t.input,message:t.message};
  for(const key of midiFields(t.message)){
    const c=t.conditions[key];
    m[key]={op:c.op};
    if(c.op==="exact") m[key].value=numeric(c.value);
    if(c.op==="range") Object.assign(m[key],{min:numeric(c.min),max:numeric(c.max)});
  }
  return m;
}

export function readValue(v) {
  return fixed(types[v.type], v.type === "bool" ? label(String(v.value)) : text(v.value));
}
function readSource(v,initial = fixed()) {
  switch (v.source) {
    case "fixed": return readValue(v.value);
    case "input_argument": {
      const source={...initial,source:"Input Argument",index:String(v.index)};
      if (v.convert) {
        const fx=source.convert={...v.convert};
        for (const key of numbers) if (key in fx) fx[key]=text(fx[key]);
      }
      return source;
    }
    case "loop_index": return {...fixed(), source:"Loop Index"};
    default: throw new Error(tr("decode.source",{source:v.source}));
  }
}
export const request=()=>({kind:"HTTP Request",profile:"",method:"GET",path:"/",query:[],headers:[],bodyKind:"none",timeout:"3000",stop:true});
function parameter(v){return v.rebind?{rebind:v.rebind}:readSource(v)}
function readNode(n){
  if(n===null)return {nodeType:"null"};
  if(n.value)return {nodeType:"value",value:parameter(n.value)};
  return n.array?{nodeType:"array",children:n.array.map(readNode)}:
    {nodeType:"object",children:n.object.map(m=>({...readNode(m.node),name:m.name}))};
}
function wireParam(v){return v.rebind?{rebind:v.rebind}:writeSource(v)}
function writeNode(n){
  switch(n.nodeType){
    case "null":return null;
    case "value":return {value:wireParam(n.value)};
    case "array":return {array:n.children.map(writeNode)};
    case "object":return {object:n.children.map(c=>({name:c.name,node:writeNode(c)}))};
    default:throw new Error("JSON");
  }
}
function readAction(a) {
  switch (a.kind) {
    case "http_request":return {...request(),profile:a.profile_id,method:a.method,path:a.path,timeout:String(a.timeout_ms),
      stop:a.stop_on_failure??true,query:a.query.map(q=>({name:q.name,value:parameter(q.value)})),headers:structuredClone(a.headers),
      bodyKind:a.body?.kind??"none",body:a.body?.kind==="json"?readNode(a.body.root):a.body?parameter(a.body.value):undefined};
    case "keyboard": {
      const item=keyAction();
      item.message=a.message;
      if(a.usage!==undefined)item[a.message==="consumer"?"consumer":"usage"]=text(a.usage);
      if(a.modifiers!==undefined)item.modifiers=a.modifiers;
      if(a.hold_ms!==undefined)item.hold_ms=text(a.hold_ms);
      return item;
    }
    case "obs": return readObs(a);
    case "midi": {
      const item=midiAction(a.message,a.output.mode==="default" ? "" : a.output.output_id);
      if(a.message==="note_on_off"){
        if(!Number.isInteger(a.hold_ms)||!validHold(String(a.hold_ms)))throw new Error(tr("output.invalid"));
        item.hold_ms=String(a.hold_ms);
      }
      for(const k of midiFields(a.message)) item.values[k]=readSource(a[k]);
      return item;
    }
    case "stop_all_chains": return stop();
    case "call_chain": return callChain(a.chain_id);
    case "loop": return loop(readSource(a.count),a.actions.map(readAction));
    case "wait": return {kind:"Wait", duration:readSource(a.duration_ms)};
    case "osc": {
      const item = osc(a.address);
      item.args = a.arguments.map(v=>readSource(v));
      const dest = a.destination_override;
      if (dest) Object.assign(item, {override:true, ip:dest.ip, port:String(dest.port)});
      return item;
    }
    default: throw new Error(tr("decode.action",{kind:a.kind}));
  }
}
export const readChain = c => chain(c.id, c.name, c.actions.map(readAction), label(c.retrigger));
export function decode(config) {
  if (config.triggers.some(t=>!["midi","keyboard","exact","address_only"].includes(t.match.mode))) {
    throw new Error(tr("decode.trigger"));
  }
  const {receive, default_destination:dest} = config.osc;
  return {
    chains:config.chains.map(readChain),
    ...(config.list_layout?{list_layout:structuredClone(config.list_layout)}:{}),
    triggers:config.triggers.map(t => t.match.mode==="keyboard" ? {
      id:t.id,name:t.name,target:t.chain_id,enabled:t.enabled,kind:"Keyboard",
      key:t.match.key,modifiers:[...t.match.modifiers]
    } : t.match.mode==="midi" ? {
      id:t.id,name:t.name,target:t.chain_id,enabled:t.enabled,kind:"MIDI",
      input:t.match.input_id,message:t.match.message,conditions:midiMatch(t.match.message,t.match)
    } : ({
      ...trigger(t.id,t.name,t.match.address,t.chain_id,t.enabled),
      mode:t.match.mode === "exact" ? "Exact Match" : "Address Only",
      args:t.match.arguments?.map(readValue) ?? []
    })),
    settings:{
      http:{enabled:config.http?.enabled??false,profiles:(config.http?.profiles??[]).map(p=>({
        id:p.id,name:p.name,origin:p.origin,authKind:p.auth.kind,username:p.auth.username??"",header:p.auth.header??"X-API-Key",
        stored:p.stored,allowed:p.allowed,secretMode:p.stored?"keep":"delete"
      }))},
      output:config.keyboard_output?.enabled,
      keyboard:config.keyboard && {enabled:config.triggers.some(t=>t.match.mode==="keyboard") && config.keyboard.enabled},
      midi:{...config.midi,default_output_id:config.midi.default_output_id ?? ""},
      obs:{...config.obs,port:String(config.obs.port)},
      receive:receive.interface === "local_only" ? "Local Only" : "All Interfaces",
      port:String(receive.port), ip:dest.ip, destination:String(dest.port), log:label(config.log_mode)
    }
  };
}

function numeric(s) {
  // Invalid or empty text must reach the validator as a type error, not zero.
  if (!/^-?(?:0|[1-9]\d*)(?:\.\d+)?(?:[eE][+-]?\d+)?$/.test(s)) return s;
  if (JSON.rawJSON) return JSON.rawJSON(s);
  const n = Number(s);
  if (Number.isSafeInteger(n) && String(n) === s) return n;
  if (!Number.isInteger(n) && Number.isFinite(n)) return n;
  throw new Error(tr("decode.precision"));
}
function writeValue(arg) {
  const type = arg.type.toLowerCase();
  const value = type === "string" ? arg.value : type === "bool" ? arg.value === "True" : numeric(arg.value);
  return {type,value};
}
const numbers=["in_min","in_max","out_start","out_end","threshold"];
export function writeConversion(fx) {
  const result={...fx};
  for (const key of numbers) if (key in result) result[key]=numeric(result[key]);
  return result;
}
export function preview(target,fx,trial) {
  // A malformed trial must not break serialization of a valid plan.
  let value=null;
  if (fx.from==="bool") value=trial==="true";
  else {
    try { value=numeric(trial); } catch { /* Rust reports a failed trial. */ }
  }
  const sample={type:fx.from,value};
  const plan={...target,convert:writeConversion(fx)};
  const body=JSON.stringify({...plan,sample});
  return api("preview",new TextEncoder().encode(body).length>16384 ?
    JSON.stringify({...plan,sample:null}) : body);
}
function writeSource(arg) {
  switch (arg.source) {
    case "Loop Index": return {source:"loop_index"};
    case "Input Argument": return {source:"input_argument",index:numeric(arg.index),
      convert:arg.convert && writeConversion(arg.convert)};
    case "Fixed Value": return {source:"fixed",value:writeValue(arg)};
    default: throw new Error(tr("decode.source",{source:arg.source}));
  }
}
function writeAction(a) {
  if(a.kind==="Keyboard"){
    const {message}=a, item={kind:"keyboard",message};
    if(message!=="release_all")item.usage=Number(message==="consumer"?a.consumer:a.usage);
    if(message==="key_down"||message==="key_down_up")item.modifiers=a.modifiers;
    if(message==="key_down_up"){
      if(!validHold(a.hold_ms))throw new Error(tr("output.invalid"));
      item.hold_ms=Number(a.hold_ms);
    }
    return item;
  }
  if(a.kind==="MIDI") {
    const output=a.output ? {mode:"device",output_id:a.output} : {mode:"default"};
    const item={kind:"midi",message:a.message,output};
    if(a.message==="note_on_off"){
      if(!validHold(a.hold_ms))throw new Error(tr("output.invalid"));
      item.hold_ms=Number(a.hold_ms);
    }
    for(const k of midiFields(a.message)) item[k]=writeSource(a.values[k]);
    return item;
  }
  switch (a.kind) {
    case "HTTP Request":return {kind:"http_request",profile_id:a.profile,method:a.method,path:a.path,
      query:a.query.map(q=>({name:q.name,value:wireParam(q.value)})),headers:a.headers,timeout_ms:numeric(a.timeout),
      body:a.bodyKind==="json"?{kind:"json",root:writeNode(a.body)}:a.bodyKind==="text"?{kind:"text",value:wireParam(a.body)}:null,
      ...(a.stop===false?{stop_on_failure:false}:{})};
    case "OBS": return writeObs(a);
    case "Stop All Chains": return {kind:"stop_all_chains"};
    case "Call Chain": return {kind:"call_chain",chain_id:a.target};
    case "Loop": return {kind:"loop",count:writeSource(a.count),actions:a.actions.map(writeAction)};
    case "Wait": return {kind:"wait",duration_ms:writeSource(a.duration)};
    case "OSC": return {
      kind:"osc",address:a.address,arguments:a.args.map(writeSource),
      destination_override:a.override ? {ip:a.ip,port:numeric(a.port)} : undefined
    };
    default: throw new Error(tr("decode.action",{kind:a.kind}));
  }
}
export const endpoint = o => ({enabled:o.enabled,ip:o.ip,port:numeric(o.port)});
export const writeChain = c => ({
  id:c.id,name:c.name,retrigger:c.mode.toLowerCase(),actions:c.actions.map(writeAction)
});
export function encode(draft) {
  const s = draft.settings;
  return {
    schema_version:1,
    ...(draft.list_layout?{list_layout:structuredClone(draft.list_layout)}:{}),
    http:s.http&&{enabled:s.http.enabled,approvals:[],profiles:s.http.profiles.map(p=>({
      id:p.id,name:p.name,origin:p.origin,auth:{kind:p.authKind,username:p.authKind==="basic"?p.username:undefined,header:p.authKind==="api_key"?p.header:undefined}
    }))},
    keyboard_output:s.output===undefined?undefined:{enabled:s.output},
    // Preserve the legacy field only for wire compatibility. No runtime gate.
    keyboard:s.keyboard && {enabled:draft.triggers.some(t=>t.kind==="Keyboard") && s.keyboard.enabled},
    midi:{...s.midi,default_output_id:s.midi.default_output_id || null},
    obs:endpoint(s.obs),
    osc:{
      receive:{interface:s.receive === "Local Only" ? "local_only" : "all_interfaces",port:numeric(s.port)},
      default_destination:{ip:s.ip,port:numeric(s.destination)}
    },
    log_mode:s.log.toLowerCase(),
    triggers:draft.triggers.map(t => ({
      id:t.id,name:t.name,enabled:t.enabled,chain_id:t.target,
      match:t.kind==="Keyboard" ? {mode:"keyboard",key:t.key,modifiers:t.modifiers} :
        t.kind==="MIDI" ? writeMidi(t) : t.mode === "Address Only" ? {mode:"address_only",address:t.address} :
        {mode:"exact",address:t.address,arguments:t.args.map(writeValue)}
    })),
    chains:draft.chains.map(writeChain)
  };
}

// Only the matching app module imports this export. Older callers of api()
// must never advertise keyboard support just because config.js is newer.
export const outputApi = (path,body)=>api(path,body,path==="config"||path.startsWith("config/")||path.startsWith("keyboard/"));
export const httpApi=(path,body)=>api(path,body,path==="config"||/^(config|keyboard|http)\//.test(path),true);
export const pairApi=(path,body)=>path==="config"||path.startsWith("config/")?api(path,body,true,true,true):httpApi(path,body);
export const layoutApi=(path,body)=>path==="config"||path.startsWith("config/")?api(path,body,true,true,true,true):pairApi(path,body);
export async function api(path, body, keyboard=false, modern=false,pair=false,layout=false) {
  if(layout&&body&&new TextEncoder().encode(body).length>2097152)throw new Error(tr("api.size"));
  const capability="X-ChainHub-Keyboard";
  const response = await fetch(`/api/${path}`, {
    method:body === undefined ? "GET" : "POST",
    headers:{Authorization:`Bearer ${sessionStorage.getItem("chainhub-session")}`, "Content-Type":"application/json",
      ...(pair?{"X-ChainHub-Pair":"pair_v1"}:{}),
      ...(layout?{"X-ChainHub-Layout":"layout_v1"}:{}),
      ...(keyboard ? {[capability]:"keyboard_v2",...(modern?{"X-ChainHub-HTTP":"http_v1"}:{})} : {})},
    body, credentials:"omit", redirect:"error", cache:"no-store",keepalive:path==="keyboard/capture"||path==="inputs/session",
    ...(path.startsWith("inputs/")?{signal:AbortSignal.timeout(2500)}:{})
  });
  if (response.status === 401 || response.status === 403) {
    throw new Error(tr("api.authentication"));
  }
  if (response.status === 413) throw new Error(tr("api.size"));
  if(pair&&response.headers.get("X-ChainHub-Pair")!=="pair_v1")throw new Error(tr("api.format"));
  if(layout&&response.headers.get("X-ChainHub-Layout")!=="layout_v1")throw new Error(tr("api.format"));
  if(keyboard&&modern&&response.headers.get("X-ChainHub-HTTP")!=="http_v1")throw new Error(tr("api.format"));
  if (keyboard && response.headers.get(capability)!=="keyboard_v2") {
    throw new Error(tr("api.keyboardSupport"));
  }
  // No editable argument indices in Monitor or Learn projections.
  const result = path==="inputs/session" ? await response.json() : parseWire(await response.text());
  if(keyboard && ((result.saved && !result.config) || [result.config,result.applied].some(c=>c && (typeof c.keyboard?.enabled!=="boolean"||typeof c.keyboard_output?.enabled!=="boolean")))){
    throw new Error(tr("api.keyboardMissing"));
  }
  if (!response.ok) {
    const error=Object.assign(new Error(),result);
    Object.defineProperty(error,"message",{get:()=>apiMessage(path,result)});
    throw error;
  }
  return result;
}
export function parseWire(text) {
  return JSON.parse(text, (key, value, context) => {
    if (key === "index" && typeof value === "number" && !Number.isSafeInteger(value)) {
      if (!context?.source) throw new Error(tr("api.argumentSize"));
      return context.source;
    }
    return value;
  });
}
