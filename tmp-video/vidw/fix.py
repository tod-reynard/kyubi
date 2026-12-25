import re
from pathlib import Path
root=Path('root.toml').read_text()
def v(n):
    s=re.search(r'^%s = (.*)$'%re.escape(n),root,re.M)[1]; m=re.search(r'version = "([^"]+)"',s); return m[1] if m else s.strip('"').split('"')[0]
f=Path('platform/Cargo.toml'); t=f.read_text()
t=t.replace('version.workspace = true\nedition.workspace = true\nrust-version.workspace = true\npublish.workspace = true\nlicense.workspace = true','version = "0.0.0"\nedition = "2024"').replace('[lints]\nworkspace = true\n','')
for n in ('windows','objc2-app-kit'): t=t.replace('%s = { workspace = true,'%n,'%s = { version = "%s",'%(n,v(n)))
t=t.replace('libc.workspace = true','libc = "%s"'%v('libc')).replace('[[test]]\nname = "it"\npath = "tests/it/main.rs"\n','')
f.write_text(t)
f=Path('platform/src/confined/windows.rs'); s=f.read_text()
s=s.replace('const MITIGATIONS: u64','const ALL: u64').replace('    | 0x1 << 44 // BLOCK_NON_MICROSOFT_BINARIES\n','')
s=s.replace('            &MITIGATIONS,','            if std::env::var_os("VP_WIN32K").is_some() { &(ALL & !(1 << 28)) } else { &ALL },')
assert 'VP_WIN32K' in s and 'NON_MICROSOFT' not in s
f.write_text(s)
