use anyhow::Result;
use std::{mem::size_of, os::windows::io::AsRawHandle, process::Child};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};

pub struct Job(HANDLE);

impl Job {
    pub fn new() -> Result<Self> {
        let job = Self(unsafe { CreateJobObjectW(None, None)? });
        let mut info = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        unsafe {
            SetInformationJobObject(
                job.0,
                JobObjectExtendedLimitInformation,
                (&info as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            )?;
        }
        Ok(job)
    }

    pub fn attach(&self, child: &mut Child) -> Result<()> {
        let status = unsafe { AssignProcessToJobObject(self.0, HANDLE(child.as_raw_handle())) };
        if let Err(error) = status {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.into());
        }
        Ok(())
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = unsafe { CloseHandle(self.0) };
    }
}
