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
export const callChain = (target = "") => ({ kind:"Call Chain", target });
export const loop = (count = fixed("Int32","2"), actions = []) => ({ kind:"Loop", count, actions });
export const chain = (id, name, actions = [], mode = "Ignore") => ({ id, name, actions, mode });
export const trigger = (id, name, address, target, enabled = true) => ({
  id, name, address, target, enabled, mode:"Exact Match", args:[fixed()]
});

function readValue(v) {
  return fixed(types[v.type], v.type === "bool" ? label(String(v.value)) : text(v.value));
}
function readSource(v) {
  switch (v.source) {
    case "fixed": return readValue(v.value);
    case "input_argument": return {...fixed(), source:"Input Argument", index:String(v.index)};
    case "loop_index": return {...fixed(), source:"Loop Index"};
    default: throw new Error(`未対応の値の指定：${v.source}`);
  }
}
function readAction(a) {
  switch (a.kind) {
    case "stop_all_chains": return stop();
    case "call_chain": return callChain(a.chain_id);
    case "loop": return loop(readSource(a.count),a.actions.map(readAction));
    case "wait": return {kind:"Wait", duration:readSource(a.duration_ms)};
    case "osc": {
      const item = osc(a.address);
      item.args = a.arguments.map(readSource);
      const dest = a.destination_override;
      if (dest) Object.assign(item, {override:true, ip:dest.ip, port:String(dest.port)});
      return item;
    }
    default: throw new Error(`未対応のAction：${a.kind}`);
  }
}
export function decode(config) {
  const {receive, default_destination:dest} = config.osc;
  return {
    chains:config.chains.map(c => chain(c.id, c.name, c.actions.map(readAction), label(c.retrigger))),
    triggers:config.triggers.map(t => ({
      ...trigger(t.id,t.name,t.match.address,t.chain_id,t.enabled),
      mode:t.match.mode === "exact" ? "Exact Match" : "Address Only",
      args:t.match.arguments?.map(readValue) ?? []
    })),
    settings:{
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
  throw new Error("数値を正確に保存するには最新のブラウザで開いてください。");
}
function writeValue(arg) {
  const type = arg.type.toLowerCase();
  const value = type === "string" ? arg.value : type === "bool" ? arg.value === "True" : numeric(arg.value);
  return {type,value};
}
function writeSource(arg) {
  switch (arg.source) {
    case "Loop Index": return {source:"loop_index"};
    case "Input Argument": return {source:"input_argument",index:numeric(arg.index)};
    case "Fixed Value": return {source:"fixed",value:writeValue(arg)};
    default: throw new Error(`未対応の値の指定：${arg.source}`);
  }
}
function writeAction(a) {
  switch (a.kind) {
    case "Stop All Chains": return {kind:"stop_all_chains"};
    case "Call Chain": return {kind:"call_chain",chain_id:a.target};
    case "Loop": return {kind:"loop",count:writeSource(a.count),actions:a.actions.map(writeAction)};
    case "Wait": return {kind:"wait",duration_ms:writeSource(a.duration)};
    case "OSC": return {
      kind:"osc",address:a.address,arguments:a.args.map(writeSource),
      destination_override:a.override ? {ip:a.ip,port:numeric(a.port)} : undefined
    };
    default: throw new Error(`未対応のAction：${a.kind}`);
  }
}
export function encode(draft) {
  const s = draft.settings;
  return {
    schema_version:1,
    osc:{
      receive:{interface:s.receive === "Local Only" ? "local_only" : "all_interfaces",port:numeric(s.port)},
      default_destination:{ip:s.ip,port:numeric(s.destination)}
    },
    log_mode:s.log.toLowerCase(),
    triggers:draft.triggers.map(t => ({
      id:t.id,name:t.name,enabled:t.enabled,chain_id:t.target,
      match:t.mode === "Address Only" ? {mode:"address_only",address:t.address} :
        {mode:"exact",address:t.address,arguments:t.args.map(writeValue)}
    })),
    chains:draft.chains.map(c => ({
      id:c.id,name:c.name,retrigger:c.mode.toLowerCase(),actions:c.actions.map(writeAction)
    }))
  };
}

export async function api(path, body) {
  const response = await fetch(`/api/${path}`, {
    method:body === undefined ? "GET" : "POST",
    headers:{Authorization:`Bearer ${sessionStorage.getItem("chainhub-session")}`, "Content-Type":"application/json"},
    body, credentials:"omit", redirect:"error", cache:"no-store"
  });
  if (response.status === 401 || response.status === 403) {
    throw new Error("認証できません。トレイの「Open WebUI」から開き直してください。");
  }
  if (response.status === 413) throw new Error("送信内容がWebUIの上限（2 MiB）を超えています。");
  const result = JSON.parse(await response.text(), (key, value, context) => {
    if (key === "index" && typeof value === "number" && !Number.isSafeInteger(value)) {
      if (!context?.source) throw new Error("大きな引数番号を扱えるブラウザで開いてください。");
      return context.source;
    }
    return value;
  });
  if (!response.ok) throw Object.assign(new Error(result.message || result.error),result);
  return result;
}
