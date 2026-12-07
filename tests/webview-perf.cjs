const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const net = require("node:net");
const assert = require("node:assert/strict");
const { spawn, execFileSync } = require("node:child_process");
const { performance } = require("node:perf_hooks");
const exe = path.resolve(process.argv[2] || "");
const count = Number(process.argv[3] || 1000);
assert.ok(fs.existsSync(exe) && Number.isInteger(count) && count >= 100 && count <= 10000);
const cycles = Number(process.argv[4] || 0);
assert.ok(Number.isInteger(cycles) && cycles >= 0 && cycles <= 60);
const reportPath = process.argv[5] ? path.resolve(process.argv[5]) : null;
const sleep = ms => new Promise(r => setTimeout(r, ms));
function sampleProcesses(pid) {
  const script = [
    "$ErrorActionPreference='Stop'",
    "$all=@(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name)",
    "$ids=New-Object 'System.Collections.Generic.HashSet[int]'",
    "[void]$ids.Add("+Number(pid)+")",
    "do {$old=$ids.Count;foreach($p in $all){if($ids.Contains([int]$p.ParentProcessId)){[void]$ids.Add([int]$p.ProcessId)}}}while($ids.Count -ne $old)",
    "$rows=@(Get-Process -Id @($ids) -ErrorAction SilentlyContinue | ForEach-Object {[pscustomobject]@{pid=$_.Id;start=$_.StartTime.ToUniversalTime().Ticks.ToString();name=$_.ProcessName;cpu=$_.CPU;working=$_.WorkingSet64;private=$_.PrivateMemorySize64;handles=$_.HandleCount}})",
    "ConvertTo-Json -InputObject $rows -Compress"
  ].join("; ");
  return JSON.parse(execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command",script],{encoding:"utf8",timeout:10000}));
}
async function soak(evaluate, call, proc, fixture, count, cycles) {
  const started=performance.now();
  const samples=[], navigation=[];
  const navigate=async(folder, expected)=>{
    const t=performance.now();
    await evaluate("(()=>{document.getElementById('addressBox').click();const el=document.getElementById('addressInput');el.value="+JSON.stringify(folder)+";el.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));return true})()");
    await waitFor(()=>evaluate("document.getElementById('statusCounts').textContent.trim()==="+JSON.stringify(expected+" items")),"soak folder");
    return performance.now()-t;
  };
  async function sample(phase,i){
    const heap=await call("Runtime.getHeapUsage");
    const counters=await call("Memory.getDOMCounters");
    const rows=sampleProcesses(proc.pid);
    assert.ok(rows.some(r=>r.pid===proc.pid),"App process not sampled");
    assert.ok(rows.some(r=>r.name.toLowerCase()==="msedgewebview2"),"WebView2 descendant not sampled");
    const sum=(arr,key)=>arr.reduce((v,r)=>v+Number(r[key]||0),0);
    const prev=samples.at(-1);
    const now=performance.now();
    const keys=new Map((prev?.rows||[]).map(r=>[r.pid+":"+r.start,r]));
    const cpuDelta=rows.reduce((v,r)=>v+(keys.has(r.pid+":"+r.start)?Math.max(0,r.cpu-keys.get(r.pid+":"+r.start).cpu):0),0);
    const point={phase,i,elapsedMs:Math.round(now-started),processes:rows.length,appPrivate:sum(rows.filter(r=>r.pid===proc.pid),"private"),privateBytes:sum(rows,"private"),workingBytes:sum(rows,"working"),handles:sum(rows,"handles"),jsHeap:heap.usedSize,domNodes:counters.nodes,documents:counters.documents,cpuCorePercent:prev?100*cpuDelta/((now-prev.clock)/1000):null,clock:now,rows};
    samples.push(point);
    const {rows:unused,clock:unusedClock,...safe}=point;
    console.log("SOAK "+JSON.stringify(safe));
  }
  const small=path.join(path.dirname(fixture),"small");
  fs.mkdirSync(small);fs.writeFileSync(path.join(small,"one.txt"),"fixture");
  await evaluate("document.querySelector('[data-view-val=details]').click()");
  await navigate(small,1);
  await navigate(fixture,count);
  await sleep(1200);await sample("baseline",0);
  for(let i=1;i<=cycles;i++){
    await navigate(small,1);
    navigation.push(await navigate(fixture,count));
    const mode=["details","grid","grid-xl"][(i-1)%3];
    const selector=mode==="details"?".file-row":".grid-tile";
    await evaluate("document.querySelector('[data-view-val="+mode+"]').click();document.getElementById('contentPane').scrollTop=document.getElementById('contentPane').scrollHeight");
    await waitFor(()=>evaluate("Number(document.querySelectorAll("+JSON.stringify(selector)+")[document.querySelectorAll("+JSON.stringify(selector)+").length-1]?.dataset.idx)==="+(count-1)),"soak last file");
    const mounted=await evaluate("document.querySelectorAll("+JSON.stringify(selector)+").length");
    assert.ok(mounted<count&&mounted<=160,"Unbounded mount count");
    await evaluate("document.getElementById('contentPane').scrollTop=0");
    await waitFor(()=>evaluate("Number(document.querySelector("+JSON.stringify(selector)+")?.dataset.idx)===0"),"soak return to top");
    await sleep(500);
    if(i%3===0||i===cycles)await sample("active",i);
  }
  await evaluate("document.querySelector('[data-view-val=details]').click()");
  await navigate(small,1);await navigate(fixture,count);
  await sleep(10000);await sample("settled",cycles);
  await sleep(5000);await sample("idle",cycles);
  const clean=samples.map(({rows,clock,...s})=>s);
  const sorted=[...navigation].sort((a,b)=>a-b);
  const summary={cycles,count,durationMs:Math.round(performance.now()-started),navigationMedianMs:Math.round(sorted[Math.floor(sorted.length/2)]),navigationP95Ms:Math.round(sorted[Math.ceil(sorted.length*.95)-1]),baseline:clean[0],peakPrivateBytes:Math.max(...clean.map(s=>s.privateBytes)),peakWorkingBytes:Math.max(...clean.map(s=>s.workingBytes)),peakJsHeap:Math.max(...clean.map(s=>s.jsHeap)),final:clean.at(-1),samples:clean};
  if(reportPath)fs.writeFileSync(reportPath,JSON.stringify(summary,null,2));
  console.log("SOAK SUMMARY "+JSON.stringify({...summary,samples:undefined}));
}
async function waitFor(fn, desc, timeout=15000) {
  const end=Date.now()+timeout;
  do { const result=await fn(); if(result) return result; await sleep(100); } while(Date.now()<end);
  throw Error("Timed out: "+desc);
}
async function freePort(){
  const s=net.createServer();
  await new Promise((resolve,reject)=>{s.once("error",reject);s.listen(0,"127.0.0.1",resolve);});
  const port=s.address().port;
  await new Promise(resolve=>s.close(resolve));
  return port;
}
(async()=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"FluxCdpTest-"));
  const fixture=path.join(root,"files");
  fs.mkdirSync(fixture);
  let proc, socket, port;
  try {
    for(let i=0;i<count;i++) fs.writeFileSync(path.join(fixture,"flux-test-"+String(i).padStart(5,"0")+".txt"),"fixture");
    port=await freePort();
    proc=spawn(exe,[],{env:{...process.env,FLUX_TEST_PROFILE:root,WEBVIEW2_USER_DATA_FOLDER:path.join(root,"webview"),WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--remote-debugging-address=127.0.0.1 --remote-debugging-port="+port},stdio:"ignore",windowsHide:false});
    const target=await waitFor(async()=>{
      if(proc.exitCode!==null) throw Error("Test app exited: "+proc.exitCode);
      try { const r=await fetch("http://127.0.0.1:"+port+"/json/list"); const pages=await r.json(); return pages.find(p=>p.type==="page" && /tauri\.localhost|tauri:\/\//.test(p.url)); } catch {return null;}
    },"local test WebView debug endpoint");
    const url=new URL(target.webSocketDebuggerUrl);
    assert.ok(["127.0.0.1","localhost"].includes(url.hostname));
    socket=new WebSocket(url.href);
    await new Promise((resolve,reject)=>{socket.addEventListener("open",resolve,{once:true});socket.addEventListener("error",reject,{once:true});});
    let seq=0;const pending=new Map();
    socket.addEventListener("message",ev=>{
      const m=JSON.parse(ev.data);const task=pending.get(m.id);if(!task)return;pending.delete(m.id);clearTimeout(task.timer);
      if(m.error)task.reject(Error(m.error.message));else task.resolve(m.result);
    });
    function call(method,params={}){
      return new Promise((resolve,reject)=>{
        const id=++seq;const timer=setTimeout(()=>{pending.delete(id);reject(Error("CDP timeout "+method));},10000);
        pending.set(id,{resolve,reject,timer});socket.send(JSON.stringify({id,method,params}));
      });
    }
    async function evaluate(expression){
      const r=await call("Runtime.evaluate",{expression,returnByValue:true,awaitPromise:true});
      if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||r.exceptionDetails.text);
      return r.result.value;
    }
    await waitFor(()=>evaluate("Boolean(document.querySelector('.tab-item.active') && document.getElementById('statusCounts')?.textContent.includes('drives'))"),"app home ready");
    const t=performance.now();
    await evaluate("(()=>{document.getElementById('addressBox').click();const el=document.getElementById('addressInput');el.value="+JSON.stringify(fixture)+";el.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));return true})()");
    try {
      await waitFor(()=>evaluate("document.getElementById('statusCounts').textContent.trim()==="+JSON.stringify(count+" items")),"fixture listing");
    } catch (error) {
      console.error("Fixture diagnostic",await evaluate("({status:document.getElementById('statusCounts')?.textContent,toast:document.getElementById('toastBanner')?.textContent,activeTab:document.querySelector('.tab-item.active .tab-title')?.textContent,rows:document.querySelectorAll('.file-row').length})"));
      throw error;
    }
    console.log("PASS actual folder navigation "+count+" files; status after "+Math.round(performance.now()-t)+" ms including polling");
    for(const mode of ["details","grid","grid-xl"]){
      if(mode!=="details"){
        await evaluate("document.querySelector('[data-view-val="+mode+"]')?.click()");
      }
      const selector=mode==="details"?".file-row":".grid-tile";
      const last= count-1;
      const snapshot="(()=>{const p=document.getElementById('contentPane');const nodes=[...document.querySelectorAll("+JSON.stringify(selector)+")];return {count:nodes.length,first:Number(nodes[0]?.dataset.idx??-1),last:Number(nodes.at(-1)?.dataset.idx??-1),scrollHeight:p.scrollHeight,height:p.clientHeight,visible:nodes.filter(n=>{const b=n.getBoundingClientRect(),r=p.getBoundingClientRect();return b.bottom>r.top && b.top<r.bottom;}).length}})()";
      await waitFor(async()=>{const s=await evaluate(snapshot);return s.first===0 && s.visible>0 && s.scrollHeight>s.height;},mode+" first viewport");
      const before=await evaluate(snapshot);
      assert.ok(before.count<count);
      await evaluate("(()=>{const p=document.getElementById('contentPane');p.scrollTop=p.scrollHeight;return true})()");
      await waitFor(async()=>{const s=await evaluate(snapshot);return s.last===last&&s.visible>0;},mode+" last viewport");
      const after=await evaluate(snapshot);
      assert.ok(after.count<count);
      assert.ok(after.first>0);
      const selection=await evaluate("(()=>{const row=document.querySelector("+JSON.stringify(selector+"[data-idx='"+last+"']")+");row.dispatchEvent(new MouseEvent('click',{bubbles:true,button:0,detail:1}));return row.classList.contains('selected')})()");
      assert.equal(selection,true);
      console.log("PASS "+mode+" "+JSON.stringify({mountedFirst:before.count,mountedLast:after.count,lastIndex:after.last,visibleLast:after.visible,scrollHeight:after.scrollHeight,selection:true}));
      await evaluate("document.getElementById('contentPane').scrollTop=0");
      await waitFor(async()=>{const s=await evaluate(snapshot);return s.first===0;},mode+" return to top");
    }
    if(cycles)await soak(evaluate,call,proc,fixture,count,cycles);
    try {await evaluate("document.getElementById('windowClose').click();true");} catch {}
    await waitFor(()=>proc.exitCode!==null,"close test app");
    console.log("PASS app closed");
  }finally{
    if(socket)try{socket.close()}catch{}
    if(proc && proc.exitCode===null){proc.kill();await Promise.race([new Promise(r=>proc.once("exit",r)),sleep(3000)]);}
    for(let i=0;i<5;i++){try{fs.rmSync(root,{recursive:true,force:true});break}catch(e){if(i===4)console.error("Temporary test folder cleanup failed:",root,e.message);else await sleep(500)}}
  }
})().catch(e=>{console.error(e);process.exitCode=1});
