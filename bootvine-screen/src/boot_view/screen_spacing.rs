use unicode_width::UnicodeWidthStr;

pub(crate) const TEXT_ROW_HEIGHT: u16 = 1;
pub(crate) const RULED_ROW_HEIGHT: u16 = 2;
pub(crate) const PANEL_MINIMUM_HEIGHT: u16 = 4;
pub(crate) const COLUMN_GAP_WIDTH: u16 = 1;
pub(crate) const ANNOTATION_COLUMN_WIDTH: u16 = 9;
pub(crate) const TIMELINE_LABEL_WIDTH: u16 = 28;
pub(crate) const TALLY_GAP_WIDTH: u16 = 2;

pub(crate) fn text_width(text: &str) -> u16 {
    u16::try_from(text.width()).expect("text on one line is narrower than u16::MAX columns")
}
