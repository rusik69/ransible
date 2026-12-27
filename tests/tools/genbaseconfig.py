import json, os, re, subprocess
ansible_config='/opt/ansible-venv/bin/ansible-config'
clean={'HOME':'/__HOME__','PATH':'/usr/local/bin:/usr/bin:/bin','PYTHONUTF8':'1','LC_ALL':'C.UTF-8','LANG':'C.UTF-8'}
def out(args):
    return subprocess.check_output([ansible_config]+args, env=clean, text=True, stderr=subprocess.DEVNULL)
meta=json.loads(out(['list','--format','json']))
dump=out(['dump','--type','base'])
entries=[]
for line in dump.splitlines():
    if not line.strip() or line.endswith(':') and ' = ' not in line: continue
    m=re.match(r'^([A-Za-z0-9_()]+?)(?:\(([^)]*)\))? = (.*)$', line)
    if not m: raise SystemExit(f'unparsed: {line!r}')
    name, origin, val=m.groups()
    key='CONFIG_FILE' if name=='CONFIG_FILE()' else name
    md=meta.get(key)
    if md is None: raise SystemExit(f'no meta {name}')
    # normalize home/ansible_home placeholders and volatile local tmp suffix
    val=val.replace('/__HOME__/.ansible','{{ANSIBLE_HOME}}').replace('/__HOME__','{{HOME}}')
    val=re.sub(r'ansible-local-\d+\w{8}', 'ansible-local-{{PID}}{{RAND}}', val)
    if 'ansible-local-' in val and '{{RAND}}' not in val:
        val=re.sub(r'ansible-local-\S+', 'ansible-local-{{PID}}{{RAND}}', val)
    env=[e['name'] for e in (md.get('env') or [])]
    inis=md.get('ini') or []
    ini=[(i.get('section',''), i.get('key','')) for i in inis]
    kind=md.get('type','str')
    entries.append((name,kind,env,ini,val))

def rs(s):
    return json.dumps(s, ensure_ascii=False)
with open('/root/ransible/src/config_base.rs','w') as f:
    f.write('//! Base configuration definitions for `ansible-config dump`, generated from\n')
    f.write('//! ansible-core 2.22 `ansible-config list --format json` and base dump.\n')
    f.write('//! Regenerate with `tests/tools/genbaseconfig.py` when upgrading ansible-core.\n\n')
    f.write('pub struct BaseOption {\n')
    f.write('    pub name: &\'static str,\n')
    f.write('    pub kind: &\'static str,\n')
    f.write('    pub env: &\'static [&\'static str],\n')
    f.write('    pub ini: &\'static [(&\'static str, &\'static str)],\n')
    f.write('    pub default_display: &\'static str,\n')
    f.write('}\n\n')
    f.write('pub static BASE_OPTIONS: &[BaseOption] = &[\n')
    for name,kind,env,ini,val in entries:
        envs='&['+', '.join(rs(x) for x in env)+']'
        inis='&['+', '.join('('+rs(s)+', '+rs(k)+')' for s,k in ini)+']'
        f.write('    BaseOption { name: %s, kind: %s, env: %s, ini: %s, default_display: %s },\n' % (rs(name),rs(kind),envs,inis,rs(val)))
    f.write('];\n')
print('wrote',len(entries),'entries')
