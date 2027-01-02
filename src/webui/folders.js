const pages=["chains","triggers"];
export const folders=(draft,key)=>draft?.list_layout?.[key]?.folders??[];
export function view(draft,key){
  return draft.list_layout?.[key]??{folders:[],unfiled:draft[key].map(x=>x.id)};
}
// Incoming Call edges include calls inside Loops. The source itself is omitted
// from the picker; its other ancestors stay visible with a warning.
export function ancestors(source,references){
  const ids=new Set([source]);
  for(const id of ids)for(const {caller} of references.get(id)??[])ids.add(caller.id);
  return ids;
}
export function chainChoices(draft,display,source,excluded=new Set()){
  const list=view(draft,"chains"), counts=new Map(), items=new Map();
  draft.chains.forEach((chain,i)=>{
    const name=display(chain);
    counts.set(name,(counts.get(name)??0)+1);
    if(chain.id!==source)items.set(chain.id,{id:chain.id,name,number:i+1,disabled:excluded.has(chain.id)});
  });
  for(const item of items.values()){
    item.label=counts.get(item.name)>1?`#${item.number} · ${item.name}`:item.name;
    item.search=item.name.toLowerCase();
  }
  const groups=[...list.folders,{items:list.unfiled}].map(({id,name,items:ids})=>({
    id,name,rows:ids.map(key=>items.get(key)).filter(Boolean)
  }));
  return value=>{
    const q=value.trim().toLowerCase();
    return groups.map(({id,name,rows})=>({id,name,heading:!!list.folders.length,
      rows:!q||name?.toLowerCase().includes(q)?rows:rows.filter(row=>row.search.includes(q))
    })).filter(group=>group.rows.length);
  };
}
export function put(draft,key,list){
  if(!list.folders.length&&list.unfiled.length===draft[key].length&&
     list.unfiled.every((id,i)=>id===draft[key][i].id)){
    if(draft.list_layout){
      delete draft.list_layout[key];
      if(!Object.keys(draft.list_layout).length)delete draft.list_layout;
    }
  }else (draft.list_layout??={})[key]=list;
}
export function append(draft,key,items,parent){
  const list=view(draft,key);
  const dest=parent?list.folders.find(f=>f.id===parent)?.items:list.unfiled;
  if(!dest)throw new Error("Unknown folder");
  for(const item of items){draft[key].push(item);dest.push(item.id);}
  put(draft,key,list);
}
export function remove(draft,key,id){
  const list=view(draft,key);
  const folder=list.folders.find(x=>x.id===id);
  if(folder){
    for(const item of folder.items)list.unfiled.push(item);
    list.folders.splice(list.folders.indexOf(folder),1);
  }else{
    const group=list.folders.find(x=>x.items.includes(id))?.items??list.unfiled;
    const i=group.indexOf(id);
    if(i<0)return;
    group.splice(i,1);
    draft[key]=draft[key].filter(x=>x.id!==id);
  }
  put(draft,key,list);
}
export function nameError(list,name,id){
  if(!name||name.trim()!==name||[...name].length>64||/[\p{Cc}\p{Cs}]/u.test(name))return "layout.invalid";
  if(list.folders.some(x=>x.id!==id&&x.name===name))return "layout.duplicate";
}
export function locate(list,id){
  if(list.folders.some(f=>f.id===id))return {rows:list.folders,index:list.folders.findIndex(f=>f.id===id),folder:true};
  const parent=list.folders.find(f=>f.items.includes(id));
  const rows=parent?.items??list.unfiled;
  return {rows,index:rows.indexOf(id),parent:parent?.id};
}
// Anchors refer to IDs before removal, never to execution array positions.
export function move(draft,key,id,target,side,commit=true){
  const list=view(draft,key),src=locate(list,id);
  if(src.index<0||target===id)return false;
  let rows,at;
  if(side==="inside"){
    if(src.folder)return false;
    rows=target?list.folders.find(f=>f.id===target)?.items:list.unfiled;
    if(!rows)return false;
    at=rows.length;
  }else{
    const dst=locate(list,target);
    if(dst.index<0||dst.folder!==src.folder||!["before","after"].includes(side))return false;
    rows=dst.rows;
    at=dst.index+Number(side==="after");
  }
  if(rows===src.rows&&src.index<at)at--;
  if(rows===src.rows&&src.index===at)return false;
  if(commit){
    const [item]=src.rows.splice(src.index,1);
    rows.splice(at,0,item);
    put(draft,key,list);
  }
  return true;
}

// Serialize preference changes in this tab. On conflict replay only the user's
// delta against fresh data. A config revision conflict requires an explicit reload.
export function preferences(api,display){
  let state,queue=Promise.resolve(),failed=false;
  const local={chains:new Map(),triggers:new Map()};
  const index=saved=>Object.fromEntries(pages.map(key=>[key,new Set(folders(saved,key).map(f=>f.id))]));
  let known=index(null);
  const closed={chains:new Set(),triggers:new Set()};
  function accept(value){
    state=value;
    for(const key of pages)closed[key]=new Set(value?.[key]);
  }
  function report(value){failed=value;display(value);}
  function send(changes,revision){
    queue=queue.then(async()=>{
      for(let i=0;i<2;i++){
        if(!state)accept(await api("ui/folders"));
        const body={...state,revision};
        for(const key of pages){
          const ids=new Set(state[key]);
          for(const [page,id,closed] of changes)if(page===key)closed?ids.add(id):ids.delete(id);
          body[key]=[...ids];
        }
        try{
          accept(await api("ui/folders",JSON.stringify(body)));
          for(const [key,id,closed] of changes){
            if(local[key].get(id)===closed)local[key].delete(id);
          }
          report(pages.some(k=>[...local[k].keys()].some(id=>known[k].has(id))));
          return;
        }catch(e){
          if(i||e.error!=="conflict")throw e;
          accept(await api("ui/folders"));
        }
      }
    }).catch(()=>report(true));
    return queue;
  }
  return {
    async load(saved){
      await queue;
      known=index(saved);
      for(const key of pages)local[key].clear();
      try{accept(await api("ui/folders"));report(false);}
      catch{accept(null);report(true);}
    },
    failed:()=>failed,
    closed:(key,id)=>local[key].get(id)??closed[key].has(id),
    set(key,id,closed,revision){
      local[key].set(id,closed);
      if(known[key].has(id))return send([[key,id,closed]],revision);
    },
    discard(){
      for(const key of pages)for(const id of local[key].keys())if(!known[key].has(id))local[key].delete(id);
    },
    saved(saved,revision){
      const changes=[];
      const next=index(saved);
      let cleanup=false;
      for(const key of pages){
        for(const id of known[key])if(!next[key].has(id))cleanup=true;
        for(const [id,closed] of local[key]){
          if(next[key].has(id))changes.push([key,id,closed]);
          else local[key].delete(id);
        }
      }
      known=next;
      if(changes.length||cleanup)return send(changes,revision);
    }
  };
}
