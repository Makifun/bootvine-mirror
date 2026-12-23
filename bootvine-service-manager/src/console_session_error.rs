use std::{env::VarError, io};

use toml::{de::Error as RecordParseError, ser::Error as RecordWriteError};

#[derive(Debug, thiserror::Error)]
pub enum ConsoleSessionError {
    #[error("console: {0}")]
    Console(#[from] io::Error),
    #[error("reading SERVICE_RESULT: {0}")]
    ServiceResult(#[from] VarError),
    #[error("writing the finished phases for the following viewer: {0}")]
    PhaseRecordWrite(#[from] RecordWriteError),
    #[error("reading the finished phases of the earlier viewer: {0}")]
    PhaseRecordRead(#[from] RecordParseError),
}
