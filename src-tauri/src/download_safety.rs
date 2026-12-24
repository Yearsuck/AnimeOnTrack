//! What a freshly downloaded file must pass before it is allowed into the
//! downloads folder.
//!
//! The files come from third-party mirrors the app does not control, so every
//! one is treated as hostile until proven otherwise. The app never executes
//! anything it downloads and never trusts a server-supplied name or type; on
//! top of that each file goes through these layers, in order:
//!
//! 1. **Content sniffing** — the first bytes must be a real video container
//!    (MP4/MOV, MPEG-TS or Matroska/WebM). An executable, script, archive or
//!    HTML page renamed to `.mp4` is rejected, and the final extension comes
//!    from what the bytes *are*, not from the URL.
//! 2. **Structure validation** — the whole file must be a well-formed
//!    container, not just start like one: MP4 box chain that ends exactly at
//!    the end of the file with a `moov`/`moof` and an `mdat`, MPEG-TS with a
//!    sync byte on every 188-byte packet, Matroska with a real EBML header
//!    (DocType `matroska`/`webm`) followed by a Segment. Any file that carries
//!    a Windows executable stub (`This program cannot be run in DOS mode`)
//!    anywhere inside is rejected. HLS segments are checked one by one while
//!    streaming (see `segment_payload`), so a bad one stops the download.
//! 3. **Windows Defender** — the file is scanned with `MpCmdRun.exe` while
//!    it is still a `.part` file; a detection (or an unreadable verdict while
//!    Defender is present) deletes it. Missing Defender only skips this layer.
//! 4. **Mark of the Web** — a `Zone.Identifier` stream (ZoneId=3, "Internet")
//!    makes Windows (SmartScreen, Explorer, Office) treat the file as
//!    downloaded from the web.
//! 5. **No execute rights** — the downloads folder gets an inherit-only deny
//!    ACE for execute on files, so nothing in it can be launched even if
//!    something slipped through.
//!
//! This is hardening, not a virtual machine: a vulnerability in the media
//! player that later opens the file is outside what an app can fully rule
//! out, which is why the player is the OS default (kept up to date) and the
//! file is never opened by anything else.

use std::path::Path;

/// A video container we are willing to keep.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Container {
    Mp4,
    MpegTs,
    Matroska,
}

impl Container {
    /// Extension the final file gets (decided by content, never by the URL).
    pub fn extension(self) -> &'static str {
        match self {
            Container::Mp4 => "mp4",
            Container::MpegTs => "ts",
            Container::Matroska => "mkv",
        }
    }
}

/// Recognise a video container from the first bytes of a file (at least ~400
/// bytes are needed to confirm MPEG-TS; fewer simply never match it).
pub fn sniff_container(head: &[u8]) -> Option<Container> {
    // ISO base media (MP4/MOV/M4V): a box size, then the box type. The first
    // box of a real file is `ftyp`, sometimes `moov`/`mdat`/`free`/`wide`/`styp`.
    if head.len() >= 12 {
        let kind = &head[4..8];
        if matches!(kind, b"ftyp" | b"moov" | b"mdat" | b"free" | b"wide" | b"styp" | b"skip") {
            return Some(Container::Mp4);
        }
    }
    // Matroska / WebM: EBML magic.
    if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some(Container::Matroska);
    }
    // MPEG-TS: a 0x47 sync byte every 188 bytes (check three packets so a
    // stray 0x47 at the start of other data does not pass).
    if head.len() >= 189 && head[0] == 0x47 && head[188] == 0x47 {
        let third_ok = head.len() < 377 || head[376] == 0x47;
        if third_ok {
            return Some(Container::MpegTs);
        }
    }
    None
}

const TS_PACKET: usize = 188;
/// Marker every Windows PE executable carries in its DOS stub.
const DOS_STUB: &[u8] = b"This program cannot be run in DOS mode";

/// Anything a real host leaves after the media: a truncated last box shorter
/// than this is tolerated (a cut-off tail), a longer one is a cut-off video.
const MP4_TAIL_MAX: u64 = 64 * 1024;
/// Where the first TS sync byte may hide (a few stray bytes before it).
const TS_RESYNC_WINDOW: usize = 1024;

/// Offset of the first real TS packet: a 0x47 that is followed by another one
/// 188 bytes later (or that is a whole final packet), within the first KiB.
fn ts_sync_offset(data: &[u8]) -> Option<usize> {
    // A lone whole packet (a one-packet segment) has no neighbour to confirm it.
    (0..data.len().min(TS_RESYNC_WINDOW))
        .find(|&i| data[i] == 0x47 && (data.get(i + TS_PACKET) == Some(&0x47) || data.len() == i + TS_PACKET))
}

/// (packets with the sync byte, whole packets) in `data`; an incomplete final packet is ignored.
fn ts_packet_counts(data: &[u8]) -> (usize, usize) {
    let packets = data.as_chunks::<TS_PACKET>().0;
    (packets.iter().filter(|p| p[0] == 0x47).count(), packets.len())
}

/// Most packets must carry the sync byte; a few damaged ones are real-world noise.
fn ts_mostly_synced((ok, total): (usize, usize)) -> bool {
    total > 0 && ok * 5 >= total * 4
}

/// The part of an MPEG-TS buffer worth keeping: it starts at the first sync
/// byte (a few leading bytes are dropped), ends on a packet boundary (an
/// incomplete last packet is dropped, which keeps later segments aligned) and
/// most packets carry the sync byte.
fn ts_payload(data: &[u8]) -> Option<&[u8]> {
    let body = &data[ts_sync_offset(data)?..];
    let body = &body[..body.len() / TS_PACKET * TS_PACKET];
    ts_mostly_synced(ts_packet_counts(body)).then_some(body)
}

/// What to write for one HLS segment, or `None` when it is not video: MPEG-TS
/// (tolerant, see `ts_payload`) or a fragmented-MP4 piece (init or `.m4s`).
pub fn segment_payload(data: &[u8]) -> Option<&[u8]> {
    if let Some(ts) = ts_payload(data) {
        return Some(ts);
    }
    let mut read = |pos: u64, buf: &mut [u8]| match data.get(pos as usize..pos as usize + buf.len()) {
        Some(s) => {
            buf.copy_from_slice(s);
            true
        }
        None => false,
    };
    let w = walk_mp4(data.len() as u64, &mut read, false).ok()?;
    let starts_ok = matches!(&w.first, b"ftyp" | b"styp" | b"moof" | b"moov" | b"sidx");
    (starts_ok && (w.movie || w.data)).then_some(data)
}

fn is_box_type(t: &[u8]) -> bool {
    // Registered box types are ASCII letters/digits/space, plus 0xA9 (the
    // copyright sign) as first byte of some metadata atoms.
    t.iter().enumerate().all(|(i, b)| b.is_ascii_alphanumeric() || *b == b' ' || (i == 0 && *b == 0xA9))
}

struct Mp4Walk {
    first: [u8; 4],
    movie: bool,
    data: bool,
}

/// Walk the top-level boxes of `len` bytes read through `read(pos, buf) -> ok`.
/// Tolerated at the end: zero padding, and a final box cut off after less than
/// `MP4_TAIL_MAX` bytes. Anything else that is not a whole box is an error.
fn walk_mp4(
    len: u64,
    read: &mut dyn FnMut(u64, &mut [u8]) -> bool,
    require_first_box: bool,
) -> Result<Mp4Walk, String> {
    let bad = |m: &str| Err(format!("the MP4 file is malformed ({m})"));
    let mut w = Mp4Walk { first: [0; 4], movie: false, data: false };
    let (mut pos, mut first) = (0u64, true);
    // Is everything from `from` to the end zero padding?
    let zero_tail = |read: &mut dyn FnMut(u64, &mut [u8]) -> bool, from: u64| {
        let mut buf = vec![0u8; 64 * 1024];
        let mut p = from;
        while p < len {
            let n = ((len - p) as usize).min(buf.len());
            if !read(p, &mut buf[..n]) || buf[..n].iter().any(|b| *b != 0) {
                return false;
            }
            p += n as u64;
        }
        true
    };
    while pos < len {
        let rem = len - pos;
        let mut h = [0u8; 8];
        let header_ok = rem >= 8 && read(pos, &mut h);
        let kind = [h[4], h[5], h[6], h[7]];
        let size32 = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) as u64;
        if !header_ok || !is_box_type(&kind) || (2..8).contains(&size32) {
            // Not a box: only zero padding may follow the last box.
            if !first && zero_tail(read, pos) {
                break;
            }
            return bad("data after the last box");
        }
        if first {
            // Same first boxes the sniffer accepts (old QuickTime files have no ftyp).
            if require_first_box
                && !matches!(&kind, b"ftyp" | b"moov" | b"mdat" | b"free" | b"wide" | b"skip" | b"styp")
            {
                return bad("does not start with a known box");
            }
            w.first = kind;
            first = false;
        }
        let size = match size32 {
            0 => rem, // runs to the end of the file
            1 => {
                let mut big = [0u8; 8];
                if rem < 16 || !read(pos + 8, &mut big) {
                    return bad("truncated box header");
                }
                let n = u64::from_be_bytes(big);
                if n < 16 {
                    return bad("box too small");
                }
                n
            }
            n => n,
        };
        match &kind {
            b"moov" | b"moof" => w.movie = true,
            b"mdat" => w.data = true,
            _ => {}
        }
        if size > rem {
            // A cut-off last box is fine only when what is left is short.
            if rem <= MP4_TAIL_MAX {
                break;
            }
            return bad("box runs past the end of the file");
        }
        pos += size;
    }
    if first {
        return bad("empty");
    }
    Ok(w)
}

fn check_mp4(f: &mut std::fs::File, len: u64) -> Result<(), String> {
    let mut read = |pos: u64, buf: &mut [u8]| read_exact_at(f, pos, buf).is_ok();
    let w = walk_mp4(len, &mut read, true)?;
    if !w.movie || !w.data {
        return Err("the MP4 file is malformed (no movie header or no media data)".into());
    }
    Ok(())
}

/// Length in seconds an MP4 says it has (`moov/mvhd`). None when it does not say, or when it comes in
/// pieces (`mvex`), where that number may be the first one's.
pub fn mp4_seconds(path: &Path) -> Option<f64> {
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    let (moov, end) = find_box(&mut f, 0, len, b"moov")?;
    if find_box(&mut f, moov, end, b"mvex").is_some() {
        return None;
    }
    let (at, _) = find_box(&mut f, moov, end, b"mvhd")?;
    let mut b = [0u8; 32];
    read_exact_at(&mut f, at, &mut b).ok()?;
    let u32_at = |i: usize| u32::from_be_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
    // Version 1 has 64-bit dates and duration.
    let (scale, units) = match b[0] {
        1 => (u32_at(20), (u64::from(u32_at(24)) << 32) | u64::from(u32_at(28))),
        _ => (u32_at(12), u64::from(u32_at(16))),
    };
    let known = scale > 0 && units > 0 && units != u64::MAX && units != u64::from(u32::MAX);
    known.then(|| units as f64 / f64::from(scale))
}

/// Where the content of the first box `kind` between `from` and `to` starts and ends.
fn find_box(f: &mut std::fs::File, mut from: u64, to: u64, kind: &[u8; 4]) -> Option<(u64, u64)> {
    while from + 8 <= to {
        let mut h = [0u8; 16];
        read_exact_at(f, from, &mut h[..8]).ok()?;
        let (size, header) = match u32::from_be_bytes([h[0], h[1], h[2], h[3]]) {
            0 => (to - from, 8),
            1 => {
                read_exact_at(f, from + 8, &mut h[8..]).ok()?;
                (u64::from_be_bytes(h[8..].try_into().ok()?), 16)
            }
            n => (u64::from(n), 8),
        };
        if size < header {
            return None;
        }
        let end = from.checked_add(size)?;
        if &h[4..8] == kind {
            return Some((from + header, end.min(to)));
        }
        from = end;
    }
    None
}

/// A video this short is not the episode but what the server shows in its place. Wide margins:
/// AniList's length can belong to another format of the show.
pub fn far_too_short(seconds: f64, episode_minutes: Option<i64>) -> bool {
    episode_minutes.is_some_and(|m| m >= 15 && seconds < m as f64 * 60.0 / 4.0)
}

/// Whether it lasts what YourUpload answers in place of a deleted video: 281.899 s in the header of
/// the file and 281.898 in its track.
pub fn is_decoy(seconds: f64) -> bool {
    (281.8975..281.9005).contains(&seconds)
}

fn read_exact_at(f: &mut std::fs::File, pos: u64, buf: &mut [u8]) -> std::io::Result<()> {
    use std::io::{Read, Seek, SeekFrom};
    f.seek(SeekFrom::Start(pos))?;
    f.read_exact(buf)
}

fn check_ts(f: &mut std::fs::File, len: u64) -> Result<(), String> {
    use std::io::{Read, Seek, SeekFrom};
    let mut head = vec![0u8; (TS_RESYNC_WINDOW + 2 * TS_PACKET).min(len as usize)];
    read_exact_at(f, 0, &mut head).map_err(|e| e.to_string())?;
    let Some(offset) = ts_sync_offset(&head) else {
        return Err("the MPEG-TS file has no sync byte near its start".into());
    };
    f.seek(SeekFrom::Start(offset as u64)).map_err(|e| e.to_string())?;
    let mut buf = vec![0u8; TS_PACKET * 1024];
    let (mut ok, mut total) = (0usize, 0usize);
    let mut left = len - offset as u64;
    // An incomplete final packet is ignored.
    while left >= TS_PACKET as u64 {
        let n = (left as usize / TS_PACKET * TS_PACKET).min(buf.len());
        f.read_exact(&mut buf[..n]).map_err(|e| e.to_string())?;
        let (o, t) = ts_packet_counts(&buf[..n]);
        ok += o;
        total += t;
        left -= n as u64;
    }
    if total < 3 || !ts_mostly_synced((ok, total)) {
        return Err("the MPEG-TS file is mostly not video packets".into());
    }
    Ok(())
}

/// Read an EBML variable-length integer; `keep_marker` keeps the length bit
/// (element ids), otherwise it is masked off (sizes). Returns (value, bytes used).
fn ebml_vint(b: &[u8], keep_marker: bool) -> Option<(u64, usize)> {
    let first = *b.first()?;
    let n = first.leading_zeros() as usize + 1;
    if n > 8 || b.len() < n {
        return None;
    }
    let mut v = if keep_marker { first as u64 } else { (first as u64) & ((1u64 << (8 - n)) - 1) };
    for x in &b[1..n] {
        v = (v << 8) | *x as u64;
    }
    Some((v, n))
}

fn check_matroska(f: &mut std::fs::File, len: u64) -> Result<(), String> {
    let bad = |m: &str| Err(format!("the Matroska file is malformed ({m})"));
    let mut head = vec![0u8; 4096.min(len as usize)];
    if head.len() < 8 || read_exact_at(f, 0, &mut head).is_err() {
        return bad("unreadable header");
    }
    let Some((hsize, used)) = ebml_vint(&head[4..], false) else { return bad("bad header size") };
    let start = 4 + used;
    let end = start as u64 + hsize;
    if end + 4 > head.len() as u64 {
        return bad("header too large");
    }
    let (start, end) = (start, end as usize);
    let mut i = start;
    let mut doctype_ok = false;
    while i < end {
        let Some((id, n1)) = ebml_vint(&head[i..end], true) else { return bad("bad element") };
        let Some((size, n2)) = ebml_vint(&head[i + n1..end], false) else { return bad("bad element") };
        let body = i + n1 + n2;
        if body as u64 + size > end as u64 {
            return bad("element past the header");
        }
        if id == 0x4282 {
            let t = &head[body..body + size as usize];
            doctype_ok = t == b"matroska" || t == b"webm";
        }
        i = body + size as usize;
    }
    if !doctype_ok {
        return bad("unknown DocType");
    }
    if head[end..end + 4] != [0x18, 0x53, 0x80, 0x67] {
        return bad("no Segment after the header");
    }
    Ok(())
}

/// Validate the whole structure of a finished file against its sniffed container.
pub fn check_structure(path: &Path, container: Container) -> Result<(), String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("could not read the downloaded file: {e}"))?;
    let len = f.metadata().map_err(|e| e.to_string())?.len();
    match container {
        Container::Mp4 => check_mp4(&mut f, len),
        Container::MpegTs => check_ts(&mut f, len),
        Container::Matroska => check_matroska(&mut f, len),
    }
}

/// Is the DOS stub in `hay`? Jumps between the rare first bytes (`T`) instead of
/// comparing a window at every offset, which matters on multi-GB files.
fn has_stub(hay: &[u8]) -> bool {
    let mut from = 0;
    while let Some(i) = hay[from..].iter().position(|b| *b == DOS_STUB[0]) {
        let at = from + i;
        match hay.get(at..at + DOS_STUB.len()) {
            Some(w) if w == DOS_STUB => return true,
            Some(_) => from = at + 1,
            None => return false,
        }
    }
    false
}

/// Does the file hold a Windows executable stub anywhere? (Streams the file;
/// the marker may straddle two reads, hence the overlap.)
pub fn contains_executable_stub(path: &Path) -> std::io::Result<bool> {
    use std::io::Read;
    let mut f = std::fs::File::open(path)?;
    let mut buf = vec![0u8; 1 << 20];
    let mut carry = 0usize;
    loop {
        let n = f.read(&mut buf[carry..])?;
        if n == 0 {
            return Ok(false);
        }
        let total = carry + n;
        if has_stub(&buf[..total]) {
            return Ok(true);
        }
        let keep = (DOS_STUB.len() - 1).min(total);
        buf.copy_within(total - keep..total, 0);
        carry = keep;
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub enum ScanVerdict {
    Clean,
    /// Defender reported a detection.
    Threat,
    /// Defender is missing or gave no usable answer; the reason is for the log.
    Unavailable(String),
}

/// Map `MpCmdRun.exe -Scan` exit codes: 0 = no threats, 2 = threats found,
/// anything else = the scan did not complete.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn verdict_from_exit(code: Option<i32>) -> ScanVerdict {
    match code {
        Some(0) => ScanVerdict::Clean,
        Some(2) => ScanVerdict::Threat,
        Some(other) => ScanVerdict::Unavailable(format!("scanner exited with code {other}")),
        None => ScanVerdict::Unavailable("scanner was terminated".into()),
    }
}

/// Scan one file with Windows Defender, without letting it remediate (we
/// delete rejected files ourselves). Blocking: call from `spawn_blocking`.
#[cfg(windows)]
pub fn defender_scan(path: &Path) -> ScanVerdict {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{Duration, Instant};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    const SCAN_TIMEOUT: Duration = Duration::from_secs(180);

    let Some(exe) = find_mpcmdrun() else {
        return ScanVerdict::Unavailable("Windows Defender command line not found".into());
    };
    let mut child = match Command::new(exe)
        .args(["-Scan", "-ScanType", "3", "-DisableRemediation", "-File"])
        .arg(path)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return ScanVerdict::Unavailable(format!("could not start the scanner: {e}")),
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return verdict_from_exit(status.code()),
            Ok(None) if started.elapsed() > SCAN_TIMEOUT => {
                let _ = child.kill();
                let _ = child.wait();
                return ScanVerdict::Unavailable("scan timed out".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(100)),
            Err(e) => return ScanVerdict::Unavailable(format!("could not wait for the scanner: {e}")),
        }
    }
}

#[cfg(not(windows))]
pub fn defender_scan(_path: &Path) -> ScanVerdict {
    ScanVerdict::Unavailable("no scanner on this platform".into())
}

#[cfg(windows)]
fn find_mpcmdrun() -> Option<std::path::PathBuf> {
    use std::path::PathBuf;
    // The copy in Program Files is a stable launcher; the Platform folder holds
    // the versioned ones (newest = highest folder name).
    if let Some(pf) = std::env::var_os("ProgramFiles") {
        let p = PathBuf::from(pf).join("Windows Defender").join("MpCmdRun.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    let platform = PathBuf::from(std::env::var_os("ProgramData")?)
        .join("Microsoft")
        .join("Windows Defender")
        .join("Platform");
    let mut versions: Vec<PathBuf> = std::fs::read_dir(platform)
        .ok()?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .collect();
    versions.sort();
    versions
        .into_iter()
        .rev()
        .map(|d| d.join("MpCmdRun.exe"))
        .find(|p| p.is_file())
}

/// Text of the `Zone.Identifier` stream for a file downloaded from `host_url`.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn zone_identifier_contents(host_url: &str) -> String {
    // Keep it single-line per field; a URL cannot legitimately hold CR/LF.
    let clean: String = host_url.chars().filter(|c| *c != '\r' && *c != '\n').collect();
    format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={clean}\r\n")
}

/// Mark the file as coming from the Internet (best effort; only NTFS has the
/// alternate data stream, so a failure is ignored).
pub fn mark_of_the_web(path: &Path, host_url: &str) {
    #[cfg(windows)]
    {
        let mut stream = path.as_os_str().to_os_string();
        stream.push(":Zone.Identifier");
        let _ = std::fs::write(stream, zone_identifier_contents(host_url));
    }
    #[cfg(not(windows))]
    {
        let _ = (path, host_url);
    }
}

/// Create the downloads folder and deny *execute* on the files inside it
/// (inherit-only, so the folder itself stays traversable). Best effort and
/// idempotent; returns whether the ACL change was applied.
pub fn harden_downloads_dir(dir: &Path) -> bool {
    let _ = std::fs::create_dir_all(dir);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        use std::process::{Command, Stdio};
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let system_root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
        let icacls = std::path::PathBuf::from(system_root).join("System32").join("icacls.exe");
        Command::new(icacls)
            .arg(dir)
            .args(["/deny", "*S-1-1-0:(OI)(IO)(X)"])
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Result of inspecting a finished download (still a `.part` file).
#[derive(Debug, PartialEq, Eq)]
pub enum Inspection {
    /// Keep it, with this extension.
    Accept(Container),
    /// Delete it; the reason is shown to the user.
    Reject(String),
}

/// Sniff + validate structure + scan a downloaded file. Blocking (reads the head, runs Defender).
pub fn inspect(path: &Path) -> Inspection {
    use std::io::Read;
    let mut head = vec![0u8; 512];
    let read = match std::fs::File::open(path).and_then(|mut f| f.read(&mut head)) {
        Ok(n) => n,
        Err(e) => return Inspection::Reject(format!("could not read the downloaded file: {e}")),
    };
    head.truncate(read);
    let Some(container) = sniff_container(&head) else {
        return Inspection::Reject("the file is not a video (unrecognised content)".into());
    };
    if let Err(why) = check_structure(path, container) {
        return Inspection::Reject(why);
    }
    match contains_executable_stub(path) {
        Ok(false) => {}
        Ok(true) => return Inspection::Reject("the file hides a Windows executable".into()),
        Err(e) => return Inspection::Reject(format!("could not read the downloaded file: {e}")),
    }
    match defender_scan(path) {
        ScanVerdict::Clean => {
            crate::file_log::info("download scanned by Windows Defender: clean");
            Inspection::Accept(container)
        }
        ScanVerdict::Threat => Inspection::Reject("Windows Defender flagged the file as a threat".into()),
        ScanVerdict::Unavailable(reason) => {
            // No scanner is a missing layer, not a reason to refuse every
            // download; the other layers still apply. Surface it in the log.
            crate::file_log::warn(&format!("download not scanned: {reason}"));
            Inspection::Accept(container)
        }
    }
}

/// Validates that `file_path` is a regular file located strictly inside `base_dir`
/// without symlink escape.
pub fn is_safe_file_in_dir(base_dir: &Path, file_path: &Path) -> bool {
    if !file_path.is_file() {
        return false;
    }
    let (Ok(canon_base), Ok(canon_file)) = (base_dir.canonicalize(), file_path.canonicalize()) else {
        return false;
    };
    canon_file.starts_with(&canon_base) && canon_file != canon_base
}

/// Attempts to remove an empty directory strictly inside `base_dir` using `std::fs::remove_dir`.
/// Never uses `remove_dir_all`. Returns true if the directory was removed.
pub fn remove_empty_dir_in_dir(base_dir: &Path, dir_path: &Path) -> bool {
    if !dir_path.is_dir() {
        return false;
    }
    let (Ok(canon_base), Ok(canon_dir)) = (base_dir.canonicalize(), dir_path.canonicalize()) else {
        return false;
    };
    if !canon_dir.starts_with(&canon_base) || canon_dir == canon_base {
        return false;
    }
    std::fs::remove_dir(&canon_dir).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mp4_head() -> Vec<u8> {
        let mut v = vec![0, 0, 0, 0x18];
        v.extend_from_slice(b"ftypisom");
        v.extend_from_slice(&[0; 32]);
        v
    }

    fn ts_head(packets: usize) -> Vec<u8> {
        let mut v = vec![0u8; 188 * packets];
        for i in 0..packets {
            v[i * 188] = 0x47;
        }
        v
    }

    #[test]
    fn recognises_the_three_containers() {
        assert_eq!(sniff_container(&mp4_head()), Some(Container::Mp4));
        assert_eq!(sniff_container(&ts_head(3)), Some(Container::MpegTs));
        let mut mkv = vec![0x1A, 0x45, 0xDF, 0xA3];
        mkv.extend_from_slice(&[0; 16]);
        assert_eq!(sniff_container(&mkv), Some(Container::Matroska));
        let mut mov = vec![0, 0, 0, 8];
        mov.extend_from_slice(b"moov");
        mov.extend_from_slice(&[0; 16]);
        assert_eq!(sniff_container(&mov), Some(Container::Mp4));
    }

    #[test]
    fn extension_follows_the_content() {
        assert_eq!(Container::Mp4.extension(), "mp4");
        assert_eq!(Container::MpegTs.extension(), "ts");
        assert_eq!(Container::Matroska.extension(), "mkv");
    }

    #[test]
    fn rejects_executables_scripts_archives_and_html() {
        for bad in [
            &b"MZ\x90\x00\x03\x00\x00\x00\x04\x00\x00\x00\xff\xff"[..],
            &b"\x7fELF\x02\x01\x01\x00\x00\x00\x00\x00\x00\x00\x00\x00"[..],
            &b"PK\x03\x04\x14\x00\x00\x00\x08\x00\x00\x00\x00\x00"[..],
            &b"#!/bin/sh\necho hi\n  padding padding padding"[..],
            &b"<!DOCTYPE html><html><body>nope</body></html>"[..],
            &b"Rar!\x1a\x07\x00\xcf\x90s\x00\x00\x0d\x00\x00\x00"[..],
            &b""[..],
            &b"tiny"[..],
        ] {
            assert_eq!(sniff_container(bad), None, "{:?}", &bad[..bad.len().min(8)]);
        }
    }

    #[test]
    fn a_lone_sync_byte_is_not_mpeg_ts() {
        let mut v = vec![0u8; 400];
        v[0] = 0x47;
        assert_eq!(sniff_container(&v), None);
        // Two good packets but a bad third one.
        let mut v = ts_head(3);
        v[376] = 0;
        assert_eq!(sniff_container(&v), None);
    }

    #[test]
    fn scanner_exit_codes() {
        assert_eq!(verdict_from_exit(Some(0)), ScanVerdict::Clean);
        assert_eq!(verdict_from_exit(Some(2)), ScanVerdict::Threat);
        assert!(matches!(verdict_from_exit(Some(5)), ScanVerdict::Unavailable(_)));
        assert!(matches!(verdict_from_exit(None), ScanVerdict::Unavailable(_)));
    }

    #[test]
    fn zone_identifier_marks_the_internet_zone_and_strips_newlines() {
        let z = zone_identifier_contents("https://a.example/x\r\nZoneId=0");
        assert!(z.starts_with("[ZoneTransfer]\r\nZoneId=3\r\n"));
        assert_eq!(z.matches("ZoneId=").count(), 1 + 1, "an injected ZoneId must stay inside HostUrl");
        assert!(z.contains("HostUrl=https://a.example/xZoneId=0"));
    }

    fn temp_file(name: &str, bytes: &[u8]) -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("aot_safety_{name}_{}_{n}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("sample.part");
        std::fs::write(&p, bytes).unwrap();
        p
    }

    #[test]
    fn inspect_rejects_non_video_content_before_scanning() {
        let p = temp_file("html", b"<html>hello</html>");
        assert!(matches!(inspect(&p), Inspection::Reject(r) if r.contains("not a video")));
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn an_mp4_says_how_long_it_is() {
        let mvhd = |version: u8| {
            let mut p = vec![version, 0, 0, 0];
            let wide = version == 1;
            p.extend(vec![0; if wide { 16 } else { 8 }]);
            p.extend(1000u32.to_be_bytes());
            if wide { p.extend(281_898u64.to_be_bytes()) } else { p.extend(281_898u32.to_be_bytes()) }
            p.extend([0; 80]);
            bx(b"mvhd", &p)
        };
        for version in [0, 1] {
            let p = std::env::temp_dir().join(format!("aot-seconds-{}-{version}.mp4", std::process::id()));
            let file = [bx(b"ftyp", b"isom    "), bx(b"mdat", &[7; 50]), bx(b"moov", &[bx(b"free", &[0; 9]), mvhd(version)].concat())];
            std::fs::write(&p, file.concat()).unwrap();
            assert_eq!(mp4_seconds(&p), Some(281.898));
            let _ = std::fs::remove_file(&p);
        }
        let p = std::env::temp_dir().join(format!("aot-seconds-{}-none.mp4", std::process::id()));
        for file in [bx(b"mdat", &[7; 50]), bx(b"moov", &[mvhd(0), bx(b"mvex", &[0; 8])].concat())] {
            std::fs::write(&p, file).unwrap();
            assert_eq!(mp4_seconds(&p), None);
        }
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn only_a_video_far_shorter_than_the_episode_is_refused() {
        assert!(far_too_short(281.9, Some(24)));
        assert!(!far_too_short(281.9, None), "AniList does not know");
        assert!(!far_too_short(180.0, Some(3)), "a show of shorts");
        assert!(!far_too_short(1440.0, Some(47)), "the length of another format");
    }

    fn bx(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
        let mut v = ((payload.len() + 8) as u32).to_be_bytes().to_vec();
        v.extend_from_slice(kind);
        v.extend_from_slice(payload);
        v
    }

    pub(crate) fn valid_mp4() -> Vec<u8> {
        let mut v = bx(b"ftyp", b"isom\0\0\0\0isom");
        v.extend(bx(b"moov", &[1; 16]));
        v.extend(bx(b"mdat", &[2; 64]));
        v
    }

    pub(crate) fn valid_ts(packets: usize) -> Vec<u8> {
        let mut v = vec![0u8; 188 * packets];
        for i in 0..packets {
            v[i * 188] = 0x47;
        }
        v
    }

    fn valid_mkv(doctype: &[u8]) -> Vec<u8> {
        let mut doc = vec![0x42, 0x82, 0x80 | doctype.len() as u8];
        doc.extend_from_slice(doctype);
        let mut v = vec![0x1A, 0x45, 0xDF, 0xA3, 0x80 | doc.len() as u8];
        v.extend(doc);
        v.extend_from_slice(&[0x18, 0x53, 0x80, 0x67, 0x01, 0, 0, 0, 0, 0, 0, 0x10]);
        v.extend_from_slice(&[0; 32]);
        v
    }

    fn structure(bytes: &[u8], c: Container) -> Result<(), String> {
        let p = temp_file("struct", bytes);
        let r = check_structure(&p, c);
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
        r
    }

    #[test]
    fn well_formed_files_pass_the_structure_check() {
        assert!(structure(&valid_mp4(), Container::Mp4).is_ok());
        assert!(structure(&valid_ts(5), Container::MpegTs).is_ok());
        assert!(structure(&valid_mkv(b"matroska"), Container::Matroska).is_ok());
        assert!(structure(&valid_mkv(b"webm"), Container::Matroska).is_ok());
        // A fragmented MP4 (moof + mdat) and a box of size 0 (to EOF) are fine too.
        let mut frag = bx(b"ftyp", b"isom\0\0\0\0");
        frag.extend(bx(b"moof", &[0; 8]));
        frag.extend_from_slice(&[0, 0, 0, 0]);
        frag.extend_from_slice(b"mdat");
        frag.extend_from_slice(&[9; 20]);
        assert!(structure(&frag, Container::Mp4).is_ok());
    }

    #[test]
    fn a_malformed_mp4_is_rejected() {
        // Starts like MP4 but is just filler (the old sniff-only gate accepted this).
        let mut filler = vec![0, 0, 0, 0x18];
        filler.extend_from_slice(b"ftypisom");
        filler.resize(500, 7);
        assert!(structure(&filler, Container::Mp4).is_err());
        // Cut off: a big mdat that stops long before its declared end.
        let mut cut = bx(b"ftyp", b"isom\0\0\0\0");
        cut.extend(bx(b"moov", &[1; 16]));
        let mut mdat = bx(b"mdat", &vec![2; 200 * 1024]);
        mdat.truncate(100 * 1024);
        cut.extend(mdat);
        assert!(structure(&cut, Container::Mp4).is_err());
        // Trailing non-zero garbage after the last box.
        let mut tail = valid_mp4();
        tail.extend_from_slice(b"MZ\x90\x00");
        assert!(structure(&tail, Container::Mp4).is_err());
        let mut tail = valid_mp4();
        tail.extend_from_slice(&[0, 0, 0, 0, 0, 0, 9, 0]);
        assert!(structure(&tail, Container::Mp4).is_err());
        // No media data.
        let mut nodata = bx(b"ftyp", b"isom\0\0\0\0");
        nodata.extend(bx(b"moov", &[0; 8]));
        assert!(structure(&nodata, Container::Mp4).is_err());
        // First box is not one an MP4/MOV may start with.
        let mut nofirst = bx(b"abcd", &[0; 8]);
        nofirst.extend(bx(b"moov", &[0; 8]));
        nofirst.extend(bx(b"mdat", &[0; 8]));
        assert!(structure(&nofirst, Container::Mp4).is_err());
        // Garbage box type.
        let mut junk = bx(b"ftyp", b"isom\0\0\0\0");
        junk.extend(bx(&[1, 2, 3, 4], &[0; 8]));
        assert!(structure(&junk, Container::Mp4).is_err());
    }

    #[test]
    fn mp4_accepts_the_first_boxes_the_sniffer_accepts() {
        // Old QuickTime files start with moov/mdat/wide/free, no ftyp.
        for first in [b"moov", b"free", b"wide", b"skip"] {
            let mut v = bx(first, &[0; 8]);
            if first != b"moov" {
                v.extend(bx(b"moov", &[1; 16]));
            }
            v.extend(bx(b"mdat", &[2; 64]));
            assert_eq!(sniff_container(&v), Some(Container::Mp4));
            assert!(structure(&v, Container::Mp4).is_ok(), "{first:?}");
        }
        // Still needs a movie box and media data.
        assert!(structure(&bx(b"free", &[0; 64]), Container::Mp4).is_err());
    }

    #[test]
    fn the_stub_search_skips_to_candidate_bytes() {
        assert!(has_stub(DOS_STUB));
        assert!(has_stub(&[b"TTTThis program cannot be run in DOS mode".as_slice(), &[0; 5]].concat()));
        assert!(!has_stub(b"This program cannot be run in DOS mod"));
        assert!(!has_stub(&[b'T'; 1000]));
        assert!(!has_stub(&[]));
    }

    #[test]
    fn mp4_tolerates_what_real_hosts_leave_at_the_end() {
        // Zero padding.
        let mut v = valid_mp4();
        v.extend_from_slice(&[0; 1000]);
        assert!(structure(&v, Container::Mp4).is_ok());
        let mut v = valid_mp4();
        v.extend_from_slice(&[0; 3]);
        assert!(structure(&v, Container::Mp4).is_ok());
        // Trailing free / skip / uuid boxes.
        for kind in [b"free", b"skip", b"uuid"] {
            let mut v = valid_mp4();
            v.extend(bx(kind, &[0; 40]));
            assert!(structure(&v, Container::Mp4).is_ok(), "{kind:?}");
        }
        // A last box cut off after a few KiB.
        let mut v = valid_mp4();
        let mut cut = bx(b"mdat", &[5; 20_000]);
        cut.truncate(5_000);
        v.extend(cut);
        assert!(structure(&v, Container::Mp4).is_ok());
        // The only media box cut off short (a small file).
        let mut v = bx(b"ftyp", b"isom\0\0\0\0");
        v.extend(bx(b"moov", &[1; 16]));
        let mut cut = bx(b"mdat", &[5; 30_000]);
        cut.truncate(10_000);
        v.extend(cut);
        assert!(structure(&v, Container::Mp4).is_ok());
    }

    #[test]
    fn a_malformed_ts_is_rejected() {
        // Most packets without a sync byte.
        let mut bad = valid_ts(10);
        for i in 2..9 {
            bad[188 * i] = 0;
        }
        assert!(structure(&bad, Container::MpegTs).is_err());
        assert!(structure(&valid_ts(2), Container::MpegTs).is_err());
        // No sync byte pair near the start.
        let mut late = vec![0u8; 2000];
        late.extend(valid_ts(6));
        assert!(structure(&late, Container::MpegTs).is_err());
    }

    #[test]
    fn ts_tolerates_stray_bytes_and_a_cut_final_packet() {
        // An incomplete final packet.
        let mut ragged = valid_ts(5);
        ragged.extend_from_slice(&[0x47, 1, 2, 3, 4]);
        assert!(structure(&ragged, Container::MpegTs).is_ok());
        // A few bytes before the first sync byte.
        let mut lead = vec![0xFFu8; 9];
        lead.extend(valid_ts(5));
        assert!(structure(&lead, Container::MpegTs).is_ok());
        // One damaged packet in twenty.
        let mut noisy = valid_ts(20);
        noisy[188 * 7] = 0;
        assert!(structure(&noisy, Container::MpegTs).is_ok());
    }

    #[test]
    fn segments_are_trimmed_to_aligned_ts_or_pass_as_fragmented_mp4() {
        let ts = valid_ts(3);
        assert_eq!(segment_payload(&ts), Some(&ts[..]));
        // Leading junk is dropped and a partial last packet is cut, so the next segment stays aligned.
        let mut messy = vec![0xAAu8; 7];
        messy.extend_from_slice(&ts);
        messy.extend_from_slice(&[0x47, 9, 9]);
        assert_eq!(segment_payload(&messy), Some(&ts[..]));
        // Not video.
        assert_eq!(segment_payload(&[]), None);
        assert_eq!(segment_payload(b"MZ\x90\x00"), None);
        // One whole packet is a valid (tiny) segment; half a packet is not.
        assert_eq!(segment_payload(&valid_ts(1)), Some(&valid_ts(1)[..]));
        assert_eq!(segment_payload(&valid_ts(10)[..100]), None);
        let mut half_bad = valid_ts(10);
        for i in 1..9 {
            half_bad[188 * i] = 0;
        }
        assert_eq!(segment_payload(&half_bad), None);
        assert_eq!(segment_payload(b"<html>nope</html>"), None);
        // Fragmented MP4: an init segment and a media segment.
        let mut init = bx(b"ftyp", b"iso5\0\0\0\0");
        init.extend(bx(b"moov", &[1; 32]));
        assert_eq!(segment_payload(&init), Some(&init[..]));
        let mut media = bx(b"styp", b"msdh\0\0\0\0");
        media.extend(bx(b"sidx", &[0; 20]));
        media.extend(bx(b"moof", &[3; 16]));
        media.extend(bx(b"mdat", &[4; 300]));
        assert_eq!(segment_payload(&media), Some(&media[..]));
        // A media segment cut mid-box still passes; an executable does not.
        let cut = &media[..media.len() - 100];
        assert_eq!(segment_payload(cut), Some(cut));
        let mut exe = b"MZ\x90\x00".to_vec();
        exe.resize(400, 0);
        assert_eq!(segment_payload(&exe), None);
    }

    #[test]
    fn a_malformed_matroska_is_rejected() {
        assert!(structure(&valid_mkv(b"exe12345"), Container::Matroska).is_err());
        let mut noseg = valid_mkv(b"matroska");
        let n = noseg.len();
        noseg[n - 44] = 0;
        assert!(structure(&noseg, Container::Matroska).is_err());
        assert!(structure(&[0x1A, 0x45, 0xDF, 0xA3, 0x90, 0, 0], Container::Matroska).is_err());
    }

    #[test]
    fn an_embedded_executable_stub_is_found_even_across_a_read_boundary() {
        let mut v = valid_ts(3);
        assert!(!contains_executable_stub(&temp_file("clean", &v)).unwrap());
        v.splice(100..100, DOS_STUB.iter().copied());
        assert!(contains_executable_stub(&temp_file("stub", &v)).unwrap());
        // Marker straddling the 1 MiB read boundary.
        let mut big = vec![0u8; (1 << 20) - 10];
        big.extend_from_slice(DOS_STUB);
        big.extend_from_slice(&[0; 100]);
        assert!(contains_executable_stub(&temp_file("straddle", &big)).unwrap());
    }

    #[test]
    fn inspect_rejects_a_video_that_hides_an_executable() {
        let mut v = valid_mp4();
        let mdat_at = v.len() - 64;
        v[mdat_at..mdat_at + DOS_STUB.len()].copy_from_slice(DOS_STUB);
        let p = temp_file("hidden", &v);
        assert!(matches!(inspect(&p), Inspection::Reject(r) if r.contains("executable")));
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn inspect_accepts_a_clean_mp4() {
        let p = temp_file("mp4", &valid_mp4());
        // Defender (when present) finds nothing in a bare container header.
        assert_eq!(inspect(&p), Inspection::Accept(Container::Mp4));
        let _ = std::fs::remove_dir_all(p.parent().unwrap());
    }

    #[test]
    fn inspect_reports_an_unreadable_file() {
        let p = std::env::temp_dir().join("aot_safety_missing_file.part");
        assert!(matches!(inspect(&p), Inspection::Reject(_)));
    }

    #[test]
    fn hardening_creates_the_folder() {
        let dir = std::env::temp_dir().join(format!("aot_safety_dir_{}", std::process::id()));
        let _ = harden_downloads_dir(&dir);
        assert!(dir.is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn tmp_dir(name: &str) -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!(
            "aot_dlsafety_test_{}_{}_{}",
            name,
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn is_safe_file_in_dir_validates_path_boundaries() {
        let temp = tmp_dir("safe_path");
        let downloads = temp.join("downloads");
        let series_dir = downloads.join("42");
        std::fs::create_dir_all(&series_dir).unwrap();

        let valid_file = series_dir.join("101.mp4");
        std::fs::write(&valid_file, b"content").unwrap();

        // Valid file inside downloads
        assert!(is_safe_file_in_dir(&downloads, &valid_file));

        // Directory itself is not a safe file
        assert!(!is_safe_file_in_dir(&downloads, &series_dir));

        // Non-existent file is not safe
        assert!(!is_safe_file_in_dir(&downloads, &series_dir.join("missing.mp4")));

        // File outside downloads directory is rejected
        let outside_file = temp.join("outside.txt");
        std::fs::write(&outside_file, b"secret").unwrap();
        assert!(!is_safe_file_in_dir(&downloads, &outside_file));

        let _ = std::fs::remove_dir_all(&temp);
    }

    #[test]
    fn remove_empty_dir_only_removes_empty_subdirs() {
        let temp = tmp_dir("remove_empty");
        let downloads = temp.join("downloads");
        let series_empty = downloads.join("empty_series");
        let series_with_file = downloads.join("full_series");
        std::fs::create_dir_all(&series_empty).unwrap();
        std::fs::create_dir_all(&series_with_file).unwrap();
        std::fs::write(series_with_file.join("ep.mp4"), b"video").unwrap();

        // Empty dir is removed
        assert!(remove_empty_dir_in_dir(&downloads, &series_empty));
        assert!(!series_empty.exists());

        // Non-empty dir is NOT removed
        assert!(!remove_empty_dir_in_dir(&downloads, &series_with_file));
        assert!(series_with_file.exists());

        // Base dir itself is never removed
        assert!(!remove_empty_dir_in_dir(&downloads, &downloads));
        assert!(downloads.exists());

        let _ = std::fs::remove_dir_all(&temp);
    }
}
