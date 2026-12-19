use bootvine_screen::boot_model::{UnitDescription, UnitFacts, UnitKind, UnitTimeouts};

#[must_use]
pub(crate) fn short_unit_name(name: &str) -> String {
    match UnitKind::from(name) {
        UnitKind::Target | UnitKind::Other => name.to_owned(),
        UnitKind::Service
        | UnitKind::Socket
        | UnitKind::Mount
        | UnitKind::Automount
        | UnitKind::Device
        | UnitKind::Swap
        | UnitKind::Path
        | UnitKind::Timer
        | UnitKind::Slice
        | UnitKind::Scope => name
            .rsplit_once('.')
            .map_or_else(|| name.to_owned(), |(stem, _)| stem.to_owned()),
    }
}

#[must_use]
pub fn systemd_unit_facts(
    name: String,
    description: UnitDescription,
    after: Vec<String>,
    before: Vec<String>,
    timeouts: UnitTimeouts,
) -> UnitFacts {
    UnitFacts {
        short_name: short_unit_name(&name),
        kind: UnitKind::from(name.as_str()),
        name,
        description,
        after,
        before,
        timeouts,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds_with_a_tag_drop_their_suffix() {
        assert_eq!(UnitKind::from("docker.socket"), UnitKind::Socket);
        assert_eq!(short_unit_name("docker.socket"), "docker");
        assert_eq!(short_unit_name("sshd.service"), "sshd");
        assert_eq!(short_unit_name("basic.target"), "basic.target");
    }
}
