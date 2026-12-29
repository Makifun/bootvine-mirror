#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct JobId(u32);

impl From<u32> for JobId {
    fn from(issued_number: u32) -> Self {
        Self(issued_number)
    }
}

impl From<JobId> for u32 {
    fn from(job: JobId) -> Self {
        job.0
    }
}
