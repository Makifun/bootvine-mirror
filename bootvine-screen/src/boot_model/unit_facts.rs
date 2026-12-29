use bootvine_service_manager::unit_facts::{UnitDescription, UnitFacts, UnitKind};

fn description_label(facts: &UnitFacts) -> Option<&String> {
    match (&facts.description, facts.kind) {
        (
            UnitDescription::Text(description),
            UnitKind::Device | UnitKind::Mount | UnitKind::Swap | UnitKind::Automount,
        ) => Some(description),
        _ => None,
    }
}

pub(super) fn display_label(facts: &UnitFacts) -> String {
    description_label(facts).map_or_else(|| facts.name.short_label(), Clone::clone)
}

pub(super) fn shown_description(facts: &UnitFacts) -> UnitDescription {
    let UnitDescription::Text(description) = &facts.description else {
        return UnitDescription::Missing;
    };
    if description_label(facts).is_some()
        || *description == facts.name.to_string()
        || description.eq_ignore_ascii_case(&display_label(facts))
    {
        return UnitDescription::Missing;
    }
    facts.description.clone()
}
