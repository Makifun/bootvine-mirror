use bootvine_service_manager::{
    service_manager::UnitVocabulary,
    unit_facts::{BootvineLabelSource, UnitDescription, UnitFacts},
};

fn description_label<Manager: UnitVocabulary>(facts: &UnitFacts<Manager>) -> Option<&String> {
    match (
        &facts.description,
        Manager::unit_drawing(&facts.name).label_source,
    ) {
        (UnitDescription::Text(description), BootvineLabelSource::Description) => Some(description),
        (UnitDescription::Missing, BootvineLabelSource::Description)
        | (_, BootvineLabelSource::Name) => None,
    }
}

pub(super) fn display_label<Manager: UnitVocabulary>(facts: &UnitFacts<Manager>) -> String {
    description_label(facts).map_or_else(
        || Manager::unit_label(&facts.name).to_string(),
        Clone::clone,
    )
}

pub(super) fn shown_description<Manager: UnitVocabulary>(
    facts: &UnitFacts<Manager>,
) -> UnitDescription {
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
