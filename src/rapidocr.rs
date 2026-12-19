// Model dimensions and resized image sides come from the ONNX session and are
// bounded by the input image; the integer casts are intentional.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

//! Local PP-OCR through statically linked ONNX Runtime. Detection and CTC decoding
//! follow the public RapidOCR reference postprocessing.

mod db;

use crate::{Settings, digest, ocr::Line, state_file};
use anyhow::{Context, Result, bail, ensure};
use db::{Quad, distance};
use image::{Rgb, RgbImage, imageops};
use imageproc::geometric_transformations::Projection;
use ort::{
    ep,
    logging::LogLevel,
    session::{Session, builder::GraphOptimizationLevel},
    value::Tensor,
};
use serde_json::{Value, json};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

struct Model {
    name: &'static str,
    url: &'static str,
    bytes: usize,
    sha256: &'static str,
}

// RapidAI RapidOCR v3.10.0: pinned release URLs and upstream manifest hashes.
const DET: Model = Model {
    name: "PP-OCRv6_det_small.onnx",
    url: "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv6/det/PP-OCRv6_det_small.onnx",
    bytes: 9_929_594,
    sha256: "090f04abcd9d9a7498bc4ebf677e4cb9bdce1fe4197ddb7e529f1ef44e1ff94f",
};
const REC: Model = Model {
    name: "korean_PP-OCRv5_rec_mobile.onnx",
    url: "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv5/rec/korean_PP-OCRv5_rec_mobile.onnx",
    bytes: 13_488_748,
    sha256: "cd6e2ea50f6943ca7271eb8c56a877a5a90720b7047fe9c41a2e541a25773c9b",
};
const REC_HEIGHT: u32 = 48;
static ENGINE: Mutex<Option<(PathBuf, Engine)>> = Mutex::new(None);

fn directory(settings: &Settings) -> Option<PathBuf> {
    if let Some(dir) = &settings.rapidocr_model_dir {
        return Some(dir.clone());
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let root = if cfg!(windows) {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
            .join("kakaocli")
            .join("cache")
    } else if cfg!(target_os = "macos") {
        home?.join("Library").join("Caches").join("kakaocli")
    } else {
        std::env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|| home.map(|p| p.join(".cache")))?
            .join("kakaocli")
    };
    Some(root.join("rapidocr"))
}

fn cached(dir: &Path, model: &Model) -> Option<Vec<u8>> {
    let file = fs::File::open(dir.join(model.name)).ok()?;
    let mut bytes = Vec::new();
    file.take(model.bytes as u64 + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    (bytes.len() == model.bytes && digest(&bytes) == model.sha256).then_some(bytes)
}

fn model_bytes(dir: &Path, model: &Model) -> Result<Vec<u8>> {
    if let Some(bytes) = cached(dir, model) {
        return Ok(bytes);
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(4)
        .timeout_global(Some(Duration::from_secs(35)))
        .build()
        .into();
    let mut response = agent
        .get(model.url)
        .call()
        .context("download RapidOCR model")?;
    let bytes = response
        .body_mut()
        .with_config()
        .limit(model.bytes as u64 + 1)
        .read_to_vec()?;
    ensure!(
        bytes.len() == model.bytes && digest(&bytes) == model.sha256,
        "RapidOCR checksum mismatch for {}",
        model.name
    );
    let stage = dir.join(format!(".{}.{}.partial", model.name, std::process::id()));
    let mut opts = fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut file = opts.open(&stage)?;
    let written = file.write_all(&bytes);
    drop(file);
    let installed = written.and_then(|()| fs::rename(&stage, dir.join(model.name)));
    if installed.is_err() {
        let _ = fs::remove_file(stage);
    }
    installed?;
    Ok(bytes)
}

#[cfg(windows)]
fn runtime_path() -> Option<PathBuf> {
    Some(
        std::env::current_exe()
            .ok()?
            .parent()?
            .join("onnxruntime.dll"),
    )
}

fn runtime_available() -> bool {
    #[cfg(windows)]
    {
        runtime_path().is_some_and(|p| p.is_file())
    }
    #[cfg(not(windows))]
    {
        true
    }
}

pub fn available(settings: &Settings) -> bool {
    settings.rapidocr_enabled && directory(settings).is_some() && runtime_available()
}

pub fn doctor(settings: &Settings) -> Value {
    let active = available(settings);
    let verified = active
        && directory(settings)
            .is_some_and(|dir| cached(&dir, &DET).is_some() && cached(&dir, &REC).is_some());
    json!({"present": active, "models_cached_and_verified": verified,
        "improves": if !runtime_available() {
            "put the supported onnxruntime.dll beside kakaocli.exe to enable local Korean OCR"
        } else if !active {
            "local Korean OCR disabled or no cache directory"
        } else if verified {
            "native Korean PP-OCR; both model checksums verified"
        } else {
            "native Korean PP-OCR; downloads verified models on first use"
        }
    })
}

pub fn read(frame: &RgbImage, settings: &Settings) -> Result<Vec<Line>> {
    ensure!(
        available(settings),
        "RapidOCR disabled or cache directory unavailable"
    );
    let dir = directory(settings).context("RapidOCR cache directory unavailable")?;
    let mut state = ENGINE
        .lock()
        .map_err(|_| anyhow::anyhow!("RapidOCR session unavailable"))?;
    load(&mut state, dir)?;
    state
        .as_mut()
        .expect("initialized engine")
        .1
        .recognize(frame)
}

/// Load the models once per process (0.18-0.2 s on Windows, 2026-12-19).
fn load(state: &mut Option<(PathBuf, Engine)>, dir: PathBuf) -> Result<()> {
    if state.as_ref().is_none_or(|(path, _)| path != &dir) {
        #[cfg(windows)]
        ort::init_from(runtime_path().context("ONNX Runtime DLL path unavailable")?)
            .map_err(|e| anyhow::anyhow!("load bundled ONNX Runtime: {e}"))?
            .commit();
        let _lock = state_file(&dir, ".models.lock")?;
        let detector = model_bytes(&dir, &DET)?;
        let recognizer = model_bytes(&dir, &REC)?;
        *state = Some((dir, Engine::new(&detector, &recognizer)?));
    }
    Ok(())
}

/// Start loading the models in the background while the room is being found, so the
/// read does not wait for them afterwards. A failure here is left to `read` to report.
#[cfg(windows)]
pub fn warm(settings: &Settings) {
    if !available(settings) {
        return;
    }
    let Some(dir) = directory(settings) else {
        return;
    };
    std::thread::spawn(move || {
        if let Ok(mut state) = ENGINE.lock() {
            let _ = load(&mut state, dir);
        }
    });
}

struct Engine {
    det: Session,
    rec: Session,
    alphabet: Vec<String>,
}

impl Engine {
    fn new(detector: &[u8], recognizer: &[u8]) -> Result<Self> {
        let det = session(detector)?;
        let rec = session(recognizer)?;
        let chars = rec
            .metadata()?
            .custom("character")
            .context("RapidOCR recognizer missing its character dictionary")?;
        let alphabet = std::iter::once(String::new())
            .chain(chars.lines().map(str::to_owned))
            .chain(std::iter::once(" ".to_owned()))
            .collect();
        Ok(Self { det, rec, alphabet })
    }

    fn recognize(&mut self, original: &RgbImage) -> Result<Vec<Line>> {
        let (orig_w, orig_h) = original.dimensions();
        ensure!(orig_w > 0 && orig_h > 0, "empty image");
        let ratio = (2000.0 / f64::from(orig_w.max(orig_h))).min(1.0);
        let mut image = if ratio < 1.0 {
            resize(
                original,
                multiple_of_32(orig_w, ratio),
                multiple_of_32(orig_h, ratio),
            )
        } else {
            original.clone()
        };
        let (w, h) = image.dimensions();
        let pad = if h <= 30 || u64::from(w) > u64::from(h) * 8 {
            (w / 8).max(30).saturating_mul(2).abs_diff(h) / 2
        } else {
            0
        };
        if pad > 0 {
            let mut padded = RgbImage::new(w, h + 2 * pad);
            imageops::replace(&mut padded, &image, 0, i64::from(pad));
            image = padded;
        }
        let (dw, dh) = image.dimensions();
        let s = (736.0 / f64::from(dw.min(dh)))
            .max(1.0)
            .min(2000.0 / f64::from(dw.max(dh)));
        let (tw, th) = (multiple_of_32(dw, s), multiple_of_32(dh, s));
        let mut input = vec![0.0; tw as usize * th as usize * 3];
        normalize(&resize(&image, tw, th), tw, &mut input);
        let tensor = Tensor::from_array(([1, 3, th as usize, tw as usize], input))?;
        let map = self.det.run(ort::inputs![tensor])?;
        let (shape, data) = map[0].try_extract_tensor::<f32>()?;
        let [1, 1, mh, mw] = **shape else {
            bail!("unexpected RapidOCR detector shape")
        };
        ensure!(mw > 0 && mh > 0, "empty detector output");
        let boxes = db::boxes(data, mw as usize, mh as usize, dw, dh);
        drop(map);
        let mut crops: Vec<_> = boxes
            .into_iter()
            .filter_map(|q| {
                let crop = crop(&image, q)?;
                let ratio = f64::from(crop.width()) / f64::from(crop.height());
                Some((ratio, crop, q))
            })
            .collect();
        crops.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut lines = Vec::new();
        for batch in crops.chunks(6) {
            let width =
                (f64::from(REC_HEIGHT) * batch.last().unwrap().0).clamp(320.0, 2048.0) as u32;
            let stride = 3 * REC_HEIGHT as usize * width as usize;
            let mut input = vec![0.0; stride * batch.len()];
            for ((ratio, crop, _), slice) in batch.iter().zip(input.chunks_exact_mut(stride)) {
                let resized_w = ((f64::from(REC_HEIGHT) * ratio).ceil() as u32).clamp(1, width);
                normalize(&resize(crop, resized_w, REC_HEIGHT), width, slice);
            }
            let tensor =
                Tensor::from_array(([batch.len(), 3, REC_HEIGHT as usize, width as usize], input))?;
            let result = self.rec.run(ort::inputs![tensor])?;
            let (shape, data) = result[0].try_extract_tensor::<f32>()?;
            let [n, steps, classes] = **shape else {
                bail!("unexpected RapidOCR recognizer shape")
            };
            ensure!(
                n as usize == batch.len() && steps > 0 && classes as usize == self.alphabet.len(),
                "RapidOCR recognizer shape does not match dictionary"
            );
            for ((_, _, q), values) in batch
                .iter()
                .zip(data.chunks_exact((steps * classes) as usize))
            {
                let (text, score) = decode(values, &self.alphabet);
                if score < 0.5 || text.trim().is_empty() {
                    continue;
                }
                let (x0, y0, x1, y1) = q.iter().fold(
                    (1.0_f64, 1.0_f64, 0.0_f64, 0.0_f64),
                    |(x0, y0, x1, y1), (x, y)| {
                        let x = (x / f64::from(w)).clamp(0.0, 1.0);
                        let y = ((y - f64::from(pad)) / f64::from(h)).clamp(0.0, 1.0);
                        (x0.min(x), y0.min(y), x1.max(x), y1.max(y))
                    },
                );
                if x1 > x0 && y1 > y0 {
                    lines.push(Line {
                        text,
                        rect: [x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32],
                        score: Some(score as f32),
                    });
                }
            }
        }
        Ok(lines)
    }
}

// ort's error type is fixed by the dependency and larger than clippy's threshold.
#[allow(clippy::result_large_err)]
fn session(bytes: &[u8]) -> Result<Session> {
    Session::builder()?
        .with_optimization_level(GraphOptimizationLevel::All)
        .and_then(|b| b.with_log_level(LogLevel::Fatal))
        .and_then(|b| b.with_intra_threads(4))
        .and_then(|b| {
            b.with_execution_providers([ep::CPU::default().with_arena_allocator(false).build()])
        })
        .map_err(|e| anyhow::anyhow!("configure RapidOCR ONNX Runtime: {e}"))?
        .commit_from_memory(bytes)
        .context("load verified RapidOCR model")
}

fn multiple_of_32(size: u32, ratio: f64) -> u32 {
    ((((f64::from(size) * ratio).trunc() / 32.0).round_ties_even() as u32) * 32).max(32)
}

// Half-pixel bilinear resize, without an antialiasing filter on downscales,
// matching the sampling convention of OpenCV INTER_LINEAR.
fn resize(img: &RgbImage, width: u32, height: u32) -> RgbImage {
    if (width, height) == img.dimensions() {
        return img.clone();
    }
    let axis = |at: u32, from: u32, to: u32| {
        let p = (((f64::from(at) + 0.5) * f64::from(from) / f64::from(to)) - 0.5).clamp(0.0, f64::from(from - 1));
        let lo = p as u32;
        (lo, (lo + 1).min(from - 1), (p - f64::from(lo)) as f32)
    };
    let cols: Vec<_> = (0..width).map(|x| axis(x, img.width(), width)).collect();
    RgbImage::from_fn(width, height, |x, y| {
        let (x0, x1, fx) = cols[x as usize];
        let (y0, y1, fy) = axis(y, img.height(), height);
        let (a, b, c, d) = (
            img.get_pixel(x0, y0),
            img.get_pixel(x1, y0),
            img.get_pixel(x0, y1),
            img.get_pixel(x1, y1),
        );
        Rgb(std::array::from_fn(|k| {
            let top = f32::from(a[k]) * (1.0 - fx) + f32::from(b[k]) * fx;
            let bot = f32::from(c[k]) * (1.0 - fx) + f32::from(d[k]) * fx;
            (top * (1.0 - fy) + bot * fy).round() as u8
        }))
    })
}

// BGR CHW, [-1, 1]; any recognizer right-padding remains zero.
fn normalize(img: &RgbImage, stride: u32, output: &mut [f32]) {
    let plane = (stride * img.height()) as usize;
    for (x, y, rgb) in img.enumerate_pixels() {
        let i = (y * stride + x) as usize;
        for c in 0..3 {
            output[c * plane + i] = (f32::from(rgb[2 - c]) / 255.0 - 0.5) / 0.5;
        }
    }
}

fn cubic(t: f32) -> f32 {
    let t = t.abs();
    const A: f32 = -0.75;
    if t <= 1.0 {
        ((A + 2.0) * t - (A + 3.0)) * t * t + 1.0
    } else if t < 2.0 {
        (((A * t - 5.0 * A) * t + 8.0 * A) * t) - 4.0 * A
    } else {
        0.0
    }
}

fn crop(img: &RgbImage, q: Quad) -> Option<RgbImage> {
    let w = distance(q[0], q[1]).max(distance(q[2], q[3])) as u32;
    let h = distance(q[0], q[3]).max(distance(q[1], q[2])) as u32;
    if w == 0 || h == 0 {
        return None;
    }
    let rect = [
        (0.0, 0.0),
        (w as f32, 0.0),
        (w as f32, h as f32),
        (0.0, h as f32),
    ];
    let transform = Projection::from_control_points(rect, q.map(|(x, y)| (x as f32, y as f32)))?;
    let cropped = RgbImage::from_fn(w, h, |x, y| {
        let (sx, sy) = transform * (x as f32, y as f32);
        let (sx, sy) = ((sx * 32.0).round() / 32.0, (sy * 32.0).round() / 32.0);
        let (ix, iy) = (sx.floor() as i32, sy.floor() as i32);
        let weights = [-1, 0, 1, 2].map(|i| cubic(sx - (ix + i) as f32));
        let mut value = [0.0; 3];
        for dy in -1..=2 {
            let wy = cubic(sy - (iy + dy) as f32);
            let y = (iy + dy).clamp(0, img.height() as i32 - 1) as u32;
            for (dx, wx) in (-1..=2).zip(weights) {
                let x = (ix + dx).clamp(0, img.width() as i32 - 1) as u32;
                let p = img.get_pixel(x, y);
                for c in 0..3 {
                    value[c] += f32::from(p[c]) * wx * wy;
                }
            }
        }
        Rgb(value.map(|v| v.round() as u8))
    });
    Some(if f64::from(h) / f64::from(w) >= 1.5 {
        imageops::rotate270(&cropped)
    } else {
        cropped
    })
}

fn round5(n: f64) -> f64 {
    (n * 100_000.0).round_ties_even() / 100_000.0
}

fn decode(values: &[f32], alphabet: &[String]) -> (String, f64) {
    let mut text = String::new();
    let (mut previous, mut sum, mut n) = (0, 0.0, 0);
    for tokens in values.chunks_exact(alphabet.len()) {
        let (mut id, mut best) = (0, tokens[0]);
        for (candidate, &p) in tokens.iter().enumerate().skip(1) {
            if p > best {
                id = candidate;
                best = p;
            }
        }
        if id != 0 && id != previous {
            text.push_str(&alphabet[id]);
            sum += round5(f64::from(best));
            n += 1;
        }
        previous = id;
    }
    (text, if n == 0 { 0.0 } else { round5(sum / f64::from(n)) })
}
