use crate::{Settings, ocr::Line};
use anyhow::{Result, bail};
use image::RgbImage;
use serde_json::{Value, json};

pub fn available(_: &Settings) -> bool {
    false
}

pub fn doctor(_: &Settings) -> Value {
    json!({"present": false, "improves": "no prebuilt native RapidOCR runtime for this target"})
}

pub fn read(_: &RgbImage, _: &Settings) -> Result<Vec<Line>> {
    bail!("RapidOCR unavailable on this target")
}
