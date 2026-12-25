# SPDX-License-Identifier: Apache-2.0
from pathlib import Path
import sys
import json, os, subprocess

repo, home, base, core = map(Path, sys.argv[1:])
repo.mkdir(parents=True, exist_ok=True)
base.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, RILTRA_HOME=str(home), TMP=str(base), TEMP=str(base))
def run(args, cwd=None):
    r = subprocess.run(args, cwd=cwd, env=env, capture_output=True, text=True)
    if r.returncode: raise RuntimeError(f'{args}: {r.stderr} {r.stdout}')
    return r.stdout
for d, text in {
    **{f'alpha/entry{i}.rs': 'fn main() {}\n' for i in range(5)},
    'alpha/lib.rs': 'pub fn target() -> u32 { 1 }\n',
    'beta/lib.rs': 'pub fn caller() -> u32 { target() }\n',
    'gamma/lib.rs': 'pub fn outer() -> u32 { caller() }\nfn extra() { target(); }\n',
}.items():
    p = repo / d; p.parent.mkdir(exist_ok=True); p.write_text(text, encoding='utf8')
run(['git','init','-q'], repo)
run(['git','add','-A'], repo)
run(['git','-c','user.name=Fixture','-c','user.email=fixture@example.invalid','commit','-qm','fixture'], repo)
run([str(core),'init','--repo',str(repo),'--name','semantic'])
run([str(core),'index','--repo','semantic'])
def v(n):
    b = bytearray()
    while n > 127: b.append((n & 127) | 128); n >>= 7
    b.append(n); return bytes(b)
def var(f,n): return v(f*8) + v(n)
def field(f,b):
    if isinstance(b,str): b=b.encode()
    return v(f*8+2)+v(len(b))+b
def occ(sym,role,start,end):
    return field(2,sym)+var(3,role)+field(8,var(1,0)+var(2,start)+var(3,end))
def info(sym,name): return field(1,sym)+field(6,name)
def doc(path,occs,infos):
    return field(1,path)+b''.join(field(2,x) for x in occs)+b''.join(field(3,x) for x in infos)+var(6,1)
target='scip-test test test-pkg 1.0.0 alpha/lib.rs/target().'
caller='scip-test test test-pkg 1.0.0 beta/lib.rs/caller().'
outer='scip-test test test-pkg 1.0.0 gamma/lib.rs/outer().'
docs=[doc('alpha/lib.rs',[occ(target,1,7,13)],[info(target,'target')]),
      doc('beta/lib.rs',[occ(caller,1,7,13),occ(target,0,25,31)],[info(caller,'caller')]),
      doc('gamma/lib.rs',[occ(outer,1,7,12),occ(caller,0,24,30)],[info(outer,'outer')])]
meta=field(2,field(1,'scip-test-cli')+field(2,'1.0'))+field(3,'file://'+str(repo).replace('\\','/'))+var(4,1)
scip=base/'fixture.scip'; scip.write_bytes(field(1,meta)+b''.join(field(2,d) for d in docs))
print(run([str(core),'semantic','import','--repo','semantic','--scip',str(scip)]))
# The report the app asks for: over MCP and without flows, which the CLI cannot leave out.
def app_map():
    start = {'protocolVersion':'2025-06-18','capabilities':{},'clientInfo':{'name':'r4','version':'0'}}
    call = {'name':'riltra_project_map','arguments':{'repo':'semantic','flows':False,'depth':4}}
    p = subprocess.Popen([str(core),'mcp'], env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, encoding='utf-8')
    for m in ({'id':1,'method':'initialize','params':start},
              {'method':'notifications/initialized'},
              {'id':2,'method':'tools/call','params':call}):
        p.stdin.write(json.dumps({'jsonrpc':'2.0', **m})+'\n')
    p.stdin.flush()
    reply = next(r for r in map(json.loads, p.stdout) if r.get('id') == 2)
    p.stdin.close(); p.wait(timeout=30)
    if reply['result'].get('isError'): raise RuntimeError(reply)
    return reply['result']['content'][0]['text']
result=app_map()
(base/'map.json').write_text(result,encoding='utf8')
data=json.loads(result)
print(json.dumps({'areas':len(data['areas']),'links':data['links'],'hubs':[(a['area'],a['hubs']) for a in data['areas']], 'omissions':data['omissions']}))
