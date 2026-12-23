// SPDX-License-Identifier: Apache-2.0
const fs = require('node:fs');
const path = require('node:path');
const { spawn, execFileSync } = require('node:child_process');
const readline = require('node:readline');
const [pidText, work, riltraHome, core, shimDir] = process.argv.slice(2);
const pid = Number(pidText), port = 9224;
if (!pid || !work || !riltraHome || !core || !shimDir) throw new Error('missing measurement arguments');
const out = path.join(work, 'r7-measurements.jsonl');
const append = x => { fs.appendFileSync(out, JSON.stringify(x) + '\n', 'utf8'); console.log('R7-MEASURE ' + JSON.stringify(x)); };
const sleep = ms => new Promise(r => setTimeout(r, ms));
async function wait(fn, ms=40000) { const until=Date.now()+ms; while(Date.now()<until) { const v=await fn(); if(v) return v; await sleep(100); } throw new Error('measurement state timed out'); }
let ws, seq=0; const pending=new Map();
function call(method, params) { const id=++seq; return new Promise((resolve,reject)=>{ const t=setTimeout(()=>{pending.delete(id);reject(new Error('CDP timeout'));},10000); pending.set(id,{resolve:x=>{clearTimeout(t);resolve(x)},reject}); ws.send(JSON.stringify({id,method,params})); }); }
async function evaluate(expression) { const r=await call('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true}); if(r.exceptionDetails) throw new Error(JSON.stringify(r.exceptionDetails)); return r.result.value; }
async function key(name, mods=0) { const codeMap={Tab:9,Enter:13,Home:36,ArrowLeft:37,ArrowRight:39,ArrowDown:40}; const letter=/^[a-z]$/.test(name); const vk=letter?name.toUpperCase().charCodeAt(0):codeMap[name]; const event={key:name,code:letter?'Key'+name.toUpperCase():name,windowsVirtualKeyCode:vk,modifiers:mods}; const down={...event,type:'keyDown'}; if(name==='Enter') down.text='\r'; else if(letter && !mods) down.text=name; await call('Input.dispatchKeyEvent',down); await call('Input.dispatchKeyEvent',{...event,type:'keyUp'}); await sleep(25); }
async function tabWhere(test) { for(let i=0;i<200;i++){if(await evaluate(`(() => { const e = document.activeElement; return !!(${test}) })()`))return; await key('Tab');} throw new Error('focus not reachable: '+test); }
const tabTo = id => tabWhere(`e.id === ${JSON.stringify(id)}`);
// The index state: the header names it, except while the warning block does (as installed.ps1).
const indexText = "(() => { const h = document.getElementById('index-status')?.innerText ?? ''; if (h) return h; const s = [...document.querySelectorAll('#strip strong')].find(e => !e.innerText.startsWith('graph_proof')); return s ? 'Index: ' + s.innerText : '' })()";
const activeRepo = "(document.querySelector('#tree .v-project[aria-current] bdi')?.textContent ?? null)";
async function selectRepo(name) {
 const started=performance.now(), startedAt=new Date().toISOString(), transitions=[];
 const snapshot=async()=>evaluate(`(async () => { const view=await window.__TAURI_INTERNALS__.invoke("view"); return ({
  repo: ${activeRepo},
  status: ${indexText},
  strip: document.getElementById('strip')?.innerText ?? null,
  alerts: [...document.querySelectorAll('[role=alert]')].map(e=>e.innerText),
  backend_repo: view?.repo ?? null,
  backend_panels: Object.fromEntries(['status','map','search','detail','callers','callees','impact','changes','checks','notes','note','outbound','inbound'].map(k=>[k,view?.[k]?.state ?? null])),
  panels: Object.fromEntries([...document.querySelectorAll('[id$="-state"]')].map(e=>[e.id,e.innerText])),
  cancel_buttons: [...document.querySelectorAll('button[id^="cancel-"]')].map(e=>e.id)
 }); })()`);
 let last='';
 const record=async()=>{const state=await snapshot(), signature=JSON.stringify(state); if(signature!==last){transitions.push({elapsed_ms:performance.now()-started,at:new Date().toISOString(),...state});last=signature;} return state;};
 try {
  await record(); await tabWhere(`e.matches('#tree .v-project') && e.querySelector('bdi').textContent === ${JSON.stringify(name)}`);
  if((await evaluate("document.activeElement.getAttribute('aria-expanded')"))!=='true') await key('Enter');
  // The row under an unfolded project is its Overview.
  await key('Tab'); await key('Enter'); await record();
  await wait(async()=>{
   const state=await record();
   if(state.repo!==name || state.backend_repo!==name) return false;
   if(state.backend_panels.status==='timed-out' && /Index:\s*Timed out/.test(state.status ?? '')) throw new Error('repository status timed out: '+name);
   return /Index: (fresh|stale)/.test(state.status ?? '');
  },60000);
 } catch(e) {
  try {await record();} catch(snapshotError) {transitions.push({elapsed_ms:performance.now()-started,snapshot_error:String(snapshotError)});}
  append({kind:'repo-selection-diagnostic',requested_repo:name,started_at:startedAt,elapsed_ms:performance.now()-started,transitions});
  throw e;
 }
}
async function arm(kind,term) { const target=kind==='search'?'palette-text':'result-0'; await evaluate(`(() => {
  window.__r7metric?.observer?.disconnect();
  const m=window.__r7metric={start:null,first:null,frame:null,done:null,busy:false};
  const handler=e=>{if(e.key==='Enter' && document.activeElement?.id===${JSON.stringify(target)}){m.start=performance.now();document.removeEventListener('keydown',handler,true);}};
  document.addEventListener('keydown',handler,true);
  m.observer=new MutationObserver(()=>{if(m.start===null)return;
    const state=document.getElementById(${JSON.stringify(kind==='search'?'search-state':'detail-state')})?.innerText ?? '';
    const busy=${kind==='search'?"/Search: (Queued|Loading)/.test(state)":"/Definition: (Queued|Loading)/.test(state)"};
    const done=${kind==='search'?`!!document.getElementById('result-0') && (document.getElementById('search-state')?.innerText ?? '').includes(${JSON.stringify(term)})`:"!!document.getElementById('inspector') && !!document.getElementById('detail-title')"};
    if(busy && m.first===null){m.busy=true;m.first=performance.now();requestAnimationFrame(()=>{m.frame=performance.now();});}
    if(done && m.busy){m.done=performance.now();m.observer.disconnect();}
  }); m.observer.observe(document.body,{subtree:true,childList:true,characterData:true,attributes:true});return true;
 })()`); }
async function result() { await wait(()=>evaluate('window.__r7metric?.done !== null && window.__r7metric?.frame !== null'),40000); return evaluate('({feedback_ms:__r7metric.frame-__r7metric.start,done_ms:__r7metric.done-__r7metric.start,busy:__r7metric.busy})'); }
function memory(label,repo) { const script=`$all=@(Get-CimInstance Win32_Process); $map=@{};foreach($p in $all){$map[[int]$p.ProcessId]=$p};if(-not $map[${pid}]){throw 'app missing'};$ids=[Collections.Generic.HashSet[int]]::new();$null=$ids.Add(${pid});do{$n=$ids.Count;foreach($p in $all){$q=$map[[int]$p.ParentProcessId];if($q -and $ids.Contains([int]$p.ParentProcessId) -and $p.CreationDate -ge $q.CreationDate){$null=$ids.Add([int]$p.ProcessId)}}}while($ids.Count -gt $n);@($all|Where-Object{$ids.Contains([int]$_.ProcessId)}|ForEach-Object{[pscustomobject]@{pid=$_.ProcessId;name=$_.Name;birth=$_.CreationDate.ToString('o');working_set=[long]$_.WorkingSetSize}})|ConvertTo-Json -Compress`; const raw=execFileSync('pwsh',['-NoProfile','-Command',script],{encoding:'utf8',windowsHide:true,timeout:30000});const procs=[JSON.parse(raw)].flat(); if(!procs.some(p=>p.pid===pid))throw new Error('process root missing');const bytes=procs.reduce((n,p)=>n+Number(p.working_set),0);append({kind:'memory',repo,label,total_bytes:bytes,processes:procs}); }
function mcp(repo,anchor) { return new Promise((resolve,reject)=>{ const env={...process.env,RILTRA_HOME:riltraHome,PATH:shimDir+';'+process.env.PATH}; const child=spawn(core,['mcp'],{env,windowsHide:true,stdio:['pipe','pipe','pipe']});const pending=new Map();let next=1,err='';child.stderr.on('data',b=>{err+=b.toString().slice(0,2000)});readline.createInterface({input:child.stdout}).on('line',line=>{let x;try{x=JSON.parse(line)}catch(e){reject(e);return} const p=pending.get(x.id);if(!p)return;pending.delete(x.id);clearTimeout(p.timer);if(x.error||x.result?.isError)p.reject(new Error(JSON.stringify(x)));else p.resolve(x);}); child.on('error',reject); const send=(method,params)=>new Promise((res,rej)=>{const id=next++;const timer=setTimeout(()=>{pending.delete(id);rej(new Error('MCP timeout'));},120000);pending.set(id,{resolve:res,reject:rej,timer});child.stdin.write(JSON.stringify({jsonrpc:'2.0',id,method,params})+'\n')}); (async()=>{try{await send('initialize',{protocolVersion:'2024-11-05',capabilities:{},clientInfo:{name:'r7-measure',version:'1'}});child.stdin.write(JSON.stringify({jsonrpc:'2.0',method:'notifications/initialized'})+'\n');for(let i=0;i<30;i++){for(const [name,args] of [['riltra_code_search',{repo,query:'map'}],['riltra_code_packet',{repo,anchors:[anchor]}]]){const t=performance.now();await send('tools/call',{name,arguments:args});append({kind:'core',repo,iteration:i+1,operation:name,elapsed_ms:performance.now()-t});}}child.stdin.end();await new Promise((r,j)=>{child.once('exit',code=>code===0?r():j(new Error('core exit '+code+' '+err)))});resolve();}catch(e){child.kill();reject(e)}})(); }); }
(async()=>{try{
 const page=await wait(async()=>{try{return (await (await fetch(`http://127.0.0.1:${port}/json`)).json()).find(p=>p.type==='page')}catch{return null}});
 ws=new WebSocket(page.webSocketDebuggerUrl);await new Promise((r,j)=>{ws.onopen=r;ws.onerror=j});ws.onmessage=e=>{const x=JSON.parse(e.data);const p=pending.get(x.id);if(!p)return;pending.delete(x.id);if(x.error)p.reject(new Error(JSON.stringify(x.error)));else p.resolve(x.result)};
 for(const repo of ['medium','scale']){
  await selectRepo(repo);await sleep(12000);
  await wait(()=>evaluate("!document.querySelector('button[id^=cancel-]')"),40000);memory('idle',repo);
  let anchor;
  for(let i=0;i<30;i++){
   // Ctrl+K, then "Code by name": the dialog keeps its last kind, so it is chosen each time.
   await key('k',2);await key('Tab',8);await key('Home');await key('ArrowDown');await key('Tab');
   for(const ch of 'map') await key(ch);await arm('search','map');await key('Enter');const search=await result();
   await tabTo('result-0');await arm('detail','map');await key('Enter');const detail=await result();
   const location=await evaluate("document.getElementById('detail-title')?.innerText ?? ''"); const m=location.match(/^(.*):(\d+):(\d+)$/);if(!m)throw new Error('detail anchor unavailable: '+location);anchor={path:m[1],line:Number(m[2]),col:Number(m[3])};
   append({kind:'ui',repo,iteration:i+1,search,detail,anchor});
  }
  // Between the definition and the Overview, as a reader goes back and forth.
  await tabTo('nav-overview');await key('Enter');await wait(()=>evaluate("document.getElementById('nav-overview')?.getAttribute('aria-current')==='page'"));
  for(let i=0;i<50;i++){await key(i%2?'ArrowRight':'ArrowLeft',1);await wait(()=>evaluate(i%2?"document.getElementById('nav-overview')?.getAttribute('aria-current')==='page'":"!!document.getElementById('detail-title')"));}
  await sleep(12000);memory('after-50',repo);await mcp(repo,anchor);
 }
 append({kind:'complete'});ws.close();
}catch(e){append({kind:'error',message:String(e.stack||e)});if(ws)ws.close();process.exitCode=1}})();
