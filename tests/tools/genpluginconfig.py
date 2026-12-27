import json, os, re, subprocess
ansible_config='/opt/ansible-venv/bin/ansible-config'
clean={'HOME':'/__HOME__','PATH':'/usr/local/bin:/usr/bin:/bin','PYTHONUTF8':'1','LC_ALL':'C.UTF-8','LANG':'C.UTF-8'}
def run(args):
    return subprocess.check_output([ansible_config]+args, env=clean, text=True, stderr=subprocess.DEVNULL, cwd='/tmp')
dump=json.loads(run(['dump','--type','all','--format','json']))
# collect plugin dump list keyed by type
plugin_lists={}
for item in dump:
    if isinstance(item,dict) and len(item)==1:
        k,v=next(iter(item.items()))
        if k.endswith('_PLUGINS'):
            plugin_lists[k[:-len('_PLUGINS')].lower()] = v
# ordered section metadata from existing config_plugins SECTIONS mapping
sections=[
 ('GALAXY_SERVERS','galaxy_servers'),
 ('BECOME','become'),
 ('CACHE','cache'),
 ('CALLBACK','callback'),
 ('CLICONF','cliconf'),
 ('CONNECTION','connection'),
 ('HTTPAPI','httpapi'),
 ('INVENTORY','inventory'),
 ('LOOKUP','lookup'),
 ('NETCONF','netconf'),
 ('SHELL','shell'),
 ('VARS','vars'),
]
types=['become','cache','callback','cliconf','connection','httpapi','inventory','lookup','netconf','shell','vars']
meta_by_type={}
for t in types:
    d=json.loads(run(['list','-t',t,'--format','json']))
    meta_by_type[t]=d.get('PLUGINS',{}).get(t,{})

def rs(s):
    return json.dumps(s, ensure_ascii=False)

def pystr_repr(s):
    out="'"
    for c in s:
        if c=='\\': out+='\\\\'
        elif c=="'": out+="\\'"
        elif c=='\n': out+='\\n'
        elif c=='\r': out+='\\r'
        elif c=='\t': out+='\\t'
        else: out+=c
    return out+"'"

def pyrepr(v):
    if v is None: return 'None'
    if v is True: return 'True'
    if v is False: return 'False'
    if isinstance(v,str): return v
    if isinstance(v,(int,float)): return str(v)
    if isinstance(v,list): return '['+', '.join(pystr_repr(x) if isinstance(x,str) else pyrepr(x) for x in v)+']'
    if isinstance(v,dict): return '{'+', '.join(pystr_repr(str(k))+': '+(pystr_repr(x) if isinstance(x,str) else pyrepr(x)) for k,x in v.items())+'}'
    return str(v)

def normalize_display(v):
    s=pyrepr(v)
    s=s.replace('/__HOME__/.ansible','{{ANSIBLE_HOME}}').replace('/__HOME__','{{HOME}}')
    return s

def get_opts(val):
    # val is a list of {plugin: [options...]}; each plugin entry is single-key dict
    out=[]
    for p in val:
        name=next(iter(p))
        opts=[]
        for o in p[name]:
            opts.append((o['name'],o.get('origin','default'),normalize_display(o.get('value'))))
        out.append((name,opts))
    return out

lines=[]
lines.append('//! Plugin configuration sections for `config dump`, generated from ansible-core 2.22')
lines.append('//! `ansible-config dump --type all --format json` and `ansible-config list`.')
lines.append('//! Regenerate with `tests/tools/genpluginconfig.py` when upgrading ansible-core.')
lines.append('')
lines.append('pub struct PluginOption {')
lines.append("    pub name: &'static str,")
lines.append("    pub origin: &'static str,")
lines.append("    pub display: &'static str,")
lines.append("    pub kind: &'static str,")
lines.append("    pub env: &'static [&'static str],")
lines.append("    pub ini: &'static [(&'static str, &'static str)],")
lines.append('}')
lines.append('pub struct Plugin {')
lines.append("    pub name: &'static str,")
lines.append("    pub options: &'static [PluginOption],")
lines.append('}')
lines.append('pub struct Section {')
lines.append("    pub title: &'static str,")
lines.append("    pub cli: &'static str,")
lines.append("    pub plugins: &'static [Plugin],")
lines.append('}')
lines.append('')
for title,cli in sections:
    arr='PLUGINS_'+title
    lines.append(f"static {arr}: &[Plugin] = &[")
    if cli in plugin_lists:
        for pname,opts in get_opts(plugin_lists[cli]):
            lines.append('    Plugin {')
            lines.append(f'        name: {rs(pname)},')
            lines.append('        options: &[')
            mdmap=meta_by_type.get(cli,{}).get(pname,{})
            for oname,origin,display in opts:
                md=mdmap.get(oname,{})
                # metadata default maybe matches display; no need
                env=[e['name'] for e in (md.get('env') or [])]
                ini=[(i.get('section',''),i.get('key','')) for i in (md.get('ini') or [])]
                kind=md.get('type','str')
                envs='&['+', '.join(rs(x) for x in env)+']'
                inis='&['+', '.join('('+rs(s)+', '+rs(k)+')' for s,k in ini)+']'
                lines.append('            PluginOption {')
                lines.append(f'                name: {rs(oname)},')
                lines.append(f'                origin: {rs(origin)},')
                lines.append(f'                display: {rs(display)},')
                lines.append(f'                kind: {rs(kind)},')
                lines.append(f'                env: {envs},')
                lines.append(f'                ini: {inis},')
                lines.append('            },')
            lines.append('        ],')
            lines.append('    },')
    lines.append('];')
    lines.append('')
lines.append('pub static SECTIONS: &[Section] = &[')
for title,cli in sections:
    lines.append('    Section {')
    lines.append(f'        title: {rs(title)},')
    lines.append(f'        cli: {rs(cli)},')
    lines.append(f'        plugins: PLUGINS_{title},')
    lines.append('    },')
lines.append('];')
open('/root/ransible/src/config_plugins.rs','w').write('\n'.join(lines)+'\n')
print('wrote config_plugins.rs')
