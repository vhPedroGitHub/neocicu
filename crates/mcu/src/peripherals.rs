//! Deterministic register-level GPIO and 16-bit timer peripheral models.

use crate::{CycleCount, Interrupt, LogicLevel, McuError, Peripheral};

pub mod gpio_register {
    pub const DATA: u32 = 0x00;
    pub const DIRECTION: u32 = 0x04;
    pub const PULL_UP: u32 = 0x08;
    pub const PULL_DOWN: u32 = 0x0c;
}

/// A bank of up to 32 digital pins. Output data overrides external input;
/// input pins with unresolved floating levels read as zero in the register
/// view, while [`GpioPort::pin_level`] preserves the `HighImpedance` state.
#[derive(Clone, Debug)]
pub struct GpioPort {
    width: u8,
    direction: u32,
    output: u32,
    pull_up: u32,
    pull_down: u32,
    external: Vec<LogicLevel>,
}

impl GpioPort {
    pub fn new(width: u8) -> Result<Self, McuError> {
        if !(1..=32).contains(&width) {
            return Err(McuError::Backend("GPIO width must be 1..=32".into()));
        }
        Ok(Self {
            width,
            direction: 0,
            output: 0,
            pull_up: 0,
            pull_down: 0,
            external: vec![LogicLevel::HighImpedance; width as usize],
        })
    }
    fn mask(&self) -> u32 {
        if self.width == 32 {
            u32::MAX
        } else {
            (1u32 << self.width) - 1
        }
    }
    pub fn pin_level(&self, pin: u8) -> Result<LogicLevel, McuError> {
        if pin >= self.width {
            return Err(McuError::InvalidPin(crate::PinNumber(pin as u16)));
        }
        let bit = 1u32 << pin;
        if self.direction & bit != 0 {
            Ok(if self.output & bit != 0 {
                LogicLevel::High
            } else {
                LogicLevel::Low
            })
        } else if self.external[pin as usize] != LogicLevel::HighImpedance {
            Ok(self.external[pin as usize])
        } else if self.pull_up & bit != 0 && self.pull_down & bit != 0 {
            Ok(LogicLevel::Unknown)
        } else if self.pull_up & bit != 0 {
            Ok(LogicLevel::High)
        } else if self.pull_down & bit != 0 {
            Ok(LogicLevel::Low)
        } else {
            Ok(LogicLevel::HighImpedance)
        }
    }
    fn input_register(&self) -> u32 {
        (0..self.width).fold(0, |value, pin| {
            value
                | if self.pin_level(pin) == Ok(LogicLevel::High) {
                    1 << pin
                } else {
                    0
                }
        })
    }
}

impl Peripheral for GpioPort {
    fn name(&self) -> &'static str {
        "gpio"
    }
    fn reset(&mut self) {
        self.direction = 0;
        self.output = 0;
        self.pull_up = 0;
        self.pull_down = 0;
        self.external.fill(LogicLevel::HighImpedance);
    }
    fn advance(&mut self, _: CycleCount) -> Result<(), McuError> {
        Ok(())
    }
    fn read_register(&mut self, offset: u32) -> Result<u32, McuError> {
        match offset {
            gpio_register::DATA => Ok(self.input_register()),
            gpio_register::DIRECTION => Ok(self.direction),
            gpio_register::PULL_UP => Ok(self.pull_up),
            gpio_register::PULL_DOWN => Ok(self.pull_down),
            _ => Err(McuError::InvalidAddress),
        }
    }
    fn write_register(&mut self, offset: u32, value: u32) -> Result<(), McuError> {
        let value = value & self.mask();
        match offset {
            gpio_register::DATA => self.output = value,
            gpio_register::DIRECTION => self.direction = value,
            gpio_register::PULL_UP => self.pull_up = value,
            gpio_register::PULL_DOWN => self.pull_down = value,
            _ => return Err(McuError::InvalidAddress),
        }
        Ok(())
    }
    fn interrupt_lines(&self) -> Vec<Interrupt> {
        Vec::new()
    }
}

impl GpioPort {
    pub fn set_external(&mut self, pin: u8, level: LogicLevel) -> Result<(), McuError> {
        let Some(slot) = self.external.get_mut(pin as usize) else {
            return Err(McuError::InvalidPin(crate::PinNumber(pin as u16)));
        };
        *slot = level;
        Ok(())
    }
}

pub mod timer_register {
    pub const COUNT: u32 = 0x00;
    pub const COMPARE: u32 = 0x04;
    pub const CONTROL: u32 = 0x08;
    pub const STATUS: u32 = 0x0c;
    pub const ENABLE: u32 = 1;
    pub const INTERRUPT_PENDING: u32 = 1;
}

/// Up-counting 16-bit timer with one equality compare and latched interrupt.
#[derive(Clone, Debug)]
pub struct Timer16 {
    count: u16,
    compare: u16,
    enabled: bool,
    pending: bool,
    interrupt_line: u32,
    priority: u8,
}

impl Timer16 {
    pub fn new(interrupt_line: u32, priority: u8) -> Self {
        Self {
            count: 0,
            compare: u16::MAX,
            enabled: false,
            pending: false,
            interrupt_line,
            priority,
        }
    }
    pub fn clear_interrupt(&mut self) {
        self.pending = false;
    }
    fn cycles_until_compare(&self) -> u64 {
        let distance = self.compare.wrapping_sub(self.count) as u64;
        if distance == 0 {
            1 << 16
        } else {
            distance
        }
    }
}

pub mod uart_register {
    pub const DATA: u32 = 0x00;
    pub const STATUS: u32 = 0x04;
    pub const CONTROL: u32 = 0x08;
    pub const DIVISOR: u32 = 0x0c;
    pub const RX_READY: u32 = 1;
    pub const TX_READY: u32 = 2;
    pub const OVERRUN: u32 = 4;
    pub const ENABLE: u32 = 1;
    pub const IRQ_RX: u32 = 1;
}

/// Cycle-driven 8N1 UART with bounded FIFOs and explicit host receive/transmit
/// queues. The divisor denotes peripheral clock cycles per bit.
#[derive(Clone, Debug)]
pub struct Uart {
    divisor: u32,
    enabled: bool,
    tx_fifo: std::collections::VecDeque<u8>,
    rx_fifo: std::collections::VecDeque<u8>,
    tx_wire: std::collections::VecDeque<u8>,
    tx_shift: Option<u8>,
    tx_cycles_remaining: u64,
    tx_capacity: usize,
    rx_capacity: usize,
    overrun: bool,
    interrupt_line: u32,
    priority: u8,
}

impl Uart {
    pub fn new(
        tx_capacity: usize,
        rx_capacity: usize,
        interrupt_line: u32,
        priority: u8,
    ) -> Result<Self, McuError> {
        if tx_capacity == 0 || rx_capacity == 0 {
            return Err(McuError::Backend(
                "UART FIFO capacities must be positive".into(),
            ));
        }
        Ok(Self {
            divisor: 1,
            enabled: false,
            tx_fifo: std::collections::VecDeque::new(),
            rx_fifo: std::collections::VecDeque::new(),
            tx_wire: std::collections::VecDeque::new(),
            tx_shift: None,
            tx_cycles_remaining: 0,
            tx_capacity,
            rx_capacity,
            overrun: false,
            interrupt_line,
            priority,
        })
    }

    /// Inject a completed byte from an external serial peer.
    pub fn receive_byte(&mut self, byte: u8) {
        if self.rx_fifo.len() == self.rx_capacity {
            self.overrun = true;
        } else {
            self.rx_fifo.push_back(byte);
        }
    }

    /// Remove one fully transmitted byte from the serial output queue.
    pub fn take_transmitted(&mut self) -> Option<u8> {
        self.tx_wire.pop_front()
    }
}

impl Peripheral for Uart {
    fn name(&self) -> &'static str {
        "uart-8n1"
    }
    fn reset(&mut self) {
        self.enabled = false;
        self.tx_fifo.clear();
        self.rx_fifo.clear();
        self.tx_wire.clear();
        self.tx_shift = None;
        self.tx_cycles_remaining = 0;
        self.overrun = false;
    }
    fn advance(&mut self, cycles: CycleCount) -> Result<(), McuError> {
        if !self.enabled {
            return Ok(());
        }
        let mut remaining = cycles.0;
        while remaining > 0 {
            if self.tx_cycles_remaining == 0 {
                if let Some(byte) = self.tx_fifo.pop_front() {
                    self.tx_shift = Some(byte);
                    self.tx_cycles_remaining = u64::from(self.divisor).saturating_mul(10);
                } else {
                    break;
                }
            }
            let elapsed = remaining.min(self.tx_cycles_remaining);
            remaining -= elapsed;
            self.tx_cycles_remaining -= elapsed;
            if self.tx_cycles_remaining == 0 {
                if let Some(byte) = self.tx_shift.take() {
                    self.tx_wire.push_back(byte);
                }
            }
        }
        Ok(())
    }
    fn read_register(&mut self, offset: u32) -> Result<u32, McuError> {
        match offset {
            uart_register::DATA => self
                .rx_fifo
                .pop_front()
                .map(u32::from)
                .ok_or(McuError::InvalidAddress),
            uart_register::STATUS => Ok((if !self.rx_fifo.is_empty() {
                uart_register::RX_READY
            } else {
                0
            }) | (if self.tx_fifo.len() < self.tx_capacity {
                uart_register::TX_READY
            } else {
                0
            }) | (if self.overrun {
                uart_register::OVERRUN
            } else {
                0
            })),
            uart_register::CONTROL => Ok(u32::from(self.enabled)),
            uart_register::DIVISOR => Ok(self.divisor),
            _ => Err(McuError::InvalidAddress),
        }
    }
    fn write_register(&mut self, offset: u32, value: u32) -> Result<(), McuError> {
        match offset {
            uart_register::DATA if self.enabled && self.tx_fifo.len() < self.tx_capacity => {
                self.tx_fifo.push_back(value as u8)
            }
            uart_register::DATA => return Err(McuError::InvalidBudget),
            uart_register::CONTROL => self.enabled = value & uart_register::ENABLE != 0,
            uart_register::DIVISOR if value > 0 => self.divisor = value,
            uart_register::DIVISOR => return Err(McuError::InvalidBudget),
            uart_register::STATUS if value & uart_register::OVERRUN != 0 => self.overrun = false,
            uart_register::STATUS => {}
            _ => return Err(McuError::InvalidAddress),
        }
        Ok(())
    }
    fn interrupt_lines(&self) -> Vec<Interrupt> {
        vec![Interrupt {
            line: self.interrupt_line,
            priority: self.priority,
            asserted: !self.rx_fifo.is_empty(),
        }]
    }
}

pub mod adc_register {
    pub const DATA: u32 = 0x00;
    pub const CONTROL: u32 = 0x04;
    pub const STATUS: u32 = 0x08;
    pub const START: u32 = 1;
    pub const READY: u32 = 1;
}

/// Ideal unipolar ADC. Conversion is triggered explicitly with a sampled
/// voltage; conversion latency is represented in peripheral clock cycles.
#[derive(Clone, Debug)]
pub struct Adc {
    bits: u8,
    reference_high_volts: f64,
    reference_low_volts: f64,
    latency_cycles: u64,
    remaining_cycles: u64,
    result: u32,
    ready: bool,
    pending_code: u32,
}

impl Adc {
    pub fn new(bits: u8, low: f64, high: f64, latency_cycles: u64) -> Result<Self, McuError> {
        if !(1..=24).contains(&bits)
            || !low.is_finite()
            || !high.is_finite()
            || high <= low
            || latency_cycles == 0
        {
            return Err(McuError::Backend(
                "invalid ADC resolution, reference, or latency".into(),
            ));
        }
        Ok(Self {
            bits,
            reference_high_volts: high,
            reference_low_volts: low,
            latency_cycles,
            remaining_cycles: 0,
            result: 0,
            ready: false,
            pending_code: 0,
        })
    }

    pub fn start_conversion(&mut self, volts: f64) -> Result<(), McuError> {
        if !volts.is_finite() || self.remaining_cycles > 0 {
            return Err(McuError::InvalidBudget);
        }
        let levels = (1u32 << self.bits) - 1;
        let normalized = ((volts - self.reference_low_volts)
            / (self.reference_high_volts - self.reference_low_volts))
            .clamp(0.0, 1.0);
        self.pending_code = (normalized * levels as f64).round() as u32;
        self.remaining_cycles = self.latency_cycles;
        self.ready = false;
        Ok(())
    }
}

impl Peripheral for Adc {
    fn name(&self) -> &'static str {
        "ideal-adc"
    }
    fn reset(&mut self) {
        self.remaining_cycles = 0;
        self.result = 0;
        self.ready = false;
        self.pending_code = 0;
    }
    fn advance(&mut self, cycles: CycleCount) -> Result<(), McuError> {
        if self.remaining_cycles > 0 {
            if cycles.0 >= self.remaining_cycles {
                self.remaining_cycles = 0;
                self.result = self.pending_code;
                self.ready = true;
            } else {
                self.remaining_cycles -= cycles.0;
            }
        }
        Ok(())
    }
    fn read_register(&mut self, offset: u32) -> Result<u32, McuError> {
        match offset {
            adc_register::DATA => {
                self.ready = false;
                Ok(self.result)
            }
            adc_register::CONTROL => Ok(0),
            adc_register::STATUS => Ok(if self.ready { adc_register::READY } else { 0 }),
            _ => Err(McuError::InvalidAddress),
        }
    }
    fn write_register(&mut self, offset: u32, value: u32) -> Result<(), McuError> {
        match offset {
            adc_register::CONTROL if value & adc_register::START == 0 => Ok(()),
            adc_register::CONTROL => Err(McuError::Unsupported),
            _ => Err(McuError::InvalidAddress),
        }
    }
    fn interrupt_lines(&self) -> Vec<Interrupt> {
        Vec::new()
    }
}

/// Ideal unipolar DAC code-to-voltage conversion. The resolved output voltage
/// is queryable by the analog co-simulation adapter.
#[derive(Clone, Debug)]
pub struct Dac {
    bits: u8,
    low_volts: f64,
    high_volts: f64,
    code: u32,
}

impl Dac {
    pub fn new(bits: u8, low: f64, high: f64) -> Result<Self, McuError> {
        if !(1..=24).contains(&bits) || !low.is_finite() || !high.is_finite() || high <= low {
            return Err(McuError::Backend(
                "invalid DAC resolution or reference".into(),
            ));
        }
        Ok(Self {
            bits,
            low_volts: low,
            high_volts: high,
            code: 0,
        })
    }
    pub fn output_volts(&self) -> f64 {
        let levels = ((1u32 << self.bits) - 1) as f64;
        self.low_volts + (self.high_volts - self.low_volts) * self.code as f64 / levels
    }
}

impl Peripheral for Dac {
    fn name(&self) -> &'static str {
        "ideal-dac"
    }
    fn reset(&mut self) {
        self.code = 0;
    }
    fn advance(&mut self, _: CycleCount) -> Result<(), McuError> {
        Ok(())
    }
    fn read_register(&mut self, offset: u32) -> Result<u32, McuError> {
        if offset == adc_register::DATA {
            Ok(self.code)
        } else {
            Err(McuError::InvalidAddress)
        }
    }
    fn write_register(&mut self, offset: u32, value: u32) -> Result<(), McuError> {
        if offset != adc_register::DATA {
            return Err(McuError::InvalidAddress);
        }
        self.code = value.min((1u32 << self.bits) - 1);
        Ok(())
    }
    fn interrupt_lines(&self) -> Vec<Interrupt> {
        Vec::new()
    }
}

impl Peripheral for Timer16 {
    fn name(&self) -> &'static str {
        "timer16"
    }
    fn reset(&mut self) {
        self.count = 0;
        self.compare = u16::MAX;
        self.enabled = false;
        self.pending = false;
    }
    fn advance(&mut self, cycles: CycleCount) -> Result<(), McuError> {
        if self.enabled {
            if cycles.0 >= self.cycles_until_compare() {
                self.pending = true;
            }
            self.count = self.count.wrapping_add(cycles.0 as u16);
        }
        Ok(())
    }
    fn read_register(&mut self, offset: u32) -> Result<u32, McuError> {
        match offset {
            timer_register::COUNT => Ok(self.count as u32),
            timer_register::COMPARE => Ok(self.compare as u32),
            timer_register::CONTROL => Ok(u32::from(self.enabled)),
            timer_register::STATUS => Ok(if self.pending {
                timer_register::INTERRUPT_PENDING
            } else {
                0
            }),
            _ => Err(McuError::InvalidAddress),
        }
    }
    fn write_register(&mut self, offset: u32, value: u32) -> Result<(), McuError> {
        match offset {
            timer_register::COUNT => self.count = value as u16,
            timer_register::COMPARE => self.compare = value as u16,
            timer_register::CONTROL => self.enabled = value & timer_register::ENABLE != 0,
            timer_register::STATUS if value & timer_register::INTERRUPT_PENDING != 0 => {
                self.pending = false
            }
            timer_register::STATUS => {}
            _ => return Err(McuError::InvalidAddress),
        }
        Ok(())
    }
    fn interrupt_lines(&self) -> Vec<Interrupt> {
        vec![Interrupt {
            line: self.interrupt_line,
            priority: self.priority,
            asserted: self.pending,
        }]
    }
}
