use crate::{Window, ocr::Line};
use anyhow::{Result, bail};
use image::RgbImage;
use serde_json::{Map, Value, json};

pub const OCR_NAME: &str = "unavailable";
fn unavailable<T>() -> Result<T> {
    bail!("desktop support requires Windows or macOS; try --android with an attached phone")
}
pub fn installed() -> bool {
    false
}
pub fn installed_version() -> Option<String> {
    None
}
pub fn running() -> bool {
    false
}
pub fn version() -> Option<String> {
    None
}
pub fn windows() -> Result<Vec<Window>> {
    unavailable()
}
pub fn capture(_: &Window) -> Result<RgbImage> {
    unavailable()
}
pub fn ocr(_: &RgbImage) -> Result<Vec<Line>> {
    unavailable()
}
pub fn idle_state() -> Result<(bool, f64)> {
    unavailable()
}
/// Foreground visibility for `doctor`. Only Windows reports it.
pub fn foreground_probe() -> serde_json::Value {
    serde_json::Value::Null
}
pub fn guard(_: u64) -> Result<()> {
    unavailable()
}
pub fn start() -> Result<()> {
    unavailable()
}
pub fn close_window(_: &Window) -> Result<()> {
    unavailable()
}
pub fn quit() -> Result<()> {
    unavailable()
}
pub fn send(_: &Window, _: &str, _: bool, _: u64) -> Result<()> {
    unavailable()
}
pub fn doctor() -> Map<String, Value> {
    Map::from_iter([
        ("platform".into(), json!(std::env::consts::OS)),
        (
            "native_ocr".into(),
            json!({"present":false,"improves":"native desktop OCR requires macOS or Windows"}),
        ),
    ])
}

pub fn account(
    _main_titles: &[&str],
    _idle: u64,
) -> Option<(Option<String>, Option<String>, Option<String>, &'static str)> {
    None
}

pub fn login_required() -> bool {
    false
}
