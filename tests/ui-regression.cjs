const fs = require('node:fs');
const vm = require('node:vm');
const assert = require('node:assert/strict');
const path = require('node:path');
const source = fs.readFileSync(path.join(__dirname, '..', 'ui', 'app.js'), 'utf8');
function section(start, end) {
  const a = source.indexOf(start), b = source.indexOf(end, a);
  assert.ok(a >= 0 && b > a, 'Source section not found');
  return source.slice(a,b);
}
async function navigation() {
  const a={path:'A',id:1}, b={path:'B',id:2};
  let active=a;
  const pending={};
  const element={classList:{add(){},remove(){}}};
  const ctx={activeTab:()=>active,selectedPaths:new Set(),lastClickedIndex:0,
    renderTabs(){},updateSidebarActive(){},HOME_PATH:'HOME',showHidden:false,
    invoke:(_,args)=>new Promise(resolve=>pending[args.path]=resolve),
    folderTitleFromPath:p=>p,renderBreadcrumbs(){},applyFilterAndSort(){},
    updateNavAndToolbar(){},renderEmptyDetails(){},showToast(e){throw Error(e)},
    document:{getElementById:()=>element},currentListing:null,displayedEntries:[],isSearchMode:false};
  vm.createContext(ctx);
  vm.runInContext(section('  let navigationEpoch = 0;', '  function updateNavAndToolbar()'),ctx);
  const old=ctx.loadActiveTab();
  active=b;
  const latest=ctx.loadActiveTab();
  pending.B({current_path:'B',breadcrumbs:[],entries:[]});
  await latest;
  pending.A({current_path:'A',breadcrumbs:[],entries:[]});
  await old;
  assert.equal(ctx.currentListing.current_path,'B');
  console.log('PASS: stale navigation response rejected');
}
async function partialCut() {
  const tab={path:'D'};
  let written=null;
  const ctx={activeTab:()=>tab,HOME_PATH:'HOME',folderReady:true,clipboardBusy:false,clipboardRevision:0,navigationEpoch:1,clipboard:{paths:[],isCut:false},
    invoke:async(cmd,args)=>{
      if(cmd==='read_file_clipboard') return {paths:['A','B'],is_cut:true,sequence:7};
      if(cmd==='transfer_files') return {processed_count:1,processed_paths:['A'],errors:['B: move failed']};
      if(cmd==='write_file_clipboard'){written=args;return 8;}
      throw Error(cmd);
    },showToast(){},updateNavAndToolbar(){},syncSplitButtons(){},splitOpen:false,loadActiveTab:async()=>{}};
  vm.createContext(ctx);
  vm.runInContext(section('  let pasteBusy = false;', '  async function refreshAfterTransfer('),ctx);
  ctx.refreshAfterTransfer=async()=>{};
  ctx.runTransfer=args=>ctx.invoke("transfer_files",args);
  ctx.transferSummary=res=>String(res.processed_count);
  await ctx.doPaste();
  assert.equal(JSON.stringify(ctx.clipboard.paths),'["B"]');
  assert.equal(ctx.clipboard.isCut,true);
  assert.equal(written.expectedSequence,7);
  assert.equal(JSON.stringify(written.paths),'["B"]');
  console.log('PASS: partial cut retains failed paths and uses clipboard sequence guard');
  ctx.invoke=async(cmd,args)=>{
    if(cmd==='read_file_clipboard') return {paths:['A'],is_cut:true,sequence:8};
    if(cmd==='transfer_files') return {processed_count:1,processed_paths:['A'],errors:[]};
    if(cmd==='write_file_clipboard') throw Error('Clipboard changed; newer contents preserved');
  };
  await ctx.doPaste();
  assert.equal(ctx.clipboard.paths.length,0);
  console.log('PASS: clipboard replacement is not retried after sequence conflict');
}
function preferences() {
  const ctx={HOME_PATH:'HOME',THEME_MODES:['dark','light','system']};
  vm.createContext(ctx);
  vm.runInContext(section('  function normalizePreferences(', '  function savePreferences()'),ctx);
  const defaults=ctx.normalizePreferences(null);
  assert.equal(defaults.restoreTabs,false);
  assert.equal(defaults.theme,'dark');
  assert.equal(ctx.normalizePreferences({theme:'bad',restoreTabs:'yes'}).restoreTabs,false);
  assert.equal(ctx.normalizePreferences({theme:'light',restoreTabs:true,nativeTitleBar:true}).nativeTitleBar,true);
  const session=ctx.normalizeSession({paths:['C:\\test','\\\\server\\share','bad'],active:99});
  assert.equal(JSON.stringify(session.paths),'["C:\\\\test","HOME","HOME"]');
  assert.equal(session.active,2);
  assert.equal(ctx.normalizeSession({paths:Array(100).fill('HOME'),active:100}).paths.length,32);
  console.log('PASS: preference validation, opt-in restore, UNC rejection and session cap');
}
(async()=>{await navigation();await partialCut();preferences();})().catch(e=>{console.error(e);process.exitCode=1;});
