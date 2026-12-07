const fs = require("node:fs");
const os = require("node:os");
const path = require("node:path");
const net = require("node:net");
const assert = require("node:assert/strict");
const {spawn,execFileSync} = require("node:child_process");
const exe = path.resolve(process.argv[2] || "");
assert.ok(fs.existsSync(exe));
const sleep=ms=>new Promise(r=>setTimeout(r,ms));
async function waitFor(fn, label, timeout=15000) {
  const end=Date.now()+timeout;
  do {const result=await fn();if(result)return result;await sleep(100);}while(Date.now()<end);
  throw Error("Timed out: "+label);
}
async function freePort(){
  const s=net.createServer();
  await new Promise((resolve,reject)=>{s.once("error",reject);s.listen(0,"127.0.0.1",resolve);});
  const port=s.address().port;
  await new Promise(r=>s.close(r));return port;
}
function clipboardMeta(){
  // Inspect format count/sequence only; never read or overwrite existing user content.
  const script = [
    "$ErrorActionPreference='Stop'",
    "Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class ClipMeta { [DllImport(\"user32.dll\")] public static extern bool OpenClipboard(IntPtr h); [DllImport(\"user32.dll\")] public static extern bool CloseClipboard(); [DllImport(\"user32.dll\")] public static extern int CountClipboardFormats(); [DllImport(\"user32.dll\")] public static extern uint GetClipboardSequenceNumber(); }'",
    "if(![ClipMeta]::OpenClipboard([IntPtr]::Zero)){throw 'Clipboard busy'}",
    "try { @{count=[ClipMeta]::CountClipboardFormats();sequence=[ClipMeta]::GetClipboardSequenceNumber()} | ConvertTo-Json -Compress } finally {[void][ClipMeta]::CloseClipboard()}"
  ].join("; ");
  return JSON.parse(execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command",script],{encoding:"utf8",timeout:10000}).trim());
}
function nativeTopInset(pid) {
  // Tao intentionally retains WS_CAPTION for top-level windows; measure actual
  // non-client geometry instead of assuming that the style bit disappears.
  const script = [
    "$ErrorActionPreference='Stop'",
    "Add-Type -TypeDefinition 'using System; using System.Runtime.InteropServices; public static class CaptionCheck { [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L,T,R,B; } [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X,Y; } [DllImport(\"user32.dll\")] public static extern bool GetWindowRect(IntPtr h,out RECT r); [DllImport(\"user32.dll\")] public static extern bool ClientToScreen(IntPtr h,ref POINT p); }'",
    "$p=Get-Process -Id "+Number(pid),
    "if($p.MainWindowHandle -eq 0){throw 'Window unavailable'}",
    "$r=New-Object CaptionCheck+RECT; $pt=New-Object CaptionCheck+POINT",
    "if(![CaptionCheck]::GetWindowRect($p.MainWindowHandle,[ref]$r) -or ![CaptionCheck]::ClientToScreen($p.MainWindowHandle,[ref]$pt)){throw 'Geometry unavailable'}",
    "$pt.Y - $r.T"
  ].join("; ");
  const result=Number(execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command",script],{encoding:"utf8",timeout:10000}).trim());
  assert.ok(Number.isFinite(result));
  return result;
}
async function launch(profile,args=[]){
  const port=await freePort();
  const proc=spawn(exe,args,{env:{...process.env,FLUX_TEST_PROFILE:path.dirname(profile),WEBVIEW2_USER_DATA_FOLDER:profile,WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:"--remote-debugging-address=127.0.0.1 --remote-debugging-port="+port},stdio:"ignore"});
  let socket;
  try {
    const target=await waitFor(async()=>{
      if(proc.exitCode!==null)throw Error("Process exited "+proc.exitCode);
      try{return (await (await fetch("http://127.0.0.1:"+port+"/json/list")).json()).find(p=>p.type==="page"&&/tauri\.localhost|tauri:\/\//.test(p.url));}catch{return null;}
    },"local WebView target");
    const u=new URL(target.webSocketDebuggerUrl);assert.ok(["127.0.0.1","localhost"].includes(u.hostname));
    socket=new WebSocket(u.href);
    await new Promise((resolve,reject)=>{socket.addEventListener("open",resolve,{once:true});socket.addEventListener("error",reject,{once:true});});
    let seq=0;const pending=new Map();
    socket.addEventListener("message",ev=>{const m=JSON.parse(ev.data);const task=pending.get(m.id);if(!task)return;pending.delete(m.id);clearTimeout(task.timer);if(m.error)task.reject(Error(m.error.message));else task.resolve(m.result);});
    function call(method,params={}){return new Promise((resolve,reject)=>{const id=++seq;const timer=setTimeout(()=>{pending.delete(id);reject(Error("CDP timeout "+method));},10000);pending.set(id,{resolve,reject,timer});socket.send(JSON.stringify({id,method,params}));});}
    async function evaluate(expression){const r=await call("Runtime.evaluate",{expression,returnByValue:true,awaitPromise:true});if(r.exceptionDetails)throw Error(r.exceptionDetails.exception?.description||r.exceptionDetails.text);return r.result.value;}
    return {proc,socket,evaluate,invoke:(cmd,args={})=>evaluate("window.__TAURI__.core.invoke("+JSON.stringify(cmd)+","+JSON.stringify(args)+")"),
      async close(){try{await evaluate("window.__TAURI__.window.getCurrentWindow().close()");}catch{}await waitFor(()=>proc.exitCode!==null,"application close");socket.close();}};
  }catch(e){if(socket)socket.close();if(proc.exitCode===null)proc.kill();throw e;}
}
(async()=>{
  const root=fs.mkdtempSync(path.join(os.tmpdir(),"FluxNativeTest-"));
  const a=path.join(root,"A"),b=path.join(root,"B"),profile=path.join(root,"webview");
  fs.mkdirSync(a);fs.mkdirSync(b);
  const copy=path.join(a,"copy.txt"),cut=path.join(a,"move.txt");
  fs.writeFileSync(copy,"copy fixture");fs.writeFileSync(cut,"move fixture");
  fs.writeFileSync(path.join(b,"second.txt"),"second folder");
  let app,ownedSequence=null;
  try {
    if(process.argv.includes("--installed-default")){
      // Explicit opt-in integration test: temporarily changes the real HKCU folder default.
      const verify=execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; foreach($c in 'Directory','Drive'){$k='HKCU:\\Software\\Classes\\'+$c+'\\shell'; if(Test-Path $k){if((Get-Item $k).GetValueNames() -contains '' -or (Test-Path (Join-Path $k 'FluxExplorer.OpenFolder'))){throw 'Existing folder association'}}}; 'clean'"],{encoding:"utf8",timeout:10000}).trim();
      assert.equal(verify,"clean");
      app=await launch(profile);
      await waitFor(()=>app.evaluate("document.querySelector('.tab-item.active') && document.getElementById('statusCounts').textContent.includes('drives')"),"installed home");
      const before=await app.invoke("folder_default_status");
      assert.equal(before.installed,true);
      assert.equal(before.enabled,false);
      assert.equal(before.partial,false);
      try {
        const enabled=await app.invoke("set_folder_default",{enabled:true});
        assert.equal(enabled.enabled,true);
        console.log("PASS installed app registered folder defaults");
        const folder=path.join(root,"Shell folder with spaces");
        fs.mkdirSync(folder);fs.writeFileSync(path.join(folder,"shell-test.txt"),"fixture");
        execFileSync("powershell.exe",["-NoProfile","-NonInteractive","-Command","$ErrorActionPreference='Stop'; Start-Process -FilePath '"+folder.replace(/'/g,"''")+"'"],{timeout:10000,stdio:"ignore"});
        await waitFor(()=>app.evaluate("document.querySelector('.tab-item.active .tab-title')?.textContent==='Shell folder with spaces' && document.getElementById('statusCounts').textContent==='1 items'"),"real Windows shell folder dispatch",12000);
        console.log("PASS Windows shell opened folder in existing Flux window");
      }finally{
        const restored=await app.invoke("set_folder_default",{enabled:false});
        assert.equal(restored.enabled,false);assert.equal(restored.partial,false);
        console.log("PASS restored Windows folder default");
      }
      await app.close();app=null;
      return;
    }
    if(process.argv.includes("--folder-launch")){
      // Only isolated test builds are allowed for this launch regression.
      app=await launch(profile,["--open-folder",a]);
      await waitFor(()=>app.evaluate("document.querySelector('.tab-item.active .tab-title')?.textContent==='A' && document.getElementById('statusCounts').textContent==='2 items'"),"cold folder launch");
      console.log("PASS cold command-line folder launch");
      const child=spawn(exe,["--open-folder",b],{env:{...process.env,FLUX_TEST_PROFILE:root},stdio:"ignore"});
      await waitFor(()=>child.exitCode!==null,"secondary launch exit");
      assert.equal(child.exitCode,0);
      await waitFor(()=>app.evaluate("document.querySelector('.tab-item.active .tab-title')?.textContent==='B' && document.getElementById('statusCounts').textContent==='1 items'"),"warm folder launch");
      assert.equal(await app.evaluate("document.querySelectorAll('.tab-item').length"),2);
      console.log("PASS second launch forwarded into existing window and preserved first tab");
      await app.evaluate("document.getElementById('btnSettings').click()");
      await waitFor(()=>app.evaluate("document.getElementById('settingsFolderDefault')?.textContent==='Set as default'"),"folder integration settings");
      assert.equal(await app.evaluate("document.getElementById('settingsFolderDefault').disabled"),true);
      await assert.rejects(()=>app.invoke("set_folder_default",{enabled:true}));
      console.log("PASS portable/test app cannot change actual Windows default");
      await app.close();app=null;
      return;
    }
    app=await launch(profile);
    let ev=app.evaluate;
    const click=id=>ev("document.getElementById("+JSON.stringify(id)+").click()");
    const value=(id,v)=>ev("document.getElementById("+JSON.stringify(id)+").value="+JSON.stringify(v));
    const checked=(id,v)=>ev("document.getElementById("+JSON.stringify(id)+").checked="+v);
    await waitFor(()=>ev("document.querySelector('.tab-item.active') && document.getElementById('statusCounts').textContent.includes('drives')"),"home");
    await click("btnSettings");
    assert.equal(await ev("document.querySelectorAll('#modalBody select').length"),0);
    await ev("document.querySelector('input[name=settingsTheme][value=light]').click()");
    assert.equal(await ev("document.querySelector('input[name=settingsTheme]:checked').value"),"light");
    await checked("settingsRestore",true);
    await click("settingsSave");
    await waitFor(()=>ev("document.documentElement.dataset.theme==='light'"),"light theme");
    assert.equal(await ev("getComputedStyle(document.documentElement).colorScheme"),"light");
    console.log("PASS settings + light theme");
    await ev("(()=>{document.getElementById('addressBox').click();const e=document.getElementById('addressInput');e.value="+JSON.stringify(a)+";e.dispatchEvent(new KeyboardEvent('keydown',{key:'Enter',bubbles:true}));})()");
    await waitFor(()=>ev("document.getElementById('statusCounts').textContent==='2 items'"),"main folder");
    await click("btnSplit");
    await waitFor(()=>ev("document.getElementById('splitStatus').textContent.startsWith('2 items')"),"split first load");
    await value("splitAddress",b);await click("splitGo");
    await waitFor(()=>ev("document.getElementById('splitStatus').textContent.startsWith('1 items')"),"split independent navigation");
    assert.equal(await ev("document.querySelector('.tab-item.active .tab-title').textContent"),"A");
    assert.equal(await ev("document.querySelector('#splitList .split-entry span').textContent"),"second.txt");
    console.log("PASS split independent folders");
    let meta;
    try{meta=clipboardMeta();}catch(e){console.log("SKIP real clipboard: unavailable");}
    if(meta && meta.count===0){
      ownedSequence=await app.invoke("write_file_clipboard",{paths:[copy],isCut:false,expectedSequence:meta.sequence});
      let current=await app.invoke("read_file_clipboard");
      assert.equal(current.sequence,ownedSequence);assert.deepEqual(current.paths,[copy]);assert.equal(current.is_cut,false);
      // Another application can use this CF_HDROP. Paste via the actual second-pane handler.
      await click("splitPaste");
      await waitFor(()=>fs.existsSync(path.join(b,"copy.txt")),"native copy file");
      await waitFor(()=>ev("document.getElementById('splitStatus').textContent.startsWith('2 items')"),"split after copy");
      assert.equal(fs.readFileSync(copy,"utf8"),fs.readFileSync(path.join(b,"copy.txt"),"utf8"));
      ownedSequence=await app.invoke("write_file_clipboard",{paths:[cut],isCut:true,expectedSequence:ownedSequence});
      current=await app.invoke("read_file_clipboard");
      assert.equal(current.sequence,ownedSequence);assert.deepEqual(current.paths,[cut]);assert.equal(current.is_cut,true);
      await click("splitPaste");
      await waitFor(()=>fs.existsSync(path.join(b,"move.txt"))&&!fs.existsSync(cut),"native cut file");
      await waitFor(()=>ev("document.getElementById('splitStatus').textContent.startsWith('3 items') && document.getElementById('statusCounts').textContent==='1 items'"),"both panes refreshed");
      current=await app.invoke("read_file_clipboard");
      assert.equal(current.paths.length,0);ownedSequence=null;
      console.log("PASS real Windows CF_HDROP copy and cut via split pane");
    }else if(meta){console.log("SKIP real clipboard mutation: existing clipboard preserved");}
    // Real transfer IPC using isolated fixtures; never modify the existing Windows clipboard.
    const from=path.join(root,"transfer-source"),to=path.join(root,"transfer-destination");
    fs.mkdirSync(from);fs.mkdirSync(to);
    const source=path.join(from,"sample.txt"),dest=path.join(to,"sample.txt");
    fs.writeFileSync(source,"new data");fs.writeFileSync(dest,"original data");
    const args={sources:[source],destinationDir:to,isCut:false,skipConflicts:true};
    let result=await app.invoke("transfer_files",args);
    assert.equal(result.skipped_count,1);assert.equal(result.processed_count,0);
    assert.equal(fs.readFileSync(dest,"utf8"),"original data");
    result=await app.invoke("transfer_files",{...args,skipConflicts:false});
    assert.equal(result.processed_count,1);
    assert.equal(fs.readFileSync(path.join(to,"sample (1).txt"),"utf8"),"new data");
    assert.equal(fs.readFileSync(source,"utf8"),"new data");
    console.log("PASS conflict skip / keep both; source and original destination preserved");
    const moved=path.join(from,"move.txt");fs.writeFileSync(moved,"move data");
    result=await app.invoke("transfer_files",{sources:[moved],destinationDir:to,isCut:true,skipConflicts:false});
    assert.equal(result.processed_count,1);assert.ok(!fs.existsSync(moved));
    assert.equal(fs.readFileSync(path.join(to,"move.txt"),"utf8"),"move data");
    console.log("PASS real same-volume move");
    const batch=Array.from({length:2000},(_,i)=>path.join(from,"batch-"+i+".txt"));
    for(const file of batch)fs.writeFileSync(file,"test");
    const running=app.invoke("transfer_files",{sources:batch,destinationDir:to,isCut:false,skipConflicts:false});
    let cancellation;
    try {
      await waitFor(async()=>Boolean(await app.invoke("transfer_status")),"active transfer",5000);
      cancellation=await app.invoke("cancel_transfer");
    } finally {result=await running;}
    assert.equal(cancellation,true);
    assert.equal(result.cancelled,true);
    assert.ok(result.processed_count<batch.length);
    assert.ok(batch.every(file=>fs.existsSync(file)));
    assert.equal(await app.invoke("transfer_status"),null);
    console.log("PASS running batch cancellation; "+result.processed_count+"/"+batch.length+" copied; all sources preserved");
    // Emit a test-only drag event with a fixture; exercise the real frontend transfer panel
    // without sending mouse input to other programs or altering the Windows clipboard.
    const uiSource=path.join(from,"ui-copy.txt");
    fs.writeFileSync(uiSource,"UI fixture");
    await ev("(()=>{window.__fluxTestPanelSeen=false;const panel=document.getElementById('transferPanel');const observer=new MutationObserver(()=>{if(!panel.classList.contains('hidden'))window.__fluxTestPanelSeen=true});observer.observe(panel,{attributes:true,attributeFilter:['class']});return true})()");
    await ev("window.__TAURI__.event.emit('tauri://drag-drop',"+JSON.stringify({paths:[uiSource]})+")");
    await waitFor(()=>fs.existsSync(path.join(a,"ui-copy.txt")),"UI drop copy");
    await waitFor(()=>ev("window.__fluxTestPanelSeen && document.getElementById('transferPanel').classList.contains('hidden')"),"transfer panel lifecycle");
    assert.equal(fs.readFileSync(path.join(a,"ui-copy.txt"),"utf8"),"UI fixture");
    console.log("PASS real transfer panel lifecycle (synthetic drag-drop event)");
    await click("btnSplit");
    const customInset=nativeTopInset(app.proc.pid);
    await click("btnSettings");
    await ev("document.querySelector('input[name=settingsTheme][value=light]').click();document.querySelector('input[name=settingsConflict][value=keep]').click();document.getElementById('settingsNativeTitle').checked=true;document.getElementById('settingsSave').click()");
    await waitFor(()=>ev("document.getElementById('modalBackdrop').classList.contains('hidden')"),"native settings committed");
    assert.equal(await ev("JSON.parse(localStorage.getItem('flux-explorer.preferences.v1')).nativeTitleBar"),true);
    assert.equal(await ev("document.querySelector('.window-controls').classList.contains('hidden')"),false);
    await click("newTabBtn");
    await waitFor(()=>ev("document.querySelectorAll('.tab-item').length===2 && document.getElementById('statusCounts').textContent.includes('drives')"),"second tab");
    await app.close(); app=null;await sleep(600);
    app=await launch(profile);ev=app.evaluate;
    await waitFor(()=>ev("document.querySelectorAll('.tab-item').length===2 && document.getElementById('statusCounts').textContent.includes('drives') && document.querySelector('.window-controls').classList.contains('hidden')"),"native title bar after restart");
    const nativeInset=nativeTopInset(app.proc.pid);
    assert.ok(nativeInset>customInset+12, "Native title bar did not add a non-client inset");
    assert.equal(await ev("document.documentElement.dataset.theme"),"light");
    console.log("PASS native title bar after restart, top inset "+customInset+" -> "+nativeInset+" px");
    await click("btnSettings");await checked("settingsNativeTitle",false);await click("settingsSave");
    await waitFor(()=>ev("document.getElementById('modalBackdrop').classList.contains('hidden')"),"custom settings committed");
    assert.equal(await ev("JSON.parse(localStorage.getItem('flux-explorer.preferences.v1')).nativeTitleBar"),false);
    assert.equal(await ev("document.querySelector('.window-controls').classList.contains('hidden')"),true);
    await app.close();app=null;await sleep(600);
    app=await launch(profile);ev=app.evaluate;
    await waitFor(()=>ev("document.querySelectorAll('.tab-item').length===2 && document.getElementById('statusCounts').textContent.includes('drives') && !document.querySelector('.window-controls').classList.contains('hidden')"),"custom title bar after restart");
    const restoredInset=nativeTopInset(app.proc.pid);
    assert.ok(Math.abs(restoredInset-customInset)<=2,"Custom title bar geometry not restored");
    console.log("PASS custom title bar after restart, top inset "+restoredInset+" px");
    assert.equal(await ev("document.documentElement.dataset.theme"),"light");
    assert.equal(await ev("document.querySelector('.tab-item .tab-title').textContent"),"A");
    console.log("PASS restart restores tabs, active tab and theme");
    await ev("document.getElementById('btnSettings').click();document.getElementById('settingsRestore').checked=false;document.getElementById('settingsSave').click()");
    await waitFor(()=>ev("localStorage.getItem('flux-explorer.session.v1')===null"),"clear opt-in session");
    console.log("PASS disabling restore removes saved paths");
    await app.close();app=null;
  } finally{
    if(app && ownedSequence!==null){
      try{await app.invoke("write_file_clipboard",{paths:[],isCut:false,expectedSequence:ownedSequence});}catch(e){console.log("Clipboard cleanup not performed: sequence changed or unavailable");}
    }
    if(app){try{await app.close();}catch{if(app.proc.exitCode===null)app.proc.kill();}try{app.socket.close();}catch{}}
    for(let i=0;i<5;i++){try{fs.rmSync(root,{recursive:true,force:true});break;}catch(e){if(i===4)console.error("Temporary cleanup failed",e.message);else await sleep(500);}}
  }
})().catch(e=>{console.error(e);process.exitCode=1});
