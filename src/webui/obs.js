import {tr, htmlText, joinNames} from "./i18n.js";
import {describe} from "./messages.js";
// OBS editor and manual input assistance.
import {api,endpoint,obsChoices} from "./config.js";

const states = ()=>({
  disabled:tr("obs.disabled"),disconnected:tr("obs.state.disconnected"),connecting:tr("obs.state.connecting"),identifying:tr("obs.authenticating"),
  ready:tr("obs.state.ready"),retrying:tr("obs.retrying"),suspended:tr("obs.suspended"),stopped:tr("obs.status.stopped")
});
const credentials = ()=>({unset:tr("obs.passwordUnset"),set:tr("obs.configured"),unavailable:tr("obs.unavailable")});
const target=o=>!o?tr("save.none"):o.enabled?`${o.ip}:${o.port}`:tr("chain.disabled",{name:`${o.ip}:${o.port}`});
const $ = s => document.querySelector(s);
export function diagnostic(s) {
  if (!s) return tr("obs.unchecked");
  const o = s.obs;
  const state=states()[o.state]??tr("common.unknown");
  const reason=describe(o.reason_detail,o.reason,o.close_code);
  const failure=describe(s.obs_failure_detail,s.obs_failure);
  return [tr(o.retry_ms!=null?"obs.statusRetry":reason?"obs.statusReason":"obs.status",{state,reason,seconds:Math.ceil(o.retry_ms/1000)}),
    failure && tr("obs.lastFailure",{failure}),
    s.obs_cancel && tr("obs.lastCancel",{reason:describe(s.obs_cancel_detail,s.obs_cancel)})].filter(Boolean).join("\n");
}

// Keep the actual input node outside the clonable draft, including during tab changes.
const password = document.createElement("input");
password.type = "password";
password.autocomplete = "new-password";
password.setAttribute("aria-label",tr("obs.newPassword"));
export const secret = {action:"keep"};
let edit = 0, testing = false, result = "";
export function invalidate() {
  ++edit;
  result = "";
}
export function resetSecret() {
  secret.action = "keep";
  password.value = "";
  invalidate();
}
export function intent() {
  return secret.action === "replace" ? {action:"replace",provided:!!password.value} : {action:secret.action};
}
export function post(path,data,send=api) {
  const replace = secret.action === "replace";
  try {
    return send(path,JSON.stringify({...data,secret:replace ? {action:"replace",password:password.value} : secret}));
  } finally {
    password.value = "";
  }
}
export function settings(o,field,icon) {
  return `<h3 class="rule">OBS WebSocket <span class="count">${htmlText("obs.editing")}</span></h3>
    ${field(o,"enabled",tr("obs.enable"))}
    <div class="fields">${field(o,"ip","OBS IPv4")}${field(o,"port",tr("obs.port"))}
    ${field(secret,"action",tr("obs.password"),[["keep",tr("obs.keep")],["replace",tr("obs.replace")],["delete",tr("credential.remove")]])}</div>
    <label id="password-slot" ${secret.action === "replace" ? "" : "hidden"}>${htmlText("obs.clearPassword")}</label>
    <p class="call-error" id="secret-warning"></p>
    <div class="row"><button class="mini" data-action="probe">${icon("connect")}${htmlText("obs.test")}</button>
      <small>${htmlText("obs.testHint")}</small></div>
    <p id="probe-result" role="status"></p>
    <details id="probe-missing" hidden><summary>${htmlText("obs.unsupported")}</summary><div></div></details>
    <div class="obs-status"></div>`;
}
export function warning(o,saved,credential) {
  if (secret.action === "keep" && credential !== "unset" && (o.ip !== saved.ip || o.port !== saved.port))
    return tr("obs.endpointChanged");
  if (secret.action === "replace" && !password.value) return tr("obs.enterPassword");
  return "";
}
export function refresh(o,saved,applied,credential,activeCredential,s,base) {
  if (!$("#password-slot")) return;
  if (secret.action !== "replace") password.value = "";
  else if (!password.isConnected) $("#password-slot").append(password);
  $("#secret-warning").textContent = warning(o,saved,credential);
  $('[data-action="probe"]').disabled = testing || !o.enabled || !!warning(o,saved,credential);
  $("#probe-result").textContent = testing ? tr("obs.testing") : result.message || tr("obs.untested");
  $("#probe-missing").hidden = testing || !result.missing?.length;
  $("#probe-missing div").textContent = joinNames(result.missing ?? []);
  const info = (o,c) => o ? tr("obs.credentials",{endpoint:target(o),credential:credentials()[c]}) : tr("save.none");
  const same = s?.generation === base.generation;
  $(".obs-status").textContent = tr("obs.endpoints",{saved:info(saved,credential),active:same ? info(applied,s.obs.credential_unavailable ? "unavailable" : activeCredential) : tr("obs.stale"),diagnostic:diagnostic(s)});
}
export async function probe(o,base,update) {
  const token = ++edit;
  const address = target(o);
  testing = true;
  update();
  try {
    const v = await post("obs/probe",{base,obs:endpoint(o)});
    if (token !== edit) return;
    result = {get message(){
    const capability = v.info_error ? tr("obs.versionFailed",{reason:describe(v.info_detail,v.info_error)}) : !v.missing ? tr("obs.incomplete") :
      v.missing.length ? tr("obs.unsupportedCount",{count:v.missing.length}) : tr("obs.supported");
    return tr("obs.success",{endpoint:address,obsVersion:v.obs || tr("common.unknown"),socketVersion:v.websocket || tr("common.unknown"),rpcVersion:v.rpc ?? tr("common.unknown"),support:capability});},missing:v.missing};
  } catch (e) {
    if (token === edit) result = {get message(){return tr("obs.result",{endpoint:address,result:e.error === "busy" ? tr("obs.busy") : tr("obs.testFailed",{reason:e.message})});}};
  } finally {
    testing = false;
    update();
  }
}

const titles = ()=>({scenes:tr("obs.operation.scene"),groups:tr("obs.operation.group"),audio:tr("obs.target.audio"),media:tr("obs.target.media"),
  scene_items:tr("obs.target.sceneItem"),group_items:tr("obs.target.groupItem")});
const volume = a => tr(obsChoices[a.selected].params.mode === "absolute"?"obs.target.absoluteRange":"obs.target.relativeRange");
function operation(a) {
  const c = obsChoices[a.selected];
  const state = a.enabled || a.muted;
  if (state?.source === "Input Argument") return tr("obs.target.dynamic",{operation:tr(a.muted?"action.mute":c.params.container_type==="group"?"obs.target.groupItem":"obs.target.sceneItem")});
  return c.label;
}
export function summary(a) {
  const c = obsChoices[a.selected];
  const target = c.params.container_type ? tr("obs.target.item",{container:a.scene_name,itemId:a.scene_item_id}) : "";
  return [operation(a),target,...Object.keys(c.sources).map(k => a[k].value+(k === "volume_db" ? " dB" : ""))].filter(Boolean).join(" · ");
}
export function editor(a,path,field,button,values) {
  const c = obsChoices[a.selected], container = c.params.container_type;
  const options = obsChoices.map((v,i) => [String(i),String(i) === a.selected ? operation(a) : v.label]);
  let html = field(a,"selected",tr("obs.target.operation"),options);
  const pick = category => button(`candidates:${path}:${category}`,tr("osc.pick"),"search","mini");
  if (container) {
    const group = container === "group";
    html += `<div class="fields">
      <div class="osc-address">${field(a,"scene_name",group ? tr("obs.target.parentGroup") : tr("obs.target.parentScene"))}${pick(group ? "groups" : "scenes")}</div>
      <div class="osc-address">${field(a,"scene_item_id",tr("obs.target.itemId"))}${pick(container+"_items")}</div></div>`;
  }
  for (const [key,type] of Object.entries(c.sources)) {
    if (type !== "String") continue;
    const category = key === "scene_name" ? "scenes" : c.params.media_action ? "media" : "audio";
    const title = key==="scene_name" ? tr("obs.target.scene") : tr(category==="media"?"obs.mediaName":"obs.audioName");
    html += `<div class="fields obs-fields"><div class="osc-address">${field(a[key],"value",title)}${pick(category)}</div></div>`;
  }
  return html+values;
}
export function changed(a,obj,key) {
  if (key !== "value" || obj.type !== "Bool") return;
  const c = obsChoices[a.selected];
  a.selected = String(obsChoices.findIndex(d => d.operation === c.operation &&
    d.params.container_type === c.params.container_type && d.preset === obj.value));
}
export function issue(a,key) {
  const [name,part] = key.split(".");
  const v = a[name];
  if (name === "scene_item_id") return {obj:a,field:name,reason:tr("obs.target.invalidId")};
  if (part === "index") return {obj:v,field:"index",reason:tr("obs.target.invalidReference")};
  if (name === "volume_db") return {obj:v,field:"value",reason:tr("obs.target.invalidVolume",{range:volume(a)})};
  if (["scene_name","input_name"].includes(name)) return {
    obj:typeof v === "string" ? a : v,field:typeof v === "string" ? name : "value",reason:tr("obs.target.invalidName")
  };
}

// One snapshot per category, never one per container. A closed picker owns
// neither a refresh timer nor permission to publish a late response.
const cache = new Map();
let serial = 0;
export function candidates(a,category,base,applied,editing,commit) {
  const items = category.endsWith("_items");
  const container = items ? a.scene_name : undefined;
  const query = {category,container};
  const obj = items || typeof a.scene_name === "string" ? a : a.scene_name || a.input_name;
  const key = items ? "scene_item_id" : obj === a ? "scene_name" : "value";
  const dialog = document.createElement("dialog");
  dialog.className = "osc-picker";
  dialog.innerHTML = `<h2>${htmlText("obs.target.suggestions",{category:titles()[category]})}</h2><div class="obs-status"></div>
    <div class="row"><input type="search" autocomplete="off" aria-label="${htmlText("obs.target.search")}" placeholder="${htmlText("obs.target.search")}"><button class="mini">${htmlText("obs.target.fetch")}</button></div>
    <div class="hint" role="status"></div><div class="picker-results"></div>
    <div class="row"><small>${htmlText("obs.target.manual")}</small><button class="push">${htmlText("dialog.cancel")}</button></div>`;
  document.body.append(dialog);
  const [fetchList,close] = dialog.querySelectorAll("button");
  const search = dialog.querySelector("input"), results = dialog.querySelector(".picker-results");
  const label = dialog.querySelector(".hint");
  let snapshot, fetching = false, timer;
  let batch = cache.get(category);
  if (batch?.query.container !== container) batch = undefined;
  let failure = batch?.failure || "";
  const ready = () => snapshot?.generation === base.generation && snapshot.obs.state === "ready";
  const matches = b => ready() && b.settings === snapshot.generation && b.generation === snapshot.obs.generation &&
    b.query.category === category && b.query.container === container;
  const value = item => items ? String(item.id) : item.name;
  function draw() {
    clearTimeout(timer);
    results.replaceChildren();
    dialog.querySelector(".obs-status").textContent =
      tr("obs.target.source",{active:snapshot && snapshot.generation !== base.generation ? tr("obs.target.stale") : target(applied),draft:target(editing)})+
      (items ? `
${tr("obs.target.parent",{parent:container || tr("obs.target.enterParent")})}` : "")+
      (snapshot ? "\n"+tr("obs.target.status",{state:states()[snapshot.obs.state]??tr("common.unknown")}) : "");
    fetchList.disabled = fetching || !ready() || (items && !container);
    const stale = batch && (!matches(batch) || performance.now() >= batch.until);
    const state = !batch ? (failure ? "" : tr("loopback.portUnknown")) : stale ? tr("obs.target.outdated") : failure ? tr("obs.target.previous") : batch.unavailable ? tr("obs.target.noAudio") :
      batch.incomplete ? tr("obs.target.partial") : batch.items.length ? tr("obs.target.complete") : tr("obs.target.empty");
    const outside = batch && !fetching && !failure && !stale && !batch.incomplete && obj[key] &&
      !batch.items.some(item => value(item) === obj[key]);
    label.textContent = [fetching ? tr("obs.target.loading") : failure,state,batch && tr("obs.target.count",{count:batch.items.length,fetchedAt:batch.time}),
      outside && tr("obs.target.absent")].filter(Boolean).join(" · ");
    if (!batch) return;
    if (!stale) timer = setTimeout(draw,Math.max(1,batch.until-performance.now()));
    for (const item of batch.items) {
      const text = items ? `${item.name}  ·  ID ${item.id}` : item.name;
      if (!text.toLowerCase().includes(search.value.toLowerCase())) continue;
      const button = document.createElement("button");
      button.textContent = text;
      button.disabled = fetching || stale;
      button.onclick = async () => {
        const number = ++serial;
        const status = await api("status").catch(() => null);
        if (!dialog.open || number !== serial || (items && container !== a.scene_name)) return;
        snapshot = status;
        if (!matches(batch) || performance.now() >= batch.until) return draw();
        dialog.close();
        obj[key] = value(item);
        commit();
      };
      results.append(button);
    }
  }
  async function request(load) {
    const number = ++serial;
    const current = () => dialog.open && serial === number && (!items || container === a.scene_name);
    fetching = true;
    draw();
    try {
      snapshot = await api("status");
      if (!current() || !load || !ready()) return;
      const data = await api("obs/candidates",JSON.stringify(query));
      const until = performance.now()+data.ttl;
      if (!current()) return;
      const previous = snapshot;
      snapshot = await api("status");
      if (!current() || !matches(data) || previous.obs.generation !== data.generation) return;
      batch = {...data,until,time:new Date().toLocaleTimeString()};
      cache.set(category,batch);
      failure = "";
    } catch (e) {
      failure = tr("obs.target.failed",{time:new Date().toLocaleTimeString(),reason:e.message});
      if (current() && batch) batch.failure = failure;
      if (current()) snapshot = await api("status").catch(() => null);
    } finally {
      fetching = false;
      if (current()) draw();
    }
  }
  search.oninput = draw;
  fetchList.onclick = () => request(true);
  close.onclick = () => dialog.close();
  dialog.onclose = () => { clearTimeout(timer); dialog.remove(); };
  dialog.showModal();
  request(false);
}
export const probing=()=>testing;
export function localizePassword(){password.setAttribute("aria-label",tr("obs.newPassword"));}
