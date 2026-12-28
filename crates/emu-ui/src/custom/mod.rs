//! Custom systems, UI side (design 8.0 §2.5, ADR 0025): the filter of the « add » view, the machines a core offers,
//! the definition written from a `.info` and a probe, and the probe itself.

mod addability;
mod draft;
mod machine;
mod probe;
pub(crate) mod transfer;

pub use self::addability::{AddWarning, Addability, addability, addability_with};
pub(crate) use self::addability::{ProposedNature, Support, proposed_nature};
pub(crate) use self::draft::{AddRow, Machine, MachineState, add_rows, drafts_for};
pub(crate) use self::machine::{
    machine_input, machine_of, machine_options, machine_ports, machines_added_for,
    missing_required, pretested, row_pretested, shared_options,
};
pub(crate) use self::probe::{ProbeFailure, probe_core, probe_outcome};
