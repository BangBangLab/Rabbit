//! One length-delimited JSON message on an inherited anonymous pipe. Nothing
//! from the user's workspace is placed on a command line or in a temp file.
use anyhow::{Context, Result, ensure};
use serde::{Serialize, de::DeserializeOwned};
use std::{
    io::{Read, Write},
    path::Path,
    process::{ChildStdin, Command, Stdio},
};

const MAX_MESSAGE: usize = 8 * 1024 * 1024;
const READY: &[u8; 4] = b"OK01";
const COMMIT: &[u8; 4] = b"GO01";
const PHASE: &str = "RABBIT_INTERNAL_RESTART";
pub(super) const WORKER: &str = "install-v1";
pub(super) const REOPEN: &str = "resume-v1";

pub(super) fn phase() -> Option<String> {
    // File associations and ordinary command-line arguments never enter
    // the updater's private protocol.
    if std::env::args_os()
        .skip(1)
        .ne([std::ffi::OsStr::new("--rabbit-handoff")])
    {
        return None;
    }
    std::env::var(PHASE).ok()
}

fn send(out: &mut impl Write, data: &impl Serialize) -> Result<()> {
    let packet = serde_json::to_vec(data)?;
    ensure!(
        packet.len() <= MAX_MESSAGE,
        tr!("工作区过大，请关闭部分文稿后重试。")
    );
    out.write_all(&(packet.len() as u32).to_le_bytes())?;
    out.write_all(&packet)?;
    out.flush()?;
    Ok(())
}

pub(super) fn read<T: DeserializeOwned>(input: &mut impl Read) -> Result<T> {
    let mut size = [0; 4];
    input.read_exact(&mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    ensure!(size > 0 && size <= MAX_MESSAGE, tr!("无法读取工作区。"));
    let mut bytes = vec![0; size];
    input.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

pub(super) fn launch(executable: &Path, phase: &str, data: &impl Serialize) -> Result<ChildStdin> {
    let mut child = Command::new(executable)
        .arg("--rabbit-handoff")
        .env(PHASE, phase)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .context(tr!("无法启动 Rabbit 更新进程。"))?;
    let mut input = child.stdin.take().context(tr!("无法传递工作区。"))?;
    send(&mut input, data)?;
    let mut output = child.stdout.take().context(tr!("无法读取更新进程状态。"))?;
    let (sender, receiver) = std::sync::mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("rabbit-restart-ack".into())
        .spawn(crate::app::i18n::worker(move || {
            let mut ack = [0; 4];
            if output.read_exact(&mut ack).is_ok() {
                let _ = sender.send(ack);
            }
            drop(output);
            let _ = child.wait();
        }))?;
    let ack = receiver
        .recv_timeout(std::time::Duration::from_secs(45))
        .context(tr!("更新进程没有就绪，文稿仍然打开。"))?;
    ensure!(&ack == READY, tr!("无法传递工作区。"));
    Ok(input)
}

pub(super) fn ready() -> Result<()> {
    let mut output = std::io::stdout().lock();
    output.write_all(READY)?;
    output.flush()?;
    Ok(())
}

pub(super) fn committed(input: &mut impl Read) -> bool {
    let mut bytes = Vec::new();
    input.take(5).read_to_end(&mut bytes).is_ok() && bytes == COMMIT
}

pub(super) fn commit(mut input: ChildStdin) -> Result<()> {
    input.write_all(COMMIT)?;
    // The OS closes this final pipe handle on process termination. That EOF
    // releases the worker only after the editor's executable and draft locks.
    std::mem::forget(input);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn child_requires_the_exact_commit_after_a_complete_handoff() {
        let mut data = Vec::new();
        let value = vec!["中文文件.md", "a b.md"];
        send(&mut data, &value).unwrap();
        let mut source = data.as_slice();
        assert_eq!(read::<Vec<String>>(&mut source).unwrap(), value);
        assert!(!committed(&mut source));
        assert!(!committed(&mut b"GO0".as_slice()));
        assert!(!committed(&mut b"GO01!".as_slice()));
        assert!(committed(&mut COMMIT.as_slice()));
        assert!(read::<String>(&mut &data[..data.len() - 1]).is_err());
        assert!(read::<String>(&mut u32::MAX.to_le_bytes().as_slice()).is_err());
    }
}
