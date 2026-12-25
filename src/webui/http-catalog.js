import vlc from "./vlc.json" with {type:"json"};

export const operations=[vlc].flatMap(app=>app.operations.map(op=>({...op,app})));
export const percent=n=>String(Math.round(Number(n)*256/100));
export const localFile=s=>/^file:\/\/\/[a-z]:\/[^\\?#\s]+$/i.test(s)&&!/%(?:00|0[ad]|2f|5c)/i.test(s);
export const numeric=(value,max)=>/^(0|[1-9]\d*)$/.test(value)&&Number(value)<=max;

// Compare the request itself, including query order and cardinality. Neither
// the editor nor an imported document can certify a string by supplying an ID.
function matches(a,op,checkParameter){
  const entries=Object.entries(op.query);
  if(a.method!==op.app.defaults.method||a.path!==op.app.defaults.path||
     a.headers.length||a.bodyKind!=="none"||a.body!=null||a.query.length!==entries.length)return false;
  return entries.every(([name,expected],i)=>{
    const {name:key,value:v}=a.query[i];
    if(key!==name||v.rebind)return false;
    if(typeof expected==="string")
      return v.source==="Fixed Value"&&v.type==="String"&&v.value===expected;
    const p=op.parameters.find(x=>x.name===expected.parameter);
    if(!p)return false;
    // A custom parameter need not fit the simplified controls. Re-selecting
    // the same operation must still preserve its complete value source.
    if(!checkParameter)return true;
    const fixed=v.source==="Fixed Value";
    if(p.localOnly)return fixed&&v.type==="String"&&(localFile(v.value)||!v.value);
    if(!p.encode)return fixed&&v.type==="Int32"&&numeric(v.value,p.max);
    if(fixed)return v.type==="Int32"&&numeric(v.value,256)&&percent(Math.round(v.value*100/256))===v.value;
    const f=v.convert;
    return v.source==="Input Argument"&&f?.kind==="linear"&&f.to===p.encode.to&&
      f.out_start===String(p.encode.out_start)&&f.out_end===String(p.encode.out_end);
  });
}
export function identify(a){
  return operations.find(op=>matches(a,op,true));
}
export function selection(a,op){
  if(matches(a,op,false))return "keep";
  return a.method==="GET"&&a.path==="/"&&!a.query.length&&!a.headers.length&&
    a.bodyKind==="none"&&a.body==null?"apply":"confirm";
}
export function publicValues(a){
  const op=identify(a);
  return new Set(op?a.query.filter(q=>Object.hasOwn(op.query,q.name)&&
    typeof op.query[q.name]==="string").map(q=>q.value):[]);
}
