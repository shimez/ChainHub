// Adapted from ChainPad 8227229 (MIT, see osc-catalog.js).
import {entries, license} from "./osc-catalog.js";
import {fixed} from "./config.js";

function signature(entry) {
  const required = entry.args.filter(a => !a.omitted).length;
  return required === entry.args.length ? `${required}引数` : `${required}〜${entry.args.length}引数`;
}
function description(entry) {
  if (entry.args.length === 1) return entry.note;
  const lines = entry.args.map((a,i) =>
    `${i+1}. ${a.name} · ${a.type}（${a.omitted ? "任意・省略時 "+a.omitted : "必須"}）${a.description}`);
  return [...lines,`使用例：${entry.example}`,entry.note].join("\n");
}

export function search(query,group) {
  const q = query.trim().toLowerCase();
  return entries.filter(e => (!group || e.group === group) &&
    `${e.label} ${e.address} ${description(e)}`.toLowerCase().includes(q));
}

export function addressHint(action) {
  const entry = entries.find(e => e.address === action.address);
  if (!entry) return "";
  const {label,args,note} = entry;
  if (args.length > 1) return `${label} · 推奨：${signature(entry)}\n${description(entry)}`;
  const {type} = args[0];
  const warning = action.args.length === 1 && action.args[0].source === "Loop Index" && type !== "Int32";
  return `${label} · 推奨：${type} × 1\n${note}` +
    (warning ? `\n注意：Loop IndexはInt32で送信されます。推奨型の${type}とは異なります。` : "");
}

function formatArgs(args) {
  return args.map((arg,i) => {
    let text = arg.source;
    if (arg.source === "Input Argument") text += ` #${arg.index}（実行時に決定）`;
    else if (arg.source === "Loop Index") text += "（Int32・反復番号）";
    else text += ` · ${arg.type} = ${arg.type === "String" ? JSON.stringify(arg.value) : arg.value}`;
    return `${i+1}. ${text}`;
  }).join("\n");
}

// Prepare the change without touching the draft while confirmation is pending.
export function selection(action,entry) {
  const [arg] = action.args;
  const required = entry.args.filter(a => !a.omitted).map(a => fixed(a.type,a.initial));
  const addressOnly = () => { action.address = entry.address; };
  const replace = () => { addressOnly(); action.args = required; };
  if (!arg) return {apply:replace};
  const heading = `${entry.address}（${entry.label}）`;
  if (entry.args.length === 1) {
    const {type,value} = required[0];
    if (action.args.length !== 1 || arg.source !== "Fixed Value" || arg.type === type) return {apply:addressOnly};
    return {
      confirmation:`${heading}\n\nFixed Valueの型を ${arg.type} → ${type} に変更します。\n現在の値は破棄され、${type === "String" ? "空文字列" : value.toLowerCase()} にリセットされます。`,
      apply:replace
    };
  }
  const matches = action.args.length >= required.length &&
    action.args.every((a,i) => a.source === "Fixed Value" && a.type === entry.args[i]?.type);
  if (matches) return {apply:addressOnly};
  return {
    confirmation:`${heading}\n\n現在の引数（${action.args.length}個）\n${formatArgs(action.args)}\n\n推奨構成（${required.length}個）\n${formatArgs(required)}\n\n推奨構成に置き換えると、現在の値と参照設定はすべて破棄されます。`,
    apply:addressOnly, replace
  };
}

export function confirmStructure(change,finish) {
  const dialog = document.createElement("dialog");
  dialog.className = "osc-confirm";
  dialog.setAttribute("aria-labelledby","structure-title");
  dialog.innerHTML = `<h2 id="structure-title">引数の扱いを選択</h2><p></p>
    <form method="dialog" class="row">
      <button value="keep" class="primary" autofocus>Addressのみ変更</button>
      <button value="replace">推奨構成に置き換える</button>
      <button value="cancel">キャンセル</button>
    </form>`;
  dialog.querySelector("p").textContent = change.confirmation;
  dialog.onclose = () => {
    dialog.remove();
    if (dialog.returnValue === "keep") finish(change.apply);
    if (dialog.returnValue === "replace") finish(change.replace);
  };
  document.body.append(dialog);
  dialog.showModal();
}

export function openPicker(action,onSelect) {
  const dialog = document.createElement("dialog");
  dialog.className = "osc-picker";
  dialog.setAttribute("aria-labelledby","picker-title");
  dialog.innerHTML = `
    <div class="row"><h2 id="picker-title">VRChat OSC Address</h2>
      <button class="push mini">キャンセル</button></div>
    <div class="picker-search">
      <input type="search" aria-label="OSC Addressを検索" placeholder="検索：ジャンプ、Voice、/usercamera/…" autofocus>
      <select aria-label="カテゴリ"><option value="">すべてのカテゴリ</option></select>
    </div>
    <div class="row"><strong role="status"></strong><span class="hint">候補を選択して反映</span></div>
    <div class="picker-results"></div>
    <div class="picker-foot">
      <div class="picker-policy"></div>
      <details><summary>出典・ライセンス・変更内容</summary>
        <p>VRChatでOSCを有効にしてください。単一引数87件はChainPad 8227229 から移植。動作確認の記述はChainPadでの結果です。</p>
        <a href="https://docs.vrchat.com/docs/osc-as-input-controller" target="_blank" rel="noopener noreferrer">VRChat Docs</a> ·
        <a href="https://wiki.vrchat.com/index.php?title=OSC&amp;oldid=71908" target="_blank" rel="noopener noreferrer">VRChat Wiki contributors（参照版71908）</a>
        <p>Wikiの説明を日本語に要約・再構成し、ChainHub向けにボタン操作を送信値と順序の説明に変更しました。Wiki由来の改変データ：
        <a href="https://creativecommons.org/licenses/by-sa/4.0/" target="_blank" rel="noopener noreferrer">CC BY-SA 4.0</a></p>
        <p>ChainHub追加調査（2026-12-14）：複数引数25件は上記Wikiと公式Docs（2025-11-13更新）のチャット・
        <a href="https://docs.vrchat.com/docs/osc-trackers" target="_blank" rel="noopener noreferrer">トラッカー</a>・
        <a href="https://docs.vrchat.com/docs/osc-eye-tracking" target="_blank" rel="noopener noreferrer">視線入力</a>、
        <a href="https://docs.vrchat.com/docs/vrchat-202612" target="_blank" rel="noopener noreferrer">2026.1.2更新情報</a>
        を日本語で要約。VRChat実機では未検証です。初期値はChainHubの設定例であり、VRChatの既定値ではありません。</p>
        <pre></pre>
      </details>
    </div>`;
  const query = dialog.querySelector("input");
  const category = dialog.querySelector("select");
  const results = dialog.querySelector(".picker-results");
  const count = dialog.querySelector("[role=status]");
  dialog.querySelector("pre").textContent = license;
  dialog.querySelector(".picker-policy").textContent = !action.args.length ?
    "必須引数をFixed Valueで追加します。初期値は使用例と異なります。選択後に値を設定してください。" :
    "既存の引数を維持します。型や構成の置き換えが可能な場合は、反映前に確認します。";
  for (const group of new Set(entries.map(e => e.group))) category.add(new Option(group,group));
  let selected;
  function render() {
    const matches = search(query.value,category.value);
    count.textContent = `${matches.length} / ${entries.length} 件`;
    results.replaceChildren();
    results.scrollTop = 0;
    if (!matches.length) results.textContent = "一致する候補がありません。独自のAddressは元の入力欄に直接入力できます。";
    for (const entry of matches) {
      const button = document.createElement("button");
      button.innerHTML = "<b></b><span></span><code></code><small></small>";
      const [name,type,address,note] = button.children;
      name.textContent = entry.label;
      type.textContent = `推奨：${entry.args.length === 1 ? entry.args[0].type : signature(entry)}`;
      address.textContent = entry.address;
      note.textContent = description(entry);
      button.onclick = () => { selected = entry; dialog.close(); };
      results.append(button);
    }
  }
  query.oninput = category.onchange = render;
  dialog.querySelector("button").onclick = () => dialog.close();
  dialog.onclose = () => {
    dialog.remove();
    if (selected) onSelect(selection(action,selected));
  };
  document.body.append(dialog);
  render();
  dialog.showModal();
}
