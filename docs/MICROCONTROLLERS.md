# Microcontrollers

`neocicu-mcu` adds **MCU simulation** to the mixed-signal engine.

## Backends (pluggable trait, T-601)

- **QEMU** (ARM Cortex-M, RISC-V, Xtensa/ESP32, …) with GDB stub.
- **simavr** (AVR/ATmega/ATtiny).
- **Renode** (broad MCU/SoC, peripherals, multi-node).
- **HIL** (Hardware-in-the-Loop adapters to real boards).
- (Optional) RTL sim (Verilator) later.

## Coupling (T-604)

MCU pins are **nets** in the analog circuit; the backend runs **in lockstep**
with `sim-core`. **Timing-true**: GPIO edges, **ADC sampling**, **PWM**,
interrupts, UART/SPI/I2C/CAN traffic all drive/read real-time analog. Real-time
pacing + deterministic replay.

## Peripherals (T-603)

GPIO, UART, SPI, **I2C**, **CAN(-FD)**, USB, **PWM**, **ADC**, **DAC**, timers,
**DMA**, interrupts, watchdog, RTC, flash, EEPROM, **LIN**, **Modbus**,
**Ethernet**, wireless. Protocol analyzers. SVD-derived register maps.

## Firmware (T-605)

Build embedded **Rust / C / C++**; flash; debug; **CI** firmware builds. Attach
a firmware project to an MCU in the schematic. Firmware is **not** faked.

## Industry / safety (T-606)

Functional-safety hooks (e.g. IEC 61508-style analysis scaffolding), JTAG/SWD,
secure boot notes, watchdog/diagnostic checks. (Safety certification itself is
out of scope; we expose what you need + honest limits.)

## MCU catalog (T-607)

Supported MCUs + variants; footprints + 3D; SVD; suggested firmware templates.

## Honesty

Emulator accuracy varies by backend + peripheral; we state what's modeled and
what isn't. HIL uses real hardware — results depend on it. Nothing invented.

See tasks T-601…T-607.
