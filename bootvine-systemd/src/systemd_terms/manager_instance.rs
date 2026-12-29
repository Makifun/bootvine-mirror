use std::{
    fmt::{self, Display, Formatter},
    num::ParseIntError,
    str::FromStr,
};

use super::unit_name::UnitName;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct UserId(u32);

impl From<u32> for UserId {
    fn from(numeric_user: u32) -> Self {
        Self(numeric_user)
    }
}

impl FromStr for UserId {
    type Err = ParseIntError;

    fn from_str(written_user: &str) -> Result<Self, ParseIntError> {
        written_user.parse().map(Self)
    }
}

impl Display for UserId {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ManagerInstance {
    System,
    User(UserId),
}

impl ManagerInstance {
    #[must_use]
    pub fn unit_named(self, written_name: &str) -> BootvineUnitKey {
        BootvineUnitKey {
            manager: self,
            name: UnitName::from(written_name),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BootvineUnitKey {
    pub manager: ManagerInstance,
    pub name: UnitName,
}

impl Display for BootvineUnitKey {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.name.fmt(formatter)
    }
}
