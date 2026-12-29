// The optional stdio transport never needs a durable bearer. Both endpoints
// must be this installation's own executable, under this macOS account.
use crate::agents::{send, SharedLinks};
use serde_json::{json, Value};
use std::{
    fs,
    io::{Read, Write},
    os::unix::{
        fs::{DirBuilderExt, FileTypeExt, MetadataExt, PermissionsExt},
        io::AsRawFd,
        net::{UnixListener, UnixStream},
    },
    path::PathBuf,
    thread,
    time::Duration,
};

fn path(service: &str) -> PathBuf {
    let uid = unsafe { libc::geteuid() };
    let suffix = &crate::agents::fingerprint(service)[..12];
    PathBuf::from(format!("/tmp/voxlet-{uid}-{suffix}/control.sock"))
}

fn same_installation(stream: &UnixStream) -> bool {
    let mut pid: libc::pid_t = 0;
    let mut size = std::mem::size_of_val(&pid) as libc::socklen_t;
    let mut uid = 0;
    let mut gid = 0;
    let mut buf = [0u8; 4096];
    let fd = stream.as_raw_fd();
    // getpeereid and LOCAL_PEERPID report kernel-supplied peer metadata.
    let n = unsafe {
        if libc::getpeereid(fd, &mut uid, &mut gid) != 0
            || uid != libc::geteuid()
            || libc::getsockopt(
                fd,
                libc::SOL_LOCAL,
                libc::LOCAL_PEERPID,
                (&mut pid as *mut libc::pid_t).cast(),
                &mut size,
            ) != 0
            || pid <= 0
        {
            return false;
        }
        libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32)
    };
    n > 0
        && std::env::current_exe()
            .is_ok_and(|p| p.as_os_str().as_encoded_bytes() == &buf[..n as usize])
}

pub fn listen(service: &str, links: SharedLinks) -> Result<(), String> {
    let sock = path(service);
    let parent = sock.parent().unwrap();
    if !parent.exists() {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(parent)
            .map_err(|e| e.to_string())?;
    }
    let meta = fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
    if !meta.is_dir()
        || meta.permissions().mode() & 0o077 != 0
        || meta.uid() != unsafe { libc::geteuid() }
    {
        return Err("本机连接目录不安全".into());
    }
    if fs::symlink_metadata(&sock).is_ok_and(|m| m.file_type().is_socket()) {
        fs::remove_file(&sock).map_err(|e| e.to_string())?;
    }
    let listener = UnixListener::bind(sock).map_err(|e| e.to_string())?;
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            if !same_installation(&stream) {
                continue;
            }
            let _ = stream.set_read_timeout(Some(Duration::from_secs(4)));
            let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
            let Ok((id, body)) =
                serde_json::from_reader::<_, (String, Value)>((&stream).take(34 * 1024 * 1024))
            else {
                continue;
            };
            let answer = send(&links, &format!("native/{id}"), body)
                .unwrap_or_else(|(_, e)| json!({"ok":false,"error":e}));
            let _ = serde_json::to_writer(&mut stream, &answer);
        }
    });
    Ok(())
}

pub fn request(service: &str, id: &str, body: Value) -> Option<Value> {
    if id.len() != 32 {
        return None;
    }
    let mut s = UnixStream::connect(path(service)).ok()?;
    if !same_installation(&s) {
        return None;
    }
    s.set_read_timeout(Some(Duration::from_secs(19))).ok()?;
    s.set_write_timeout(Some(Duration::from_secs(8))).ok()?;
    let message = serde_json::to_vec(&(id, body)).ok()?;
    s.write_all(&message).ok()?;
    s.shutdown(std::net::Shutdown::Write).ok()?;
    serde_json::from_reader(s.take(64 * 1024 * 1024)).ok()
}
