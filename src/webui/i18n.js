import ja from "./ja.json" with {type:"json"};
import en from "./en.json" with {type:"json"};

export const languages=Object.freeze({ja,en});
export let locale="ja";
export function setLocale(value) {
  locale=value==="ja"?"ja":"en";
}
export function preferred(browser) {
  try {
    const tag=browser.languages?.length?browser.languages[0]:browser.language;
    return new Intl.Locale(tag).language==="ja"?"ja":"en";
  } catch { return "en"; }
}
// Only interpolate the template, never parse the resulting user data.
export function translate(lang,key,args={}) {
  const table=languages[lang];
  const pattern=Object.hasOwn(table,key)?table[key]:null;
  if(!pattern) return `[${key}]`+(Object.hasOwn(en,key)?` ${en[key]}`:"");
  return pattern.replace(/\{(\w+)\}/g,(_,name)=>Object.hasOwn(args,name)?String(args[name]):`[${key}:${name}]`);
}
export const tr=(key,args)=>translate(locale,key,args);
export const joinNames=names=>names.join(locale==="ja"?"、":", ");
export const plural=(key,count)=>tr(`${key}.${Number(count)===1?"one":"other"}`,{count});
export function escapeText(value) {
  return String(value).replaceAll("&","&amp;").replaceAll("<","&lt;").replaceAll(">","&gt;").replaceAll('"',"&quot;");
}
export const htmlText=(key,args)=>escapeText(tr(key,args));
