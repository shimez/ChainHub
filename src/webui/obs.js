// OBS editor and manual input assistance.
import {api,endpoint,obsChoices} from "./config.js";

const states = {
  disabled:"機能無効",disconnected:"未接続",connecting:"接続中",identifying:"認証中",
  ready:"接続済み",retrying:"再接続待ち",suspended:"再試行休止",stopped:"停止"
};
const credentials = {unset:"未設定",set:"設定済み",unavailable:"利用不可（再入力または削除）"};
const target = o => o ? `${o.ip}:${o.port}${o.enabled ? "" : "（無効）"}` : "なし";
const $ = s => document.querySelector(s);
export function diagnostic(s) {
  if (!s) return "OBS状態未取得";
  const o = s.obs;
  const reason = o.reason ? ` · ${o.close_code ? "Close "+o.close_code+" " : ""}${o.reason}` : "";
  const retry = o.retry_ms == null ? "" : `（取得時点であと約${Math.ceil(o.retry_ms/1000)}秒）`;
  const failure = s.obs_failure?.replace("Unknown(","結果不明 (").replace("Unsent","未送信")
    .replace("ReadFailed","読取失敗").replace("Rejected","Request失敗");
  return [`OBS：${states[o.state]}${retry}${reason}`,failure && `直近の操作失敗：${failure}`,
    s.obs_cancel && `直近の停止取消：${s.obs_cancel}`].filter(Boolean).join("\n");
}

// Keep the actual input node outside the clonable draft, including during tab changes.
const password = document.createElement("input");
password.type = "password";
password.autocomplete = "new-password";
password.setAttribute("aria-label","新しいパスワード");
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
export function post(path,data) {
  const replace = secret.action === "replace";
  try {
    return api(path,JSON.stringify({...data,secret:replace ? {action:"replace",password:password.value} : secret}));
  } finally {
    password.value = "";
  }
}
export function settings(o,field) {
  return `<h3 class="rule">OBS WebSocket <span class="count">編集中</span></h3>
    ${field(o,"enabled","OBSを有効にする")}
    <div class="fields">${field(o,"ip","OBS IPv4")}${field(o,"port","OBSポート（1～65,535）")}
    ${field(secret,"action","パスワード",[["keep","保存済みを維持"],["replace","設定・変更"],["delete","削除"]])}</div>
    <label id="password-slot" ${secret.action === "replace" ? "" : "hidden"}>新しいパスワード（送信後に消去）</label>
    <p class="call-error" id="secret-warning"></p>
    <div class="row"><button class="mini" data-action="probe">編集先を接続テスト</button>
      <small>保存・適用なし · ws://（同一PCまたは信頼できるLAN）</small></div>
    <p id="probe-result" role="status"></p>
    <details id="probe-missing" hidden><summary>非対応Requestの詳細</summary><div></div></details>
    <div class="obs-status"></div>`;
}
export function warning(o,saved,credential) {
  if (secret.action === "keep" && credential !== "unset" && (o.ip !== saved.ip || o.port !== saved.port))
    return "接続先が変わりました。パスワードを再入力するか、削除を選択してください。";
  if (secret.action === "replace" && !password.value) return "新しいパスワードを入力してください。送信後は再入力が必要です。";
  return "";
}
export function refresh(o,saved,applied,credential,activeCredential,s,base) {
  if (!$("#password-slot")) return;
  if (secret.action !== "replace") password.value = "";
  else if (!password.isConnected) $("#password-slot").append(password);
  $("#secret-warning").textContent = warning(o,saved,credential);
  $('[data-action="probe"]').disabled = testing || !o.enabled || !!$("#secret-warning").textContent;
  $("#probe-result").textContent = testing ? "接続テスト中…" : result.message || "接続テスト：未確認";
  $("#probe-missing").hidden = testing || !result.missing?.length;
  $("#probe-missing div").textContent = result.missing?.join("、") || "";
  const info = (o,c) => o ? `${target(o)} · パスワード：${credentials[c]}` : "なし";
  const same = s?.generation === base.generation;
  $(".obs-status").textContent = `保存済み：${info(saved,credential)}\n適用中：${same ? info(applied,s.obs.credential_unavailable ? "unavailable" : activeCredential) : "設定を再取得してください"}\n${diagnostic(s)}`;
}
export async function probe(o,base,update) {
  const token = ++edit;
  const address = target(o);
  testing = true;
  update();
  try {
    const v = await post("obs/probe",{base,obs:endpoint(o)});
    if (token !== edit) return;
    const capability = v.info_error ? `GetVersion失敗・情報不足：${v.info_error}` : !v.missing ? "対応Requestの情報不足" :
      v.missing.length ? `非対応Request：${v.missing.length}件` : "対象Requestすべてに対応";
    result = {message:`テスト先 ${address} · RPC交渉成功\nOBS ${v.obs || "不明"} / WebSocket ${v.websocket || "不明"} / RPC ${v.rpc ?? "不明"} · ${capability}`,missing:v.missing};
  } catch (e) {
    if (token === edit) result = {message:`テスト先 ${address} · ${e.error === "busy" ? "別の接続テストを実行中です" : "接続テスト失敗："+e.message}`};
  } finally {
    testing = false;
    update();
  }
}

const titles = {scenes:"シーン",groups:"グループ",audio:"音声入力",media:"メディア入力",
  scene_items:"シーン内アイテム",group_items:"グループ内アイテム"};
const volume = a => obsChoices[a.selected].params.mode === "absolute" ? "−100～＋26 dB" : "−126～＋126 dB";
function operation(a) {
  const c = obsChoices[a.selected];
  const state = a.enabled || a.muted;
  if (state?.source === "Input Argument") return c.label.split(" · ")[0]+" · 状態を参照";
  return c.label;
}
export function summary(a,argText) {
  const c = obsChoices[a.selected];
  const target = c.params.container_type ? `「${a.scene_name}」 ID ${a.scene_item_id}` : "";
  return [operation(a),target,...Object.keys(c.sources).map(k => argText(a[k])+(k === "volume_db" ? " dB" : ""))].filter(Boolean).join(" · ");
}
export function editor(a,path,field,button) {
  const c = obsChoices[a.selected], container = c.params.container_type;
  const options = obsChoices.map((v,i) => [String(i),String(i) === a.selected ? operation(a) : v.label]);
  let html = field(a,"selected","OBS操作",options);
  const pick = category => button(`candidates:${path}:${category}`,"候補一覧",null,"mini");
  if (container) {
    const group = container === "group";
    html += `<div class="fields">
      <div class="osc-address">${field(a,"scene_name",group ? "所属グループ名" : "所属シーン名")}${pick(group ? "groups" : "scenes")}</div>
      <div class="osc-address">${field(a,"scene_item_id","アイテムID（0～9,007,199,254,740,991）")}${pick(container+"_items")}</div></div>`;
  }
  for (const [key,type] of Object.entries(c.sources)) {
    const category = key === "scene_name" ? "scenes" : c.params.media_action ? "media" : "audio";
    const title = {enabled:"表示状態",muted:"ミュート状態",volume_db:`音量（${volume(a)}）`}[key] || titles[category]+"名";
    const v = a[key];
    html += `<div class="fields obs-fields">${field(v,"source",`${title} · ${type}`,["Fixed Value","Input Argument"])}
      ${v.source === "Input Argument" ? field(v,"index","参照番号（1始まり）") :
      type === "String" ? `<div class="osc-address">${field(v,"value",title+"（空文字・NUL不可）")}${pick(category)}</div>` :
      field(v,"value",title,type === "Bool" ? ["True","False"] : null)}</div>`;
  }
  return html;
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
  if (name === "scene_item_id") return {obj:a,field:name,reason:"0～9,007,199,254,740,991の整数を入力してください。"};
  if (part === "index") return {obj:v,field:"index",reason:"1以上の整数で参照番号を指定してください。"};
  if (name === "volume_db") return {obj:v,field:"value",reason:`有限のFloat32（${volume(a)}）を入力してください。`};
  if (["scene_name","input_name"].includes(name)) return {
    obj:typeof v === "string" ? a : v,field:typeof v === "string" ? name : "value",reason:"空文字・NULを含まない名称を入力してください。"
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
  dialog.innerHTML = `<h2>${titles[category]}の候補</h2><div class="obs-status"></div>
    <div class="row"><input aria-label="候補を検索" placeholder="候補を検索"><button class="mini">一覧を取得</button></div>
    <div class="hint" role="status"></div><div class="picker-results"></div>
    <div class="row"><small>候補にない値も手入力できます。</small><button class="push">キャンセル</button></div>`;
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
      `取得元（適用中）：${snapshot && snapshot.generation !== base.generation ? "変更あり・設定を再取得してください" : target(applied)}\n編集中：${target(editing)}`+
      (items ? `\n所属：${container || "先に所属名を入力してください"}` : "")+
      (snapshot ? `\nOBS：${states[snapshot.obs.state]}` : "");
    fetchList.disabled = fetching || !ready() || (items && !container);
    const stale = batch && (!matches(batch) || performance.now() >= batch.until);
    const state = !batch ? (failure ? "" : "未取得") : stale ? "古い一覧" : failure ? "前回の一覧" : batch.unavailable ? "音声判定情報なし・手入力してください" :
      batch.incomplete ? "不完全一覧" : batch.items.length ? "最新完全一覧" : "最新完全一覧（空）";
    const outside = batch && !fetching && !failure && !stale && !batch.incomplete && obj[key] &&
      !batch.items.some(item => value(item) === obj[key]);
    label.textContent = [fetching ? "取得中…" : failure,state,batch && `${batch.items.length}件 · ${batch.time}`,
      outside && "入力値は取得時点の候補にありません"].filter(Boolean).join(" · ");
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
      failure = `取得失敗 ${new Date().toLocaleTimeString()}：${e.message}`;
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
