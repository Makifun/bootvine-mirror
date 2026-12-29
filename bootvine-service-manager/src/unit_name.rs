use std::{
    cmp::Ordering,
    fmt::{self, Display, Formatter},
    iter::once,
};

use crate::unit_facts::UnitKind;

const INSTANCE_SEPARATOR: &str = "@";
const SUFFIX_SEPARATOR: &str = ".";

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum UnitName {
    Plain {
        prefix: String,
        kind: UnitKind,
    },
    Instance {
        template: String,
        instance: String,
        kind: UnitKind,
    },
}

impl UnitName {
    #[must_use]
    pub fn kind(&self) -> UnitKind {
        match self {
            Self::Plain { kind, .. } | Self::Instance { kind, .. } => *kind,
        }
    }

    fn parts_before_suffix(&self) -> impl Iterator<Item = &str> {
        let (stem, instance_parts) = match self {
            Self::Plain { prefix, .. } => (prefix.as_str(), ["", ""]),
            Self::Instance {
                template, instance, ..
            } => (template.as_str(), [INSTANCE_SEPARATOR, instance.as_str()]),
        };
        once(stem).chain(instance_parts)
    }

    fn written_parts(&self) -> impl Iterator<Item = &str> {
        let suffix_parts = match self.kind().suffix() {
            Some(suffix) => [SUFFIX_SEPARATOR, suffix],
            None => ["", ""],
        };
        self.parts_before_suffix().chain(suffix_parts)
    }

    #[must_use]
    pub fn without_suffix(&self) -> String {
        self.parts_before_suffix().collect()
    }

    #[must_use]
    pub fn short_label(&self) -> String {
        match self.kind() {
            UnitKind::Target | UnitKind::Other => self.to_string(),
            UnitKind::Service
            | UnitKind::Socket
            | UnitKind::Mount
            | UnitKind::Automount
            | UnitKind::Device
            | UnitKind::Swap
            | UnitKind::Path
            | UnitKind::Timer
            | UnitKind::Slice
            | UnitKind::Scope => self.without_suffix(),
        }
    }
}

impl From<&str> for UnitName {
    fn from(unit_name: &str) -> Self {
        let kind = UnitKind::from(unit_name);
        let Some((stem, _)) = unit_name
            .rsplit_once(SUFFIX_SEPARATOR)
            .filter(|_| kind != UnitKind::Other)
        else {
            return Self::Plain {
                prefix: unit_name.to_owned(),
                kind,
            };
        };
        match stem.split_once(INSTANCE_SEPARATOR) {
            Some((template, instance)) => Self::Instance {
                template: template.to_owned(),
                instance: instance.to_owned(),
                kind,
            },
            None => Self::Plain {
                prefix: stem.to_owned(),
                kind,
            },
        }
    }
}

impl From<String> for UnitName {
    fn from(unit_name: String) -> Self {
        Self::from(unit_name.as_str())
    }
}

impl Display for UnitName {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        self.written_parts()
            .try_for_each(|part| formatter.write_str(part))
    }
}

impl Ord for UnitName {
    fn cmp(&self, other: &Self) -> Ordering {
        self.written_parts()
            .flat_map(str::bytes)
            .cmp(other.written_parts().flat_map(str::bytes))
    }
}

impl PartialOrd for UnitName {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_splits_into_prefix_instance_and_suffix() {
        assert_eq!(
            UnitName::from("user@1000.service"),
            UnitName::Instance {
                template: "user".to_owned(),
                instance: "1000".to_owned(),
                kind: UnitKind::Service,
            }
        );
        assert_eq!(
            UnitName::from("docker.socket"),
            UnitName::Plain {
                prefix: "docker".to_owned(),
                kind: UnitKind::Socket,
            }
        );
    }

    #[test]
    fn a_name_without_a_known_suffix_is_kept_whole() {
        let openrc_service = UnitName::from("net.eth0");
        assert_eq!(openrc_service.kind(), UnitKind::Other);
        assert_eq!(openrc_service.to_string(), "net.eth0");
        assert_eq!(UnitName::from("sshd").to_string(), "sshd");
    }

    #[test]
    fn every_name_is_written_back_as_it_was_read() {
        [
            "user@1000.service",
            "getty@tty1.service",
            "basic.target",
            r"dev-disk-by\x2duuid-12.device",
            r"systemd-fsck@dev-disk-by\x2duuid-1.service",
            "home.mount",
        ]
        .into_iter()
        .for_each(|written| assert_eq!(UnitName::from(written).to_string(), written));
    }

    #[test]
    fn kinds_with_a_tag_drop_their_suffix() {
        assert_eq!(UnitName::from("docker.socket").short_label(), "docker");
        assert_eq!(UnitName::from("sshd.service").short_label(), "sshd");
        assert_eq!(UnitName::from("basic.target").short_label(), "basic.target");
    }
}
