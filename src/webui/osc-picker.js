import {tr, htmlText} from "./i18n.js";
// Adapted from ChainPad 8227229 (MIT, see osc-catalog.js).
import {entries, license} from "./osc-catalog.js";
import {fixed} from "./config.js";

function signature(entry) {
  const required = entry.args.filter(a => !a.omitted).length;
  return required === entry.args.length ? tr("picker.count",{count:required}) : tr("picker.range",{required,total:entry.args.length});
}
function description(entry) {
  if (entry.args.length === 1) return entry.note;
  const lines = entry.args.map((a,i) =>
    tr("osc.argument",{index:i+1,name:a.name,type:a.type,required:a.omitted ? tr("picker.optional",{defaultValue:a.omitted}) : tr("picker.required"),description:a.description}));
  return [...lines,tr("picker.example",{example:entry.example}),entry.note].join("\n");
}

export function search(query,group) {
  const q = query.trim().toLowerCase();
  return entries.filter(e => (!group || e.category===group || e.group === group) &&
    [e.address, ...e.searchTerms()].some(t=>t.toLowerCase().includes(q)));
}

export function addressHint(action) {
  const entry = entries.find(e => e.address === action.address);
  if (!entry) return "";
  const {label,args,note} = entry;
  if (args.length > 1) return tr("picker.multi",{label,signature:signature(entry),description:description(entry)});
  const {type} = args[0];
  const warning = action.args.length === 1 && action.args[0].source === "Loop Index" && type !== "Int32";
  return tr("picker.single",{label,type,note}) +
    (warning ? `
${tr("picker.indexWarning",{type})}` : "");
}

function formatArgs(args) {
  return args.map((arg,i) => {
    let text = arg.source;
    if (arg.source === "Input Argument") text = tr("picker.argument",{index:arg.index});
    else if (arg.source === "Loop Index") text = tr("picker.loopIndex");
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
      confirmation:tr("picker.replaceType",{heading,previousType:arg.type,nextType:type,initial:type === "String" ? tr("picker.emptyString") : value.toLowerCase()}),
      apply:replace
    };
  }
  const matches = action.args.length >= required.length &&
    action.args.every((a,i) => a.source === "Fixed Value" && a.type === entry.args[i]?.type);
  if (matches) return {apply:addressOnly};
  return {
    confirmation:tr("picker.replaceAll",{heading,previousCount:action.args.length,previousArgs:formatArgs(action.args),nextCount:required.length,nextArgs:formatArgs(required)}),
    apply:addressOnly, replace
  };
}

export function confirmStructure(change,finish) {
  const dialog = document.createElement("dialog");
  dialog.className = "osc-confirm";
  dialog.setAttribute("aria-labelledby","structure-title");
  dialog.innerHTML = `<h2 id="structure-title">${htmlText("picker.choice")}</h2><p></p>
    <form method="dialog" class="row">
      <button value="keep" class="primary" autofocus>${htmlText("picker.onlyAddress")}</button>
      <button value="replace">${htmlText("picker.recommended")}</button>
      <button value="cancel">${htmlText("dialog.cancel")}</button>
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
    <div class="row"><h2 id="picker-title">${htmlText("picker.title")}</h2>
      <button class="push mini">${htmlText("dialog.cancel")}</button></div>
    <div class="picker-search">
      <input type="search" aria-label="${htmlText("picker.search")}" placeholder="${htmlText("picker.placeholder")}" autofocus>
      <select aria-label="${htmlText("picker.category")}"><option value="">${htmlText("picker.all")}</option></select>
    </div>
    <div class="row"><strong role="status"></strong><span class="hint">${htmlText("picker.select")}</span></div>
    <div class="picker-results"></div>
    <div class="picker-foot">
      <div class="picker-policy"></div>
      <details><summary>${htmlText("picker.credits")}</summary>
        <p>${htmlText("picker.enable")}</p>
        <a href="https://docs.vrchat.com/docs/osc-as-input-controller" target="_blank" rel="noopener noreferrer">VRChat Docs</a> ·
        <a href="https://wiki.vrchat.com/index.php?title=OSC&amp;oldid=71908" target="_blank" rel="noopener noreferrer">${htmlText("picker.wiki")}</a>
        <p>${htmlText("picker.adaptation")}
        <a href="https://creativecommons.org/licenses/by-sa/4.0/" target="_blank" rel="noopener noreferrer">CC BY-SA 4.0</a></p>
        <p id="research">${htmlText("picker.research",{trackers:"{trackers}",gaze:"{gaze}",releaseNotes:"{releaseNotes}"})}</p>
        <template data-link="trackers"><a href="https://docs.vrchat.com/docs/osc-trackers" target="_blank" rel="noopener noreferrer">${htmlText("picker.trackers")}</a></template>
        <template data-link="gaze"><a href="https://docs.vrchat.com/docs/osc-eye-tracking" target="_blank" rel="noopener noreferrer">${htmlText("picker.gaze")}</a></template>
        <template data-link="releaseNotes"><a href="https://docs.vrchat.com/docs/vrchat-202612" target="_blank" rel="noopener noreferrer">${htmlText("picker.notes")}</a></template>

        <pre></pre>
      </details>
    </div>`;
  const research=dialog.querySelector("#research");
  const parts=research.textContent.split(/(\{(?:trackers|gaze|releaseNotes)\})/);
  research.replaceChildren(...parts.map((text,i)=>i%2?dialog.querySelector(`[data-link="${text.slice(1,-1)}"]`).content:text));
  const query = dialog.querySelector("input");
  const category = dialog.querySelector("select");
  const results = dialog.querySelector(".picker-results");
  const count = dialog.querySelector("[role=status]");
  dialog.querySelector("pre").textContent = license;
  dialog.querySelector(".picker-policy").textContent = !action.args.length ?
    tr("picker.initial") :
    tr("picker.preserve");
  for (const [id,label] of new Map(entries.map(e=>[e.category,e.group]))) category.add(new Option(label,id));
  let selected;
  function render() {
    const matches = search(query.value,category.value);
    count.textContent = tr("picker.results",{matches:matches.length,total:entries.length});
    results.replaceChildren();
    results.scrollTop = 0;
    if (!matches.length) results.textContent = tr("picker.empty");
    for (const entry of matches) {
      const button = document.createElement("button");
      button.innerHTML = "<b></b><span></span><code></code><small></small>";
      const [name,type,address,note] = button.children;
      name.textContent = entry.label;
      type.textContent = tr("picker.recommendation",{recommendation:entry.args.length === 1 ? entry.args[0].type : signature(entry)});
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
