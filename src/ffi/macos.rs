// Pixel and model geometry is bounded by the captured image (far below 2^31);
// the integer pixel casts are intentional and clamped by the caller. Window
// dimensions and timeout seconds stay far below f64's 2^52 exact range.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::cast_sign_loss
)]

use crate::{
    Profile, Window, exact_room,
    index::{Pane, Room},
    normal,
    ocr::Line,
};
use anyhow::{Context, Result, ensure};
use block2::RcBlock;
use image::RgbImage;
use objc2::{
    AnyThread, ClassType, msg_send,
    rc::{Retained, autoreleasepool},
};
use objc2_app_kit::{
    NSApplicationActivationOptions, NSRunningApplication, NSSpellChecker, NSWorkspace,
};
use objc2_core_foundation::{
    CFArray, CFBoolean, CFData, CFDictionary, CFNumber, CFNumberType, CFRetained, CFString, CFType,
    CGPoint, CGRect, CGSize, Type,
};
use objc2_core_graphics::*;
use objc2_foundation::{NSArray, NSBundle, NSDictionary, NSError, NSIndexSet, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCScreenshotManager, SCShareableContent, SCStreamConfiguration,
};
use objc2_vision::{
    VNImageRequestHandler, VNRecognizeTextRequest, VNRequest, VNRequestTextRecognitionLevel,
};
use serde_json::{Map, Value, json};
use std::{
    ffi::c_void,
    io::{Read, Write},
    process::{Command, Stdio},
    ptr::NonNull,
    time::Duration,
};

pub const OCR_NAME: &str = "apple-vision";
const BUNDLE_ID: &str = "com.kakao.KakaoTalkMac";
pub const VISION_WORKER_ARG: &str = "--internal-vision-ocr-worker";
const VISION_WORKER_BUSY: i32 = 75;
unsafe extern "C" {
    fn alarm(seconds: std::ffi::c_uint) -> std::ffi::c_uint;
}
#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    fn CFRunLoopRunInMode(mode: &CFString, seconds: f64, return_after_source: u8) -> i32;
    fn AXIsProcessTrusted() -> bool;
    fn AXUIElementCreateApplication(pid: i32) -> *mut CFType;
    fn AXUIElementCreateSystemWide() -> *mut CFType;
    fn AXUIElementCopyElementAtPosition(
        element: &CFType,
        x: f32,
        y: f32,
        out: &mut *mut CFType,
    ) -> i32;
    fn AXUIElementCopyAttributeValue(
        element: *const CFType,
        name: &CFString,
        out: *mut *mut CFType,
    ) -> i32;
    fn AXUIElementCopyMultipleAttributeValues(
        element: &CFType,
        names: &CFArray,
        options: u32,
        out: &mut *mut CFArray,
    ) -> i32;
    fn AXUIElementPerformAction(element: *const CFType, name: &CFString) -> i32;
    fn AXUIElementSetAttributeValue(element: &CFType, name: &CFString, value: &CFType) -> i32;
    #[link_name = "AXValueGetValue"]
    fn ax_value_get_value(value: &CFType, kind: u32, out: *mut c_void) -> bool;
    fn AXValueGetTypeID() -> usize;
}
#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> *mut CFDictionary;
}

fn apps() -> Retained<NSArray<NSRunningApplication>> {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(BUNDLE_ID))
}
fn workspace() -> Retained<NSWorkspace> {
    NSWorkspace::sharedWorkspace()
}
/// NSWorkspace learns of a change of the front app only through the run loop, which a command
/// line tool does not run: without this it keeps naming the app that was in front at first.
fn front_app() -> Option<Retained<NSRunningApplication>> {
    unsafe {
        CFRunLoopRunInMode(&CFString::from_str("kCFRunLoopDefaultMode"), 0.01, 0);
    }
    workspace().frontmostApplication()
}
pub fn running() -> bool {
    apps().count() != 0
}
pub fn installed() -> bool {
    workspace()
        .URLForApplicationWithBundleIdentifier(&NSString::from_str(BUNDLE_ID))
        .is_some()
}
pub fn installed_version() -> Option<String> {
    version()
}
pub fn version() -> Option<String> {
    let url = apps()
        .firstObject()
        .and_then(|r| r.bundleURL())
        .or_else(|| {
            workspace().URLForApplicationWithBundleIdentifier(&NSString::from_str(BUNDLE_ID))
        })?;
    let bundle = NSBundle::bundleWithURL(&url)?;
    bundle
        .objectForInfoDictionaryKey(&NSString::from_str("CFBundleShortVersionString"))?
        .downcast::<NSString>()
        .ok()
        .map(|s| s.to_string())
}
fn cf_value<'a>(dict: &'a CFDictionary, key: &str) -> Option<&'a CFType> {
    let key = CFString::from_str(key);
    unsafe {
        dict.value((&*key as *const CFString).cast())
            .cast::<CFType>()
            .as_ref()
    }
}
fn num(dict: &CFDictionary, key: &str) -> Option<i32> {
    let n = cf_value(dict, key)?.downcast_ref::<CFNumber>()?;
    let mut val = 0i32;
    unsafe { n.value(CFNumberType::SInt32Type, (&mut val as *mut i32).cast()) }.then_some(val)
}
pub fn windows() -> Result<Vec<Window>> {
    enumerate_windows(false)
}
pub fn login_windows() -> Result<Vec<Window>> {
    enumerate_windows(true)
}
fn enumerate_windows(include_untitled: bool) -> Result<Vec<Window>> {
    let pids: Vec<_> = apps().iter().map(|a| a.processIdentifier()).collect();
    if pids.is_empty() {
        return Ok(vec![]);
    }
    ensure!(
        CGPreflightScreenCaptureAccess(),
        "enable Screen Recording permission for the terminal/CLI to read KakaoTalk window titles"
    );
    let list = CGWindowListCopyWindowInfo(
        CGWindowListOption::OptionOnScreenOnly | CGWindowListOption::ExcludeDesktopElements,
        kCGNullWindowID,
    )
    .context("CoreGraphics did not expose windows in this session")?;
    let front = front_app()
        .map(|a| a.processIdentifier());
    let mut result: Vec<Window> = Vec::new();
    for i in 0..list.count() {
        let Some(row) = (unsafe { list.value_at_index(i).cast::<CFDictionary>().as_ref() }) else {
            continue;
        };
        let Some(pid) = num(row, "kCGWindowOwnerPID").filter(|pid| pids.contains(pid)) else {
            continue;
        };
        if num(row, "kCGWindowLayer") != Some(0) {
            continue;
        }
        let Some(id) = num(row, "kCGWindowNumber") else {
            continue;
        };
        let title = cf_value(row, "kCGWindowName")
            .and_then(CFType::downcast_ref::<CFString>)
            .map(ToString::to_string)
            .unwrap_or_default();
        let Some(bounds) =
            cf_value(row, "kCGWindowBounds").and_then(CFType::downcast_ref::<CFDictionary>)
        else {
            continue;
        };
        let mut rect = CGRect::default();
        if !unsafe { CGRectMakeWithDictionaryRepresentation(Some(bounds), &mut rect) }
            || rect.size.width < 100.
            || rect.size.height < 150.
            || (title.trim().is_empty() && !(include_untitled && front == Some(pid)))
        {
            continue;
        }
        let front = front == Some(pid) && !result.iter().any(|w| w.front);
        result.push(Window {
            id: usize::try_from(id).unwrap_or_default(),
            pid: u32::try_from(pid).unwrap_or_default(),
            title,
            rect: [
                rect.origin.x as i32,
                rect.origin.y as i32,
                rect.size.width as i32,
                rect.size.height as i32,
            ],
            front,
        });
    }
    Ok(result)
}
fn is_unlocked() -> Option<bool> {
    let p = NonNull::new(unsafe { CGSessionCopyCurrentDictionary() })?;
    let dict = unsafe { CFRetained::from_raw(p) };
    let flag = |key| {
        cf_value(&dict, key)
            .and_then(CFType::downcast_ref::<CFBoolean>)
            .map(CFBoolean::value)
    };
    Some(
        flag("kCGSSessionOnConsoleKey") == Some(true)
            && flag("kCGSessionLoginDoneKey") == Some(true)
            && flag("CGSSessionScreenIsLocked") != Some(true),
    )
}
pub fn idle_state() -> Result<(bool, f64)> {
    let idle = CGEventSource::seconds_since_last_event_type(
        CGEventSourceStateID::HIDSystemState,
        CGEventType(u32::MAX),
    );
    ensure!(
        idle.is_finite() && idle >= 0.,
        "cannot measure device idle time"
    );
    Ok((
        is_unlocked().context("the macOS GUI session is unknown")?,
        idle,
    ))
}
/// Whether the desktop can take input at all. How recently the person touched a
/// mouse or keyboard does not gate anything: their own request is the permission,
/// and a read avoids their pointer and focus entirely.
/// Foreground visibility for `doctor`. Only Windows reports it.
pub fn foreground_probe() -> serde_json::Value {
    serde_json::Value::Null
}
pub fn guard(_min: u64) -> Result<()> {
    let unlocked = is_unlocked().context("the macOS GUI session is unknown")?;
    ensure!(
        unlocked,
        "screen is locked or not the interactive macOS session"
    );
    Ok(())
}
fn navigation_guard(_min: u64) -> Result<()> {
    ensure!(
        is_unlocked() == Some(true),
        "screen is locked or not the interactive macOS session"
    );
    Ok(())
}
pub fn start() -> Result<()> {
    if !running() {
        let status = std::process::Command::new("/usr/bin/open")
            .args(["-g", "-b", BUNDLE_ID])
            .status()?;
        ensure!(
            status.success(),
            "KakaoTalk could not start; install it first"
        );
    }
    Ok(())
}
pub fn quit() -> Result<()> {
    for app in apps().iter() {
        ensure!(app.terminate(), "KakaoTalk declined the quit request");
    }
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while running() && std::time::Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    ensure!(!running(), "KakaoTalk still running after the quit request");
    Ok(())
}
fn capture_rgb(cg: &CGImage) -> Result<RgbImage> {
    let width = CGImage::width(Some(cg));
    let height = CGImage::height(Some(cg));
    ensure!(
        width > 0 && height > 0 && width.saturating_mul(height) <= 32_000_000,
        "invalid capture size"
    );
    let mut rgba = vec![0; width * height * 4];
    let color = CGColorSpace::new_device_rgb().context("cannot create RGB color space")?;
    let ctx = unsafe {
        CGBitmapContextCreate(
            rgba.as_mut_ptr().cast::<c_void>(),
            width,
            height,
            8,
            width * 4,
            Some(&color),
            CGImageAlphaInfo::PremultipliedLast.0,
        )
    }
    .context("cannot create bitmap context")?;
    CGContext::draw_image(
        Some(&ctx),
        CGRect::new(CGPoint::ZERO, CGSize::new(width as f64, height as f64)),
        Some(cg),
    );
    drop(ctx);
    let mut rgb = Vec::with_capacity(width * height * 3);
    for p in rgba.as_chunks::<4>().0 {
        rgb.extend_from_slice(&p[..3]);
    }
    ensure!(
        rgb.as_chunks::<3>().0.iter().any(|p| p != &rgb[..3]),
        "KakaoTalk window image is blank"
    );
    RgbImage::from_raw(width as u32, height as u32, rgb).context("invalid image buffer")
}
pub fn capture(w: &Window) -> Result<RgbImage> {
    capture_window(w, true)
}
/// The conversation window alone. While it scrolls, KakaoTalk attaches a floating date label
/// beside it as a child window, and a capture with that label is scaled down to fit both.
pub fn capture_history(w: &Window) -> Result<RgbImage> {
    capture_window(w, false)
}
fn capture_window(w: &Window, children: bool) -> Result<RgbImage> {
    // The lock gates input, not a permitted capture of the exact KakaoTalk window.
    ensure!(
        CGPreflightScreenCaptureAccess(),
        "enable Screen Recording for the terminal or CLI"
    );
    ensure!(
        objc2::runtime::AnyClass::get(c"SCScreenshotManager").is_some_and(|class| {
            class
                .metaclass()
                .responds_to(objc2::sel!(captureImageWithFilter:configuration:completionHandler:))
        }),
        "macOS 14 or later is required for window capture"
    );
    let (tx, rx) = std::sync::mpsc::channel();
    let (wanted, pid, title) = (u32::try_from(w.id).unwrap_or(u32::MAX), i32::try_from(w.pid).unwrap_or_default(), w.title.clone());
    let completion = RcBlock::new(move |c: *mut SCShareableContent, _: *mut NSError| {
        autoreleasepool(|_| {
            let Some(content) = (unsafe { c.as_ref() }) else {
                let _ = tx.send(Err(anyhow::anyhow!(
                    "ScreenCaptureKit did not enumerate content"
                )));
                return;
            };
            let windows = unsafe { content.windows() };
            let e = windows.iter().find(|w| unsafe {
                w.windowID() == wanted
                    && w.owningApplication().is_some_and(|a| a.processID() == pid)
                    && w.title().map(|s| s.to_string()).unwrap_or_default() == title
            });
            let Some(exact) = e else {
                let _ = tx.send(Err(anyhow::anyhow!(
                    "KakaoTalk window disappeared; open it on this desktop"
                )));
                return;
            };
            let frame = unsafe { exact.frame() };
            let max = frame.size.width.max(frame.size.height);
            let scale = (1800.0 / max).min(1.0);
            let config = unsafe { SCStreamConfiguration::new() };
            unsafe {
                config.setWidth((frame.size.width * scale) as usize);
                config.setHeight((frame.size.height * scale) as usize);
                config.setShowsCursor(false);
                config.setIgnoreShadowsSingleWindow(true);
                // The option exists from macOS 14.2.
                if !children && objc2::runtime::NSObjectProtocol::respondsToSelector(
                        &*config,
                        objc2::sel!(setIncludeChildWindows:),
                    ) {
                    config.setIncludeChildWindows(false);
                }
            }
            let filter = unsafe {
                SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &exact)
            };
            let image_tx = tx.clone();
            let image_end = RcBlock::new(move |ptr: *mut CGImage, _: *mut NSError| {
                let result = unsafe { ptr.as_ref() }
                    .context("ScreenCaptureKit did not return an image")
                    .and_then(capture_rgb);
                let _ = image_tx.send(result);
            });
            unsafe {
                SCScreenshotManager::captureImageWithFilter_configuration_completionHandler(
                    &filter,
                    &config,
                    Some(&image_end),
                );
            }
        });
    });
    unsafe {
        SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true,true,&completion);
    }
    rx.recv_timeout(Duration::from_secs(8))
        .context("ScreenCaptureKit timed out")?
}
pub fn run_vision_worker(frame: &RgbImage) -> Result<Option<Vec<Line>>> {
    let mut child = Command::new(std::env::current_exe()?)
        .arg(VISION_WORKER_ARG)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut input = child
        .stdin
        .take()
        .context("Vision worker stdin unavailable")?;
    let write = input
        .write_all(&frame.width().to_le_bytes())
        .and_then(|_| input.write_all(&frame.height().to_le_bytes()))
        .and_then(|_| input.write_all(frame.as_raw()));
    drop(input);
    let result = child.wait_with_output()?;
    if result.status.code() == Some(VISION_WORKER_BUSY) {
        return Ok(None);
    }
    write?;
    ensure!(result.status.success(), "Vision worker failed");
    Ok(Some(serde_json::from_slice(&result.stdout)?))
}

/// A marker per installed binary (path, size, modification time) that its Vision
/// model is compiled. It lives in the temp directory, so a reboot that clears the
/// compiled model also clears the marker.
fn vision_warm_marker() -> Option<std::path::PathBuf> {
    use std::hash::{Hash, Hasher};
    let exe = std::env::current_exe().ok()?;
    let meta = std::fs::metadata(&exe).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    (&exe, meta.len(), meta.modified().ok()).hash(&mut hasher);
    Some(
        std::env::temp_dir()
            .join("kakaocli")
            .join(format!("vision-warm-{:016x}", hasher.finish())),
    )
}
pub fn vision_warm() -> bool {
    vision_warm_marker().is_some_and(|marker| marker.is_file())
}
pub fn mark_vision_warm() {
    if let Some(marker) = vision_warm_marker()
        && let Some(dir) = marker.parent()
        && std::fs::create_dir_all(dir).is_ok()
    {
        let _ = std::fs::write(marker, b"");
    }
}

pub fn vision_worker_main() -> Result<i32> {
    // Let a cold Vision compile finish if a read times out. Never leave a resident service.
    unsafe {
        alarm(90);
    }
    let mut stdin = std::io::stdin().lock();
    let mut width = [0u8; 4];
    let mut height = [0u8; 4];
    stdin.read_exact(&mut width)?;
    stdin.read_exact(&mut height)?;
    let (width, height) = (u32::from_le_bytes(width), u32::from_le_bytes(height));
    let count = u64::from(width) * u64::from(height);
    ensure!(
        (1..=32_000_000).contains(&count),
        "invalid Vision worker image size"
    );
    let mut bytes = vec![0; count as usize * 3];
    stdin.read_exact(&mut bytes)?;
    let frame = RgbImage::from_raw(width, height, bytes).context("invalid Vision worker frame")?;
    // One Vision request at a time. A worker still finishing an earlier request (the
    // first one after an install compiles Apple's model) is waited for instead of being
    // reported busy at once, which the caller read as an OCR timeout.
    let dir = std::env::temp_dir().join("kakaocli");
    let started = std::time::Instant::now();
    let _lock = loop {
        match crate::state_file(&dir, "vision-worker") {
            Ok(lock) => break lock,
            Err(_) if started.elapsed() < Duration::from_secs(20) => {
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(_) => return Ok(VISION_WORKER_BUSY),
        }
    };
    let lines = autoreleasepool(|_| ocr(&frame))?;
    serde_json::to_writer(std::io::stdout().lock(), &lines)?;
    Ok(0)
}

fn ocr(frame: &RgbImage) -> Result<Vec<Line>> {
    // The capture is already sized for vision; run one request on the caller's crop.
    let mut rgba = Vec::with_capacity(frame.width() as usize * frame.height() as usize * 4);
    for pixel in frame.as_raw().as_chunks::<3>().0 {
        rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
    }
    let bytes = CFData::from_bytes(&rgba);
    let provider =
        CGDataProvider::with_cf_data(Some(&bytes)).context("Vision image provider unavailable")?;
    let space = CGColorSpace::new_device_rgb().context("RGB color space unavailable")?;
    let cg = unsafe {
        CGImage::new(
            frame.width() as usize,
            frame.height() as usize,
            8,
            32,
            frame.width() as usize * 4,
            Some(&space),
            CGBitmapInfo(CGImageAlphaInfo::PremultipliedLast.0),
            Some(&provider),
            std::ptr::null(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
    .context("Vision image unavailable")?;
    let request = VNRecognizeTextRequest::new();
    // Ask the text request class, not VNRequest, for its supported revisions.
    let revisions: Retained<NSIndexSet> =
        unsafe { msg_send![VNRecognizeTextRequest::class(), supportedRevisions] };
    if revisions.count() != 0 {
        unsafe { request.setRevision(revisions.lastIndex()) };
    }
    request.setRecognitionLevel(VNRequestTextRecognitionLevel::Accurate);
    request.setRecognitionLanguages(&NSArray::from_retained_slice(&[
        NSString::from_str("ko-KR"),
        NSString::from_str("en-US"),
    ]));
    request.setUsesLanguageCorrection(false);
    let options = NSDictionary::dictionary();
    let handler = unsafe {
        VNImageRequestHandler::initWithCGImage_options(
            VNImageRequestHandler::alloc(),
            &cg,
            &options,
        )
    };
    handler
        .performRequests_error(&NSArray::from_slice(&[&*request as &VNRequest]))
        .map_err(|_| anyhow::anyhow!("Vision OCR failed"))?;
    let Some(result) = request.results() else {
        return Ok(vec![]);
    };
    Ok(result
        .iter()
        .filter_map(|r| {
            let top = r.topCandidates(1).firstObject()?;
            let b = unsafe { r.boundingBox() };
            Some(Line {
                text: top.string().to_string(),
                rect: [
                    b.origin.x as f32,
                    (1. - b.origin.y - b.size.height) as f32,
                    b.size.width as f32,
                    b.size.height as f32,
                ],
                score: Some(top.confidence()),
            })
        })
        .collect())
}
pub fn korean_word_ok(word: &str) -> bool {
    autoreleasepool(|_| {
        let checker = NSSpellChecker::sharedSpellChecker();
        let word = NSString::from_str(word);
        let language = NSString::from_str("ko");
        let missing = unsafe {
            checker.checkSpellingOfString_startingAt_language_wrap_inSpellDocumentWithTag_wordCount(
                &word,
                0,
                Some(&language),
                false,
                0,
                std::ptr::null_mut(),
            )
        };
        missing.length == 0
    })
}

fn ax_allowed() -> bool {
    (unsafe { AXIsProcessTrusted() }) && CGPreflightPostEventAccess()
}
fn ax_children(e: &CFType, key: &str) -> Vec<CFRetained<CFType>> {
    let Some(array) = ax_get(e, key).and_then(|a| a.downcast::<CFArray>().ok()) else {
        return Vec::new();
    };
    (0..array.count().min(1_000))
        .filter_map(|i| unsafe {
            array
                .value_at_index(i)
                .cast::<CFType>()
                .as_ref()
                .map(CFType::retain)
        })
        .collect()
}
fn ax_get(e: &CFType, key: &str) -> Option<CFRetained<CFType>> {
    let mut out = std::ptr::null_mut();
    let res = unsafe { AXUIElementCopyAttributeValue(e, &CFString::from_str(key), &mut out) };
    if res != 0 {
        return None;
    }
    Some(unsafe { CFRetained::from_raw(NonNull::new(out)?) })
}
fn ax_string(e: &CFType, key: &str) -> Option<String> {
    Some(ax_get(e, key)?.downcast::<CFString>().ok()?.to_string())
}
#[path = "macos/room_list.rs"]
mod room_list;
pub use room_list::unlock;
pub use room_list::{
    RoomRows, account, close_window, composer_point, conversation_bounds,
    list_index, login_click, login_controls, login_fill, open_indexed,
};

fn focus_edit(app: &CFType, w: &Window) -> Result<CFRetained<CFType>> {
    ensure!(
        is_unlocked() == Some(true)
            && front_app()
                .is_some_and(|a| a.processIdentifier() == i32::try_from(w.pid).unwrap_or_default()),
        "screen or app focus changed; stopped"
    );
    let win = ax_get(app, "AXFocusedWindow").context("cannot verify focused KakaoTalk window")?;
    ensure!(
        ax_string(&win, "AXTitle").as_deref() == Some(w.title.as_str()),
        "the exact conversation is not the active KakaoTalk window"
    );
    let field = ax_get(app, "AXFocusedUIElement").context("cannot verify conversation composer")?;
    ensure!(
        matches!(
            ax_string(&field, "AXRole").as_deref(),
            Some("AXTextArea") | Some("AXTextField")
        ),
        "KakaoTalk composer is not a verifiable text field"
    );
    Ok(field)
}
struct Foreground {
    previous: Option<Retained<NSRunningApplication>>,
    pid: i32,
}
impl Drop for Foreground {
    fn drop(&mut self) {
        if is_unlocked() == Some(true)
            && front_app()
                .is_some_and(|x| x.processIdentifier() == self.pid)
            && let Some(old) = &self.previous
            && old.processIdentifier() != self.pid
        {
            old.activateWithOptions(NSApplicationActivationOptions::empty());
        }
    }
}
pub fn send(w: &Window, text: &str, draft: bool, idle: u64) -> Result<()> {
    ensure!(ax_allowed(), "enable Accessibility for the terminal or CLI");
    guard(idle)?;
    let pid = i32::try_from(w.pid).unwrap_or_default();
    let _front = Foreground {
        previous: front_app(),
        pid,
    };
    let app = apps()
        .iter()
        .find(|a| a.processIdentifier() == pid)
        .context("KakaoTalk is no longer running")?;
    let ax = unsafe {
        CFRetained::from_raw(
            NonNull::new(AXUIElementCreateApplication(pid))
                .context("no KakaoTalk Accessibility object")?,
        )
    };
    // Raise the exact room window instead of demanding it was already focused;
    // another room can be frontmost after a read or a person's own use.
    let exact = ax_children(&ax, "AXWindows")
        .into_iter()
        .find(|e| ax_string(e, "AXTitle").as_deref() == Some(w.title.as_str()))
        .context("open the exact KakaoTalk conversation before sending")?;
    ensure!(
        app.activateWithOptions(NSApplicationActivationOptions::empty())
            || front_app()
                .is_some_and(|x| x.processIdentifier() == pid),
        "could not activate KakaoTalk"
    );
    unsafe {
        AXUIElementPerformAction(&*exact, &CFString::from_str("AXRaise"));
    }
    std::thread::sleep(Duration::from_millis(120));
    let focused = ax_get(&ax, "AXFocusedWindow")
        .context("the exact KakaoTalk conversation did not take focus")?;
    ensure!(
        ax_string(&focused, "AXTitle").as_deref() == Some(w.title.as_str()),
        "could not focus the exact conversation in KakaoTalk"
    );
    let target = windows()?
        .into_iter()
        .find(|v| v.id == w.id && v.title == w.title)
        .context("the exact chat window disappeared")?;
    guard(idle)?;
    let point = composer_point(&target)
        .context("KakaoTalk message input was not found; open the exact chat and retry")?;
    for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
        let ev = CGEvent::new_mouse_event(None, kind, point, CGMouseButton::Left)
            .context("could not create click")?;
        CGEvent::post_to_pid(pid, Some(&ev));
    }
    std::thread::sleep(Duration::from_millis(85));
    let field = focus_edit(&ax, w)?;
    ensure!(
        ax_string(&field, "AXValue").as_deref() == Some(""),
        "composer contains a draft or its contents are not verifiable"
    );
    if text.contains('\n') {
        // A typed line break could be the Return that sends, so the field gets the text at once.
        ensure!(
            unsafe {
                AXUIElementSetAttributeValue(
                    &field,
                    &CFString::from_str("AXValue"),
                    &CFString::from_str(text),
                )
            } == 0,
            "KakaoTalk did not take a text of several lines; Return was not sent"
        );
    } else {
        let mut units = Vec::new();
        for c in text.chars() {
            units.extend_from_slice(c.encode_utf16(&mut [0; 2]));
            if units.len() >= 16 {
                unicode(pid, &units)?;
                units.clear();
            }
        }
        if !units.is_empty() {
            unicode(pid, &units)?;
        }
    }
    std::thread::sleep(Duration::from_millis(180));
    let actual = focus_edit(&ax, w)?;
    ensure!(
        *actual == *field
            && ax_string(&actual, "AXValue").is_some_and(|v| crate::lines_as_lf(&v) == text),
        "composer did not verify the full text; Return was not sent"
    );
    if draft {
        return Ok(());
    }
    for key_down in [true, false] {
        let ev = CGEvent::new_keyboard_event(None, 36, key_down)
            .context("could not create Return event")?;
        CGEvent::set_flags(Some(&ev), CGEventFlags::empty());
        CGEvent::post_to_pid(pid, Some(&ev));
    }
    Ok(())
}
fn unicode(pid: i32, units: &[u16]) -> Result<()> {
    for key_down in [true, false] {
        let ev = CGEvent::new_keyboard_event(None, 0, key_down)
            .context("could not create text event")?;
        unsafe {
            CGEvent::keyboard_set_unicode_string(Some(&ev), units.len() as u64, units.as_ptr());
        }
        CGEvent::set_flags(Some(&ev), CGEventFlags::empty());
        CGEvent::post_to_pid(pid, Some(&ev));
    }
    Ok(())
}
pub fn doctor() -> Map<String, Value> {
    let (unlocked, idle) = idle_state()
        .map(|(u, i)| (Some(u), Some(i)))
        .unwrap_or((None, None));
    Map::from_iter([
        ("platform".into(), json!("macos")),
        ("version".into(), json!(version())),
        (
            "screen_recording".into(),
            json!(CGPreflightScreenCaptureAccess()),
        ),
        ("accessibility".into(), json!(ax_allowed())),
        ("unlocked_interactive_desktop".into(), json!(unlocked)),
        ("idle_seconds_observed".into(), json!(idle)),
        (
            "native_ocr".into(),
            json!({"present":true,"improves":"on-device Korean and English Apple Vision OCR"}),
        ),
    ])
}

pub use room_list::chat_list_shown;

pub fn login_required() -> bool {
    false
}
