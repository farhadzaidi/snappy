//! Apps that hang, played by stopping their process with a signal, so Snappy's calls to them
//! wait out their timeouts as they do when an app hangs.

use std::process::Command;

/// A process stopped as a hung app is, until this is dropped.
pub struct Hung {
    pid: u32,
}

impl Hung {
    pub fn stop(pid: u32) -> Result<Self, String> {
        signal(pid, "STOP")?;
        Ok(Self { pid })
    }
}

impl Drop for Hung {
    fn drop(&mut self) {
        let _ = signal(self.pid, "CONT");
    }
}

fn signal(pid: u32, name: &str) -> Result<(), String> {
    let status = Command::new("kill")
        .arg(format!("-{name}"))
        .arg(pid.to_string())
        .status()
        .map_err(|error| error.to_string())?;
    status
        .success()
        .then_some(())
        .ok_or_else(|| format!("kill -{name} {pid} exited with {status}"))
}
