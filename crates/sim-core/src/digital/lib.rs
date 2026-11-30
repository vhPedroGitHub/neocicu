//! Deterministic four-state digital event kernel.
//!
//! Time is integer picoseconds. Logic inputs convert `Z` to `X` (and emit a
//! diagnostic); resolution itself preserves `Z`. Optional timing monitors
//! check resolved data transitions around a known rising clock edge.

use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u32);
    };
}
id_type!(DigitalNetId);
id_type!(DriverId);
id_type!(ProcessId);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Stamp {
    pub time_ps: u64,
    pub delta: u32,
}
impl Stamp {
    pub fn next_delta(self) -> Result<Self, DigitalError> {
        Ok(Self {
            time_ps: self.time_ps,
            delta: self
                .delta
                .checked_add(1)
                .ok_or(DigitalError::TimeOverflow)?,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Logic {
    Zero,
    One,
    X,
    Z,
}

impl Logic {
    fn input(self) -> Self {
        if self == Self::Z {
            Self::X
        } else {
            self
        }
    }
    pub fn invert(self) -> Self {
        match self.input() {
            Self::Zero => Self::One,
            Self::One => Self::Zero,
            _ => Self::X,
        }
    }
    pub fn and(self, rhs: Self) -> Self {
        let (a, b) = (self.input(), rhs.input());
        if a == Self::Zero || b == Self::Zero {
            Self::Zero
        } else if a == Self::One && b == Self::One {
            Self::One
        } else {
            Self::X
        }
    }
    pub fn or(self, rhs: Self) -> Self {
        let (a, b) = (self.input(), rhs.input());
        if a == Self::One || b == Self::One {
            Self::One
        } else if a == Self::Zero && b == Self::Zero {
            Self::Zero
        } else {
            Self::X
        }
    }
    pub fn xor(self, rhs: Self) -> Self {
        match (self.input(), rhs.input()) {
            (Self::Zero, Self::Zero) | (Self::One, Self::One) => Self::Zero,
            (Self::Zero, Self::One) | (Self::One, Self::Zero) => Self::One,
            _ => Self::X,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Strength {
    Off,
    Weak,
    Strong,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Drive {
    pub value: Logic,
    pub strength: Strength,
}

impl Drive {
    pub const Z: Self = Self {
        value: Logic::Z,
        strength: Strength::Off,
    };
    pub const fn new(value: Logic, strength: Strength) -> Self {
        Self { value, strength }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gate {
    Buf,
    Not,
    And,
    Or,
    Xor,
    Mux2,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriverSpec {
    pub id: DriverId,
    pub net: DigitalNetId,
    pub initial: Drive,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessSpec {
    pub id: ProcessId,
    pub gate: Gate,
    pub inputs: Vec<DigitalNetId>,
    pub output: DriverId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stimulus {
    pub time_ps: u64,
    pub order: u32,
    pub driver: DriverId,
    pub drive: Drive,
}

/// Timing constraints for a resolved data net and a rising-edge clock.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimingCheck {
    pub data: DigitalNetId,
    pub clock: DigitalNetId,
    pub setup_ps: u64,
    pub hold_ps: u64,
}

#[derive(Debug, Clone, Copy)]
struct TimingMonitor {
    check: TimingCheck,
    last_data_change: Option<u64>,
    last_clock_edge: Option<u64>,
}

#[derive(Debug, Clone, Copy)]
struct GateDelay {
    delay_ps: u64,
    pending: Option<(u64, Drive)>,
}

enum GateUpdate {
    Immediate(DriverId, Drive),
    Delayed(ProcessId, Option<(u64, Drive)>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiagnosticKind {
    Contention,
    ZInput,
    OscillationLimit,
    SetupViolation { clock: DigitalNetId },
    HoldViolation { clock: DigitalNetId },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub kind: DiagnosticKind,
    pub stamp: Stamp,
    pub net: Option<DigitalNetId>,
    pub process: Option<ProcessId>,
    pub drivers: Vec<DriverId>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub stamp: Stamp,
    pub nets: BTreeMap<DigitalNetId, Logic>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunReport {
    pub snapshots: Vec<Snapshot>,
    pub diagnostics: Vec<Diagnostic>,
    pub operations: u64,
    pub now_ps: u64,
    pub status: RunStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunStatus {
    Complete,
    BudgetExhausted,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub max_delta_iterations: u32,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_delta_iterations: 10_000,
        }
    }
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum DigitalError {
    #[error("duplicate net id {0:?}")]
    DuplicateNet(DigitalNetId),
    #[error("duplicate driver id {0:?}")]
    DuplicateDriver(DriverId),
    #[error("duplicate process id {0:?}")]
    DuplicateProcess(ProcessId),
    #[error("unknown net id {0:?}")]
    UnknownNet(DigitalNetId),
    #[error("unknown driver id {0:?}")]
    UnknownDriver(DriverId),
    #[error("unknown process id {0:?}")]
    UnknownProcess(ProcessId),
    #[error("gate delays must be configured before the first run")]
    GateDelayAfterStart,
    #[error("timing checks must be configured before the first run")]
    TimingCheckAfterStart,
    #[error("driver {driver:?} has more than one owner")]
    MultipleDriverOwners { driver: DriverId },
    #[error("process {process:?} has an invalid input/output arity")]
    InvalidArity { process: ProcessId },
    #[error("event at {event} ps is earlier than current time {now} ps")]
    PastEvent { event: u64, now: u64 },
    #[error("duplicate stimulus order {order} at {time} ps")]
    DuplicateStimulus { time: u64, order: u32 },
    #[error("driver {0:?} is owned by a process and cannot receive external stimuli")]
    ProcessOwnedDriver(DriverId),
    #[error("time or delta arithmetic overflow")]
    TimeOverflow,
    #[error("strict mode: oscillation detected at {0:?}")]
    Oscillation(Stamp),
}

#[derive(Debug, Clone)]
pub struct DigitalKernel {
    nets: BTreeMap<DigitalNetId, Logic>,
    drivers: BTreeMap<DriverId, (DigitalNetId, Drive)>,
    drivers_by_net: BTreeMap<DigitalNetId, Vec<DriverId>>,
    processes: BTreeMap<ProcessId, ProcessSpec>,
    process_owned_drivers: BTreeSet<DriverId>,
    dependents: BTreeMap<DigitalNetId, Vec<ProcessId>>,
    stimuli: BTreeMap<(u64, u32), Stimulus>,
    gate_delays: BTreeMap<ProcessId, GateDelay>,
    delayed_events: BTreeSet<(u64, ProcessId)>,
    timing_monitors: Vec<TimingMonitor>,
    now_ps: u64,
    limits: Limits,
    strict: bool,
    initialized: bool,
    pending_ready: BTreeSet<ProcessId>,
    pending_time_ps: Option<u64>,
    pending_delta: u32,
}

impl DigitalKernel {
    pub fn new(
        net_ids: impl IntoIterator<Item = DigitalNetId>,
        drivers: Vec<DriverSpec>,
        processes: Vec<ProcessSpec>,
    ) -> Result<Self, DigitalError> {
        let mut nets = BTreeMap::new();
        for net in net_ids {
            if nets.insert(net, Logic::Z).is_some() {
                return Err(DigitalError::DuplicateNet(net));
            }
        }
        let mut driver_map = BTreeMap::new();
        let mut drivers_by_net: BTreeMap<DigitalNetId, Vec<DriverId>> =
            nets.keys().map(|n| (*n, Vec::new())).collect();
        for d in drivers {
            if !nets.contains_key(&d.net) {
                return Err(DigitalError::UnknownNet(d.net));
            }
            drivers_by_net.get_mut(&d.net).unwrap().push(d.id);
            if driver_map.insert(d.id, (d.net, d.initial)).is_some() {
                return Err(DigitalError::DuplicateDriver(d.id));
            }
        }
        for ids in drivers_by_net.values_mut() {
            ids.sort();
        }
        let mut proc_map = BTreeMap::new();
        let mut owners = BTreeSet::new();
        let mut dependents: BTreeMap<_, Vec<_>> = nets.keys().map(|n| (*n, Vec::new())).collect();
        for p in processes {
            let need = match p.gate {
                Gate::Buf | Gate::Not => 1,
                Gate::And | Gate::Or | Gate::Xor => 2,
                Gate::Mux2 => 3,
            };
            if p.inputs.len() != need {
                return Err(DigitalError::InvalidArity { process: p.id });
            }
            let Some((_, initial)) = driver_map.get(&p.output) else {
                return Err(DigitalError::UnknownDriver(p.output));
            };
            if initial.strength == Strength::Off {
                return Err(DigitalError::MultipleDriverOwners { driver: p.output });
            }
            if !owners.insert(p.output) {
                return Err(DigitalError::MultipleDriverOwners { driver: p.output });
            }
            for input in &p.inputs {
                let Some(users) = dependents.get_mut(input) else {
                    return Err(DigitalError::UnknownNet(*input));
                };
                users.push(p.id);
            }
            if proc_map.insert(p.id, p.clone()).is_some() {
                return Err(DigitalError::DuplicateProcess(p.id));
            }
        }
        // Stable adjacency is explicitly caller-independent and ID ordered.
        for ids in dependents.values_mut() {
            ids.sort();
            ids.dedup();
        }
        let mut kernel = Self {
            nets,
            drivers: driver_map,
            drivers_by_net,
            processes: proc_map,
            process_owned_drivers: owners,
            dependents,
            stimuli: BTreeMap::new(),
            gate_delays: BTreeMap::new(),
            delayed_events: BTreeSet::new(),
            timing_monitors: Vec::new(),
            now_ps: 0,
            limits: Limits::default(),
            strict: false,
            initialized: false,
            pending_ready: BTreeSet::new(),
            pending_time_ps: None,
            pending_delta: 0,
        };
        kernel.resolve_nets(
            Stamp {
                time_ps: 0,
                delta: 0,
            },
            &mut Vec::new(),
            None,
        );
        Ok(kernel)
    }

    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
    }
    pub fn set_strict(&mut self, strict: bool) {
        self.strict = strict;
    }
    pub fn now_ps(&self) -> u64 {
        self.now_ps
    }
    pub fn value(&self, net: DigitalNetId) -> Result<Logic, DigitalError> {
        self.nets
            .get(&net)
            .copied()
            .ok_or(DigitalError::UnknownNet(net))
    }
    pub fn next_time_ps(&self) -> Option<u64> {
        self.stimuli
            .keys()
            .next()
            .map(|key| key.0)
            .into_iter()
            .chain(self.delayed_events.first().map(|key| key.0))
            .min()
    }

    /// Set a gate's fixed inertial propagation delay before the first run.
    ///
    /// Zero selects delta-cycle propagation. With a positive delay, an
    /// output candidate must persist until its scheduled delivery. An input
    /// transition at the delivery timestamp is resolved in the same batch
    /// as the pending output, before the gate is evaluated again.
    pub fn set_gate_delay(
        &mut self,
        process: ProcessId,
        delay_ps: u64,
    ) -> Result<(), DigitalError> {
        if self.initialized {
            return Err(DigitalError::GateDelayAfterStart);
        }
        if !self.processes.contains_key(&process) {
            return Err(DigitalError::UnknownProcess(process));
        }
        if delay_ps == 0 {
            self.gate_delays.remove(&process);
        } else {
            self.gate_delays.insert(
                process,
                GateDelay {
                    delay_ps,
                    pending: None,
                },
            );
        }
        Ok(())
    }

    /// Register a diagnostic-only check before the first run.
    ///
    /// A window of zero disables that constraint. A data transition exactly
    /// at the positive window boundary is valid. Simultaneous resolved writes
    /// are one batch, so a data change in the edge's batch violates both
    /// positive windows.
    pub fn add_timing_check(&mut self, check: TimingCheck) -> Result<(), DigitalError> {
        if self.initialized {
            return Err(DigitalError::TimingCheckAfterStart);
        }
        self.value(check.data)?;
        self.value(check.clock)?;
        self.timing_monitors.push(TimingMonitor {
            check,
            last_data_change: None,
            last_clock_edge: None,
        });
        Ok(())
    }

    pub fn schedule(&mut self, event: Stimulus) -> Result<(), DigitalError> {
        if !self.drivers.contains_key(&event.driver) {
            return Err(DigitalError::UnknownDriver(event.driver));
        }
        if self.process_owned_drivers.contains(&event.driver) {
            return Err(DigitalError::ProcessOwnedDriver(event.driver));
        }
        if event.time_ps < self.now_ps {
            return Err(DigitalError::PastEvent {
                event: event.time_ps,
                now: self.now_ps,
            });
        }
        if self.stimuli.contains_key(&(event.time_ps, event.order)) {
            // Input order IDs are unique within a timestamp.
            return Err(DigitalError::DuplicateStimulus {
                time: event.time_ps,
                order: event.order,
            });
        }
        self.stimuli.insert((event.time_ps, event.order), event);
        Ok(())
    }

    /// Initialize all combinational processes, then run events through `until_ps`.
    ///
    /// If the work budget is reached while acyclic work remains, the report has
    /// `BudgetExhausted` status and the pending wave is retained for a later call.
    pub fn run_until(&mut self, until_ps: u64) -> Result<RunReport, DigitalError> {
        if until_ps < self.now_ps {
            return Err(DigitalError::PastEvent {
                event: until_ps,
                now: self.now_ps,
            });
        }
        let (mut snapshots, mut diagnostics, mut operations) = (Vec::new(), Vec::new(), 0u64);
        if !self.initialized {
            self.initialized = true;
            self.pending_time_ps = Some(0);
            self.pending_delta = 0;
            self.pending_ready.extend(self.processes.keys().copied());
            self.now_ps = 0;
            if self.next_time_ps() == Some(0) {
                self.commit_timestamp(0, &mut diagnostics, &mut operations);
            }
            snapshots.push(self.snapshot(Stamp {
                time_ps: 0,
                delta: 0,
            }));
            let mut waves_used = 0;
            if self.settle_pending(
                &mut waves_used,
                &mut snapshots,
                &mut diagnostics,
                &mut operations,
            )? == RunStatus::BudgetExhausted
            {
                return Ok(self.report(
                    snapshots,
                    diagnostics,
                    operations,
                    RunStatus::BudgetExhausted,
                ));
            }
        }

        if !self.pending_ready.is_empty() {
            let mut waves_used = 0;
            if self.settle_pending(
                &mut waves_used,
                &mut snapshots,
                &mut diagnostics,
                &mut operations,
            )? == RunStatus::BudgetExhausted
            {
                return Ok(self.report(
                    snapshots,
                    diagnostics,
                    operations,
                    RunStatus::BudgetExhausted,
                ));
            }
        }

        while let Some(time) = self.next_time_ps() {
            if time > until_ps {
                break;
            }
            self.now_ps = time;
            let changed = self.commit_timestamp(time, &mut diagnostics, &mut operations);
            snapshots.push(self.snapshot(Stamp {
                time_ps: time,
                delta: 0,
            }));
            for net in changed {
                if let Some(ids) = self.dependents.get(&net) {
                    self.pending_ready.extend(ids.iter().copied());
                }
            }
            self.pending_time_ps = Some(time);
            self.pending_delta = 0;
            let mut waves_used = 0;
            if self.settle_pending(
                &mut waves_used,
                &mut snapshots,
                &mut diagnostics,
                &mut operations,
            )? == RunStatus::BudgetExhausted
            {
                return Ok(self.report(
                    snapshots,
                    diagnostics,
                    operations,
                    RunStatus::BudgetExhausted,
                ));
            }
        }
        self.now_ps = until_ps;
        Ok(self.report(snapshots, diagnostics, operations, RunStatus::Complete))
    }

    fn commit_timestamp(
        &mut self,
        time: u64,
        diagnostics: &mut Vec<Diagnostic>,
        operations: &mut u64,
    ) -> Vec<DigitalNetId> {
        // External writes and due gate outputs commit before resolving any net.
        let mut touched = BTreeSet::new();
        while let Some(&(event_time, order)) = self.stimuli.keys().next() {
            if event_time != time {
                break;
            }
            let event = self.stimuli.remove(&(event_time, order)).unwrap();
            let (net, drive) = self.drivers.get_mut(&event.driver).unwrap();
            touched.insert(*net);
            *drive = event.drive;
            *operations += 1;
        }
        while let Some(&(event_time, process)) = self.delayed_events.first() {
            if event_time != time {
                break;
            }
            self.delayed_events.pop_first();
            let (_, pending_drive) = self
                .gate_delays
                .get_mut(&process)
                .unwrap()
                .pending
                .take()
                .unwrap();
            let (net, drive) = self
                .drivers
                .get_mut(&self.processes[&process].output)
                .unwrap();
            touched.insert(*net);
            *drive = pending_drive;
            *operations += 1;
        }
        self.resolve_nets(
            Stamp {
                time_ps: time,
                delta: 0,
            },
            diagnostics,
            Some(&touched),
        )
    }

    fn report(
        &self,
        snapshots: Vec<Snapshot>,
        diagnostics: Vec<Diagnostic>,
        operations: u64,
        status: RunStatus,
    ) -> RunReport {
        RunReport {
            snapshots,
            diagnostics,
            operations,
            now_ps: self.now_ps,
            status,
        }
    }

    fn settle_pending(
        &mut self,
        waves_used: &mut u32,
        snapshots: &mut Vec<Snapshot>,
        diagnostics: &mut Vec<Diagnostic>,
        operations: &mut u64,
    ) -> Result<RunStatus, DigitalError> {
        let mut frozen = BTreeSet::new();
        while !self.pending_ready.is_empty() {
            let time = self.pending_time_ps.unwrap_or(self.now_ps);
            if *waves_used >= self.limits.max_delta_iterations {
                let cyclic: BTreeSet<_> = self
                    .cyclic_processes()
                    .intersection(&self.pending_ready)
                    .copied()
                    .collect();
                if cyclic.is_empty() {
                    return Ok(RunStatus::BudgetExhausted);
                }
                let stamp = Stamp {
                    time_ps: time,
                    delta: self.pending_delta,
                };
                if self.strict {
                    return Err(DigitalError::Oscillation(stamp));
                }
                let nets: BTreeSet<_> = cyclic
                    .iter()
                    .map(|id| self.drivers[&self.processes[id].output].0)
                    .collect();
                for id in &cyclic {
                    let driver = self.processes[id].output;
                    self.drivers.get_mut(&driver).unwrap().1 =
                        Drive::new(Logic::X, Strength::Strong);
                }
                let changed: Vec<_> = nets
                    .iter()
                    .copied()
                    .filter(|net| self.nets.insert(*net, Logic::X) != Some(Logic::X))
                    .collect();
                self.check_timing(stamp, &changed, &[], diagnostics);
                self.pending_ready.retain(|id| !cyclic.contains(id));
                for net in &nets {
                    if let Some(ids) = self.dependents.get(net) {
                        self.pending_ready
                            .extend(ids.iter().filter(|id| !cyclic.contains(id)).copied());
                    }
                }
                frozen.extend(cyclic.iter().copied());
                diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::OscillationLimit,
                    stamp,
                    net: nets.first().copied(),
                    process: cyclic.first().copied(),
                    drivers: cyclic.iter().map(|id| self.processes[id].output).collect(),
                });
                snapshots.push(self.snapshot(stamp));
                if self.pending_ready.is_empty() {
                    return Ok(RunStatus::Complete);
                }
                return Ok(RunStatus::BudgetExhausted);
            }
            let stamp = Stamp {
                time_ps: time,
                delta: self.pending_delta,
            }
            .next_delta()?;
            let mut updates = Vec::new();
            for &id in &self.pending_ready {
                if frozen.contains(&id) {
                    continue;
                }
                let p = &self.processes[&id];
                let values: Vec<_> = p.inputs.iter().map(|n| self.nets[n]).collect();
                for (input, value) in p.inputs.iter().zip(&values) {
                    if *value == Logic::Z {
                        diagnostics.push(Diagnostic {
                            kind: DiagnosticKind::ZInput,
                            stamp,
                            net: Some(*input),
                            process: Some(id),
                            drivers: Vec::new(),
                        });
                    }
                }
                let drive = Drive::new(eval(p.gate, &values), Strength::Strong);
                if let Some(delay) = self.gate_delays.get(&id) {
                    if !delay.pending.is_some_and(|(_, pending)| pending == drive) {
                        let pending = if self.drivers[&p.output].1 == drive {
                            None
                        } else {
                            let deadline = time
                                .checked_add(delay.delay_ps)
                                .ok_or(DigitalError::TimeOverflow)?;
                            Some((deadline, drive))
                        };
                        updates.push(GateUpdate::Delayed(id, pending));
                    }
                } else {
                    updates.push(GateUpdate::Immediate(p.output, drive));
                }
                *operations += 1;
            }
            self.pending_delta = stamp.delta;
            self.pending_ready.clear();
            let mut touched = BTreeSet::new();
            for update in updates {
                match update {
                    GateUpdate::Immediate(driver, drive) => {
                        let (net, current) = self.drivers.get_mut(&driver).unwrap();
                        touched.insert(*net);
                        *current = drive;
                    }
                    GateUpdate::Delayed(process, pending) => {
                        let delay = self.gate_delays.get_mut(&process).unwrap();
                        if let Some((deadline, _)) = delay.pending {
                            self.delayed_events.remove(&(deadline, process));
                        }
                        delay.pending = pending;
                        if let Some((deadline, _)) = pending {
                            self.delayed_events.insert((deadline, process));
                        }
                    }
                }
            }
            let changed = self.resolve_nets(stamp, diagnostics, Some(&touched));
            snapshots.push(self.snapshot(stamp));
            for net in changed {
                if let Some(ids) = self.dependents.get(&net) {
                    self.pending_ready
                        .extend(ids.iter().copied().filter(|id| !frozen.contains(id)));
                }
            }
            *waves_used += 1;
        }
        self.pending_time_ps = None;
        self.pending_delta = 0;
        Ok(RunStatus::Complete)
    }

    fn snapshot(&self, stamp: Stamp) -> Snapshot {
        Snapshot {
            stamp,
            nets: self.nets.clone(),
        }
    }

    fn resolve_nets(
        &mut self,
        stamp: Stamp,
        diagnostics: &mut Vec<Diagnostic>,
        selected: Option<&BTreeSet<DigitalNetId>>,
    ) -> Vec<DigitalNetId> {
        let nets: Vec<_> = selected
            .map(|set| set.iter().copied().collect())
            .unwrap_or_else(|| self.nets.keys().copied().collect());
        let mut changed = Vec::new();
        let mut rising = Vec::new();
        for net in nets {
            let Some(value) = self.nets.get_mut(&net) else {
                continue;
            };
            let old = *value;
            let drives: Vec<_> = self.drivers_by_net[&net]
                .iter()
                .map(|id| (*id, self.drivers[id].1))
                .collect();
            *value = resolve(&drives);
            let active: Vec<_> = drives
                .iter()
                .filter(|(_, d)| d.strength != Strength::Off && d.value != Logic::Z)
                .collect();
            let conflicting = active.iter().any(|(_, a)| {
                active.iter().any(|(_, b)| {
                    a.strength == b.strength
                        && a.value != b.value
                        && a.value != Logic::X
                        && b.value != Logic::X
                })
            });
            if conflicting {
                diagnostics.push(Diagnostic {
                    kind: DiagnosticKind::Contention,
                    stamp,
                    net: Some(net),
                    process: None,
                    drivers: active.iter().map(|(id, _)| *id).collect(),
                });
            }
            if old != *value {
                changed.push(net);
                if !self.timing_monitors.is_empty() && old == Logic::Zero && *value == Logic::One {
                    rising.push(net);
                }
            }
        }
        self.check_timing(stamp, &changed, &rising, diagnostics);
        changed
    }

    fn check_timing(
        &mut self,
        stamp: Stamp,
        changed: &[DigitalNetId],
        rising: &[DigitalNetId],
        diagnostics: &mut Vec<Diagnostic>,
    ) {
        let now = stamp.time_ps;
        // Resolution visits nets in ID order, including the oscillation fallback.
        for monitor in &mut self.timing_monitors {
            let TimingCheck {
                data,
                clock,
                setup_ps,
                hold_ps,
            } = monitor.check;
            let clock_rises = rising.binary_search(&clock).is_ok();
            if changed.binary_search(&data).is_ok() {
                let edge = if clock_rises {
                    Some(now)
                } else {
                    monitor.last_clock_edge
                };
                if edge.is_some_and(|edge| now - edge < hold_ps) {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::HoldViolation { clock },
                        stamp,
                        net: Some(data),
                        process: None,
                        drivers: Vec::new(),
                    });
                }
                monitor.last_data_change = Some(now);
            }
            if clock_rises {
                if monitor
                    .last_data_change
                    .is_some_and(|change| now - change < setup_ps)
                {
                    diagnostics.push(Diagnostic {
                        kind: DiagnosticKind::SetupViolation { clock },
                        stamp,
                        net: Some(data),
                        process: None,
                        drivers: Vec::new(),
                    });
                }
                monitor.last_clock_edge = Some(now);
            }
        }
    }

    fn cyclic_processes(&self) -> BTreeSet<ProcessId> {
        // Reachability-based SCC membership; intentionally used only at exhaustion.
        let mut graph: BTreeMap<ProcessId, BTreeSet<ProcessId>> = BTreeMap::new();
        for p in self.processes.values() {
            for input in &p.inputs {
                if let Some((_, _)) = self.drivers.get(&p.output) {
                    for q in self.processes.values() {
                        if !self.gate_delays.contains_key(&q.id)
                            && self.drivers[&q.output].0 == *input
                        {
                            graph.entry(p.id).or_default().insert(q.id);
                        }
                    }
                }
            }
        }
        let mut cyclic = BTreeSet::new();
        for start in graph.keys().copied() {
            let mut stack: Vec<_> = graph.get(&start).into_iter().flatten().copied().collect();
            let mut seen = BTreeSet::new();
            while let Some(node) = stack.pop() {
                if node == start {
                    cyclic.insert(start);
                    break;
                }
                if seen.insert(node) {
                    stack.extend(graph.get(&node).into_iter().flatten().copied());
                }
            }
        }
        cyclic
    }
}

fn eval(gate: Gate, v: &[Logic]) -> Logic {
    match gate {
        Gate::Buf => v[0].input(),
        Gate::Not => v[0].invert(),
        Gate::And => v[0].and(v[1]),
        Gate::Or => v[0].or(v[1]),
        Gate::Xor => v[0].xor(v[1]),
        Gate::Mux2 => match v[0].input() {
            Logic::Zero => v[1].input(),
            Logic::One => v[2].input(),
            _ if v[1].input() == v[2].input()
                && matches!(v[1].input(), Logic::Zero | Logic::One) =>
            {
                v[1]
            }
            _ => Logic::X,
        },
    }
}

fn resolve(drives: &[(DriverId, Drive)]) -> Logic {
    let active: Vec<_> = drives
        .iter()
        .filter(|(_, d)| d.strength != Strength::Off && d.value != Logic::Z)
        .collect();
    let Some(max) = active.iter().map(|(_, d)| d.strength).max() else {
        return Logic::Z;
    };
    let strongest: Vec<_> = active
        .iter()
        .filter(|(_, d)| d.strength == max)
        .map(|(_, d)| d.value)
        .collect();
    if strongest.contains(&Logic::X)
        || (strongest.contains(&Logic::Zero) && strongest.contains(&Logic::One))
    {
        Logic::X
    } else {
        strongest[0]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn four_state_logic_tables_and_strength_resolution() {
        use Logic::*;
        let all = [Zero, One, X, Z];
        let and = [
            [Zero, Zero, Zero, Zero],
            [Zero, One, X, X],
            [Zero, X, X, X],
            [Zero, X, X, X],
        ];
        for (i, a) in all.iter().enumerate() {
            for (j, b) in all.iter().enumerate() {
                assert_eq!(a.and(*b), and[i][j]);
                assert_eq!(a.and(*b), b.and(*a));
            }
        }
        assert_eq!(Zero.or(X), X);
        assert_eq!(One.xor(Zero), One);
        assert_eq!(Z.invert(), X);
        assert_eq!(
            resolve(&[
                (DriverId(0), Drive::new(One, Strength::Strong)),
                (DriverId(1), Drive::new(Zero, Strength::Weak))
            ]),
            One
        );
        assert_eq!(
            resolve(&[
                (DriverId(0), Drive::new(One, Strength::Strong)),
                (DriverId(1), Drive::new(Zero, Strength::Strong))
            ]),
            X
        );
    }
}
