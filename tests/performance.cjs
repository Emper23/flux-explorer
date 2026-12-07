const fs = require("node:fs");
const vm = require("node:vm");
const assert = require("node:assert/strict");
const path = require("node:path");
const {performance} = require("node:perf_hooks");
const src = fs.readFileSync(path.join(__dirname, "..", "ui", "app.js"), "utf8");
const section = (a,b) => {
  const i=src.indexOf(a),j=src.indexOf(b,i);
  assert.ok(i>=0 && j>i);
  return src.slice(i,j);
};
const cl={add(){},toggle(){}};
const nodes={};
for(const name of ["homeView","detailsView","gridView","fileTableBody"]){
  nodes[name]={classList:cl,innerHTML:"",querySelectorAll(){return []},replaceChildren(){this.innerHTML=""},style:{setProperty(){}}};
}
const viewport={scrollTop:0,clientHeight:600,clientWidth:800};
const ctx={document:{getElementById:k=>nodes[k]},contentPane:viewport,folderReady:true,navigationEpoch:1,viewMode:"details",clipboard:{isCut:false,paths:[]},selectedPaths:new Set(),displayedEntries:[],esc:x=>String(x),renderNativeOrFallbackIcon:()=>"<svg></svg>",formatBytes:n=>String(n),bindEntryEvents(){},updateStatusBar(){},hydrateIconsForRequests(req){ctx.requested=req.length;},hydrateGridThumbnails(req){ctx.thumbs=req.length;},THUMB_EXTS:new Set(["png"]),thumbCache:new Map(),thumbnailKey:e=>e.path};
vm.createContext(ctx);
vm.runInContext(section("  function virtualWindow(", "  function bindEntryEvents"),ctx);
const baseline={100:{details:46770,grid:29860},1000:{details:470670,grid:302560},10000:{details:4736670,grid:3065560},100000:{details:47666670,grid:31055560}};
for(const n of [100,1000,10000,100000]){
  ctx.displayedEntries=Array.from({length:n},(_,i)=>({path:"C:/test/"+i+".png",name:i+".png",extension:"png",is_dir:false,size_bytes:100,modified_display:"today",kind_label:"PNG"}));
  for(const mode of ["details","grid","grid-xl"]){
    ctx.viewMode=mode;viewport.scrollTop=0;
    const t=performance.now();ctx.renderFolderEntries();
    const html=nodes[mode==="details"?"fileTableBody":"gridView"].innerHTML;
    const indexes=Array.from(html.matchAll(/data-idx="(\d+)"/g),m=>Number(m[1]));
    assert.equal(indexes[0],0);
    assert.ok(indexes.length<=100);
    assert.equal(ctx.requested,indexes.length);
    if(mode!=="details") assert.equal(ctx.thumbs,indexes.length);
    const range=ctx.virtualWindow(n,0,600,800,mode);
    assert.equal(indexes.length,range.end);
    const ms=+(performance.now()-t).toFixed(3);
    const bytes=Buffer.byteLength(html);
    console.log(JSON.stringify({mode,n,mounted:indexes.length,htmlBytes:bytes,baselineBytes:baseline[n][mode]??null,ms}));
    viewport.scrollTop=Math.max(0,range.rows*range.stride-300);
    ctx.renderFolderEntries();
    const bottom=nodes[mode==="details"?"fileTableBody":"gridView"].innerHTML;
    const last=Array.from(bottom.matchAll(/data-idx="(\d+)"/g),m=>Number(m[1]));
    assert.equal(last.at(-1),n-1);
    assert.ok(last.every((v,i)=>v===last[0]+i));
    assert.ok(last.length<=100);
    assert.ok(bottom.includes('data-path="C:/test/'+(n-1)+'.png"'));
  }
}
const cacheCtx=vm.createContext({});
vm.runInContext(section("  class ImageCache {","  const iconCache =")+";globalThis.TestCache=ImageCache;",cacheCtx);
const cache=new cacheCtx.TestCache(3,12);
cache.set("a","xx");cache.set("b","xx");cache.set("c","xx");
assert.equal(cache.get("a"),"xx");
cache.set("d","xx");
assert.ok(!cache.has("b")&&cache.has("a"));
assert.ok(cache.bytes<=12);
cache.set("oversize","xxxxxxxxxx");
assert.ok(!cache.has("oversize"));
console.log("PASS: viewport bounds, bottom indexes, lazy request sizes, LRU byte budget");
