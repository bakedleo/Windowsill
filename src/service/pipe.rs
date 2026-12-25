//! How the app reaches the service: one order, one answer, each a line. Only the account that turned the service on
//! can open the pipe, and nobody over the network.

use crate::run::Event;
use std::time::Duration;
use tokio::sync::mpsc::UnboundedSender;
use windows::core::HSTRING;
use windows::Win32::Foundation::*;
use windows::Win32::Security::Authorization::{ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Pipes::*;
use windowsill::core::service::{is_sid, Order, LONGEST, PIPE_RIGHTS};

/// Who may do what, from its text form.
pub struct Rights(PSECURITY_DESCRIPTOR);

impl Rights {
    pub fn new(text: &str) -> windows::core::Result<Rights> {
        let mut d = PSECURITY_DESCRIPTOR::default();
        unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(&HSTRING::from(text), SDDL_REVISION_1, &mut d, None)? };
        Ok(Rights(d))
    }
    pub fn raw(&self) -> PSECURITY_DESCRIPTOR {
        self.0
    }
    pub fn attributes(&self) -> SECURITY_ATTRIBUTES {
        SECURITY_ATTRIBUTES { nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32, lpSecurityDescriptor: self.0 .0, bInheritHandle: FALSE }
    }
}

impl Drop for Rights {
    fn drop(&mut self) {
        unsafe {
            let _ = LocalFree(HLOCAL(self.0 .0));
        }
    }
}

/// `me`: the id of the service, `owner`: of the user it belongs to.
pub fn listen(name: &str, me: &str, owner: &str, tell: UnboundedSender<Event>) -> anyhow::Result<()> {
    anyhow::ensure!(is_sid(me) && is_sid(owner), "whose service this is cannot be read");
    let rights = Rights::new(&format!("D:P(A;;GA;;;SY)(A;;GA;;;{me})(A;;{PIPE_RIGHTS:#x};;;{owner})"))?;
    let (open, how) = (PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS);
    // (the first one of that name, and the only one: nobody else answers in its place)
    let pipe = unsafe { CreateNamedPipeW(&HSTRING::from(name), open, how, 1, LONGEST as u32, LONGEST as u32, 0, Some(&rights.attributes())) };
    if pipe.is_invalid() {
        return Err(windows::core::Error::from_win32().into());
    }
    let pipe = pipe.0 as isize;
    std::thread::Builder::new().name("pipe".into()).spawn(move || serve(HANDLE(pipe as *mut _), tell))?;
    Ok(())
}

fn serve(pipe: HANDLE, tell: UnboundedSender<Event>) {
    loop {
        unsafe {
            match ConnectNamedPipe(pipe, None) {
                Ok(()) => {}
                Err(e) if e.code() == ERROR_PIPE_CONNECTED.to_hresult() => {}
                Err(e) => {
                    log::warn!("pipe: {e}");
                    std::thread::sleep(Duration::from_secs(1));
                }
            }
            if let Some(order) = read(pipe).and_then(|l| serde_json::from_slice::<Order>(&l).ok()) {
                let (tx, rx) = std::sync::mpsc::channel();
                if tell.send(Event::Order(order, tx)).is_err() {
                    return;
                }
                if let Ok(answer) = rx.recv_timeout(Duration::from_secs(5)) {
                    let mut line = serde_json::to_vec(&answer).unwrap_or_default();
                    line.push(b'\n');
                    if WriteFile(pipe, Some(&line), None, None).is_ok() {
                        // (until the app has read it)
                        let _ = FlushFileBuffers(pipe);
                    }
                }
            }
            let _ = DisconnectNamedPipe(pipe);
        }
    }
}

/// One line.
unsafe fn read(pipe: HANDLE) -> Option<Vec<u8>> {
    let mut line = vec![];
    let mut part = [0u8; 4096];
    loop {
        let mut n = 0u32;
        ReadFile(pipe, Some(&mut part), Some(&mut n), None).ok()?;
        line.extend_from_slice(&part[..n as usize]);
        if line.last() == Some(&b'\n') {
            return Some(line);
        }
        if n == 0 || line.len() > LONGEST {
            return None;
        }
    }
}
