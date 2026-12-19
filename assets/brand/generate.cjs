// Build-time artwork only. Node.js and a local Chrome; no npm dependencies.
const fs = require("node:fs"), path = require("node:path");
const {execFileSync} = require("node:child_process");
const {pathToFileURL} = require("node:url");
const sizes = [16,20,24,32,40,48,64,128,256];
const tmp = fs.mkdtempSync(path.join(require("node:os").tmpdir(),"chainhub-art-"));
const svg = fs.readFileSync(path.join(__dirname,"ChainHub-Ch.svg")).toString("base64");
const html = path.join(tmp,"render.html");
try {
  fs.writeFileSync(html,`<!doctype html><body><img src="data:image/svg+xml;base64,${svg}">
    <script>onload=()=>{
      const images = ${JSON.stringify([...sizes,1024])}.map(n=>{
        const c=document.createElement("canvas");
        c.width=c.height=n;
        c.getContext("2d").drawImage(document.images[0],0,0,n,n);
        return c.toDataURL().split(",")[1];
      });
      document.body.textContent=JSON.stringify(images);
    }</script>`);
  const dom=execFileSync(process.env.CHROME || "C:/Program Files/Google/Chrome/Application/chrome.exe",
    ["--headless","--disable-gpu","--disable-background-networking","--disable-extensions",
      "--no-first-run","--no-default-browser-check","--user-data-dir="+path.join(tmp,"profile"),
      "--dump-dom",pathToFileURL(html).href],{encoding:"utf8",timeout:30000});
  const images=JSON.parse(dom.match(/<body>(\[.*\])<\/body>/)[1]).map(s=>Buffer.from(s,"base64"));
  const dir=Buffer.alloc(6+16*sizes.length);
  dir.writeUInt16LE(1,2);
  dir.writeUInt16LE(sizes.length,4);
  let offset=dir.length;
  for(const [i,n] of sizes.entries()){
    const pos=6+i*16;
    dir[pos]=dir[pos+1]=n%256;
    dir.writeUInt16LE(1,pos+4);
    dir.writeUInt16LE(32,pos+6);
    dir.writeUInt32LE(images[i].length,pos+8);
    dir.writeUInt32LE(offset,pos+12);
    offset+=images[i].length;
  }
  for(const [name,data] of Object.entries({
    "chainhub.ico":Buffer.concat([dir,...images.slice(0,sizes.length)]),
    "favicon.png":images[sizes.indexOf(32)],"about.png":images[sizes.indexOf(128)],
    "chainhub-1024.png":images.at(-1)
  })) fs.writeFileSync(path.join(__dirname,name),data);
} finally {
  fs.rmSync(tmp,{recursive:true,force:true,maxRetries:5});
}
