//! Optional hint for cooperating agents. No path, URL, title or instruction to
//! launch anything crosses this socket. The caller opens its own file even if
//! the menu app is absent, suspended, busy or unable to identify the origin.
use crate::{native::Obj, spaces, ui::activity, window_server as ws};
use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};
use objc2_foundation::NSString;
use std::{
    fs,
    os::unix::{
        fs::{FileTypeExt, MetadataExt},
        net::UnixDatagram,
    },
    path::{Path, PathBuf},
    time::Instant,
};

fn source_pid(value: &str) -> Option<i32> {
    if let Ok(pid) = value.parse::<i32>() {
        return (pid > 0).then_some(pid);
    }
    unsafe {
        let list: Obj = msg_send![class!(NSRunningApplication),runningApplicationsWithBundleIdentifier:&*NSString::from_str(value)];
        let count: usize = msg_send![list, count];
        if count != 1 {
            return None;
        }
        let entry: Obj = msg_send![list, firstObject];
        Some(msg_send![entry, processIdentifier])
    }
}
fn source_space(pid: i32, rows: &[ws::TransitionWindow]) -> Option<u64> {
    if pid <= 0 || !activity::regular(pid) {
        return None;
    }
    let id = activity::origin(rows, pid, 0)?;
    spaces::settings_desktops()
        .iter()
        .any(|d| d.id == id)
        .then_some(id)
}

fn endpoint() -> Option<PathBuf> {
    let dir = std::env::temp_dir();
    let m = fs::metadata(&dir).ok()?;
    (m.is_dir() && m.uid() == unsafe { libc::geteuid() } && m.mode() & 0o077 == 0)
        .then(|| dir.join("io.github.amartinrojarvis.amspace.open"))
}
fn stamp() -> u64 {
    let mut time = libc::timespec {
        tv_sec: 0,
        tv_nsec: 0,
    };
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, &mut time) } != 0 {
        return 0;
    }
    time.tv_sec as u64 * 1000 + time.tv_nsec as u64 / 1_000_000
}

struct Hint {
    source: i32,
    space: u64,
    receiver: String,
    time: u64,
}
impl Hint {
    fn parse(data: &[u8], now: u64) -> Option<Self> {
        let mut parts = std::str::from_utf8(data).ok()?.split(' ');
        let time = parts.next()?.parse().ok()?;
        let source = parts.next()?.parse().ok()?;
        let space = parts.next()?.parse().ok()?;
        let receiver = parts.next()?;
        if time == 0
            || now.checked_sub(time)? > 3000
            || source <= 0
            || space == 0
            || receiver.is_empty()
            || !receiver
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
            || receiver.len() > 255
            || parts.next().is_some()
        {
            return None;
        }
        Some(Self {
            time,
            source,
            space,
            receiver: receiver.into(),
        })
    }
}
pub(crate) struct Hints {
    socket: UnixDatagram,
    path: PathBuf,
    entries: Vec<Hint>,
}
impl Drop for Hints {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}
impl Hints {
    pub(crate) fn bind() -> Option<Self> {
        let path = endpoint()?;
        // Only the single-instance menu app owns the endpoint.
        if let Ok(m) = fs::symlink_metadata(&path) {
            if !m.file_type().is_socket() || m.uid() != unsafe { libc::geteuid() } {
                return None;
            }
            fs::remove_file(&path).ok()?;
        }
        let socket = UnixDatagram::bind(&path).ok()?;
        socket.set_nonblocking(true).ok()?;
        Some(Self {
            socket,
            path,
            entries: Vec::new(),
        })
    }
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        for _ in 0..64 {
            if self.socket.recv(&mut [0; 512]).is_err() {
                break;
            }
        }
    }
    pub(crate) fn take(
        &mut self,
        bundle: &str,
        since: Instant,
        rows: &[ws::TransitionWindow],
    ) -> Option<Option<u64>> {
        let now = stamp();
        let event = now.saturating_sub(since.elapsed().as_millis() as u64);
        self.entries
            .retain(|hint| now.saturating_sub(hint.time) <= 3000);
        let mut buf = [0; 512];
        for _ in 0..32 {
            let Ok(size) = self.socket.recv(&mut buf) else {
                break;
            };
            if self.entries.len() < 32
                && let Some(hint) = Hint::parse(&buf[..size], now)
            {
                self.entries.push(hint);
            }
        }
        // Some(None) vetoes inference for ambiguous or obsolete requests.
        consume(&mut self.entries, bundle, event).map(|pair| {
            let (pid, space) = pair?;
            (source_space(pid, rows) == Some(space)).then_some(space)
        })
    }
}
fn consume(entries: &mut Vec<Hint>, bundle: &str, event: u64) -> Option<Option<(i32, u64)>> {
    let mut matched = None;
    let mut ambiguous = false;
    entries.retain(|hint| {
        if hint.receiver != bundle || hint.time > event {
            return true;
        }
        ambiguous |= matched.is_some();
        matched = Some((hint.source, hint.space));
        false
    });
    if ambiguous {
        Some(None)
    } else {
        matched.map(Some)
    }
}
fn receiver(path: &Path) -> Option<String> {
    unsafe {
        let url: Retained<AnyObject> =
            msg_send![class!(NSURL),fileURLWithPath:&*NSString::from_str(path.to_str()?)];
        let ws: Obj = msg_send![class!(NSWorkspace), sharedWorkspace];
        let app: Option<Retained<AnyObject>> = if path
            .extension()
            .is_some_and(|v| v.eq_ignore_ascii_case("app"))
        {
            Some(url)
        } else {
            msg_send![ws,URLForApplicationToOpenURL:&*url]
        };
        let bundle: Option<Retained<AnyObject>> = msg_send![class!(NSBundle),bundleWithURL:&*app?];
        let id: Option<Retained<NSString>> = msg_send![&*bundle?, bundleIdentifier];
        id.map(|id| id.to_string())
    }
}
fn announce(source: &str, path: &Path) -> Option<()> {
    let address = endpoint()?;
    if !fs::symlink_metadata(&address).ok()?.file_type().is_socket() {
        return None;
    }
    let pid = source_pid(source)?;
    let space = source_space(pid, &ws::transition_windows()?)?;
    let bundle = receiver(path)?;
    let socket = UnixDatagram::unbound().ok()?;
    socket.set_nonblocking(true).ok()?;
    let data = format!("{} {pid} {space} {bundle}", stamp());
    socket.send_to(data.as_bytes(), address).ok()?;
    Some(())
}
pub(crate) fn run(args: &[String]) -> Result<(), &'static str> {
    let [source, path] = args else {
        return Err("Uso: amspace --open-from <PID o bundle ID> <ruta absoluta>");
    };
    let path = Path::new(path);
    if !path.is_absolute() {
        return Err("Se necesita una ruta local absoluta.");
    }
    let _ = announce(source, path);
    if std::process::Command::new("/usr/bin/open")
        .arg("-g")
        .arg(path)
        .status()
        .is_ok_and(|s| s.success())
    {
        Ok(())
    } else {
        Err("macOS rechazó la solicitud de apertura.")
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn simultaneous_open_requests_are_never_resolved_by_guessing() {
        let sample = |time| Hint {
            source: 7,
            space: 11,
            time,
            receiver: "a.b".into(),
        };
        let mut hints = vec![sample(30), sample(35), sample(80)];
        assert_eq!(consume(&mut hints, "different", 40), None);
        assert_eq!(consume(&mut hints, "a.b", 40), Some(None));
        assert_eq!(hints.len(), 1);
        assert_eq!(consume(&mut hints, "a.b", 75), None);
        assert_eq!(consume(&mut hints, "a.b", 81), Some(Some((7, 11))));
        assert_eq!(consume(&mut hints, "a.b", 81), None);
    }
    #[test]
    fn hints_do_not_accept_paths_commands_stale_times_or_unidentified_sources() {
        for data in [
            "0 1 4 app",
            "8000 24 7 app",
            "1 42 3 app",
            "3000 -1 4 app",
            "3000 42 0 app",
            "3000 42 7 app /tmp/name",
            "3000 42 7 /tmp/foo",
        ] {
            assert!(Hint::parse(data.as_bytes(), 4000).is_none());
        }
        let h = Hint::parse(b"3000 42 7 com.example.editor", 4000).unwrap();
        assert_eq!(
            (h.source, h.space, h.receiver.as_str()),
            (42, 7, "com.example.editor")
        );
    }
}
