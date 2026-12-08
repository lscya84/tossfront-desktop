//! PC 지표 수집 / PC metric collection.
//!
//! - CPU·RAM 사용률: 운영체제 기본 카운터(sysinfo) / OS counters via sysinfo
//! - NVIDIA GPU: NVML(그래픽 드라이버에 포함) / NVML shipped with the driver
//! - CPU 온도: HWiNFO 공유 메모리가 켜져 있을 때만. 커널 드라이버는 쓰지 않는다
//!   CPU temperature only from HWiNFO shared memory when enabled; no kernel drivers.
use std::time::{Duration, Instant};

use nvml_wrapper::enum_wrappers::device::TemperatureSensor;
use nvml_wrapper::Nvml;
use sysinfo::System;
use toss_proto::msg::Metrics;

pub struct Collector {
    sys: System,
    nvml: Option<Nvml>,
    temp_every: Duration,
    last_temp: Option<Instant>,
    cpu_temp: Option<f32>,
    gpu_temp: Option<f32>,
}

impl Collector {
    pub fn new(temp_ms: u64) -> Self {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        let nvml = match Nvml::init() {
            Ok(n) => Some(n),
            Err(e) => {
                tracing::info!("NVML 없음, GPU 값 생략 / NVML unavailable: {e}");
                None
            }
        };
        Self { sys, nvml, temp_every: Duration::from_millis(temp_ms), last_temp: None, cpu_temp: None, gpu_temp: None }
    }

    pub fn sample(&mut self) -> Metrics {
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        let mut m = Metrics {
            cpu: Some(round1(self.sys.global_cpu_usage())),
            ram_used: Some(self.sys.used_memory()),
            ram_total: Some(self.sys.total_memory()),
            ..Default::default()
        };

        let refresh_temp = self.last_temp.map(|t| t.elapsed() >= self.temp_every).unwrap_or(true);
        if refresh_temp {
            self.last_temp = Some(Instant::now());
            self.cpu_temp = cpu_temperature();
        }

        if let Some(nvml) = &self.nvml {
            if let Ok(dev) = nvml.device_by_index(0) {
                m.gpu = dev.utilization_rates().ok().map(|u| u.gpu as f32);
                if let Ok(mem) = dev.memory_info() {
                    m.vram_used = Some(mem.used);
                    m.vram_total = Some(mem.total);
                }
                if refresh_temp {
                    self.gpu_temp = dev.temperature(TemperatureSensor::Gpu).ok().map(|t| t as f32);
                }
            }
        }
        m.cpu_temp = self.cpu_temp;
        m.gpu_temp = self.gpu_temp;
        m
    }
}

fn round1(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}

#[cfg(windows)]
fn cpu_temperature() -> Option<f32> {
    hwinfo::cpu_temperature()
}

#[cfg(not(windows))]
fn cpu_temperature() -> Option<f32> {
    None
}

#[cfg(windows)]
mod hwinfo {
    //! HWiNFO "Shared Memory Support" 읽기 / Reads HWiNFO shared memory.
    use windows::core::w;
    use windows::Win32::Foundation::{CloseHandle, BOOL};
    use windows::Win32::System::Memory::{MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ};

    const SIGNATURE_ACTIVE: u32 = 0x5369_5748; // "HWiS"
    const READING_TEMP: u32 = 1;
    const LABEL_LEN: usize = 128;
    /// 우선순위 순 / In priority order.
    const LABELS: [&str; 4] = ["CPU Package", "CPU (Tctl/Tdie)", "CPU Die (average)", "Core Max"];

    pub fn cpu_temperature() -> Option<f32> {
        unsafe {
            let handle = OpenFileMappingW(FILE_MAP_READ.0, BOOL(0), w!("Global\\HWiNFO_SENS_SM2")).ok()?;
            let view = MapViewOfFile(handle, FILE_MAP_READ, 0, 0, 0);
            let base = view.Value as *const u8;
            let out = if base.is_null() { None } else { read(base) };
            if !base.is_null() {
                let _ = UnmapViewOfFile(view);
            }
            let _ = CloseHandle(handle);
            out
        }
    }

    unsafe fn u32_at(p: *const u8, off: usize) -> u32 {
        std::ptr::read_unaligned(p.add(off) as *const u32)
    }

    unsafe fn read(base: *const u8) -> Option<f32> {
        if u32_at(base, 0) != SIGNATURE_ACTIVE {
            return None;
        }
        // 헤더: sig, ver, rev, poll_time(i64), sensor off/size/count, reading off/size/count
        let reading_off = u32_at(base, 32) as usize;
        let reading_size = u32_at(base, 36) as usize;
        let reading_count = u32_at(base, 40) as usize;
        if reading_size < 12 + LABEL_LEN * 2 + 16 + 8 || reading_count > 10_000 {
            return None;
        }
        let mut best: Option<(usize, f32)> = None;
        for i in 0..reading_count {
            let r = base.add(reading_off + i * reading_size);
            if u32_at(r, 0) != READING_TEMP {
                continue;
            }
            let label_bytes = std::slice::from_raw_parts(r.add(12), LABEL_LEN);
            let end = label_bytes.iter().position(|b| *b == 0).unwrap_or(LABEL_LEN);
            let label = String::from_utf8_lossy(&label_bytes[..end]);
            let Some(rank) = LABELS.iter().position(|l| label.starts_with(l)) else { continue };
            let value = std::ptr::read_unaligned(r.add(12 + LABEL_LEN * 2 + 16) as *const f64) as f32;
            if !(0.0..150.0).contains(&value) {
                continue;
            }
            if best.map(|(b, _)| rank < b).unwrap_or(true) {
                best = Some((rank, value));
            }
        }
        best.map(|(_, v)| (v * 10.0).round() / 10.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_has_cpu_and_ram() {
        let mut c = Collector::new(2000);
        std::thread::sleep(Duration::from_millis(250));
        let m = c.sample();
        assert!(m.cpu.is_some());
        assert!(m.ram_total.unwrap_or(0) > 0);
    }
}
