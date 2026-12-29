use std::str::{self, Utf8Error};

use bootvine_service_manager::STARTING_MESSAGE;
use sdjournal::{EntryRef, Journal};

use crate::{
    journal_tail::{JournalReadError, current_boot_id},
    systemd_terms::{SystemdManagerStage, UnrecognisedManagerStage},
};

pub(crate) const WATCHING_MESSAGE: &str = "watching the boot";
const EARLIER_INITRD_PHASE_PREFIX: &str = "Initrd";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoggedVersion {
    Logged(String),
    Unlogged,
}

#[derive(Clone, Debug)]
pub struct BootvineRun {
    pub stage: SystemdManagerStage,
    pub version: LoggedVersion,
}

enum RunRecord {
    Started {
        process_id: String,
        version: String,
    },
    Watching {
        process_id: String,
        stage: SystemdManagerStage,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum RunRecordError {
    #[error("a run record has no {field}")]
    MissingField { field: &'static str },
    #[error("{field} of a run record is not UTF-8: {source}")]
    UnreadableField {
        field: &'static str,
        source: Utf8Error,
    },
    #[error("the stage of a run record: {0}")]
    Stage(#[from] UnrecognisedManagerStage),
}

fn field_text<'entry>(
    entry: &'entry EntryRef,
    field: &'static str,
) -> Result<&'entry str, RunRecordError> {
    let Some(field_bytes) = entry.get(field) else {
        return Err(RunRecordError::MissingField { field });
    };
    str::from_utf8(field_bytes).map_err(|source| RunRecordError::UnreadableField { field, source })
}

impl TryFrom<&EntryRef> for RunRecord {
    type Error = RunRecordError;

    fn try_from(entry: &EntryRef) -> Result<Self, RunRecordError> {
        let process_id = field_text(entry, "_PID")?.to_owned();
        if entry.get("MESSAGE") == Some(STARTING_MESSAGE.as_bytes()) {
            Ok(Self::Started {
                process_id,
                version: field_text(entry, "VERSION")?.to_owned(),
            })
        } else {
            let stage = match entry.get("STAGE") {
                Some(_) => field_text(entry, "STAGE")?.parse()?,
                None => earlier_release_stage(field_text(entry, "PHASE")?),
            };
            Ok(Self::Watching { process_id, stage })
        }
    }
}

fn earlier_release_stage(phase_label: &str) -> SystemdManagerStage {
    if phase_label.starts_with(EARLIER_INITRD_PHASE_PREFIX) {
        SystemdManagerStage::Initrd
    } else {
        SystemdManagerStage::Userspace
    }
}

fn version_started_by(run_records: &[RunRecord], watching_process: &str) -> LoggedVersion {
    run_records
        .iter()
        .find_map(|run_record| match run_record {
            RunRecord::Started {
                process_id,
                version,
            } if process_id == watching_process => Some(LoggedVersion::Logged(version.clone())),
            RunRecord::Started { .. } | RunRecord::Watching { .. } => None,
        })
        .unwrap_or(LoggedVersion::Unlogged)
}

fn watching_runs(run_records: &[RunRecord]) -> Vec<BootvineRun> {
    run_records
        .iter()
        .filter_map(|run_record| match run_record {
            RunRecord::Watching { process_id, stage } => Some(BootvineRun {
                stage: *stage,
                version: version_started_by(run_records, process_id),
            }),
            RunRecord::Started { .. } => None,
        })
        .collect()
}

pub fn this_boot_bootvine_runs() -> Result<Vec<BootvineRun>, JournalReadError> {
    let boot_id = current_boot_id()?;
    let journal = Journal::open_default()?;
    let mut query = journal.query();
    [STARTING_MESSAGE, WATCHING_MESSAGE]
        .iter()
        .for_each(|message| {
            query.or_group(|group| {
                group.match_exact("MESSAGE", message.as_bytes());
                group.match_exact("_BOOT_ID", boot_id.as_bytes());
            });
        });
    let run_records = query
        .iter()?
        .map(|entry| Ok(RunRecord::try_from(&entry?)?))
        .collect::<Result<Vec<_>, JournalReadError>>()?;
    Ok(watching_runs(&run_records))
}
