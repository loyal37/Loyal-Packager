use crate::models::{BuildError, BuildOutcome};
use encoding_rs::{GBK, UTF_8};
use std::borrow::Cow;
use std::{
    ffi::OsStr,
    io::{self, BufRead, BufReader, Read},
    path::Path,
    process::{Child, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    thread,
    time::Duration,
};

fn hidden_command(program: &OsStr) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    cmd
}

#[cfg(windows)]
fn attach_job(child: &Child) -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    // No inherited handles. OwnedHandle closes the job on normal exit or unwinding.
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return None;
    }
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let configured = unsafe {
        SetInformationJobObject(
            raw,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        ) != 0
            && AssignProcessToJobObject(raw, child.as_raw_handle()) != 0
    };
    configured.then_some(job)
}

struct ActiveChild {
    process: Child,
    #[cfg(windows)]
    job: Option<std::os::windows::io::OwnedHandle>,
}

impl ActiveChild {
    fn terminate_tree(&mut self) {
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::System::JobObjects::TerminateJobObject;
            let taskkill = std::path::PathBuf::from(
                std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()),
            )
            .join("System32/taskkill.exe");
            let mut killer = hidden_command(taskkill.as_os_str())
                .args(["/PID", &self.process.id().to_string(), "/T", "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .ok();
            // Some restricted Windows sessions deny taskkill's process enumeration.
            // The job handle still owns the descendants, including inherited output pipes.
            if let Some(job) = &self.job {
                unsafe {
                    TerminateJobObject(job.as_raw_handle(), 1);
                }
            }
            if let Some(killer) = killer.as_mut() {
                let until = std::time::Instant::now() + Duration::from_secs(2);
                while matches!(killer.try_wait(), Ok(None)) && std::time::Instant::now() < until {
                    thread::sleep(Duration::from_millis(20));
                }
                let _ = killer.kill();
                let _ = killer.wait();
            }
        }
        let _ = self.process.kill();
    }
}

#[derive(Default)]
pub struct Cancellation {
    requested: AtomicBool,
    // Keep the handle as well as the PID so cancellation cannot race PID reuse.
    active: Mutex<Option<ActiveChild>>,
}

impl Cancellation {
    pub fn cancel(&self) {
        self.requested.store(true, Ordering::Release);
        if let Some(child) = self.active.lock().unwrap().as_mut() {
            child.terminate_tree();
        }
    }
    pub fn check(&self) -> BuildOutcome<()> {
        if self.requested.load(Ordering::Acquire) {
            Err(BuildError::Cancelled)
        } else {
            Ok(())
        }
    }
    pub fn active_pid(&self) -> Option<u32> {
        self.active.lock().unwrap().as_ref().map(|c| c.process.id())
    }
}

#[derive(Clone, Copy)]
pub enum TextEncoding {
    Utf8,
    Gbk,
}

impl TextEncoding {
    fn decode(self, bytes: &[u8]) -> Cow<'_, str> {
        let encoding = match self {
            Self::Utf8 => UTF_8,
            Self::Gbk => GBK,
        };
        encoding.decode(bytes).0
    }
}

fn read_lines(
    pipe: impl Read,
    encoding: TextEncoding,
    mut on_line: impl FnMut(&str),
) -> io::Result<Vec<String>> {
    let mut pipe = BufReader::new(pipe);
    let mut lines = Vec::new();
    let mut bytes = Vec::new();
    loop {
        bytes.clear();
        if pipe.read_until(b'\n', &mut bytes)? == 0 {
            return Ok(lines);
        }
        if bytes.last() == Some(&b'\n') {
            bytes.pop();
        }
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
        let line = encoding.decode(&bytes);
        on_line(&line);
        lines.push(line.into_owned());
    }
}

pub struct ProcessResult {
    pub status: ExitStatus,
    pub stdout: Vec<String>,
    pub stderr: Vec<String>,
}

impl ProcessResult {
    pub fn ensure_success(&self, title: &str) -> BuildOutcome<()> {
        if self.status.success() {
            return Ok(());
        }
        let detail = self
            .stderr
            .iter()
            .rev()
            .chain(self.stdout.iter().rev())
            .find(|line| !line.trim().is_empty());
        Err(format!(
            "{title}（{}）{}",
            self.status,
            detail.map(String::as_str).unwrap_or("")
        )
        .into())
    }
}

pub fn run(
    executable: &Path,
    args: &[&OsStr],
    encoding: TextEncoding,
    cancel: &Cancellation,
    on_line: impl Fn(&str, bool) + Sync,
) -> BuildOutcome<ProcessResult> {
    let (stdout, stderr) = {
        let mut active = cancel.active.lock().unwrap();
        cancel.check()?;
        if active.is_some() {
            return Err("同一构建已有工具正在运行。".into());
        }
        let cwd = executable.parent().ok_or("工具路径缺少父目录。")?;
        let mut child = hidden_command(executable.as_os_str())
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("无法启动 {}：{e}", executable.display()))?;
        let pipes = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
        *active = Some(ActiveChild {
            #[cfg(windows)]
            job: attach_job(&child),
            process: child,
        });
        pipes
    };
    let result = thread::scope(|scope| -> BuildOutcome<ProcessResult> {
        let out = scope.spawn(|| read_lines(stdout, encoding, |line| on_line(line, false)));
        let err = scope.spawn(|| read_lines(stderr, encoding, |line| on_line(line, true)));
        let status = loop {
            let mut active = cancel.active.lock().unwrap();
            let child = active.as_mut().unwrap();
            match child.process.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) => {}
                Err(e) => {
                    child.terminate_tree();
                    let _ = child.process.wait();
                    return Err(e.into());
                }
            }
            drop(active);
            thread::sleep(Duration::from_millis(25));
        };
        let stdout = out.join().map_err(|_| "工具输出读取中断。")??;
        let stderr = err.join().map_err(|_| "工具错误输出读取中断。")??;
        Ok(ProcessResult {
            status,
            stdout,
            stderr,
        })
    });
    cancel.active.lock().unwrap().take();
    cancel.check()?;
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn decodes_cp936_crlf_and_final_unterminated_line() {
        let bytes =
            b"\xd5\xfd\xd4\xda\xd0\xde\xb8\xb4\xd0\xce\xcc\xac\xbc\xfc\r\n\r\n\xcd\xea\xb3\xc9";
        let mut delivered = Vec::new();
        let result = read_lines(&bytes[..], TextEncoding::Gbk, |l| {
            delivered.push(l.to_owned())
        })
        .unwrap();
        assert_eq!(result, ["正在修复形态键", "", "完成"]);
        assert_eq!(delivered, result);
        assert_eq!(
            read_lines("银城\n".as_bytes(), TextEncoding::Utf8, |_| {}).unwrap(),
            ["银城"]
        );
    }

    #[cfg(windows)]
    #[test]
    fn cancellation_reaps_descendants_holding_output_pipes() {
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("child.cmd");
        std::fs::write(&script, b"@echo off\r\npowershell.exe -NoProfile -NonInteractive -Command \"[Console]::WriteLine('child-ready'); Start-Sleep -Seconds 30\"\r\n").unwrap();
        let shell = std::path::PathBuf::from(std::env::var_os("ComSpec").unwrap());
        let cancel = Cancellation::default();
        let started = std::time::Instant::now();
        let result = run(
            &shell,
            &["/d".as_ref(), "/c".as_ref(), script.as_os_str()],
            TextEncoding::Utf8,
            &cancel,
            |line, _| {
                if line == "child-ready" {
                    cancel.cancel();
                }
            },
        );
        assert!(matches!(result, Err(BuildError::Cancelled)));
        assert!(cancel.active_pid().is_none());
        assert!(started.elapsed() < Duration::from_secs(25));
    }
}
