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
s=s.replace('            &MITIGATIONS,','            &mitigations,')
def once(a,b):
    global s
    assert s.count(a)==1,(a,s.count(a)); s=s.replace(a,b)
once('    let (lasting, first) = tokens()?;','    let soft = std::env::var("VP_SOFT").unwrap_or_default();\n    let mitigations: u64 = MITIGATIONS & !std::env::var("VP_OFF").map_or(0, |x| u64::from_str_radix(&x, 16).unwrap());\n    let (mut lasting, first) = tokens()?;\n    if soft.contains("token") { lasting = own_token(TOKEN_ALL_ACCESS)?; }')
once('    limit(&job, JobObjectBasicUIRestrictions, &windows)?;','    if !std::env::var("VP_SOFT").unwrap_or_default().contains("ui") { limit(&job, JobObjectBasicUIRestrictions, &windows)?; }')
once('    unsafe { SetThreadToken(Some(&raw const thread.0), Some(first.0)) }.map_err(|e| win_err(&e))?;','    if !soft.contains("token") { unsafe { SetThreadToken(Some(&raw const thread.0), Some(first.0)) }.map_err(|e| win_err(&e))?; }')
once('        let _ended = unsafe { TerminateProcess(self.process.0, 1) };','        let mut code = 0u32; unsafe { let _ = windows::Win32::System::Threading::GetExitCodeProcess(self.process.0, &raw mut code); } if code != 259 && code != 0 { println!("  the process ended itself with {code:#x}"); }\n        let _ended = unsafe { TerminateProcess(self.process.0, 1) };')
assert 'VP_OFF' in s
f.write_text(s)
