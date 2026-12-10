#[cfg(windows)]
pub use capture::Sampler;

#[cfg(windows)]
mod capture {
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::time::Duration;

    use tokio::process::Command;
    use tokio::task::JoinHandle;

    const SESSION_NAME: &str = "TossFrontConnector-FPS";
    const CAPTURE_SECONDS: &str = "2";
    const CAPTURE_TIMEOUT: Duration = Duration::from_secs(8);
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    #[derive(Default)]
    pub struct Sampler {
        target: Option<(u32, PathBuf)>,
        task: Option<JoinHandle<Option<f32>>>,
        last: Option<f32>,
    }

    impl Sampler {
        pub async fn sample(&mut self, target: Option<(u32, PathBuf)>) -> Option<f32> {
            if self.target != target {
                self.stop();
                self.target = target;
            }
            let (pid, exe) = self.target.as_ref()?;
            let ready = self.task.as_ref().is_some_and(|task| task.is_finished());
            if ready {
                self.last = self.task.take()?.await.ok().flatten();
            }
            if self.task.is_none() {
                let (pid, exe) = (*pid, exe.clone());
                self.task = Some(tokio::spawn(async move { capture(&exe, pid).await }));
            }
            self.last
        }

        pub fn stop(&mut self) {
            if let Some(task) = self.task.take() {
                task.abort();
            }
            self.target = None;
            self.last = None;
        }
    }

    impl Drop for Sampler {
        fn drop(&mut self) {
            self.stop();
        }
    }

    async fn capture(exe: &Path, pid: u32) -> Option<f32> {
        if !exe.is_absolute() || !exe.is_file() {
            return None;
        }
        let mut cmd = Command::new(exe);
        cmd.args([
            "-session_name",
            SESSION_NAME,
            "-stop_existing_session",
            "-process_id",
            &pid.to_string(),
            "-output_stdout",
            "-timed",
            CAPTURE_SECONDS,
            "-terminate_after_timed",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .stdin(Stdio::null());
        match tokio::time::timeout(CAPTURE_TIMEOUT, cmd.output()).await {
            Ok(Ok(out)) if out.status.success() => super::parse(&String::from_utf8_lossy(&out.stdout), pid),
            Ok(Ok(out)) => {
                tracing::debug!("PresentMon 종료 / PresentMon exited: {}", out.status);
                None
            }
            Ok(Err(e)) => {
                tracing::debug!("PresentMon 실행 실패 / PresentMon failed: {e}");
                None
            }
            Err(_) => None,
        }
    }
}

/// PresentMon 1.x CSV: use the busiest swap chain, not the sum of render surfaces.
#[cfg(any(windows, test))]
fn parse(csv: &str, pid: u32) -> Option<f32> {
    use std::collections::BTreeMap;

    let pid = pid.to_string();
    let mut lines = csv.lines();
    let header = lines.find(|line| line.trim_start_matches('\u{feff}').starts_with("Application,ProcessID,"))?;
    let names: Vec<_> = header.split(',').collect();
    let process = names.iter().position(|&n| n == "ProcessID")?;
    let swap = names.iter().position(|&n| n == "SwapChainAddress")?;
    let duration = names.iter().position(|&n| n == "msBetweenPresents")?;
    let mut chains = BTreeMap::<_, (usize, f64)>::new();
    for line in lines {
        // PresentMon's first field can be a quoted executable name containing commas.
        let rest = if let Some(quoted) = line.strip_prefix('"') {
            quoted.split_once("\",").map(|(_, rest)| rest)
        } else {
            line.split_once(',').map(|(_, rest)| rest)
        };
        let Some(rest) = rest else { continue };
        let fields: Vec<_> = rest.split(',').collect();
        if fields.get(process.checked_sub(1)?) != Some(&pid.as_str()) {
            continue;
        }
        let Some(&chain) = fields.get(swap.checked_sub(1)?) else { continue };
        let Some(ms) = fields.get(duration.checked_sub(1)?).and_then(|v| v.parse::<f64>().ok()) else { continue };
        if ms.is_finite() && ms > 0.0 {
            let entry = chains.entry(chain).or_default();
            entry.0 += 1;
            entry.1 += ms;
        }
    }
    let (count, ms) = chains.into_values().max_by_key(|&(count, _)| count)?;
    let fps = (1000.0 * count as f64 / ms) as f32;
    (count >= 2 && fps.is_finite()).then_some(fps)
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn fps_uses_target_and_busiest_swap_chain() {
        let csv = "Application,ProcessID,SwapChainAddress,msBetweenPresents\nWow.exe,1,A,10\nWow.exe,1,A,30\nWow.exe,1,B,5\nOther.exe,2,C,1\nWow.exe,1,A,NaN";
        assert_eq!(parse(csv, 1), Some(50.0));
        assert_eq!(parse(csv, 2), None);
        assert_eq!(parse(csv, 3), None);
        assert_eq!(parse("no capture", 1), None);
    }
}
