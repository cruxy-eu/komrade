//! The machines that are being added: known already, and not paired yet.

use std::collections::HashMap;

use komrade_kernel::MachineName;

use crate::{MachineEntry, MachineId};

/// One attempt to add a machine.
#[derive(Debug, Clone)]
pub(crate) struct AttemptId {
    number: u64,
    machine: MachineId,
    name: MachineName,
}

impl AttemptId {
    pub(crate) fn machine(&self) -> MachineId {
        self.machine
    }

    /// What the machine was to be called.
    pub(crate) fn name(&self) -> &MachineName {
        &self.name
    }
}

/// The attempts that have not ended, and what is to be known again when they fail.
///
/// Attempts to add one machine may overlap, and whatever they do not own may change meanwhile: a machine that is
/// removed stays removed, and whether it may connect here is never an attempt's to change.
#[derive(Debug, Clone, Default)]
pub(crate) struct Attempts {
    last: u64,
    open: HashMap<MachineId, OpenAttempts>,
}

/// The attempts to add one machine.
#[derive(Debug, Clone)]
struct OpenAttempts {
    /// The machine as it is known without them.
    settled: Option<MachineEntry>,
    /// What each of them made of it, the newest last. Never empty.
    made: Vec<(u64, MachineEntry)>,
}

impl Attempts {
    /// An attempt starts that made `entry` of a machine that was known as `before`.
    pub(crate) fn start(&mut self, entry: MachineEntry, before: Option<MachineEntry>) -> AttemptId {
        self.last += 1;
        let attempt = AttemptId {
            number: self.last,
            machine: entry.id,
            name: entry.name.clone(),
        };
        self.open
            .entry(entry.id)
            .or_insert(OpenAttempts {
                settled: before,
                made: Vec::new(),
            })
            .made
            .push((self.last, entry));
        attempt
    }

    /// The machine paired. Older attempts have nothing left to take back.
    pub(crate) fn keep(&mut self, attempt: &AttemptId) {
        let Some(open) = self.open.get_mut(&attempt.machine) else {
            return;
        };
        let Some(at) = open.position(attempt) else {
            return;
        };
        let (_, made) = open.made.drain(..=at).next_back().expect("it holds `at`");
        open.settled = Some(made);
        self.close(attempt.machine);
    }

    /// The machine did not pair. When this attempt is the newest one, what it made of the machine in `machines` goes
    /// back to what it was before.
    pub(crate) fn undo(&mut self, attempt: &AttemptId, machines: &mut Vec<MachineEntry>) {
        let Some(open) = self.open.get_mut(&attempt.machine) else {
            return;
        };
        let Some(at) = open.position(attempt) else {
            return;
        };
        let is_newest = at + 1 == open.made.len();
        let (_, made) = open.made.remove(at);
        if is_newest {
            let before = open.made.last().map(|(_, entry)| entry);
            take_back(&made, before.or(open.settled.as_ref()), machines);
        }
        self.close(attempt.machine);
    }

    /// `machine` was removed, so no attempt that is open has anything to take back.
    pub(crate) fn forget(&mut self, machine: MachineId) {
        self.open.remove(&machine);
    }

    fn close(&mut self, machine: MachineId) {
        if self
            .open
            .get(&machine)
            .is_some_and(|open| open.made.is_empty())
        {
            self.open.remove(&machine);
        }
    }
}

impl OpenAttempts {
    fn position(&self, attempt: &AttemptId) -> Option<usize> {
        self.made
            .iter()
            .position(|(number, _)| *number == attempt.number)
    }
}

/// Makes of the machine in `machines` what it was `before`, where it still is as an attempt `made` it. Whether it may
/// connect here stays as it is now.
fn take_back(made: &MachineEntry, before: Option<&MachineEntry>, machines: &mut Vec<MachineEntry>) {
    let Some(at) = machines.iter().position(|m| m.id == made.id) else {
        return;
    };
    let Some(before) = before else {
        machines[at].outbound = false;
        if !machines[at].inbound {
            machines.remove(at);
        }
        return;
    };
    let is_free = !machines
        .iter()
        .any(|m| m.id != made.id && m.name == before.name);
    let machine = &mut machines[at];
    if machine.name == made.name && is_free {
        machine.name = before.name.clone();
    }
    if machine.relay_url == made.relay_url {
        machine.relay_url = before.relay_url.clone();
    }
    machine.outbound = before.outbound;
}
