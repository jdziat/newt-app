//! Safe Rust engine abstraction over `newt-sys` plus a deterministic `MockEngine` for tests.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("engine unavailable: {0}")]
    Unavailable(String),
    #[error("operation failed: {0}")]
    Failed(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum FitVerdict {
    FitsGpu,
    PartialOffload,
    CpuOnly,
    WontFit,
    BrokenGguf,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HardwareDevice {
    pub name: String,
    pub description: String,
    pub device_type: String,
    pub memory_total: u64,
    pub memory_free: u64,
    pub is_gpu: bool,
    pub is_integrated: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HardwareInfo {
    pub devices: Vec<HardwareDevice>,
    pub cpu_threads: i32,
    pub cpu_physical_cores: i32,
    pub host_ram_total: u64,
    pub host_ram_available: u64,
    pub total_vram: u64,
    pub free_vram: u64,
    pub unified_memory: bool,
    pub os_name: String,
    pub arch_name: String,
    pub backend_summary: String,
}

pub trait Engine: Send + Sync {
    fn backend_label(&self) -> String;
    fn detect_hardware(&self) -> Result<HardwareInfo, EngineError>;
}

/// Deterministic mock engine for fast UI and unit tests without GPU/GGUF dependencies.
#[derive(Debug, Default, Clone)]
pub struct MockEngine;

impl Engine for MockEngine {
    fn backend_label(&self) -> String {
        format!("mock ({})", newt_sys::compiled_gpu_backend())
    }

    fn detect_hardware(&self) -> Result<HardwareInfo, EngineError> {
        Ok(HardwareInfo {
            devices: vec![HardwareDevice {
                name: "Mock GPU 0".into(),
                description: "Simulated Accelerator".into(),
                device_type: "GPU".into(),
                memory_total: 24 * 1024 * 1024 * 1024,
                memory_free: 22 * 1024 * 1024 * 1024,
                is_gpu: true,
                is_integrated: false,
            }],
            cpu_threads: 16,
            cpu_physical_cores: 8,
            host_ram_total: 64 * 1024 * 1024 * 1024,
            host_ram_available: 48 * 1024 * 1024 * 1024,
            total_vram: 24 * 1024 * 1024 * 1024,
            free_vram: 22 * 1024 * 1024 * 1024,
            unified_memory: false,
            os_name: std::env::consts::OS.into(),
            arch_name: std::env::consts::ARCH.into(),
            backend_summary: "Mock".into(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mock_engine_reports_hardware() {
        let engine = MockEngine;
        let hw = engine.detect_hardware().expect("mock hardware");
        assert_eq!(hw.devices.len(), 1);
        assert!(hw.total_vram > 0);
    }
}
