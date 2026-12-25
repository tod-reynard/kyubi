// Prototype, thrown away after the measurements.
use std::ffi::{CStr, OsStr, c_char, c_int, c_void};
use std::io::{Read, Write};
use std::sync::{Condvar, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};
use aes::cipher::{KeyIvInit, StreamCipher, StreamCipherSeek};
type Ctr = ctr::Ctr64BE<aes::Aes256>;

#[repr(C)]
struct Host { ctx: *mut c_void, size: i64,
  read: extern "C" fn(*mut c_void, i64, *mut u8, i64) -> i64,
  video: extern "C" fn(*mut c_void, f64, c_int, c_int, c_int, *const u8),
  audio: extern "C" fn(*mut c_void, f64, c_int, c_int, c_int, *const f32),
  seek: extern "C" fn(*mut c_void, *mut f64) -> c_int,
  say: extern "C" fn(*mut c_void, *const c_char) }
unsafe extern "C" { fn ff_play(h: *mut Host, w: c_int, hh: c_int, t: c_int) -> c_int; }
#[cfg(feature = "mpv")]
unsafe extern "C" { fn mpv_prepare() -> c_int; fn mpv_play(h: *mut Host, w: c_int, hh: c_int, t: c_int) -> c_int; }

// ---- the confined side
struct Inbox { data: Mutex<(Option<Vec<u8>>, Option<f64>, bool)>, came: Condvar }
static INBOX: Inbox = Inbox { data: Mutex::new((None, None, false)), came: Condvar::new() };
static OUT: Mutex<()> = Mutex::new(());
static ASKING: Mutex<()> = Mutex::new(());
fn raw() -> &'static std::fs::File { static F: OnceLock<std::fs::File> = OnceLock::new(); F.get_or_init(|| {
  #[cfg(unix)] { use std::os::fd::FromRawFd; unsafe { std::fs::File::from_raw_fd(1) } }
  #[cfg(windows)] { use std::os::windows::io::{AsRawHandle, FromRawHandle}; unsafe { std::fs::File::from_raw_handle(std::io::stdout().as_raw_handle()) } } }) }
fn send(tag: u8, head: &[u8], body: &[u8]) { let _l = OUT.lock().unwrap(); let mut f = raw(); let mut h = vec![tag]; h.extend((head.len() as u32).to_le_bytes()); h.extend((body.len() as u32).to_le_bytes()); h.extend(head); if f.write_all(&h).and_then(|()| f.write_all(body)).is_err() { std::process::exit(0) } }
extern "C" fn read(_: *mut c_void, off: i64, b: *mut u8, n: i64) -> i64 { let _one = ASKING.lock().unwrap(); let mut h = off.to_le_bytes().to_vec(); h.extend(n.to_le_bytes()); send(b'R', &h, &[]);
  let mut g = INBOX.data.lock().unwrap(); loop { if g.2 { return -1 } if let Some(d) = g.0.take() { let l = d.len().min(n as usize); unsafe { std::ptr::copy_nonoverlapping(d.as_ptr(), b, l) }; return l as i64 } g = INBOX.came.wait(g).unwrap(); } }
extern "C" fn video(_: *mut c_void, pts: f64, w: c_int, h: c_int, st: c_int, p: *const u8) { let mut hd = pts.to_le_bytes().to_vec(); hd.extend(w.to_le_bytes()); hd.extend(h.to_le_bytes()); send(b'V', &hd, unsafe { std::slice::from_raw_parts(p, st as usize * h as usize) }) }
extern "C" fn audio(_: *mut c_void, pts: f64, _r: c_int, ch: c_int, n: c_int, p: *const f32) { send(b'A', &pts.to_le_bytes(), unsafe { std::slice::from_raw_parts(p.cast(), (n * ch) as usize * 4) }) }
extern "C" fn seek(_: *mut c_void, to: *mut f64) -> c_int { let mut g = INBOX.data.lock().unwrap(); if g.2 { return -1 } match g.1.take() { Some(t) => { unsafe { *to = t }; 1 } None => 0 } }
extern "C" fn say(_: *mut c_void, s: *const c_char) { send(b'I', &[], unsafe { CStr::from_ptr(s) }.to_bytes()) }
fn used() -> (f64, u64) {
  #[cfg(unix)] { let mut r: libc_rusage = unsafe { std::mem::zeroed() }; unsafe { getrusage(0, &mut r) }; (r.t[0] as f64 + r.t[1] as f64 / 1e6 + r.t[2] as f64 + r.t[3] as f64 / 1e6, r.rss as u64 * 1024) }
  #[cfg(windows)] { let mut t = [0u64; 4]; let mut m = [0usize; 10]; unsafe { let me = GetCurrentProcess(); GetProcessTimes(me, &mut t[0], &mut t[1], &mut t[2], &mut t[3]); K32GetProcessMemoryInfo(me, m.as_mut_ptr().cast(), 72); } ((t[2] + t[3]) as f64 / 1e7, m[1] as u64) } }
#[cfg(unix)] #[repr(C)] #[allow(non_camel_case_types)] struct libc_rusage { t: [i64; 4], rss: i64, rest: [i64; 13] }
#[cfg(unix)] unsafe extern "C" { fn getrusage(w: c_int, r: *mut libc_rusage) -> c_int; }
#[cfg(windows)] #[link(name = "kernel32")] unsafe extern "system" { fn GetCurrentProcess() -> *mut c_void; fn GetProcessTimes(h: *mut c_void, a: *mut u64, b: *mut u64, c: *mut u64, d: *mut u64) -> i32; fn K32GetProcessMemoryInfo(h: *mut c_void, m: *mut c_void, n: u32) -> i32; }

fn child(a: &[String]) {
  let (which, size, w, h, t, free) = (&a[0], a[1].parse::<i64>().unwrap(), a[2].parse().unwrap(), a[3].parse().unwrap(), a[4].parse().unwrap(), a.get(5).is_some_and(|x| x == "free"));
  let (up, on) = mpsc::channel(); let _ = raw();
  std::thread::spawn(move || { let _ = up.send(()); let mut i = std::io::stdin().lock(); loop { let mut h = [0u8; 9]; if i.read_exact(&mut h).is_err() { std::process::exit(0) } let n = u64::from_le_bytes(h[1..].try_into().unwrap()); match h[0] {
      b'D' => { let mut d = vec![0; n as usize]; if i.read_exact(&mut d).is_err() { std::process::exit(0) } INBOX.data.lock().unwrap().0 = Some(d); }
      b'S' => INBOX.data.lock().unwrap().1 = Some(f64::from_bits(n)), _ => INBOX.data.lock().unwrap().2 = true } INBOX.came.notify_all(); } });
  on.recv().unwrap();
  #[cfg(feature = "mpv")] if which == "mpv" { let r = unsafe { mpv_prepare() }; if r != 0 { send(b'I', &[], format!("mpv_prepare {r}").as_bytes()); return } }
  let at = kyubi_platform::Attempts::usual().unwrap();
  if !free { if let Err(e) = kyubi_platform::confine_self(4 << 30, Duration::from_secs(600)) { send(b'I', &[], format!("not confined {e}").as_bytes()); return }
    let r = kyubi_platform::reach(&at); send(b'I', &[], format!("{r:?}").as_bytes()); }
  let mut host = Host { ctx: std::ptr::null_mut(), size, read, video, audio, seek, say };
  let rc = unsafe { match which.as_str() { "ff" => ff_play(&mut host, w, h, t), #[cfg(feature = "mpv")] "mpv" => mpv_play(&mut host, w, h, t), _ => 9 } };
  let (cpu, rss) = used(); let mut hd = cpu.to_le_bytes().to_vec(); hd.extend(rss.to_le_bytes()); hd.extend((rc as i32).to_le_bytes()); send(b'X', &hd, &[]);
}

// ---- kyubi's side
enum Got { Frame(f64, i32, i32, usize), }
fn main() {
  let a: Vec<String> = std::env::args().skip(1).collect();
  if a.first().is_some_and(|x| x == "--started-by-reach") || a.is_empty() { return }
  if a[0] == "child" { return child(&a[1..]) }
  // play ff|mpv FILE W H THREADS [fast] [seek=T,T] [free] [lat=MS] [for=S] [v]
  let (which, file) = (&a[1], &a[2]); let opt = |k: &str| a.iter().find_map(|x| x.strip_prefix(k).map(str::to_owned));
  let (fast, free, v) = (a.iter().any(|x| x == "fast"), a.iter().any(|x| x == "free"), a.iter().any(|x| x == "v"));
  let lat = opt("lat=").map_or(0, |x| x.parse().unwrap()); let long = opt("for=").map_or(20., |x| x.parse::<f64>().unwrap());
  let mut data = std::fs::read(file).unwrap(); let size = data.len(); let (key, iv) = ([7u8; 32], [0u8; 16]);
  Ctr::new(&key.into(), &iv.into()).apply_keystream(&mut data); // as it lies on the server
  let me = std::env::current_exe().unwrap(); let args: Vec<String> = ["child".into(), which.clone(), size.to_string(), a[3].clone(), a[4].clone(), a[5].clone()].into_iter().chain(free.then(|| "free".to_owned())).collect();
  let from = Instant::now();
  let argv: Vec<&OsStr> = args.iter().map(OsStr::new).collect();
  enum P { C(kyubi_platform::Confined), F(std::process::Child) }
  let (mut p, input, mut output): (P, Box<dyn Write + Send>, Box<dyn Read + Send>) = if free { let mut c = std::process::Command::new(&me).args(&args).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).spawn().unwrap(); let (i, o) = (c.stdin.take().unwrap(), c.stdout.take().unwrap()); (P::F(c), Box::new(i), Box::new(o)) }
    else { let (c, pipes) = kyubi_platform::spawn_confined(&me, &argv, 4 << 30).unwrap(); (P::C(c), Box::new(pipes.input), Box::new(pipes.output)) };
  let input = std::sync::Arc::new(Mutex::new(input)); let theirs = input.clone();
  let tell = move |t: u8, n: u64| { let mut b = vec![t]; b.extend(n.to_le_bytes()); let _ = theirs.lock().unwrap().write_all(&b); };
  let (tx, rx) = mpsc::sync_channel::<Got>(6); let stop_at = Duration::from_secs_f64(long + 15.);
  // a hang ends the process
  let (done, watch) = mpsc::channel::<()>(); let is = which.clone();
  let reader = std::thread::spawn(move || { let mut reads = 0u64; let mut bytes = 0u64; let mut audio = 0usize; let mut lines = vec![]; let mut end = None; let mut buf = vec![];
    loop { let mut h = [0u8; 9]; if output.read_exact(&mut h).is_err() { break } let (hl, bl) = (u32::from_le_bytes(h[1..5].try_into().unwrap()) as usize, u32::from_le_bytes(h[5..].try_into().unwrap()) as usize); let mut hd = vec![0; hl]; if output.read_exact(&mut hd).is_err() { break } buf.resize(bl, 0); if output.read_exact(&mut buf).is_err() { break }
      match h[0] { b'R' => { reads += 1; let off = (u64::from_le_bytes(hd[..8].try_into().unwrap()) as usize).min(size); let n = (u64::from_le_bytes(hd[8..].try_into().unwrap()) as usize).min(size - off).min(1 << 20); bytes += n as u64; if lat > 0 { std::thread::sleep(Duration::from_millis(lat)) }
            let mut d = data[off..off + n].to_vec(); let mut c = Ctr::new(&key.into(), &iv.into()); c.seek(off as u64); c.apply_keystream(&mut d); let mut i = input.lock().unwrap(); let mut b = vec![b'D']; b.extend((n as u64).to_le_bytes()); if i.write_all(&b).and_then(|()| i.write_all(&d)).is_err() { break } }
        b'V' => { if tx.send(Got::Frame(f64::from_le_bytes(hd[..8].try_into().unwrap()), i32::from_le_bytes(hd[8..12].try_into().unwrap()), i32::from_le_bytes(hd[12..].try_into().unwrap()), bl)).is_err() { } }
        b'A' => audio += bl / 8, b'I' => { let l = String::from_utf8_lossy(&buf).trim().to_owned(); if v { eprintln!("  {l}") } lines.push(l) }
        b'X' => { end = Some((f64::from_le_bytes(hd[..8].try_into().unwrap()), u64::from_le_bytes(hd[8..16].try_into().unwrap()), i32::from_le_bytes(hd[16..].try_into().unwrap()))); break } _ => {} } }
    let _ = done.send(()); (reads, bytes, audio, lines, end) });
  let mut seeks: Vec<f64> = opt("seek=").map_or(vec![], |s| s.split(',').map(|x| x.parse().unwrap()).collect()); seeks.reverse(); let mut asked: Option<(f64, Instant)> = None; let mut took = vec![];
  let (mut shown, mut dropped, mut first, mut base, mut last) = (0u32, 0u32, None, None::<(Instant, f64)>, None::<(Instant, f64)>); let mut off = vec![]; let mut dims = (0, 0); let mut hung = false; let mut since = Instant::now(); let mut wall = None;
  loop { match rx.recv_timeout(Duration::from_millis(200)) {
      Ok(Got::Frame(pts, w, h, _)) => { let now = Instant::now(); first.get_or_insert(now - from); dims = (w, h);
        if let Some((to, at)) = asked { if pts < to - 0.2 || pts > to + 3. { continue } took.push((now - at).as_secs_f64() * 1e3); asked = None; base = None; last = None; since = now }
        let mut at = now;
        if is == "ff" && !fast { let (b0, p0) = *base.get_or_insert((now, pts)); let due = b0 + Duration::from_secs_f64((pts - p0).clamp(0., 1e4)); if due > now { std::thread::sleep(due - now); at = Instant::now() } else if now - due > Duration::from_millis(40) { dropped += 1; if now - due > Duration::from_secs(1) { base = None } } }
        if let Some((l, lp)) = last { let d = pts - lp; if d > 0. && d < 1. { off.push(((at - l).as_secs_f64() - d).abs() * 1e3) } }
        last = Some((at, pts)); shown += 1; wall = Some(at);
        if (at - since).as_secs_f64() > if fast { 1e9 } else if a.iter().any(|x| x.starts_with("seek=")) { 2. } else { long } { if let Some(t) = seeks.pop() { asked = Some((t, Instant::now())); tell(b'S', t.to_bits()) } else { tell(b'Q', 0); break } } }
      Err(mpsc::RecvTimeoutError::Disconnected) => break,
      Err(_) => if watch.try_recv().is_ok() { break } else if from.elapsed() > stop_at * 3 || last.map_or(from.elapsed() > Duration::from_secs(15), |(l, _)| l.elapsed() > Duration::from_secs(15)) { hung = true; break } } }
  // let it say goodbye, 3 s at most, taking what still comes
  let bye = Instant::now(); while !reader.is_finished() && bye.elapsed() < Duration::from_secs(3) && !hung { let _ = rx.recv_timeout(Duration::from_millis(20)); }
  drop(rx); let late = !reader.is_finished();
  match &mut p { P::C(c) => c.kill(), P::F(c) => { let _ = c.kill(); let _ = c.wait(); } }
  let (reads, bytes, audio, lines, end) = reader.join().unwrap();
  off.sort_by(f64::total_cmp); let q = |f: f64| off.get(((off.len() as f64 - 1.) * f) as usize).copied().unwrap_or(0.);
  let secs = wall.map_or(0., |w| (w - from).as_secs_f64());
  let state = if hung { "HUNG" } else if late { "stopped-late" } else if end.is_none() { "DIED" } else { "ok" };
  let (cpu, rss, rc) = end.unwrap_or((0., 0, -1));
  println!("{which:3} {:28} {state:12} rc={rc} {}x{} shown={shown} late={dropped} first={:.0}ms jitter p50={:.1} p99={:.1} max={:.1}ms cpu={:.0}% rss={}MB audio={:.1}s reads={reads} read={:.0}% seek={took:.0?} fps={:.0} | {}", std::path::Path::new(file).file_name().unwrap().to_string_lossy(), dims.0, dims.1, first.map_or(-1., |f| f.as_secs_f64() * 1e3), q(0.5), q(0.99), q(1.), cpu / secs.max(0.01) * 100., rss >> 20, audio as f64 / 48000., bytes as f64 / size.max(1) as f64 * 100., f64::from(shown) / secs.max(0.01), lines.iter().filter(|l| !v && !l.starts_with("Reach { reads_files: false, writes_files: false, network: false, programs: false, parent: false, new_code: false")).cloned().collect::<Vec<_>>().join(" ; "));
}
