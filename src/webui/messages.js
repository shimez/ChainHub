import {tr} from "./i18n.js";

const midi = {
  "checking": "midi.state.checking",
  "safety_hold": "midi.state.hold",
  "port_changed": "midi.state.changed",
  "reconnect_wait": "midi.state.reconnect",
  "quarantined": "midi.state.quarantined",
  "reselect": "midi.state.reselect",
  "disabled": "midi.state.disabled",
  "stopping": "midi.state.stopping",
  "ready": "midi.state.ready",
  "connecting": "midi.state.connecting",
  "watch_failed": "midi.help.watchFailed",
  "access_denied": "midi.state.accessDenied",
  "occupied": "midi.state.occupied",
  "retry_wait": "midi.state.retry",
  "failed": "midi.state.failure",
  "windows_wait": "midi.help.windowsWait",
  "ambiguous": "midi.state.ambiguous",
  "identity_missing": "midi.help.identityMissing",
  "disconnected": "midi.state.disconnected",
  "manual": "midi.state.manual"
};
const reasons = {
  "layout.invalid":"layout.invalid","layout.duplicate":"layout.duplicate",
  "layout.id":"layout.id","layout.item":"layout.item","layout.missing":"layout.missing",
  "phase.error": "phase.error",
  "phase.exiting": "phase.exiting",
  "phase.inactive_error": "phase.inactiveError",
  "phase.phase_save_failed": "phase.phaseSaveFailed",
  "phase.preparing": "phase.preparing",
  "phase.receiving": "phase.receiving",
  "phase.receiving_reload": "phase.receivingReload",
  "phase.retained": "phase.retained",
  "phase.starting": "phase.starting",
  "phase.startup_failed": "phase.startupFailed",
  "phase.switching": "phase.switching",
  "dispatch.disabled": "dispatch.disabled",
  "dispatch.output_unsent": "dispatch.outputUnsent",
  "dispatch.stale_success": "dispatch.staleSuccess",
  "dispatch.unsent": "dispatch.unsent",
  "midi.canceled": "midi.reason.canceled",
  "midi.pair": "midi.pair.result",
  "midi.unsent": "midi.reason.unsent",
  "midi.release_pending": "midi.reason.releasePending",
  "midi.send_failed": "midi.reason.sendFailed",
  "midi.timeout": "midi.reason.timeout",
  "midi.unknown": "midi.reason.unknown",
  "disk.read": "midi.reason.read",
  "disk.obsolete": "midi.reason.staleSetting",
  "validation.action": "validation.reason.action",
  "validation.address": "validation.reason.address",
  "validation.binding": "validation.reason.binding",
  "validation.bool_test": "validation.reason.boolTest",
  "validation.chain_id": "validation.reason.chainId",
  "validation.choose_output": "validation.reason.chooseOutput",
  "validation.condition": "validation.reason.condition",
  "validation.container": "validation.reason.container",
  "validation.conversion": "validation.reason.conversion",
  "validation.cycle": "validation.reason.cycle",
  "validation.depth": "validation.reason.depth",
  "validation.duplicate_port": "validation.reason.duplicatePort",
  "validation.duplicate_trigger": "validation.reason.duplicateTrigger",
  "validation.dynamic_obs": "validation.reason.dynamicObs",
  "validation.empty_loop": "validation.reason.emptyLoop",
  "validation.finite": "validation.reason.finite",
  "validation.finite_float": "validation.reason.finiteFloat",
  "validation.fixed_obs": "validation.reason.fixedObs",
  "validation.hotkey": "validation.reason.hotkey",
  "validation.key": "validation.reason.key",
  "validation.keyboard": "validation.reason.keyboard",
  "validation.loop_count": "validation.reason.loopCount",
  "validation.loop_depth": "validation.reason.loopDepth",
  "validation.midi_field": "validation.reason.midiField",
  "validation.midi_id": "validation.reason.midiId",
  "validation.midi_input": "validation.reason.midiInput",
  "validation.mode": "validation.reason.mode",
  "validation.name": "validation.reason.name",
  "validation.nul": "validation.reason.nul",
  "validation.numeric": "validation.reason.numeric",
  "validation.obs_index": "validation.reason.obsIndex",
  "validation.obs_ip": "validation.reason.obsIp",
  "validation.output": "validation.reason.output",
  "validation.protected_string": "validation.reason.protectedString",
  "validation.referenced": "validation.reason.referenced",
  "validation.required": "validation.reason.required",
  "validation.route_output": "validation.reason.routeOutput",
  "validation.schema": "validation.reason.schema",
  "validation.source": "validation.reason.source",
  "validation.target": "validation.reason.target",
  "validation.trigger_id": "validation.reason.triggerId",
  "validation.unknown_chain": "validation.reason.unknownChain",
  "validation.unknown_field": "validation.reason.unknownField",
  "validation.unknown_type": "validation.reason.unknownType",
  "validation.unsafe_integer": "validation.reason.unsafeInteger",
  "validation.visibility": "validation.reason.visibility",
  "conversion.bool": "conversion.reason.bool",
  "conversion.boolean": "conversion.reason.boolean",
  "conversion.bounds": "conversion.reason.bounds",
  "conversion.cast": "conversion.reason.cast",
  "conversion.float_range": "conversion.reason.floatRange",
  "conversion.input": "conversion.reason.input",
  "conversion.int_range": "conversion.reason.intRange",
  "conversion.loop": "conversion.reason.loop",
  "conversion.midi": "conversion.reason.midi",
  "conversion.numeric": "conversion.reason.numeric",
  "conversion.output": "conversion.reason.output",
  "conversion.outside": "conversion.reason.outside",
  "conversion.volume_range": "conversion.reason.volumeRange",
  "conversion.volume_type": "conversion.reason.volumeType",
  "conversion.wait": "conversion.reason.wait",
  "conversion.sample": "validation.reason.sample",
  "loopback.conflict": "loopback.reason.conflict",
  "loopback.delete_unknown": "loopback.reason.deleteUnknown",
  "loopback.in_use": "loopback.reason.inUse",
  "loopback.invalid_response": "loopback.reason.invalidResponse",
  "loopback.missing": "loopback.reason.missing",
  "loopback.not_sent": "loopback.reason.notSent",
  "loopback.reapply": "loopback.reason.reapply",
  "loopback.record": "loopback.reason.record",
  "loopback.references": "loopback.reason.references",
  "loopback.request": "loopback.reason.request",
  "loopback.timeout": "loopback.reason.timeout",
  "loopback.trust": "loopback.reason.trust",
  "loopback.unavailable": "loopback.reason.unavailable",
  "loopback.unconfirmed": "loopback.reason.unconfirmed",
  "loopback.usage_unknown": "loopback.reason.usageUnknown",
  "dispatch.cycle": "dispatch.cycle",
  "midi.registration": "midi.reason.registration",
  "obs.endpoint": "obs.failure.endpoint",
  "obs.protect": "obs.failure.protect",
  "obs.decrypt": "obs.failure.decrypt",
  "obs.password": "obs.failure.password",
  "obs.transport": "obs.failure.connection",
  "obs.protocol": "obs.failure.protocol",
  "obs.malformed": "obs.failure.response",
  "obs.timeout": "obs.failure.timeout",
  "obs.too_large": "obs.failure.size",
  "obs.not_ready": "obs.failure.disconnected",
  "obs.full": "obs.failure.full",
  "obs.cancelled": "obs.failure.canceled",
  "obs.lost": "obs.failure.closed",
  "obs.correlation": "obs.failure.correlation",
  "obs.close": "obs.failure.close",
  "obs.status": "obs.failure.status"
};
const closeReasons = {
  "4009": "obs.failure.authentication",
  "4010": "obs.failure.rpc",
  "4011": "obs.failure.session",
  "4012": "obs.failure.feature",
  "other": "obs.failure.connection"
};
const requestReasons = {
  "204": "obs.failure.request",
  "207": "obs.failure.preparing",
  "300": "obs.failure.fields",
  "401": "obs.failure.type",
  "402": "obs.failure.range",
  "500": "obs.failure.running",
  "501": "obs.failure.stopped",
  "502": "obs.failure.paused",
  "503": "obs.failure.notPaused",
  "504": "obs.failure.disabled",
  "600": "obs.failure.missing",
  "604": "obs.failure.state",
  "701": "obs.failure.operation",
  "other": "obs.failure.rejected"
};
const warnings = {
  "enumeration": "discovery.listFailed",
  "timeout": "discovery.timeout",
  "bluetooth": "discovery.bluetooth",
  "identity": "discovery.identity",
  "unconfirmed": "discovery.releasePending"
};
const outcomes = {
  "unknown": "obs.unknown",
  "unsent": "obs.unsent",
  "read_failed": "obs.readFailed",
  "rejected": "obs.rejected"
};

export const knownMidi=code=>Object.hasOwn(midi,code);
// The fraction describes this search result only. Never derive a binding
// from the address, a display label or the row's position.
export function portLabels(found) {
  return found.map(p=>{
    const same=found.filter(q=>q.input===p.input && q.name.trim()===p.name.trim());
    return same.length<2 ? p : {...p,name:`${p.name} (${same.indexOf(p)+1}/${same.length})`};
  });
}
export function midiState(device) {
  if(!device)return tr("midi.state.disconnected");
  return knownMidi(device.state_code)?tr(midi[device.state_code]):describe(null,device.state)||tr("common.unknown");
}
export function discovery(code,raw) {
  return Object.hasOwn(warnings,code)?tr(warnings[code]):describe(null,raw);
}
function original(summary,raw){
  return raw?`${summary}\n${tr("diagnostic.raw")}: ${raw}`:summary;
}
// Only the diagnostic codes with arguments in response-codes.csv.
const parameters = {
  "disk.obsolete": {path:"text"},
  "validation.cycle": {path:"text"},
  "validation.depth": {maxDepth:"integer",path:"text"},
  "validation.referenced": {chain:"text"},
  "validation.unknown_chain": {chain:"text"},
  "phase.error": {reason:"detail"},
  "phase.inactive_error": {reason:"detail"},
  "phase.phase_save_failed": {phase:"detail",reason:"detail"},
  "phase.preparing": {phase:"detail",request:"decimalString"},
  "phase.receiving": {generation:"decimalString"},
  "phase.receiving_reload": {generation:"decimalString",reason:"detail"},
  "phase.retained": {reason:"detail",generation:"decimalString"},
  "phase.startup_failed": {reason:"detail"},
  "phase.switching": {phase:"detail"},
  "dispatch.cycle": {path:"text"},
  "dispatch.output_unsent": {reason:"detail",output:"text"},
  "dispatch.unsent": {reason:"detail"},
  "midi.pair": {stage:"text",reason:"detail"},
  "midi.release_pending": {ports:"text",watchers:"text"},
  "midi.send_failed": {code:"hex8"},
  "obs.close": {code:"u16"},
  "obs.status": {code:"u32"}
};
const record=value=>value!==null && typeof value==="object" && !Array.isArray(value);
function validArgument(type,value) {
  switch(type){
    case "text": return typeof value==="string";
    case "integer": return Number.isSafeInteger(value) && value>0; // Call depth limit
    case "decimalString":
      // Rust u64::to_string(). Compare equal-length digits without rounding.
      return typeof value==="string" && /^(0|[1-9]\d{0,19})$/.test(value) &&
        (value.length<20 || value<="18446744073709551615");
    case "hex8": return typeof value==="string" && /^[0-9A-F]{8}$/.test(value);
    case "u16": return Number.isInteger(value) && value>=0 && value<=65535;
    case "u32": return Number.isInteger(value) && value>=0 && value<=4294967295;
    default: return false;
  }
}

// Propagate null all the way up. External text may itself contain a key or
// placeholder, so never infer failure from the rendered string.
function resolveDetail(detail,depth,closeCode) {
  if(depth>2 || !record(detail))return null;
  const {code,args={}}=detail;
  if(typeof code!=="string" || !Object.hasOwn(reasons,code) || !record(args))return null;
  const fields=parameters[code]??{};
  if(Object.keys(args).some(name=>!Object.hasOwn(fields,name)))return null;
  const values={};
  for(const [name,type] of Object.entries(fields)){
    const value=Object.hasOwn(args,name)?args[name]:code==="obs.close"?closeCode:undefined;
    if(type==="detail"){
      values[name]=typeof value==="string"?value:resolveDetail(value,depth+1);
      if(values[name]===null)return null;
    }else{
      if(!validArgument(type,value))return null;
      values[name]=value;
    }
  }
  if(code==="obs.close" || code==="obs.status"){
    const table=code==="obs.close"?closeReasons:requestReasons;
    values.reason=tr(table[values.code]??table.other);
  }
  return tr(reasons[code],values);
}
export function describe(detail,raw,closeCode) {
  if(detail==null && !raw)return "";
  // OBS and MIDI results wrap the root diagnostic and keep the event details.
  if(record(detail) && Object.hasOwn(detail,"reason")){
    const {chain,outcome}=detail;
    const reason=resolveDetail(detail.reason,0,closeCode);
    if(reason===null || Object.hasOwn(detail,"code") ||
       (chain!==undefined && (typeof chain!=="string" || outcome!==undefined)) ||
       (outcome!==undefined && (typeof outcome!=="string" || !Object.hasOwn(outcomes,outcome)))){
      return original(tr("diagnostic.unknown"),raw);
    }
    if(chain!==undefined)return original(tr("midi.actionDetail",{chain,reason}),raw);
    return original(outcome===undefined?reason:tr("diagnostic.detail",{outcome:tr(outcomes[outcome]),reason}),raw);
  }
  return resolveDetail(detail,0,closeCode)??original(tr("diagnostic.unknown"),raw);
}
export function apiMessage(path,data) {
  const {error,message,detail}=data;
  if(detail)return describe(detail,message);
  if(path==="midi/devices"&&Object.hasOwn(warnings,error))return discovery(error,message);
  if(path==="keyboard/capture"&&error==="capture")return tr("api.captureConflict");
  if(path==="keyboard/capture"&&error==="request")return tr("api.captureInvalid");
  const specific=path==="sign-in"?{conflict:"api.startup.conflict",registry:"api.startup.access",path:"api.startup.path",unknown:"api.startup.unknown",request:"api.startup.request"}:
    path.startsWith("obs/")?{conflict:"api.obs.conflict",target:"api.obs.endpoint",credential:"api.obs.storage"}:{};
  const common={request:"api.invalid",busy:"api.busy",conflict:"api.conflict",selection:"api.selection",outcome_unknown:"common.outcomeUnknown"};
  if(Object.hasOwn(specific,error))return tr(specific[error]);
  if(Object.hasOwn(common,error))return original(tr(common[error]),message);
  return original(tr("diagnostic.unknown"),message||error);
}
