//! Interactive NDJSON live particle rig editing session (`voxlet rig-edit`).

mod output;
mod project;
mod protocol;
mod reply;
mod session;
#[cfg(test)]
mod tests;

use std::io::{self, BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};
use voxlet_sim::particle_rig::Rig;

/// Maximum allowed byte length of a single stdin NDJSON request line (excluding trailing `\n`).
const MAX_REQUEST_LINE_BYTES: usize = 1024 * 1024;

struct CliArgs {
    asset_path: PathBuf,
    out_dir: PathBuf,
}

enum LineRead {
    Eof,
    Line,
    TooLong,
}

/// Entry point for `voxlet rig-edit <asset.vxrig> --out <dir>`.
pub(super) fn run(args: &[String]) -> Result<(), String> {
    let parsed = parse_args(args)?;
    let bytes = super::files::read_rig_file(&parsed.asset_path, super::files::MAX_RIG_FILE_BYTES)?;
    let digest = format!("{:016x}", voxlet_format::fnv1a_64(&bytes));
    let rig = Arc::new(Rig::decode(&bytes)?);
    let mut session = session::Session::new(rig, parsed.out_dir, digest);

    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    run_loop(
        &mut session,
        &mut reader,
        &mut writer,
        MAX_REQUEST_LINE_BYTES,
    )
}

fn run_loop<R: BufRead, W: Write>(
    session: &mut session::Session,
    reader: &mut R,
    writer: &mut W,
    max_line_bytes: usize,
) -> Result<(), String> {
    let mut buf = Vec::new();
    loop {
        let reply = match read_bounded_line(reader, &mut buf, max_line_bytes)
            .map_err(|e| format!("failed reading stdin: {e}"))?
        {
            LineRead::Eof => break,
            LineRead::TooLong => error_reply(format!(
                "request line exceeds maximum allowed size of {max_line_bytes} bytes"
            )),
            LineRead::Line => match std::str::from_utf8(&buf) {
                Ok(text) => {
                    let trimmed = text.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Value>(trimmed) {
                        Ok(raw) => match session.handle(raw) {
                            Ok(reply) => reply,
                            Err(err) => error_reply(err),
                        },
                        Err(err) => error_reply(format!("invalid json: {err}")),
                    }
                }
                Err(err) => error_reply(format!("invalid utf-8 in request: {err}")),
            },
        };
        let encoded =
            serde_json::to_string(&reply).map_err(|e| format!("failed serializing reply: {e}"))?;
        writeln!(writer, "{encoded}").map_err(|e| format!("failed writing stdout: {e}"))?;
        writer
            .flush()
            .map_err(|e| format!("failed flushing stdout: {e}"))?;
    }
    Ok(())
}

/// Reads a single newline-delimited line into `buf` without growing past `max_bytes`.
/// When a line exceeds `max_bytes`, the remaining bytes through `\n` (or EOF) are drained
/// so the caller emits exactly one error response for the oversized line.
fn read_bounded_line<R: BufRead>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> io::Result<LineRead> {
    buf.clear();
    let mut saw_any = false;
    let mut exceeded = false;

    loop {
        let chunk = match reader.fill_buf() {
            Ok(chunk) => chunk,
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        };
        if chunk.is_empty() {
            if !saw_any {
                return Ok(LineRead::Eof);
            }
            return Ok(if exceeded {
                LineRead::TooLong
            } else {
                LineRead::Line
            });
        }
        saw_any = true;

        if let Some(newline_pos) = chunk.iter().position(|&b| b == b'\n') {
            if !exceeded {
                if buf.len().saturating_add(newline_pos) > max_bytes {
                    exceeded = true;
                    buf.clear();
                } else {
                    buf.extend_from_slice(&chunk[..newline_pos]);
                }
            }
            reader.consume(newline_pos + 1);
            return Ok(if exceeded {
                LineRead::TooLong
            } else {
                LineRead::Line
            });
        }

        let chunk_len = chunk.len();
        if !exceeded {
            if buf.len().saturating_add(chunk_len) > max_bytes {
                exceeded = true;
                buf.clear();
            } else {
                buf.extend_from_slice(chunk);
            }
        }
        reader.consume(chunk_len);
    }
}

fn parse_args(args: &[String]) -> Result<CliArgs, String> {
    let mut asset_path: Option<PathBuf> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut i = 0;

    while i < args.len() {
        match args[i].as_str() {
            "--out" | "-o" => {
                if out_dir.is_some() {
                    return Err("duplicate --out argument".into());
                }
                i += 1;
                let value = args.get(i).ok_or("missing directory after --out")?;
                if value.is_empty() {
                    return Err("empty directory after --out".into());
                }
                out_dir = Some(PathBuf::from(value));
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown flag '{flag}'"));
            }
            value => {
                if asset_path.is_some() {
                    return Err(format!("unexpected extra argument '{value}'"));
                }
                if value.is_empty() {
                    return Err("asset path must not be empty".into());
                }
                asset_path = Some(PathBuf::from(value));
            }
        }
        i += 1;
    }

    let asset_path = asset_path.ok_or("usage: voxlet rig-edit <asset.vxrig> --out <dir>")?;
    let out_dir = out_dir.ok_or("missing required --out <dir> argument")?;
    Ok(CliArgs {
        asset_path,
        out_dir,
    })
}

fn error_reply(message: String) -> Value {
    json!({
        "ok": false,
        "error": message,
    })
}
