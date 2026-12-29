use ratatui_core::style::Color;
use serde::{Deserialize, Deserializer, Serializer, de::Error};

const PALETTE_SLOTS: [Color; 16] = [
    Color::Black,
    Color::Red,
    Color::Green,
    Color::Yellow,
    Color::Blue,
    Color::Magenta,
    Color::Cyan,
    Color::Gray,
    Color::DarkGray,
    Color::LightRed,
    Color::LightGreen,
    Color::LightYellow,
    Color::LightBlue,
    Color::LightMagenta,
    Color::LightCyan,
    Color::White,
];

fn read_palette_slot<'de, ConfigReader: Deserializer<'de>>(
    config_reader: ConfigReader,
) -> Result<Color, ConfigReader::Error> {
    let slot_number = u8::deserialize(config_reader)?;
    PALETTE_SLOTS
        .get(usize::from(slot_number))
        .copied()
        .ok_or_else(|| ConfigReader::Error::custom("palette slots go from 0 to 15"))
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde serialize_with passes the field by reference"
)]
fn write_palette_slot<ConfigWriter: Serializer>(
    color: &Color,
    config_writer: ConfigWriter,
) -> Result<ConfigWriter::Ok, ConfigWriter::Error> {
    let slot_number = PALETTE_SLOTS
        .iter()
        .position(|palette_color| palette_color == color)
        .expect("part colors only hold palette slots");
    config_writer.serialize_u8(u8::try_from(slot_number).expect("16 slots fit in a byte"))
}

macro_rules! part_colors {
    ($name:ident { $($part:ident: $default_slot:literal),+ $(,)? }) => {
        #[derive(Clone, Copy, Debug, Deserialize, serde::Serialize, PartialEq, Eq)]
        #[serde(default, deny_unknown_fields, rename_all = "kebab-case")]
        pub struct $name {
            $(
                #[serde(deserialize_with = "read_palette_slot", serialize_with = "write_palette_slot")]
                pub $part: Color,
            )+
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $($part: PALETTE_SLOTS[$default_slot],)+ }
            }
        }
    };
}

part_colors!(Colors {
    waiting: 7,
    running: 3,
    finished: 2,
    failed: 9,
    emphasis: 15,
    text: 7,
    muted: 8,
    structure: 8,
    target: 6,
    error: 1,
    warning: 3,
    segment_text: 0,
    host_background: 7,
    system_background: 3,
    generation_background: 6,
    kernel_background: 2,
});
