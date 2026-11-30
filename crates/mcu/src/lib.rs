//! Microcontroller backend contracts and peripheral interfaces.
//!
//! This crate defines deterministic integration points only. It does not ship
//! an emulator or claim instruction-level behavior until a concrete backend
//! implements [`McuBackend`].

use std::collections::BTreeMap;

use thiserror::Error;

pub mod peripherals;

/// Number of concrete MCU backends compiled in. The contract crate itself is not a backend.
pub const fn backend_count() -> usize {
    0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CycleCount(pub u64);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CpuState {
    Running,
    Halted,
    Sleeping,
    Faulted,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TargetInfo {
    pub backend: String,
    pub architecture: String,
    pub model: String,
    pub frequency_hz: u64,
    pub address_bits: u8,
    pub pin_count: u16,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FirmwareImage {
    pub format: FirmwareFormat,
    pub bytes: Vec<u8>,
    pub entry_point: Option<u64>,
    pub digest_sha256: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirmwareFormat {
    RawBinary,
    IntelHex,
    Elf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PinNumber(pub u16);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PinMode {
    Input,
    Output,
    Alternate,
    Analog,
    HighImpedance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogicLevel {
    Low,
    High,
    Unknown,
    HighImpedance,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinState {
    pub mode: PinMode,
    pub level: LogicLevel,
    pub pull_up: bool,
    pub pull_down: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Interrupt {
    pub line: u32,
    pub priority: u8,
    pub asserted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RunReport {
    pub cycles_requested: CycleCount,
    pub cycles_executed: CycleCount,
    pub state: CpuState,
    pub program_counter: u64,
    pub interrupts_serviced: Vec<u32>,
    pub fault: Option<String>,
}

#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum McuError {
    #[error("operation is unsupported by this backend")]
    Unsupported,
    #[error("target is not initialized")]
    NotInitialized,
    #[error("firmware image is malformed or does not match the target")]
    InvalidFirmware,
    #[error("memory address range is invalid")]
    InvalidAddress,
    #[error("pin {0:?} is not present on this target")]
    InvalidPin(PinNumber),
    #[error("requested execution budget is invalid")]
    InvalidBudget,
    #[error("backend operation failed: {0}")]
    Backend(String),
}

/// Stable boundary for concrete MCU emulators (QEMU, simavr, Renode, or native).
/// Time is accounted in target cycles; a host backend must report actual work
/// and must not claim requested-but-unexecuted cycles.
pub trait McuBackend: Send {
    fn info(&self) -> &TargetInfo;
    fn state(&self) -> CpuState;
    fn reset(&mut self) -> Result<(), McuError>;
    fn load_firmware(&mut self, image: &FirmwareImage) -> Result<(), McuError>;
    fn run_cycles(&mut self, budget: CycleCount) -> Result<RunReport, McuError>;
    fn stop(&mut self) -> Result<(), McuError>;
    fn read_memory(&mut self, address: u64, output: &mut [u8]) -> Result<(), McuError>;
    fn write_memory(&mut self, address: u64, bytes: &[u8]) -> Result<(), McuError>;
    fn pin_state(&self, pin: PinNumber) -> Result<PinState, McuError>;
    fn set_external_pin(&mut self, pin: PinNumber, level: LogicLevel) -> Result<(), McuError>;
    fn set_interrupt(&mut self, interrupt: Interrupt) -> Result<(), McuError>;
    fn registers(&self) -> Result<BTreeMap<String, u64>, McuError>;
}

/// A device-level peripheral that can be advanced on the emulator's cycle clock.
pub trait Peripheral: Send {
    fn name(&self) -> &'static str;
    fn reset(&mut self);
    fn advance(&mut self, cycles: CycleCount) -> Result<(), McuError>;
    fn read_register(&mut self, offset: u32) -> Result<u32, McuError>;
    fn write_register(&mut self, offset: u32, value: u32) -> Result<(), McuError>;
    fn interrupt_lines(&self) -> Vec<Interrupt>;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffold_has_no_backends_yet() {
        assert_eq!(backend_count(), 0);
    }
}
