use crate::{
    Profile, Window, exact_room,
    index::{Pane, Room},
    normal,
    ocr::{self, Line},
};
use anyhow::{Context, Result, bail, ensure};
use image::RgbImage;
use serde_json::{Map, Value, json};
use std::{
    ffi::c_void,
    mem::size_of,
    os::windows::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    time::Duration,
};
use windows::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    Storage::{FileSystem::*, Xps::*},
    System::{
        DataExchange::*, Diagnostics::ToolHelp::*, Memory::*, Registry::*,
        RemoteDesktop::ProcessIdToSessionId, StationsAndDesktops::*,
        SystemInformation::{GetLocalTime, GetTickCount}, Threading::*, WinRT::*,
    },
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::DataWriter,
    core::{HSTRING, PCWSTR, PWSTR, w},
};

pub const OCR_NAME: &str = "windows-media-ocr-ko";
const MAX_PIXELS: usize = 32_000_000;
/// How many list pages a room search scrolls before it gives up.
const MAX_LIST_PAGES: usize = 12;
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}
fn hwnd(id: usize) -> HWND {
    HWND(id as *mut c_void)
}
fn window_title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}
fn image_path(pid: u32) -> Option<PathBuf> {
    let handle =
        Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?);
    let mut buf = vec![0; 32768];
    let mut size = buf.len() as u32;
    unsafe {
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut size,
        )
    }
    .ok()?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(
        &buf[..size as usize],
    )))
}
fn app_pids() -> Result<Vec<u32>> {
    let ss = Handle(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)? });
    let mut p = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    unsafe {
        Process32FirstW(ss.0, &mut p)?;
    }
    let mut out = Vec::new();
    loop {
        let n = p
            .szExeFile
            .iter()
            .position(|v| *v == 0)
            .unwrap_or(p.szExeFile.len());
        if String::from_utf16_lossy(&p.szExeFile[..n]).eq_ignore_ascii_case("KakaoTalk.exe") {
            out.push(p.th32ProcessID);
        }
        if unsafe { Process32NextW(ss.0, &mut p) }.is_err() {
            break;
        }
    }
    Ok(out)
}
struct Dpi(DPI_AWARENESS_CONTEXT);
impl Dpi {
    fn aware() -> Self {
        Self(unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) })
    }
}
impl Drop for Dpi {
    fn drop(&mut self) {
        if !self.0.0.is_null() {
            unsafe {
                SetThreadDpiAwarenessContext(self.0);
            }
        }
    }
}
fn rect(h: HWND) -> Result<[i32; 4]> {
    let mut r = RECT::default();
    unsafe {
        GetWindowRect(h, &mut r)?;
    }
    Ok([r.left, r.top, r.right - r.left, r.bottom - r.top])
}
pub fn installed() -> bool {
    executable().is_some()
}
pub fn running() -> bool {
    app_pids().is_ok_and(|v| !v.is_empty())
}
pub fn windows() -> Result<Vec<Window>> {
    enumerate_windows(false)
}
pub fn login_windows() -> Result<Vec<Window>> {
    enumerate_windows(true)
}
/// The minimized KakaoTalk windows, which `windows` leaves out: only a copy reads them as they are.
pub fn minimized() -> Vec<Window> {
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        if unsafe { IsIconic(h).as_bool() && IsWindowVisible(h).as_bool() } {
            unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(h);
        }
        BOOL(1)
    }
    let pids = app_pids().unwrap_or_default();
    let mut found = Vec::<HWND>::new();
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut found as *mut _ as isize));
    }
    let window = |h: HWND| {
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let (id, title) = (h.0 as usize, window_title(h));
        pids.contains(&pid).then_some(Window { id, pid, title, rect: [0; 4], front: false })
    };
    found.into_iter().filter_map(window).filter(|w| !w.title.is_empty()).collect()
}
/// Show a minimized room again, without activating it.
pub fn restore(w: &Window) -> Result<()> {
    guard(0)?;
    let h = same_window(w)?;
    let _ = unsafe { ShowWindow(h, SW_SHOWNOACTIVATE) };
    wait_until(Duration::from_secs(2), || {
        windows().ok()?.iter().any(|now| now.id == w.id).then_some(())
    })
    .context("KakaoTalk did not show the minimized room again; open it and try again")
}
/// A minimized room shown behind every other window for one capture, without activating it.
pub struct Shown(HWND);
impl Shown {
    pub fn new(w: &Window) -> Option<(Self, Window)> {
        let h = same_window(w).ok()?;
        if !unsafe { IsIconic(h) }.as_bool() {
            return None;
        }
        unsafe {
            let _ = ShowWindow(h, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        let shown = Self(h);
        std::thread::sleep(Duration::from_millis(150));
        let now = windows().ok()?.into_iter().find(|now| now.id == w.id)?;
        Some((shown, now))
    }
}
impl Drop for Shown {
    fn drop(&mut self) {
        unsafe {
            let _ = ShowWindow(self.0, SW_SHOWMINNOACTIVE);
        }
    }
}
fn enumerate_windows(include_untitled: bool) -> Result<Vec<Window>> {
    struct State {
        pids: Vec<u32>,
        front: HWND,
        windows: Vec<Window>,
        include_untitled: bool,
    }
    unsafe extern "system" fn callback(h: HWND, arg: LPARAM) -> BOOL {
        let s = unsafe { &mut *(arg.0 as *mut State) };
        let mut pid = 0;
        unsafe {
            GetWindowThreadProcessId(h, Some(&mut pid));
        }
        if s.pids.contains(&pid) && unsafe { IsWindowVisible(h).as_bool() } {
            let title = window_title(h);
            // Do not include untitled notification overlays or helper windows.
            if (!title.is_empty() || s.include_untitled && h == s.front)
                && let Ok(rect) = rect(h)
                && rect[2] >= 100
                && rect[3] >= 140
            {
                s.windows.push(Window {
                    id: h.0 as usize,
                    pid,
                    title,
                    rect,
                    front: h == s.front,
                });
            }
        }
        BOOL(1)
    }
    let pids = app_pids()?;
    if pids.is_empty() {
        return Ok(vec![]);
    }
    let _dpi = Dpi::aware();
    let mut s = State {
        pids,
        front: unsafe { GetForegroundWindow() },
        windows: vec![],
        include_untitled,
    };
    unsafe {
        EnumWindows(Some(callback), LPARAM(&mut s as *mut State as isize))?;
    }
    Ok(s.windows)
}
fn reg_path(root: HKEY, sub: PCWSTR) -> Option<PathBuf> {
    let mut buf = vec![0u16; 16384];
    let mut size = (buf.len() * 2) as u32;
    if unsafe {
        RegGetValueW(
            root,
            sub,
            None,
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    } != ERROR_SUCCESS
    {
        return None;
    }
    let end = buf.iter().position(|v| *v == 0)?;
    Some(PathBuf::from(std::ffi::OsString::from_wide(&buf[..end])))
}
fn installed_executable() -> Option<PathBuf> {
    let app_path = w!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\KakaoTalk.exe");
    let mut candidates: Vec<PathBuf> = [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE]
        .into_iter()
        .filter_map(|r| reg_path(r, app_path))
        .collect();
    candidates.extend(
        ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
            .into_iter()
            .filter_map(std::env::var_os)
            .map(|v| {
                PathBuf::from(v)
                    .join("Kakao")
                    .join("KakaoTalk")
                    .join("KakaoTalk.exe")
            }),
    );
    candidates.retain(|p| p.is_file());
    // An in-place upgrade can leave the previous major folder behind. Run the
    // newest installed build, not whichever folder happens to be listed first.
    candidates.into_iter().max_by_key(|p| version_key(p))
}
fn version_key(path: &Path) -> (u64, u64, u64, u64) {
    let Some(raw) = file_version(path) else {
        return (0, 0, 0, 0);
    };
    let mut parts = raw.split('.').map(|p| p.parse::<u64>().unwrap_or(0));
    (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    )
}
fn executable() -> Option<PathBuf> {
    let running = app_pids().ok().into_iter().flatten().find_map(image_path);
    running.or_else(installed_executable)
}
fn file_version(path: &Path) -> Option<String> {
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let file = PCWSTR(wide.as_ptr());
    let size = unsafe { GetFileVersionInfoSizeW(file, None) };
    if size == 0 || size > 1024 * 1024 {
        return None;
    }
    // Use an aligned allocation; VerQueryValue returns a pointer inside this buffer.
    let mut buf = vec![0u32; (size as usize).div_ceil(4)];
    unsafe { GetFileVersionInfoW(file, None, size, buf.as_mut_ptr().cast()) }.ok()?;
    let mut raw = std::ptr::null_mut();
    let mut n = 0;
    if !unsafe { VerQueryValueW(buf.as_ptr().cast(), w!("\\"), &mut raw, &mut n) }.as_bool()
        || raw.is_null()
        || n < size_of::<VS_FIXEDFILEINFO>() as u32
    {
        return None;
    }
    let v = unsafe { raw.cast::<VS_FIXEDFILEINFO>().read_unaligned() };
    let (hi, lo) = if v.dwProductVersionMS == 0 {
        (v.dwFileVersionMS, v.dwFileVersionLS)
    } else {
        (v.dwProductVersionMS, v.dwProductVersionLS)
    };
    Some(format!(
        "{}.{}.{}.{}",
        hi >> 16,
        hi & 0xffff,
        lo >> 16,
        lo & 0xffff
    ))
}
pub fn version() -> Option<String> {
    file_version(&executable()?)
}
/// The newest installed build, which differs from the running process until the
/// old version is restarted after an in-place upgrade.
pub fn installed_version() -> Option<String> {
    file_version(&installed_executable()?)
}
pub fn start() -> Result<()> {
    let installed = installed_executable()
        .context("KakaoTalk executable not found; install KakaoTalk first")?;
    if running() {
        // An in-place upgrade leaves the old build running until it is restarted.
        if version() == file_version(&installed) {
            return Ok(());
        }
        quit()?;
        std::thread::sleep(Duration::from_millis(500));
        ensure!(!running(), "close the old KakaoTalk from its tray Quit action");
    }
    std::process::Command::new(installed).spawn()?;
    Ok(())
}
/// Close one conversation window that this invocation opened.
///
/// `quit` closes every window, including the person's own rooms, so a read of a
/// room the tool opened tidies up with this instead. Only the exact window handle
/// and title are closed, and only when it still belongs to KakaoTalk.
pub fn close_window(w: &Window) -> Result<()> {
    let Ok(h) = checked_window(w) else {
        return Ok(());
    };
    let person = foreground_window();
    unsafe {
        PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0))?;
    }
    for _ in 0..20 {
        if !windows().is_ok_and(|all| all.iter().any(|open| open.id == w.id)) {
            // KakaoTalk puts its main window in front when a room closes.
            if let Some(id) = person {
                restore_foreground(id);
            }
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(60));
    }
    bail!("KakaoTalk did not close the conversation window it opened")
}
pub fn quit() -> Result<()> {
    let windows = windows()?;
    if windows.is_empty() && running() {
        bail!("KakaoTalk has no closeable window; use Quit in the system tray");
    }
    // Native close is graceful. Some versions keep the tray process after closing.
    for w in windows {
        unsafe {
            PostMessageW(Some(hwnd(w.id)), WM_CLOSE, WPARAM(0), LPARAM(0))?;
        }
    }
    std::thread::sleep(Duration::from_millis(750));
    ensure!(
        !running(),
        "KakaoTalk stayed in the tray or showed a prompt; use its Quit action manually"
    );
    Ok(())
}
fn desktop_name(d: HDESK) -> Option<String> {
    let mut buf = [0u16; 128];
    unsafe {
        GetUserObjectInformationW(
            HANDLE(d.0),
            UOI_NAME,
            Some(buf.as_mut_ptr().cast()),
            (buf.len() * 2) as u32,
            None,
        )
    }
    .ok()?;
    let end = buf.iter().position(|v| *v == 0)?;
    Some(String::from_utf16_lossy(&buf[..end]))
}
fn unlocked() -> bool {
    let mut session = 0;
    if unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut session) }.is_err() || session == 0
    {
        return false;
    }
    if session_locked(session) == Some(true) {
        return false;
    }
    let Ok(desktop) =
        (unsafe { OpenInputDesktop(DESKTOP_CONTROL_FLAGS(0), false, DESKTOP_READOBJECTS) })
    else {
        return false;
    };
    let name = desktop_name(desktop);
    unsafe {
        let _ = CloseDesktop(desktop);
    }
    let caller = unsafe { GetThreadDesktop(GetCurrentThreadId()) }
        .ok()
        .and_then(desktop_name);
    name.as_deref() == Some("Default") && caller.as_deref() == Some("Default")
}
fn last_input() -> Result<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    ensure!(
        unsafe { GetLastInputInfo(&mut info) }.as_bool(),
        "cannot measure input idle time"
    );
    Ok(info.dwTime)
}
pub fn idle_state() -> Result<(bool, f64)> {
    Ok((
        unlocked(),
        f64::from(unsafe { GetTickCount() }.wrapping_sub(last_input()?)) / 1000.0,
    ))
}
/// Whether the desktop can take input at all. The person's own intensity is not
/// a gate: a request from the person at the PC is the permission, and reads and
/// navigation run on window messages without taking their pointer or focus.
pub fn guard(_min_idle: u64) -> Result<()> {
    ensure!(
        unlocked(),
        "screen is locked, secure, or not in this interactive desktop"
    );
    Ok(())
}
fn checked_window(w: &Window) -> Result<HWND> {
    let h = same_window(w)?;
    ensure!(
        !unsafe { IsIconic(h).as_bool() },
        "restore the minimized chat window first"
    );
    Ok(h)
}
/// The window `w` still names, minimized or not.
fn same_window(w: &Window) -> Result<HWND> {
    let h = hwnd(w.id);
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    ensure!(
        pid == w.pid && pid != 0 && window_title(h) == w.title,
        "the exact KakaoTalk window is no longer available"
    );
    Ok(h)
}
struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            if !self.old.0.is_null() {
                SelectObject(self.dc, self.old);
            }
            if !self.bmp.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            }
            let _ = DeleteDC(self.dc);
        }
    }
}
pub fn capture(w: &Window) -> Result<RgbImage> {
    ensure!(
        unlocked(),
        "capture unavailable outside an unlocked interactive desktop"
    );
    let _dpi = Dpi::aware();
    let h = checked_window(w)?;
    let [_, _, width, height] = rect(h)?;
    // PrintWindow paints at the app's DPI, not the destination monitor's DPI.
    // A system-DPI app moved from a 200% monitor can otherwise render only a quarter of the window.
    let app_dpi = unsafe { GetDpiForWindow(h) };
    let monitor = unsafe { MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST) };
    let (mut monitor_x, mut monitor_y) = (0u32, 0u32);
    let scale =
        if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut monitor_x, &mut monitor_y) }
            .is_ok()
            && monitor_x > 0
            && monitor_y > 0
            && app_dpi > 0
        {
            (
                f64::from(app_dpi) / f64::from(monitor_x),
                f64::from(app_dpi) / f64::from(monitor_y),
            )
        } else {
            (1.0, 1.0)
        };
    let (width, height) = (
        (f64::from(width) * scale.0.max(1.0)).round() as i32,
        (f64::from(height) * scale.1.max(1.0)).round() as i32,
    );
    ensure!(
        width > 0 && height > 0 && width as usize * height as usize <= MAX_PIXELS,
        "invalid capture dimensions"
    );
    let mut surf = Surface {
        dc: unsafe { CreateCompatibleDC(None) },
        bmp: HBITMAP::default(),
        old: HGDIOBJ::default(),
    };
    ensure!(!surf.dc.0.is_null(), "cannot create a capture surface");
    let info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = std::ptr::null_mut();
    surf.bmp =
        unsafe { CreateDIBSection(Some(surf.dc), &info, DIB_RGB_COLORS, &mut pixels, None, 0)? };
    surf.old = unsafe { SelectObject(surf.dc, HGDIOBJ(surf.bmp.0)) };
    ensure!(
        !pixels.is_null() && !surf.old.0.is_null(),
        "cannot select the capture buffer"
    );
    ensure!(
        unsafe { PrintWindow(h, surf.dc, PRINT_WINDOW_FLAGS(2)) }.as_bool(),
        "KakaoTalk window capture failed"
    );
    let data = unsafe {
        std::slice::from_raw_parts(pixels.cast::<u8>(), width as usize * height as usize * 4)
    };
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    for bgra in data.as_chunks::<4>().0 {
        rgb.extend_from_slice(&[bgra[2], bgra[1], bgra[0]]);
    }
    ensure!(
        rgb.as_chunks::<3>().0.iter().any(|p| p != &rgb[..3]),
        "window capture was blank; open or restore the chat window"
    );
    RgbImage::from_raw(width as u32, height as u32, rgb).context("invalid capture buffer")
}
struct Winrt;
impl Winrt {
    fn ensure() -> Result<()> {
        // Keep one apartment alive across the doctor probe and later OCR calls on this thread.
        thread_local! {
            static APARTMENT: windows::core::Result<Winrt> = unsafe { RoInitialize(RO_INIT_MULTITHREADED).map(|()| Winrt) };
        }
        APARTMENT.with(|state| {
            state
                .as_ref()
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!("initialize Windows Runtime: {e}"))
        })
    }
}
impl Drop for Winrt {
    fn drop(&mut self) {
        unsafe {
            RoUninitialize();
        }
    }
}
fn ko_engine() -> windows::core::Result<OcrEngine> {
    let lang = Language::CreateLanguage(&HSTRING::from("ko-KR"))?;
    OcrEngine::TryCreateFromLanguage(&lang)
}
pub fn ocr(frame: &RgbImage) -> Result<Vec<Line>> {
    Winrt::ensure()?;
    let engine = ko_engine().context("install the Korean OCR language capability in Windows")?;
    let max = OcrEngine::MaxImageDimension()?;
    let big = frame.width().max(frame.height());
    // A 100% DPI list window is under 1,000 px tall and its names are too small at 2x.
    let target = big.saturating_mul(if big < 1200 { 3 } else { 2 }).min(max);
    let resized;
    let src = if target != big {
        let w = ((u64::from(frame.width()) * u64::from(target)) / u64::from(big)) as u32;
        let h = ((u64::from(frame.height()) * u64::from(target)) / u64::from(big)) as u32;
        resized = image::imageops::resize(
            frame,
            w.max(1),
            h.max(1),
            image::imageops::FilterType::Triangle,
        );
        &resized
    } else {
        frame
    };
    let mut bytes = Vec::with_capacity(src.as_raw().len() / 3 * 4);
    for p in src.as_raw().as_chunks::<3>().0 {
        bytes.extend_from_slice(&[p[2], p[1], p[0], 255]);
    }
    let writer = DataWriter::new()?;
    writer.WriteBytes(&bytes)?;
    let data = writer.DetachBuffer()?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(
        &data,
        BitmapPixelFormat::Bgra8,
        src.width() as i32,
        src.height() as i32,
    )?;
    let result = engine.RecognizeAsync(&bitmap)?.get()?;
    let mut out = Vec::new();
    for line in result.Lines()? {
        // Separate timestamp and message words sharing an OCR line when their gap is large.
        let mut group: Option<(String, [f32; 4])> = None;
        let emit = |out: &mut Vec<Line>, (text, r): (String, [f32; 4])| {
            out.push(Line {
                text,
                rect: [
                    r[0] / src.width() as f32,
                    r[1] / src.height() as f32,
                    (r[2] - r[0]) / src.width() as f32,
                    (r[3] - r[1]) / src.height() as f32,
                ],
                score: None,
            })
        };
        for word in line.Words()? {
            let w = word.BoundingRect()?;
            let text = word.Text()?.to_string();
            if group
                .as_ref()
                .is_some_and(|(_, r)| w.X - r[2] > (w.Height * 0.83).max(9.0))
            {
                emit(&mut out, group.take().unwrap());
            }
            if let Some((s, r)) = &mut group {
                s.push(' ');
                s.push_str(&text);
                r[0] = r[0].min(w.X);
                r[1] = r[1].min(w.Y);
                r[2] = r[2].max(w.X + w.Width);
                r[3] = r[3].max(w.Y + w.Height);
            } else {
                group = Some((text, [w.X, w.Y, w.X + w.Width, w.Y + w.Height]));
            }
        }
        if let Some(row) = group {
            emit(&mut out, row);
        }
    }
    Ok(out)
}
/// OCR one part of a window, given in window fractions [left, top, right, bottom]; the
/// lines come back in whole-window fractions. A smaller image reads several times faster.
fn ocr_region(frame: &RgbImage, part: [f32; 4]) -> Result<Vec<Line>> {
    let (w, h) = (frame.width() as f32, frame.height() as f32);
    let x0 = (part[0] * w).max(0.0) as u32;
    let y0 = (part[1] * h).max(0.0) as u32;
    let x1 = ((part[2] * w) as u32).min(frame.width());
    let y1 = ((part[3] * h) as u32).min(frame.height());
    ensure!(x1 > x0 + 10 && y1 > y0 + 10, "the KakaoTalk window is too small to read");
    let crop = image::imageops::crop_imm(frame, x0, y0, x1 - x0, y1 - y0).to_image();
    let (fx, fy) = ((x1 - x0) as f32 / w, (y1 - y0) as f32 / h);
    let (ox, oy) = (x0 as f32 / w, y0 as f32 / h);
    Ok(ocr(&crop)?
        .into_iter()
        .map(|mut l| {
            l.rect = [ox + l.rect[0] * fx, oy + l.rect[1] * fy, l.rect[2] * fx, l.rect[3] * fy];
            l
        })
        .collect())
}
/// Wait until a room this run opened shows its conversation. 26.11 shows the new window
/// blank for a moment, then paints it in steps; a capture in between read no text at all
/// (2026-12-19). The wait ends when a painted capture repeats unchanged; an empty or
/// animated room ends it at the limit.
pub fn wait_drawn(w: &Window) {
    let started = std::time::Instant::now();
    let mut last = None;
    while started.elapsed() < Duration::from_millis(1200) {
        let now = capture(w).ok().filter(|frame| !blank(frame)).map(|frame| crate::digest(frame.as_raw()));
        if now.is_some() && now == last {
            break;
        }
        last = now;
        std::thread::sleep(Duration::from_millis(50));
    }
    crate::timing::lap("draw_wait", started);
}
/// Whether the middle of a capture is one flat color, as before KakaoTalk paints a room.
fn blank(frame: &RgbImage) -> bool {
    let (w, h) = frame.dimensions();
    let mut counts = std::collections::HashMap::new();
    let mut total = 0u32;
    for y in (h / 10..h * 4 / 5).step_by(3) {
        for x in (0..w).step_by(3) {
            let [r, g, b] = frame.get_pixel(x, y).0;
            *counts.entry([r >> 3, g >> 3, b >> 3]).or_insert(0u32) += 1;
            total += 1;
        }
    }
    let top = counts.values().max().copied().unwrap_or(0);
    total == 0 || u64::from(top) * 1000 >= u64::from(total) * 997
}
pub fn doctor() -> Map<String, Value> {
    let (screen, idle) = idle_state()
        .map(|(s, i)| (Some(s), Some(i)))
        .unwrap_or((None, None));
    let ko = Winrt::ensure().is_ok() && ko_engine().is_ok();
    Map::from_iter([
        ("platform".into(), json!("windows")),
        ("version".into(), json!(version())),
        ("unlocked_interactive_desktop".into(), json!(screen)),
        ("idle_seconds_observed".into(), json!(idle)),
        (
            "native_ocr".into(),
            json!({"present":ko,"improves":"local Korean OCR; install the Korean OCR capability if absent"}),
        ),
    ])
}
struct ClipboardOpen;
impl ClipboardOpen {
    fn open(owner: HWND) -> Result<Self> {
        unsafe {
            OpenClipboard(Some(owner))?;
        }
        Ok(Self)
    }
    /// Another program holds the clipboard for a moment after every change of it.
    fn wait(owner: HWND) -> Result<Self> {
        for _ in 0..200 {
            if let Ok(open) = Self::open(owner) {
                return Ok(open);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Self::open(owner)
    }
}
impl Drop for ClipboardOpen {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}
struct Clipboard {
    owner: HWND,
    original: Vec<(u32, Vec<u8>)>,
    /// Our text went onto the clipboard and has to come off again.
    installed: bool,
}
impl Clipboard {
    fn new() -> Result<Self> {
        let owner = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?
        };
        Ok(Self {
            owner,
            original: vec![],
            installed: false,
        })
    }
    /// Keep what is on the opened clipboard. Only plain text can be put back exactly, and
    /// the `also` named formats a browser adds to it; anything else is refused.
    fn save(&mut self, also: &[&str]) -> Result<()> {
        let mut format = 0;
        let history = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
        let cloud = unsafe { RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")) };
        ensure!(
            history != 0 && cloud != 0,
            "clipboard privacy formats unavailable"
        );
        let name = |format: u32| {
            let mut name = [0u16; 128];
            let n = unsafe { GetClipboardFormatNameW(format, &mut name) }.max(0) as usize;
            String::from_utf16_lossy(&name[..n])
        };
        let mut all = Vec::new();
        while let next @ 1.. = unsafe { EnumClipboardFormats(all.last().copied().unwrap_or(0)) } {
            all.push(next);
        }
        let owned = unsafe { GetClipboardOwner() }
            .is_ok_and(|owner| unsafe { IsWindow(Some(owner)) }.as_bool());
        if ole_remains(&all.iter().map(|format| name(*format)).collect::<Vec<_>>(), owned) {
            return Ok(());
        }
        loop {
            unsafe {
                SetLastError(ERROR_SUCCESS);
                format = EnumClipboardFormats(format);
            }
            if format == 0 {
                unsafe {
                    GetLastError().ok()?;
                }
                break;
            }
            ensure!(
                [1, 7, 13, 16, history, cloud].contains(&format)
                    || also.contains(&name(format).as_str()),
                "clipboard is not plain text; refusing to overwrite it"
            );
            let h = unsafe { GetClipboardData(format)? };
            let mem = HGLOBAL(h.0);
            let n = unsafe { GlobalSize(mem) };
            ensure!(
                (1..=8 * 1024 * 1024).contains(&n),
                "clipboard data is not restorable"
            );
            let raw = unsafe { GlobalLock(mem) }.cast::<u8>();
            ensure!(!raw.is_null(), "clipboard data is not readable");
            self.original.push((
                format,
                unsafe { std::slice::from_raw_parts(raw, n) }.to_vec(),
            ));
            unsafe {
                let _ = GlobalUnlock(mem);
            }
        }
        Ok(())
    }
    fn install(&mut self, text: &str) -> Result<()> {
        let _open = ClipboardOpen::open(self.owner)?;
        self.save(&[])?;
        let history = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
        let cloud = unsafe { RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")) };
        let utf16: Vec<_> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        unsafe {
            EmptyClipboard()?;
        }
        self.installed = true;
        Self::put(history, &[0; 4])
            .and_then(|()| Self::put(cloud, &[0; 4]))
            .and_then(|()| Self::put(13, &utf16))
    }
    fn put(format: u32, bytes: &[u8]) -> Result<()> {
        let mem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len())? };
        let raw = unsafe { GlobalLock(mem) }.cast::<u8>();
        if raw.is_null() {
            unsafe {
                let _ = GlobalFree(Some(mem));
            }
            bail!("clipboard allocation is inaccessible");
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), raw, bytes.len());
            let _ = GlobalUnlock(mem);
            if let Err(e) = SetClipboardData(format, Some(HANDLE(mem.0))) {
                let _ = GlobalFree(Some(mem));
                return Err(e.into());
            }
        }
        Ok(())
    }
    /// The text `pid` just put on the clipboard, with the kept content back in its place before
    /// anybody else can open the clipboard. Nothing, and nothing changed, when it is another's.
    fn exchange(&mut self, pid: u32) -> Result<Option<String>> {
        let _open = ClipboardOpen::wait(self.owner)?;
        let mut owner = 0;
        if let Ok(h) = unsafe { GetClipboardOwner() } {
            unsafe { GetWindowThreadProcessId(h, Some(&mut owner)) };
        }
        if owner != pid {
            return Ok(None);
        }
        let mut text = None;
        if let Ok(h) = unsafe { GetClipboardData(13) } {
            let mem = HGLOBAL(h.0);
            let units = unsafe { GlobalSize(mem) } / 2;
            let raw = unsafe { GlobalLock(mem) }.cast::<u16>();
            if !raw.is_null() {
                let all = unsafe { std::slice::from_raw_parts(raw, units) };
                let end = all.iter().position(|unit| *unit == 0).unwrap_or(units);
                text = Some(String::from_utf16_lossy(&all[..end]));
                unsafe {
                    let _ = GlobalUnlock(mem);
                }
            }
        }
        unsafe {
            EmptyClipboard()?;
        }
        for (id, bytes) in &self.original {
            Self::put(*id, bytes).context("could not put the clipboard text back")?;
        }
        Ok(text)
    }
    fn restore(&mut self) -> Result<()> {
        if self.installed {
            let _open = ClipboardOpen::wait(self.owner)?;
            // It is ours until another program empties it. The sequence number does not tell:
            // Windows raises it again when the clipboard is closed (measured 2026-12-24), and
            // the sign-in password or the sent text then stayed there.
            if unsafe { GetClipboardOwner() }.is_ok_and(|owner| owner == self.owner) {
                unsafe {
                    EmptyClipboard()?;
                }
                for (id, bytes) in &self.original {
                    Self::put(*id, bytes)?;
                }
            }
            self.installed = false;
        }
        Ok(())
    }
}
/// Whether the clipboard holds only what OLE leaves behind when the program that offered an object
/// is gone: its two marks, with nothing to read and nobody to ask, so there is nothing to keep.
fn ole_remains(formats: &[String], owned: bool) -> bool {
    !owned
        && !formats.is_empty()
        && formats.iter().all(|name| ["DataObject", "Ole Private Data"].contains(&name.as_str()))
}
#[cfg(test)]
#[test]
fn only_an_abandoned_ole_object_counts_as_an_empty_clipboard() {
    let is = |formats: &[&str], owned| {
        ole_remains(&formats.iter().map(|name| name.to_string()).collect::<Vec<_>>(), owned)
    };
    assert!(is(&["DataObject", "Ole Private Data"], false));
    // Somebody can still deliver it.
    assert!(!is(&["DataObject", "Ole Private Data"], true));
    // Standard formats such as text and pictures have no name.
    assert!(!is(&["DataObject", "", "Ole Private Data"], false));
    assert!(!is(&["DataObject", "FileNameW", "Ole Private Data"], false));
    assert!(!is(&[], false));
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.restore();
        unsafe {
            let _ = DestroyWindow(self.owner);
        }
    }
}
/// The local date.
pub fn today() -> (u16, u8, u8) {
    let now = unsafe { GetLocalTime() };
    (now.wYear, now.wMonth as u8, now.wDay as u8)
}

/// Reasons to read one screen by OCR instead of KakaoTalk's own copy.
const NO_LIST: &str = "the room shows no single message list; read one screen by OCR";
const NOT_TEXT: &str = "the clipboard holds more than text; read one screen by OCR";
const NOT_COPIED: &str = "KakaoTalk copied nothing; read one screen by OCR";
/// The one reason that a moment later may be gone.
pub const TYPING: &str = "keys kept coming in KakaoTalk; read one screen by OCR";
/// What a browser puts beside a copied text; its bytes go back unchanged.
const WITH_TEXT: [&str; 5] = [
    "HTML Format",
    "Rich Text Format",
    "Chromium internal source URL",
    "Chromium internal source RFH token",
    "ExcludeClipboardContentFromMonitorProcessing",
];
/// With KakaoTalk in front a key pressed during the copy would become a shortcut (Ctrl+W closes
/// the room; measured 2026-12-24), so the copy goes into a gap between the person's keys.
const GAP: Duration = Duration::from_millis(300);
/// How long one read waits for such gaps altogether.
const PATIENCE: Duration = Duration::from_secs(2);

/// One room's message list, read by KakaoTalk's own "select all" and "copy" keys. They are posted
/// to that list alone: no window comes to the front and the pointer stays. When it is dropped the
/// list is at its end again and nothing stays selected.
pub struct RoomCopy {
    window: Window,
    list: HWND,
    thread: u32,
    scrolled: bool,
    selected: bool,
    /// What the read has waited for the person's keys.
    pub waited: Duration,
}
impl RoomCopy {
    pub fn new(w: &Window) -> std::result::Result<Self, &'static str> {
        unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
            let mut name = [0u16; 128];
            let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
            if String::from_utf16_lossy(&name[..n]).starts_with("EVA_VH_ListControl")
                && unsafe { IsWindowVisible(h) }.as_bool()
            {
                unsafe { &mut *(data.0 as *mut Vec<HWND>) }.push(h);
            }
            BOOL(1)
        }
        let h = same_window(w).map_err(|_| NO_LIST)?;
        let mut lists = Vec::<HWND>::new();
        unsafe {
            let _ = EnumChildWindows(Some(h), Some(visit), LPARAM(&mut lists as *mut _ as isize));
        }
        let [list] = lists.as_slice() else {
            return Err(NO_LIST);
        };
        Ok(Self {
            window: w.clone(),
            list: *list,
            thread: unsafe { GetWindowThreadProcessId(*list, None) },
            scrolled: false,
            selected: false,
            waited: Duration::ZERO,
        })
    }

    /// Width and height of the list in pixels at 100 %.
    pub fn size(&self) -> (f64, f64) {
        let _dpi = Dpi::aware();
        let [_, _, width, height] = rect(self.list).unwrap_or([0; 4]);
        let scale = f64::from(unsafe { GetDpiForWindow(self.list) }.max(96)) / 96.0;
        (f64::from(width.max(200)) / scale, f64::from(height.max(200)) / scale)
    }

    fn in_front(&self) -> bool {
        let front = unsafe { GetForegroundWindow() };
        !front.0.is_null() && unsafe { GetWindowThreadProcessId(front, None) } == self.thread
    }

    /// Wait for a gap in the person's keys while KakaoTalk is in front. A moving mouse is no
    /// reason to wait. False: the keys kept coming.
    fn gap(&mut self) -> bool {
        let started = std::time::Instant::now();
        // The last input before this moment may have been the mouse; nothing tells.
        let age = last_input().map_or(0, |last| unsafe { GetTickCount() }.wrapping_sub(last));
        let mut quiet = if keys().0 { Duration::ZERO } else { Duration::from_millis(age.into()) };
        let mut key = started;
        let found = loop {
            if !self.in_front() || quiet + key.elapsed() >= GAP {
                break true;
            }
            if self.waited + started.elapsed() >= PATIENCE {
                break false;
            }
            std::thread::sleep(Duration::from_millis(5));
            let (down, pressed) = keys();
            if down || pressed {
                (key, quiet) = (std::time::Instant::now(), Duration::ZERO);
            }
        };
        self.waited += started.elapsed();
        found
    }

    /// The loaded messages as KakaoTalk copies them. The inner error is the reason to use OCR.
    pub fn text(&mut self) -> Result<std::result::Result<String, &'static str>> {
        ensure!(unlocked(), "screen is locked, secure, or not in this interactive desktop");
        same_window(&self.window)?;
        // One copy at a time, or one would keep the other's conversation as the person's text.
        let one = Handle(unsafe { CreateMutexW(None, false, w!("Local\\kakaocli-copy"))? });
        let _ = unsafe { WaitForSingleObject(one.0, 5000) };
        let copied = self.copy();
        unsafe {
            let _ = ReleaseMutex(one.0);
        }
        copied
    }

    fn copy(&mut self) -> Result<std::result::Result<String, &'static str>> {
        let mut board = Clipboard::new()?;
        {
            let _open = ClipboardOpen::wait(board.owner)?;
            if board.save(&WITH_TEXT).is_err() {
                return Ok(Err(NOT_TEXT));
            }
        }
        let mine = unsafe { GetCurrentThreadId() };
        loop {
            if !self.gap() {
                return Ok(Err(TYPING));
            }
            if !unsafe { AttachThreadInput(mine, self.thread, true) }.as_bool() {
                return Ok(Err(NOT_COPIED)); // A plain "a" and "c" would go to the message field.
            }
            if !self.in_front() || keys() == (false, false) {
                break;
            }
            unsafe {
                let _ = AttachThreadInput(mine, self.thread, false);
            }
        }
        let before = unsafe { GetClipboardSequenceNumber() };
        let changed = || unsafe { GetClipboardSequenceNumber() } != before;
        // KakaoTalk reads Ctrl from its thread's key state. It is held only until the copy is
        // there, about a millisecond for one screen of messages.
        const MODIFIERS: [VIRTUAL_KEY; 8] =
            [VK_CONTROL, VK_LCONTROL, VK_SHIFT, VK_MENU, VK_LSHIFT, VK_RSHIFT, VK_LMENU, VK_RMENU];
        let mut old = [0u8; 256];
        let held = unsafe { GetKeyboardState(&mut old) }.is_ok() && {
            let mut state = old;
            for (i, key) in MODIFIERS.into_iter().enumerate() {
                state[key.0 as usize] = if i < 2 { 0x80 } else { 0 };
            }
            unsafe { SetKeyboardState(&state) }.is_ok()
        };
        if held {
            self.selected = true;
            for (key, scan) in [(b'A', 0x1e), (b'C', 0x2e)] {
                let _ = unsafe {
                    PostMessageW(Some(self.list), WM_KEYDOWN, WPARAM(key.into()), LPARAM(1 | scan << 16))
                };
            }
            let started = std::time::Instant::now();
            while !changed() && started.elapsed() < Duration::from_secs(3) {
                std::hint::spin_loop();
            }
            // Only these keys go back: another one may have been pressed meanwhile.
            let mut state = [0u8; 256];
            if unsafe { GetKeyboardState(&mut state) }.is_err() {
                state = old;
            }
            for key in MODIFIERS {
                state[key.0 as usize] = old[key.0 as usize];
            }
            let _ = unsafe { SetKeyboardState(&state) };
        }
        unsafe {
            let _ = AttachThreadInput(mine, self.thread, false);
        }
        if !held || !changed() {
            return Ok(Err(NOT_COPIED));
        }
        Ok(board
            .exchange(self.window.pid)?
            .filter(|text| !text.trim().is_empty())
            .ok_or(NOT_COPIED))
    }

    /// Go to the top of the loaded messages, where KakaoTalk loads older ones, or to the end.
    pub fn scroll(&mut self, up: bool) {
        self.scrolled |= up;
        let _dpi = Dpi::aware();
        let [x, y, width, height] = rect(self.list).unwrap_or([0; 4]);
        let packed = ((x + width / 2) & 0xffff) as isize | (((y + height / 2) & 0xffff) as isize) << 16;
        let notches: i16 = if up { 200 } else { -200 };
        let delta = (notches * WHEEL_DELTA as i16) as u16;
        self.send(WM_MOUSEWHEEL, usize::from(delta) << 16, packed);
    }

    fn send(&self, message: u32, wparam: usize, lparam: isize) {
        unsafe {
            SendMessageTimeoutW(
                self.list,
                message,
                WPARAM(wparam),
                LPARAM(lparam),
                SMTO_ABORTIFHUNG,
                400,
                None,
            );
        }
    }

    /// A click in the empty left margin. The list is disabled for it, since a disabled window
    /// cannot take the focus: the caret stays in the message field, and with it the Hangul letter
    /// that is being composed (the click alone broke it 24 of 24 times, measured 2026-12-24).
    fn clear_selection(&self) {
        let mut area = RECT::default();
        if unsafe { GetClientRect(self.list, &mut area) }.is_err() {
            return;
        }
        let at = 5 | ((area.bottom - 8) as isize) << 16;
        let _off = Disabled::new(self.list);
        self.send(WM_LBUTTONDOWN, 1, at);
        self.send(WM_LBUTTONUP, 0, at);
    }
}
/// A control that is disabled until this is dropped, unless it already was.
struct Disabled(Option<HWND>);
impl Disabled {
    fn new(h: HWND) -> Self {
        let was = unsafe { EnableWindow(h, false) }.as_bool();
        Self((!was).then_some(h))
    }
}
impl Drop for Disabled {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            let _ = unsafe { EnableWindow(h, true) };
        }
    }
}
impl Drop for RoomCopy {
    fn drop(&mut self) {
        if self.scrolled {
            self.scroll(false);
        }
        if self.selected {
            self.clear_selection();
        }
    }
}
struct Focus {
    old: HWND,
    current: HWND,
    cursor: Option<(POINT, POINT)>,
}
impl Drop for Focus {
    fn drop(&mut self) {
        if !unlocked() {
            return;
        }
        unsafe {
            // The pointer is put back whenever it is still where this click left it,
            // even if the click opened a room and the front window has changed.
            if let Some((old, set)) = self.cursor {
                let mut cur = POINT::default();
                if GetCursorPos(&mut cur).is_ok() && cur == set {
                    let _ = SetCursorPos(old.x, old.y);
                }
            }
            // A plain SetForegroundWindow is refused while this process does not own
            // the foreground (measured 2026-12-09), which left the person's window
            // behind KakaoTalk. Restore it through the same sequence that raised
            // KakaoTalk: share the input queue, bring it to the top, verify. The
            // restore runs while KakaoTalk (or its new room) owns the foreground, so
            // a person's own window is never lowered.
            if self.old.0.is_null() || self.old == self.current {
                return;
            }
            // Raise the person's window back only while KakaoTalk holds the front.
            // The foreground can be one of KakaoTalk's child controls, so the check
            // goes through the root window. An unreadable owner is left alone.
            let ours = foreground_root().is_some_and(is_kakao_window);
            if ours {
                let _ = raise_window(self.old);
            }
        }
    }
}
fn inject(events: &[INPUT]) -> Result<()> {
    ensure!(
        unsafe { SendInput(events, size_of::<INPUT>() as i32) } == events.len() as u32,
        "Windows rejected or only partly dispatched the input; do not retry blindly"
    );
    Ok(())
}
fn unicode_text(text: &str) -> Result<()> {
    for unit in text.encode_utf16() {
        let event = |up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(0),
                    wScan: unit,
                    dwFlags: if up {
                        KEYEVENTF_UNICODE | KEYEVENTF_KEYUP
                    } else {
                        KEYEVENTF_UNICODE
                    },
                    ..Default::default()
                },
            },
        };
        inject(&[event(false), event(true)])?;
    }
    Ok(())
}
fn key(k: VIRTUAL_KEY, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: k,
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    KEYBD_EVENT_FLAGS(0)
                },
                ..Default::default()
            },
        },
    }
}
fn mouse(flags: MOUSE_EVENT_FLAGS) -> INPUT {
    INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                ..Default::default()
            },
        },
    }
}
/// Whether a key or mouse button is down now, and whether one went down since the last call.
fn keys() -> (bool, bool) {
    (1..0xff).fold((false, false), |(down, pressed), k| {
        let state = unsafe { GetAsyncKeyState(k) };
        (down | (state < 0), pressed | (state & 1 != 0))
    })
}
fn no_modifiers() -> bool {
    [
        VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON,
    ]
    .into_iter()
    .all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0)
}
fn check_send_focus(w: &Window) -> Result<HWND> {
    let h = checked_window(w)?;
    // The room counts as front when its root window holds the foreground; focus may
    // sit in one of its child controls (the composer is one).
    ensure!(
        unlocked() && foreground_root().is_some_and(|root| root == h) && no_modifiers(),
        "send focus, desktop, or keyboard state changed; stopped"
    );
    Ok(h)
}
fn focused_edit(h: HWND) -> Result<HWND> {
    let mut gui = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    unsafe {
        GetGUIThreadInfo(0, &mut gui)?;
    }
    let focus = gui.hwndFocus;
    ensure!(
        !focus.0.is_null() && unsafe { IsChild(h, focus) }.as_bool(),
        "cannot verify the KakaoTalk message field"
    );
    let mut name = [0; 128];
    let n = unsafe { GetClassNameW(focus, &mut name) }.max(0) as usize;
    let class = String::from_utf16_lossy(&name[..n]).to_ascii_lowercase();
    ensure!(
        class == "edit"
            || class.starts_with("richedit")
            || class.starts_with("windowsforms10.richedit"),
        "KakaoTalk message field is not a verified edit control"
    );
    Ok(focus)
}
/// The text of the message field, with line ends as `\n` (a RichEdit gives CR or CRLF).
fn edit_text(focus: HWND) -> Result<String> {
    // The longest message, when every other character is a line break.
    let mut buf = vec![0u16; 8193];
    let mut n = 0usize;
    let call = unsafe {
        SendMessageTimeoutW(
            focus,
            WM_GETTEXT,
            WPARAM(buf.len()),
            LPARAM(buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            300,
            Some(&mut n),
        )
    };
    ensure!(
        call.0 != 0 && n < buf.len(),
        "could not verify the contents of the KakaoTalk message field"
    );
    Ok(crate::lines_as_lf(&String::from_utf16_lossy(&buf[..n])))
}

fn composer_empty(_w: &Window, edit: HWND) -> Result<bool> {
    let text = edit_text(edit)?;
    // RichEdit exposes KakaoTalk's placeholder as real text. Anything else is a
    // draft and is never overwritten, whatever the version's pixel layout is.
    Ok(text.is_empty()
        || matches!(
            text.as_str(),
            "메시지 입력" | "메시지를 입력하세요" | "Type a message"
        ))
}

pub fn login_click(w: &Window, xy: [f64; 2], min_idle: u64, _activate: bool) -> Result<()> {
    // The Windows click already brings the window forward for one short operation.
    click_window(w, xy, min_idle, 1)
}
/// Bring a window to the front for one short operation.
///
/// A window message route is preferred everywhere it works; this is the fallback
/// for a control that only reacts to real input, and the caller restores the
/// person's window and pointer through `Focus` immediately afterwards.
///
/// Measured 2026-12-09 on a synthetic Windows window (mona, PowerShell): a plain
/// `SetForegroundWindow` was refused (returned false, foreground unchanged)
/// because the calling process does not own the foreground, while sharing the
/// foreground thread's input queue and calling `BringWindowToTop` first both
/// succeeded and brought the requested window forward. Both are therefore used,
/// and the result is read back rather than trusted.
/// The window that is in front now. The foreground click fallback records it before
/// raising KakaoTalk and puts it back afterwards.
/// The top-level window that actually holds the foreground.
///
/// `GetForegroundWindow` can return a **child** control once focus moves into it;
/// KakaoTalk 26.10 reports `EVA_Window_Dblclk` (its search field) that way after a
/// posted click. Comparing such a child handle with a top-level window is a false
/// mismatch, which is what made a failed open look like a window the tool could not
/// put back (measured 2026-12-09 on `mona`). Resolve the root window instead.
fn foreground_root() -> Option<HWND> {
    let h = unsafe { GetForegroundWindow() };
    if h.0.is_null() {
        return None;
    }
    let root = unsafe { GetAncestor(h, GA_ROOT) };
    Some(if root.0.is_null() { h } else { root })
}
/// Whether a window belongs to KakaoTalk.
fn is_kakao_window(h: HWND) -> bool {
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    pid != 0 && app_pids().is_ok_and(|pids| pids.contains(&pid))
}
/// The person's own top-level window, if another app holds the foreground.
pub fn foreground_window() -> Option<usize> {
    let root = foreground_root()?;
    if is_kakao_window(root) {
        return None;
    }
    Some(root.0 as usize)
}
/// Whether the given top-level window holds the foreground now.
pub fn is_foreground(id: usize) -> bool {
    foreground_root().is_some_and(|root| root == hwnd(id))
}
/// Report the foreground state this process sees, for the caller's own evidence.
///
/// A script started over the device transport runs in a different session view, so
/// only the CLI that performed a click can say whether it put the person's window
/// back. Handles are reported as integers; no window title leaves the device.
pub fn foreground_probe() -> serde_json::Value {
    let raw = unsafe { GetForegroundWindow() };
    let root = foreground_root();
    let mut pid = 0;
    if let Some(root) = root {
        unsafe {
            GetWindowThreadProcessId(root, Some(&mut pid));
        }
    }
    serde_json::json!({
        "raw_handle": raw.0 as usize,
        "root_handle": root.map(|r| r.0 as usize),
        "root_owner_pid": pid,
        "kakao_owns_root": root.is_some_and(is_kakao_window),
    })
}
/// Put a previously recorded window back in front and read the result back.
///
/// KakaoTalk moves focus into its own popups asynchronously right after a click
/// (measured: a different `EVA_Window_Dblclk` handle held the foreground a moment
/// later), so the restore is repeated over a short settle window instead of being
/// attempted once. Every attempt is verified by reading the foreground back.
pub fn restore_foreground(id: usize) -> bool {
    for attempt in 0..4 {
        if attempt > 0 {
            std::thread::sleep(Duration::from_millis(220));
        }
        if is_foreground(id) || raise_window(hwnd(id)) {
            // Hold the check across one settle delay: a late focus change by
            // KakaoTalk must not silently undo this restore.
            std::thread::sleep(Duration::from_millis(200));
            if is_foreground(id) {
                return true;
            }
        }
    }
    false
}
fn raise_window(h: HWND) -> bool {
    // `GetForegroundWindow` may report one of the target's child controls once
    // focus moves into it, so the window counts as front when its root is front.
    if foreground_root().is_some_and(|root| root == h) {
        return true;
    }
    let front = unsafe { GetForegroundWindow() };
    let tid = unsafe { GetWindowThreadProcessId(front, None) };
    let mine = unsafe { GetCurrentThreadId() };
    let shared = tid != 0 && tid != mine && unsafe { AttachThreadInput(mine, tid, true) }.as_bool();
    unsafe {
        let _ = BringWindowToTop(h);
        let _ = SetForegroundWindow(h);
    }
    if shared {
        unsafe {
            let _ = AttachThreadInput(mine, tid, false);
        }
    }
    for _ in 0..35 {
        if foreground_root().is_some_and(|root| root == h) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    false
}
fn take_foreground(h: HWND) -> Result<()> {
    ensure!(
        raise_window(h),
        "KakaoTalk did not come to the front; nothing clicked"
    );
    Ok(())
}
fn click_window(w: &Window, xy: [f64; 2], min_idle: u64, count: usize) -> Result<()> {
    let _dpi = Dpi::aware();
    let h = checked_window(w)?;
    guard(min_idle)?;
    let previous = unsafe { GetForegroundWindow() };
    take_foreground(h)?;
    let [x, y, width, height] = rect(h)?;
    ensure!(
        [x, y, width, height] == w.rect,
        "KakaoTalk window moved; nothing clicked"
    );
    let p = POINT {
        x: x + (f64::from(width) * xy[0]) as i32,
        y: y + (f64::from(height) * xy[1]) as i32,
    };
    let hit = unsafe { WindowFromPoint(p) };
    ensure!(
        hit == h || unsafe { IsChild(h, hit) }.as_bool(),
        "the selected KakaoTalk control is obscured"
    );
    let mut cursor = POINT::default();
    unsafe {
        GetCursorPos(&mut cursor)?;
        SetCursorPos(p.x, p.y)?;
    }
    // Restores the person's own window and pointer on the way out.
    let _focus = Focus {
        old: previous,
        current: h,
        cursor: Some((cursor, p)),
    };
    for i in 0..count {
        if i > 0 {
            std::thread::sleep(Duration::from_millis(45));
        }
        inject(&[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)])?;
    }
    Ok(())
}
fn named_list_pane(class: &str, name: &str) -> Option<Pane> {
    // The sidebar is owner-drawn. Its active pane is a native named view, not
    // the OCR text drawn into its header. Older builds use the view name as its class.
    let role = match class {
        "EVA_Window" | "EVA_Window_Dblclk" | "EVA_ChildWindow" => name,
        _ => class,
    };
    if role.starts_with("ChatRoomListView_") {
        Some(Pane::Chat)
    } else if role.starts_with("ContactListView_") {
        Some(Pane::Friend)
    } else {
        None
    }
}

fn list_pane(main: &Window) -> Option<Pane> {
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(h) }.as_bool() {
            let mut name = [0u16; 128];
            let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
            if let Some(pane) = named_list_pane(&String::from_utf16_lossy(&name[..n]), &window_title(h)) {
                unsafe { &mut *(data.0 as *mut Vec<Pane>) }.push(pane);
            }
        }
        BOOL(1)
    }
    let h = checked_window(main).ok()?;
    let mut panes = Vec::<Pane>::new();
    unsafe {
        let _ = EnumChildWindows(Some(h), Some(visit), LPARAM(&mut panes as *mut _ as isize));
    }
    match panes.as_slice() {
        [pane] => Some(*pane),
        _ => None,
    }
}
/// A chat row's member or unread count that OCR joined to the name ("데이타방 59").
fn without_count(name: &str) -> String {
    match name.rsplit_once(' ') {
        Some((head, tail))
            if !head.trim().is_empty()
                && (1..=4).contains(&tail.len())
                && tail.chars().all(|c| c.is_ascii_digit()) =>
        {
            head.trim_end().to_owned()
        }
        _ => name.to_owned(),
    }
}
fn list_rows(lines: Vec<Line>, pane: Pane) -> Vec<Line> {
    if pane == Pane::Chat {
        return ocr::chat_rows(&lines)
            .into_iter()
            .map(|l| Line {
                text: without_count(&normal(&l.text)),
                rect: l.rect,
                score: l.score,
            })
            .collect();
    }
    lines
        .into_iter()
        .filter(|l| {
            let [x, y, _, h] = l.rect;
            let text = l.text.trim();
            (0.12..0.87).contains(&y)
                && (0.34..0.44).contains(&x)
                && h >= 0.010
                && !text.is_empty()
                && !["친구의 생일", "생일인 친구", "즐겨찾는 친구", "Favorites"]
                    .iter()
                    .any(|t| text.starts_with(t))
        })
        .collect()
}
/// KakaoTalk's "로그아웃되었습니다" notice (an untitled window of the same process that
/// sits over the login form) and the center of its single 확인 button.
fn signed_out_notice(form: &Window) -> Option<(Window, [f64; 2])> {
    login_windows()
        .ok()?
        .into_iter()
        .filter(|w| w.pid == form.pid && w.id != form.id && w.title.trim().is_empty())
        .find_map(|w| {
            let lines = ocr(&capture(&w).ok()?).ok()?;
            let compact: String = lines
                .iter()
                .flat_map(|l| l.text.chars())
                .filter(|c| !c.is_whitespace())
                .collect();
            if !compact.contains("로그아웃되었습니다") {
                return None;
            }
            let mut buttons = lines
                .iter()
                .filter(|l| matches!(l.text.trim(), "확인" | "OK"));
            let button = buttons.next()?;
            if buttons.next().is_some() {
                return None;
            }
            let xy = [
                f64::from(button.rect[0] + button.rect[2] / 2.0),
                f64::from(button.rect[1] + button.rect[3] / 2.0),
            ];
            Some((w, xy))
        })
}

pub fn login_fill(
    window: &Window,
    creds: &crate::keys::KakaoCredentials,
    idle: u64,
    activate: bool,
) -> Result<()> {
    let _dpi = Dpi::aware();
    // The notice is modal over the form: the form cannot come to the front until it is
    // dismissed (2026-12-19, etk-desktop: "KakaoTalk did not come to the front").
    if let Some((notice, xy)) = signed_out_notice(window) {
        ensure!(
            activate,
            "KakaoTalk shows its signed-out notice; press 확인 there, or run login --activate on a PC nobody is using"
        );
        click_window(&notice, xy, 0, 1)?;
        std::thread::sleep(Duration::from_millis(400));
    }
    let _front = focus_main(window, idle)?;
    let fields = login_fields(checked_window(window)?);
    let [password] = fields.secure.as_slice() else {
        bail!("KakaoTalk did not expose a unique secure password field");
    };
    let [px, py, _, ph] = rect(*password)?;
    let mut ids = fields.plain.into_iter().filter(|f| {
        rect(*f).is_ok_and(|[x, y, _, sh]| (x - px).abs() < ph / 2 && y < py && py - y <= 3 * sh)
    });
    let id = ids
        .next()
        .context("KakaoTalk account ID field is not verifiable")?;
    ensure!(
        ids.next().is_none(),
        "KakaoTalk exposes more than one account ID field"
    );
    submit_form(window, Some((id, &creds.id)), *password, &creds.password)
}

/// Never submit a PIN to the two-field sign-in form, even if the previous
/// capture showed a lock. Recheck the prompt and secure edit on this handle.
pub fn unlock(window: &Window, store: &crate::keys::Store, idle: u64) -> Result<bool> {
    let _dpi = Dpi::aware();
    guard(idle)?;
    if pin_fields(window).is_some() {
        if !split_pin_locked(window) {
            return Ok(false);
        }
        let Some(pin) = store.unlock_pin().filter(|pin| pin.len() == 4) else {
            return Ok(false);
        };
        return enter_split_pin(window, &pin, idle);
    }
    let Some(lines) = ocr::native_lines(&capture(window)?, 2000) else {
        return Ok(false);
    };
    let prompt: String = lines
        .iter()
        .flat_map(|l| l.text.chars())
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .to_lowercase();
    if !crate::login::lock_prompt(&window.title, &lines, &prompt) {
        return Ok(false);
    }
    let fields = login_fields(checked_window(window)?);
    if !fields.plain.is_empty() {
        return Ok(false);
    }
    let ([field], Some(secret)) = (fields.secure.as_slice(), store.unlock_secret(&prompt)) else {
        return Ok(false);
    };
    let _front = focus_main(window, idle)?;
    let current = login_fields(checked_window(window)?);
    if !current.plain.is_empty() || current.secure != fields.secure {
        return Ok(false);
    }
    submit_form(window, None, *field, &secret)?;
    Ok(true)
}

#[derive(Default)]
struct Fields {
    plain: Vec<HWND>,
    secure: Vec<HWND>,
}

fn login_fields(h: HWND) -> Fields {
    unsafe extern "system" fn visit(child: HWND, ptr: LPARAM) -> BOOL {
        if !unsafe { IsWindowVisible(child) }.as_bool() {
            return BOOL(1);
        }
        let mut name = [0u16; 128];
        let n = unsafe { GetClassNameW(child, &mut name) }.max(0) as usize;
        let class = String::from_utf16_lossy(&name[..n]).to_ascii_lowercase();
        if class == "edit" || class.starts_with("richedit") {
            let fields = unsafe { &mut *(ptr.0 as *mut Fields) };
            let style = unsafe { GetWindowLongPtrW(child, GWL_STYLE) } as u32;
            if style & ES_PASSWORD as u32 != 0 {
                fields.secure.push(child);
            } else {
                fields.plain.push(child);
            }
        }
        BOOL(1)
    }
    let mut fields = Fields::default();
    unsafe {
        let _ = EnumChildWindows(
            Some(h),
            Some(visit),
            LPARAM((&mut fields as *mut Fields) as isize),
        );
    }
    fields
}

fn secure_length(field: HWND) -> Option<usize> {
    let mut length = 0usize;
    // Ask only for the length, never the contents of a secure edit in another process.
    let status = unsafe {
        SendMessageTimeoutW(
            field,
            WM_GETTEXTLENGTH,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            300,
            Some(&mut length),
        )
    };
    (status.0 != 0).then_some(length)
}

fn pin_fields(window: &Window) -> Option<[HWND; 4]> {
    let h = checked_window(window).ok()?;
    let fields = login_fields(h);
    let [a, b, c, d] = *fields.secure.as_slice() else {
        return None;
    };
    let parent = unsafe { GetParent(a) }.ok()?;
    if !fields.plain.is_empty()
        || !fields.secure.iter().all(|&cell| {
            // login_fields already restricts these to visible ES_PASSWORD edits.
            unsafe {
                GetParent(cell).ok() == Some(parent)
                    && GetWindowLongPtrW(cell, GWL_STYLE) & ES_NUMBER as isize != 0
            }
        })
    {
        return None;
    }
    let cells = [
        (a, rect(a).ok()?),
        (b, rect(b).ok()?),
        (c, rect(c).ok()?),
        (d, rect(d).ok()?),
    ];
    crate::login::pin_row(cells, window.rect)
}

/// The owner-drawn heading is immediately above the four native PIN edits.
/// Read only that strip: full-window OCR also reads the account hint and the
/// forgotten-PIN footer. A four-box row on its own is not sufficient evidence.
pub fn split_pin_locked(window: &Window) -> bool {
    fn heading(window: &Window, cells: [HWND; 4]) -> Result<Vec<Line>> {
        let [x, y, _, h] = rect(cells[0])?;
        let [right, _, w, _] = rect(cells[3])?;
        let [wx, wy, ww, wh] = window.rect;
        let span = right + w - x;
        let fx = |px: i32| (px - wx) as f32 / ww as f32;
        let fy = |py: i32| (py - wy) as f32 / wh as f32;
        ocr_region(
            &capture(window)?,
            [fx(x - span), fy(y - 4 * h), fx(right + w + span), fy(y)],
        )
    }
    let _dpi = Dpi::aware();
    let Some(cells) = pin_fields(window) else {
        return false;
    };
    heading(window, cells).is_ok_and(|lines| {
        let text = lines.into_iter().map(|line| line.text).collect::<String>();
        crate::login::split_pin_prompt(cells.len(), 0, &text)
    })
}

/// KakaoTalk advances between the four boxes itself. Do not use the clipboard,
/// type past a focus change or send Enter into the window that replaces the lock.
fn enter_split_pin(window: &Window, pin: &str, idle: u64) -> Result<bool> {
    let Some(cells) = pin_fields(window) else {
        return Ok(false);
    };
    // 26.11 enables only the current cell; the remaining three are visible but disabled.
    if !unsafe { IsWindowEnabled(cells[0]) }.as_bool()
        || cells.iter().any(|&cell| secure_length(cell) != Some(0))
    {
        return Ok(false);
    }
    let _front = focus_main(window, idle)?;
    if focused_edit(check_send_focus(window)?).ok() != Some(cells[0]) {
        let [x, y, w, h] = rect(cells[0])?;
        let [wx, wy, ww, wh] = window.rect;
        click_window(
            window,
            [
                f64::from(x + w / 2 - wx) / f64::from(ww),
                f64::from(y + h / 2 - wy) / f64::from(wh),
            ],
            0,
            1,
        )?;
    }
    let mut last = last_input()?;
    for (i, digit) in pin.bytes().enumerate() {
        let start = std::time::Instant::now();
        loop {
            if last_input()? != last || pin_fields(window) != Some(cells) {
                return Ok(false);
            }
            let focus = focused_edit(check_send_focus(window)?)?;
            if focus == cells[i]
                && unsafe { IsWindowEnabled(cells[i]) }.as_bool()
                && cells
                    .iter()
                    .enumerate()
                    .all(|(j, &cell)| secure_length(cell) == Some(usize::from(j < i)))
            {
                break;
            }
            if !cells.contains(&focus) || start.elapsed() >= Duration::from_millis(450) {
                return Ok(false);
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        if focused_edit(check_send_focus(window)?)? != cells[i]
            || !unsafe { IsWindowEnabled(cells[i]) }.as_bool()
            || last_input()? != last
        {
            return Ok(false);
        }
        let vk = VIRTUAL_KEY(u16::from(digit));
        inject(&[key(vk, false), key(vk, true)])?;
        last = last_input()?;
    }
    Ok(true)
}

fn submit_form(
    window: &Window,
    account: Option<(HWND, &str)>,
    password: HWND,
    secret: &str,
) -> Result<()> {
    let paste = |field, text: &str, secure: bool| -> Result<()> {
        let [x, y, w, height] = rect(field)?;
        let [wx, wy, ww, wh] = window.rect;
        let inside = [
            f64::from(x + w / 2 - wx) / f64::from(ww),
            f64::from(y + height / 2 - wy) / f64::from(wh),
        ];
        ensure!(
            inside.iter().all(|n| (0.05..0.95).contains(n)),
            "login field outside the verified window"
        );
        click_window(window, inside, 0, 1)?;
        std::thread::sleep(Duration::from_millis(50));
        ensure!(
            focused_edit(check_send_focus(window)?)? == field,
            "KakaoTalk login field focus changed"
        );
        let last = last_input()?;
        let mut clip = Clipboard::new()?;
        clip.install(text)?;
        ensure!(
            focused_edit(check_send_focus(window)?)? == field
                && last_input()? == last
                && (!secure
                    || unsafe { GetWindowLongPtrW(field, GWL_STYLE) } as u32 & ES_PASSWORD as u32
                        != 0),
            "KakaoTalk login field focus changed"
        );
        inject(&[
            key(VK_CONTROL, false),
            key(VIRTUAL_KEY(b'A' as u16), false),
            key(VIRTUAL_KEY(b'A' as u16), true),
            key(VIRTUAL_KEY(b'V' as u16), false),
            key(VIRTUAL_KEY(b'V' as u16), true),
            key(VK_CONTROL, true),
        ])?;
        std::thread::sleep(Duration::from_millis(140));
        clip.restore()?;
        ensure!(
            focused_edit(check_send_focus(window)?)? == field,
            "KakaoTalk login field focus changed"
        );
        // The Windows Edit control intentionally denies WM_GETTEXT across processes for passwords.
        // Verify its final UTF-16 length instead; the clipboard and exact secure focus were verified before paste.
        let verified = if secure {
            ensure!(
                unsafe { GetWindowLongPtrW(field, GWL_STYLE) } as u32 & ES_PASSWORD as u32 != 0,
                "KakaoTalk password field is no longer secure"
            );
            secure_length(field) == Some(text.encode_utf16().count())
        } else {
            edit_text(field)? == text
        };
        ensure!(verified, "KakaoTalk did not verify the login field");
        Ok(())
    };
    if let Some((id, text)) = account {
        paste(id, text, false)?;
    }
    paste(password, secret, true)?;
    ensure!(
        focused_edit(check_send_focus(window)?)? == password,
        "KakaoTalk login field focus changed before submit"
    );
    inject(&[key(VK_RETURN, false), key(VK_RETURN, true)])
}

fn focus_main(main: &Window, idle: u64) -> Result<Focus> {
    guard(idle)?;
    let h = checked_window(main)?;
    let old = unsafe { GetForegroundWindow() };
    take_foreground(h)?;
    Ok(Focus {
        old,
        current: h,
        cursor: None,
    })
}
/// The chat/friend list view in physical coordinates, so a row can be addressed
/// without assuming a per-version pixel layout.
/// The scrollable list control itself. KakaoTalk's list is an owner-drawn child
/// window (`EVA_VH_ListControl_Dblclk` in 26.x), and the older per-version names are
/// kept because a build may expose either.
fn is_list_class(name: &str) -> bool {
    name.starts_with("ContactListView_")
        || name.starts_with("ChatRoomListView_")
        || name.starts_with("EVA_VH_ListControl")
}
fn list_view(main: &Window) -> Result<(HWND, [i32; 4])> {
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        let mut name = [0u16; 128];
        let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
        let class = String::from_utf16_lossy(&name[..n]);
        if is_list_class(&class)
            && unsafe { IsWindowVisible(h) }.as_bool()
            && let Ok(bounds) = rect(h)
            && bounds[2] > 0
            && bounds[3] > 0
        {
            unsafe { &mut *(data.0 as *mut Vec<(HWND, [i32; 4])>) }.push((h, bounds));
        }
        BOOL(1)
    }
    let h = checked_window(main)?;
    let mut views = Vec::<(HWND, [i32; 4])>::new();
    unsafe {
        let _ = EnumChildWindows(Some(h), Some(visit), LPARAM(&mut views as *mut _ as isize));
    }
    let [view] = views.as_slice() else {
        bail!("cannot uniquely measure the KakaoTalk list layout");
    };
    Ok(*view)
}
fn list_view_bounds(main: &Window) -> Result<[i32; 4]> {
    list_view(main).map(|(_, bounds)| bounds)
}
/// Click one KakaoTalk control without taking the person's pointer or front window.
///
/// The click goes to the control's own window procedure in its client coordinates,
/// which is the only space a window procedure uses. The target is the control found
/// in KakaoTalk's own window tree, never "whatever is on top at that point": a
/// covered KakaoTalk window must not hand the click to the app covering it.
fn post_click(target: HWND, physical: POINT, count: usize) -> Result<()> {
    let mut point = POINT {
        x: physical.x,
        y: physical.y,
    };
    ensure!(
        unsafe { ScreenToClient(target, &mut point) }.as_bool(),
        "cannot address the KakaoTalk control"
    );
    let packed = LPARAM((point.x & 0xffff) as isize | ((point.y & 0xffff) as isize) << 16);
    // A real double click sends DOWN, UP, DBLCLK, UP, and KakaoTalk's own list
    // control is named for that sequence (`EVA_VH_ListControl_Dblclk`). Sending a
    // second plain DOWN instead leaves a control waiting for a double click that
    // never arrives, which is why the posted row click was ignored on 26.10.
    //
    // wParam is the modifier state, not the click count: `MK_LBUTTON` (1) while the
    // left button is held, 0 for the release. Passing the count put an invalid
    // state on the wire, and a control that inspects wParam ignores such a click.
    const MK_LBUTTON: usize = 1;
    let mut steps = vec![(WM_MOUSEMOVE, WPARAM(0))];
    if count > 1 {
        steps.push((WM_LBUTTONDOWN, WPARAM(MK_LBUTTON)));
        steps.push((WM_LBUTTONUP, WPARAM(0)));
        steps.push((WM_LBUTTONDBLCLK, WPARAM(MK_LBUTTON)));
        steps.push((WM_LBUTTONUP, WPARAM(0)));
    } else {
        for _ in 0..count {
            steps.push((WM_LBUTTONDOWN, WPARAM(MK_LBUTTON)));
            steps.push((WM_LBUTTONUP, WPARAM(0)));
        }
    }
    for (message, wparam) in steps {
        let mut replied = 0usize;
        let sent = unsafe {
            SendMessageTimeoutW(
                target,
                message,
                wparam,
                packed,
                SMTO_ABORTIFHUNG,
                400,
                Some(&mut replied),
            )
        };
        ensure!(
            sent.0 != 0,
            "KakaoTalk ignored the posted click (window message {message})"
        );
        std::thread::sleep(Duration::from_millis(45));
    }
    Ok(())
}
/// Scroll the room list by whole notches, posted to the list control.
///
/// A wheel message carries screen coordinates and the wheel delta in the high word
/// of `wParam`; posting it needs no focus, so the person's front window and pointer
/// stay exactly where they are.
fn scroll_list(main: &Window, notches: i32) -> Result<()> {
    let (list, bounds) = list_view(main)?;
    let point = POINT {
        x: bounds[0] + bounds[2] / 2,
        y: bounds[1] + bounds[3] / 2,
    };
    let packed = LPARAM((point.x & 0xffff) as isize | ((point.y & 0xffff) as isize) << 16);
    let delta = (i16::try_from(notches.saturating_mul(WHEEL_DELTA as i32)).unwrap_or(0) as u32) << 16;
    let mut replied = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            list,
            WM_MOUSEWHEEL,
            WPARAM(delta as usize),
            packed,
            SMTO_ABORTIFHUNG,
            400,
            Some(&mut replied),
        )
    };
    ensure!(sent.0 != 0, "KakaoTalk ignored the posted list scroll");
    std::thread::sleep(Duration::from_millis(300));
    Ok(())
}
/// The list control and the physical point at the middle of one OCR row.
fn row_target(main: &Window, row: &Line) -> Result<(HWND, POINT)> {
    let (list, bounds) = list_view(main)?;
    let [_, y, _, height] = row.rect;
    let point = POINT {
        x: main.rect[0] + (f64::from(row.rect[0] + row.rect[2] * 0.5) * f64::from(main.rect[2]))
            .round() as i32,
        y: main.rect[1] + (f64::from(y + height * 0.5) * f64::from(main.rect[3])).round() as i32,
    };
    ensure!(
        point.x >= bounds[0]
            && point.x < bounds[0] + bounds[2]
            && point.y >= bounds[1]
            && point.y < bounds[1] + bounds[3],
        "the room row is outside the list control"
    );
    Ok((list, point))
}
/// The sidebar tab that shows the Chats or Friends pane, in main-window fractions.
fn tab_point(main: &Window, to: Pane) -> Result<[f64; 2]> {
    // KakaoTalk may retain its prior monitor's UI scale after moving displays.
    // Measure the visible list view in physical coordinates rather than assuming
    // that its internal scale equals either the current monitor or system DPI.
    let view = list_view_bounds(main)?;
    tab_offset(main.rect, view, to).context("unrecognized KakaoTalk tab layout")
}

fn tab_offset(main: [i32; 4], view: [i32; 4], to: Pane) -> Option<[f64; 2]> {
    let sidebar = view[0] - main[0];
    let y = f64::from(sidebar) * (if to == Pane::Friend { 57.0 } else { 118.0 }) / 64.0;
    (sidebar > 0 && sidebar < main[2] && (0.0..f64::from(main[3])).contains(&y)).then(|| {
        [f64::from(sidebar) / 2.0 / f64::from(main[2]), y / f64::from(main[3])]
    })
}

#[cfg(test)]
#[test]
fn native_list_pane_and_tab_offset_do_not_depend_on_window_width() {
    let sidebar = 72;
    for width in 360..=1920 {
        let main = [200, 10, width, 1040];
        let view = [main[0] + sidebar, 110, width - sidebar, 800];
        for (name, pane) in [("ChatRoomListView_0x1", Pane::Chat), ("ContactListView_0x2", Pane::Friend)] {
            assert_eq!(named_list_pane("EVA_Window", name), Some(pane));
            let [x, _] = tab_offset(main, view, pane).unwrap();
            assert_eq!((x * f64::from(width)).round(), f64::from(sidebar / 2));
        }
    }
    assert_eq!(named_list_pane("ContactListView_0x2", ""), Some(Pane::Friend));
    assert_eq!(named_list_pane("Edit", "ChatRoomListView_0x1"), None);
    assert_eq!(named_list_pane("EVA_VH_ListControl_Dblclk", "ChatRoomListCtrl_0x1"), None);
    assert_eq!(tab_offset([0, 0, 360, 1040], [0, 0, 360, 800], Pane::Chat), None);
}
/// Switch tabs without touching the person's pointer or front window.
fn switch_pane_background(main: &Window, to: Pane) -> Result<Vec<Line>> {
    show_pane(main, to)?;
    ocr(&capture(main)?)
}
fn show_pane(main: &Window, to: Pane) -> Result<()> {
    let [x, y] = tab_point(main, to)?;
    let point = POINT {
        x: main.rect[0] + (f64::from(main.rect[2]) * x) as i32,
        y: main.rect[1] + (f64::from(main.rect[3]) * y) as i32,
    };
    // 26.11 draws the sidebar in the view that holds the panes; the window itself ignores the click.
    let sidebar = chats_view(main).and_then(|view| unsafe { GetParent(view) }.ok());
    for target in sidebar.into_iter().chain([checked_window(main)?]) {
        post_click(target, point, 1)?;
        std::thread::sleep(Duration::from_millis(320));
        if list_pane(main) == Some(to) {
            return Ok(());
        }
    }
    bail!("KakaoTalk did not show the expected tab")
}
/// The Chats pane for a search, which works in that pane also while another one is shown: its
/// results have to be on the screen to be read. The Friends pane comes back when this is dropped.
struct ChatsPane<'a>(&'a Window, bool);
impl<'a> ChatsPane<'a> {
    fn show(main: &'a Window) -> Result<Self> {
        let _dpi = Dpi::aware();
        let before = list_pane(main);
        if before != Some(Pane::Chat) {
            show_pane(main, Pane::Chat)?;
        }
        Ok(Self(main, before == Some(Pane::Friend)))
    }
}
impl Drop for ChatsPane<'_> {
    fn drop(&mut self) {
        if self.1 {
            let _dpi = Dpi::aware();
            let _ = show_pane(self.0, Pane::Friend);
        }
    }
}
/// The chat list's search field: the `Edit` directly inside `ChatRoomListView_*`.
///
/// On 26.10 it is hidden with an empty rectangle until the person opens the search box, and it
/// still filters the list from `WM_SETTEXT` (measured on desktop-seishai, 2026-12-09), so
/// visibility and size are not part of the test. The lock screen's PIN fields have another parent.
fn list_search_field(main: &Window) -> Option<HWND> {
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        let mut name = [0u16; 128];
        let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
        if String::from_utf16_lossy(&name[..n]).eq_ignore_ascii_case("edit")
            && let Ok(parent) = unsafe { GetParent(h) }
            && window_title(parent).starts_with("ChatRoomListView_")
        {
            unsafe { *(data.0 as *mut Option<HWND>) = Some(h) };
            return BOOL(0);
        }
        BOOL(1)
    }
    let h = checked_window(main).ok()?;
    let mut field: Option<HWND> = None;
    unsafe {
        let _ = EnumChildWindows(Some(h), Some(visit), LPARAM(&mut field as *mut _ as isize));
    }
    field
}
/// The text a control currently holds (`WM_GETTEXT`), so a person's own draft is
/// never overwritten.
fn control_text(h: HWND) -> Result<String> {
    let mut buf = vec![0u16; 4097];
    let mut n = 0usize;
    let call = unsafe {
        SendMessageTimeoutW(
            h,
            WM_GETTEXT,
            WPARAM(buf.len()),
            LPARAM(buf.as_mut_ptr() as isize),
            SMTO_ABORTIFHUNG,
            300,
            Some(&mut n),
        )
    };
    ensure!(
        call.0 != 0 && n < buf.len(),
        "could not read the KakaoTalk search field"
    );
    Ok(String::from_utf16_lossy(&buf[..n]))
}
fn set_control_text(h: HWND, text: &str) -> Result<()> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let mut replied = 0usize;
    let sent = unsafe {
        SendMessageTimeoutW(
            h,
            WM_SETTEXT,
            WPARAM(0),
            LPARAM(wide.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            600,
            Some(&mut replied),
        )
    };
    ensure!(sent.0 != 0, "KakaoTalk did not accept the search text");
    Ok(())
}
/// Put a text at the caret of an edit control, as a paste does.
fn insert_text(h: HWND, text: &str) -> Result<()> {
    const EM_REPLACESEL: u32 = 0x00c2;
    let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let sent = unsafe {
        SendMessageTimeoutW(
            h,
            EM_REPLACESEL,
            WPARAM(1),
            LPARAM(wide.as_ptr() as isize),
            SMTO_ABORTIFHUNG,
            600,
            None,
        )
    };
    ensure!(sent.0 != 0, "KakaoTalk did not accept the text; nothing was sent");
    Ok(())
}
/// Two rooms of one name, or a search that could not be read: nothing is opened by guess.
#[derive(Debug, PartialEq)]
pub struct Unclear(&'static str);
impl std::fmt::Display for Unclear {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}
impl std::error::Error for Unclear {}
pub const SAME_NAME: Unclear =
    Unclear("two rooms have this name; open the right one in KakaoTalk and try again");
const UNREAD: Unclear =
    Unclear("could not read the whole search in KakaoTalk; open the room there and try again");
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hit {
    Same,
    Other,
    Unread,
}
/// Which search result has the wanted name (folded). KakaoTalk shows only names that contain it,
/// so a row counts as the same one unless it is clearly longer or clearly another.
fn hit(row: &str, wanted: &str) -> Hit {
    let tight = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let wanted = tight(wanted);
    let letters = |s: &[char]| s.iter().filter(|c| c.is_alphabetic()).count();
    let mut read = Hit::Unread;
    for seen in [crate::fold(row), crate::fold(&row.replace('6', "o"))] {
        let seen = tight(&seen);
        if letters(&seen) == 0 || letters(&seen) * 2 < letters(&wanted) {
            continue;
        }
        read = Hit::Other;
        if let Some(at) = seen.windows(wanted.len()).position(|part| part == wanted) {
            // Before it the room's badge, after it the member count, also when misread.
            let count = |c: &char| c.is_ascii_digit() || "lio|".contains(*c) || !c.is_alphanumeric();
            if at <= 3 && seen[at + wanted.len()..].iter().all(count) {
                return Hit::Same;
            }
        } else if seen.len() <= wanted.len() + (wanted.len() / 2).max(3) {
            let mut row = vec![0; wanted.len() + 1];
            for a in &seen {
                let mut above = 0;
                for (i, b) in wanted.iter().enumerate() {
                    let here = if a == b { above + 1 } else { row[i + 1].max(row[i]) };
                    above = std::mem::replace(&mut row[i + 1], here);
                }
            }
            if row[wanted.len()] * 2 >= wanted.len() {
                return Hit::Same;
            }
        }
    }
    read
}
/// The part of the Chats pane and the row of the only room with the wanted name.
fn only_room(parts: &[Vec<Hit>]) -> std::result::Result<Option<(usize, usize)>, Unclear> {
    let mut same = parts.iter().enumerate().flat_map(|(part, rows)| {
        rows.iter().enumerate().filter(|(_, hit)| **hit == Hit::Same).map(move |(row, _)| (part, row))
    });
    match (same.next(), same.next()) {
        (Some(_), Some(_)) => Err(SAME_NAME),
        _ if parts.iter().flatten().any(|hit| *hit == Hit::Unread) => Err(UNREAD),
        (found, _) => Ok(found),
    }
}
#[cfg(test)]
#[test]
fn a_room_is_opened_only_when_its_name_is_the_only_one() {
    use Hit::{Other, Same, Unread};
    let name = crate::fold("El Fenómeno");
    for (row, is) in [
        ("0 다 Fen6meno", Same),
        ("El Fenómeno 1", Same),
        ("El Fenomeno l2", Same),
        ("El Fenómeno 가족방", Other),
        ("1", Unread),
        ("0 다", Unread),
        ("", Unread),
    ] {
        assert_eq!(hit(row, &name), is, "{row}");
    }
    assert_eq!(hit("프로젝트 팀2", &crate::fold("프로젝트 팀")), Same); // May be a member count.
    let is = |parts: &[Vec<Hit>]| only_room(parts).map_err(|unclear| unclear.0);
    assert_eq!(is(&[vec![], vec![Other, Same]]), Ok(Some((1, 1))));
    assert_eq!(is(&[vec![Other], vec![]]), Ok(None));
    // One in each part, two in one part.
    assert_eq!(is(&[vec![Same], vec![Same]]), Err(SAME_NAME.0));
    assert_eq!(is(&[vec![], vec![Same, Other, Same]]), Err(SAME_NAME.0));
    // An unread row may be the second one.
    assert_eq!(is(&[vec![Unread], vec![Same]]), Err(UNREAD.0));
}
/// Set when this run opened a room for a read although a second one of its name was possible.
static UNCHECKED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
pub fn unchecked_note() -> Option<&'static str> {
    UNCHECKED.load(std::sync::atomic::Ordering::Relaxed).then_some(
        "opened the first search result; another room of the same name could not be ruled out",
    )
}
/// `open_via_search` for a read. Where the search could not be read (another KakaoTalk version,
/// scale or theme) it opens the first result, whose title is checked afterwards.
pub fn open_for_read(main: &Window, p: &Profile, name: &str) -> Result<Window> {
    open_via_search(main, p, name).or_else(|e| {
        if e.downcast_ref() != Some(&UNREAD) {
            return Err(e);
        }
        let _dpi = Dpi::aware();
        let _pane = ChatsPane::show(main)?;
        UNCHECKED.store(true, std::sync::atomic::Ordering::Relaxed);
        open_first_result(main, p, name, false)
    })
}
/// Open a room through KakaoTalk's own search field, without the pointer or the keyboard.
///
/// Both parts of the Chats tab are searched, 채팅 and 오픈채팅, and the room is opened only when
/// it is the only one of its name; `Unclear` otherwise. KakaoTalk brings the new room to the
/// front; the person's window is put back at once. A field that already holds the person's text is
/// left alone, and the text is cleared afterwards.
pub fn open_via_search(main: &Window, p: &Profile, name: &str) -> Result<Window> {
    let _dpi = Dpi::aware();
    let _pane = ChatsPane::show(main).map_err(|_| UNREAD)?;
    let field = list_search_field(main).context("no KakaoTalk search field is available")?;
    ensure!(
        control_text(field)?.trim().is_empty(),
        "the KakaoTalk search field already holds text; left it untouched"
    );
    let person = foreground_window();
    let before: Vec<_> = windows()?.iter().map(|w| w.id).collect();
    let half = Half::keep(main).ok_or(UNREAD)?;
    let wanted = crate::fold(name);
    let result = (|| -> Result<Window> {
        let started = std::time::Instant::now();
        let look = |chats: bool| -> Result<Vec<(Hit, POINT)>> {
            set_control_text(field, "")?;
            half.show(chats)?;
            let rows = results(main, field, name)?;
            Ok(rows.into_iter().map(|(text, at)| (hit(&text, &wanted), at)).collect())
        };
        let hits = |rows: &[(Hit, POINT)]| rows.iter().map(|(hit, _)| *hit).collect::<Vec<_>>();
        let open = look(false)?;
        let mut rows = look(true)?;
        let Some((part, row)) = only_room(&[hits(&open), hits(&rows)])? else {
            bail!("no room has this name");
        };
        if part == 0 {
            rows = look(false)?;
            ensure!(only_room(&[hits(&rows)])? == Some((0, row)), UNREAD);
        }
        crate::timing::lap("search_result", started);
        // Another pane's first row is no search result.
        ensure!(list_pane(main) == Some(Pane::Chat), "the Chats tab is not shown any more");
        let entered = std::time::Instant::now();
        if row == 0 {
            press_enter(field)?;
        } else {
            let list = search_list(main).context("KakaoTalk shows no search list")?;
            post_click(list.0, rows[row].1, 2)?;
        }
        if let Some(open) = wait_for_room(p, name, 24) {
            crate::timing::lap("room_open", entered);
            return Ok(open);
        }
        for other in windows()?.iter().filter(|w| crate::is_room(p, &w.title) && !before.contains(&w.id)) {
            let _ = close_window(other);
        }
        bail!("the search result did not open the room")
    })();
    let _ = set_control_text(field, "");
    if std::env::var_os("KATOKBRIDGE_DEBUG").is_some()
        && let Err(e) = &result
    {
        eprintln!("search: {e:#}");
    }
    put_back(person);
    result
}
fn press_enter(field: HWND) -> Result<()> {
    for (message, lparam) in [(WM_KEYDOWN, 0x1c_0001), (WM_KEYUP, 0xc01c_0001)] {
        unsafe { PostMessageW(Some(field), message, WPARAM(VK_RETURN.0 as usize), LPARAM(lparam))? };
        std::thread::sleep(Duration::from_millis(15));
    }
    Ok(())
}
/// The person's window in front again: KakaoTalk activates a room a moment after it exists.
fn put_back(person: Option<usize>) {
    if let Some(id) = person {
        for _ in 0..4 {
            restore_foreground(id);
            std::thread::sleep(Duration::from_millis(80));
        }
    }
}
/// The native list of search results and whether it is shown; it is there without a search too.
fn search_list(main: &Window) -> Option<(HWND, bool)> {
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        if window_title(h).starts_with("SearchListCtrl_")
            && unsafe { GetParent(h) }.is_ok_and(|view| window_title(view).starts_with("ChatRoomListView_"))
        {
            unsafe { *(data.0 as *mut Option<HWND>) = Some(h) };
            return BOOL(0);
        }
        BOOL(1)
    }
    let mut list: Option<HWND> = None;
    unsafe {
        let _ = EnumChildWindows(
            Some(checked_window(main).ok()?),
            Some(visit),
            LPARAM(&mut list as *mut _ as isize),
        );
    }
    list.map(|h| (h, unsafe { IsWindowVisible(h) }.as_bool()))
}
/// The names of all rooms a search shows in the shown part, and a point in each row. An error
/// when the result does not settle, may go on below the window, or shows rows without pictures.
fn results(main: &Window, field: HWND, name: &str) -> Result<Vec<(String, POINT)>> {
    let typed = std::time::Instant::now();
    set_control_text(field, name)?;
    let mut last = Vec::new();
    let (frame, [x, y, width, height]) = loop {
        std::thread::sleep(Duration::from_millis(150));
        ensure!(typed.elapsed() < Duration::from_secs(4), UNREAD);
        let Some((list, true)) = search_list(main) else {
            continue;
        };
        let frame = capture(main)?;
        let area = rect(list)?;
        let scale = f64::from(frame.width()) / f64::from(main.rect[2].max(1));
        let at = |n: i32| (f64::from(n) * scale).max(0.0) as u32;
        let area = [
            at(area[0] - main.rect[0]),
            at(area[1] - main.rect[1]),
            at(area[2]),
            at(area[3]),
        ];
        let view = image::imageops::crop_imm(&frame, area[0], area[1], area[2], area[3]).to_image();
        // Two equal pictures, the second at least 0.4 s after the text: the list is filtered.
        if view.as_raw() == &last && typed.elapsed() >= Duration::from_millis(400) {
            break (frame, area);
        }
        last = view.into_raw();
    };
    let view = image::imageops::crop_imm(&frame, x, y, width, height).to_image();
    let unit = x as f32 / 66.0;
    let bands = picture_rows(&view, unit).ok_or(UNREAD)?;
    let scale = f64::from(main.rect[2]) / f64::from(frame.width().max(1));
    let mut rows = Vec::new();
    for (top, bottom) in bands {
        let mut text = String::new();
        // The name with the line below it, then alone: a lone short line is missed at times.
        for tall in [bottom - top + (4.0 * unit) as u32, (28.0 * unit) as u32] {
            let part = [
                (x as f32 + 78.0 * unit) / frame.width() as f32,
                (y + top).saturating_sub((4.0 * unit) as u32) as f32 / frame.height() as f32,
                (frame.width() as f32 - 85.0 * unit) / frame.width() as f32,
                (y + top + tall).min(frame.height()) as f32 / frame.height() as f32,
            ];
            text = top_line(ocr_region(&frame, part)?);
            if hit(&text, &crate::fold(name)) != Hit::Unread {
                break;
            }
        }
        if std::env::var_os("KATOKBRIDGE_DEBUG").is_some() {
            eprintln!("search row: {text:?}");
        }
        let middle = y + (top + bottom) / 2;
        let at = |n: u32| (f64::from(n) * scale) as i32;
        rows.push((
            text,
            POINT { x: main.rect[0] + at(x + width / 2), y: main.rect[1] + at(middle) },
        ));
    }
    Ok(rows)
}
/// The topmost line of a row's text, left to right: badge, name, member count.
fn top_line(mut lines: Vec<Line>) -> String {
    let cy = |l: &Line| l.rect[1] + l.rect[3] / 2.0;
    let Some(top) = lines.iter().map(cy).min_by(f32::total_cmp) else {
        return String::new();
    };
    lines.retain(|l| (cy(l) - top).abs() <= l.rect[3] / 2.0);
    lines.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    lines.into_iter().map(|l| l.text).collect::<Vec<_>>().join(" ")
}
/// Top and bottom of each room picture in a list. `unit` is one pixel at 100 %: pictures are 44
/// of them high and stand 20 from the left, names start at 80 (measured on 26.11). Nothing when
/// the list may go on below, or shows text without a picture.
fn picture_rows(view: &RgbImage, unit: f32) -> Option<Vec<(u32, u32)>> {
    let at = |n: f32| ((n * unit) as u32).min(view.width().saturating_sub(1));
    let ink = |y: u32, from: f32, to: f32| {
        let base = view.get_pixel(at(6.0), y).0;
        (at(from)..at(to)).any(|x| {
            let pixel = view.get_pixel(x, y).0;
            pixel.iter().zip(base).map(|(a, b)| a.abs_diff(b) as u32).sum::<u32>() > 36
        })
    };
    let mut rows = Vec::<(u32, u32)>::new();
    let mut text = false;
    for y in 0..view.height() {
        text |= ink(y, 80.0, 100.0);
        if ink(y, 20.0, 64.0) {
            match rows.last_mut() {
                Some((_, end)) if (y - *end) as f32 <= 6.0 * unit => *end = y,
                _ => rows.push((y, y)),
            }
        }
    }
    let cut = rows.last().is_some_and(|(_, end)| *end + 2 >= view.height());
    rows.retain(|(top, end)| (end - top) as f32 >= 24.0 * unit);
    (!cut && (!text || !rows.is_empty())).then_some(rows)
}
#[cfg(test)]
#[test]
fn every_picture_in_the_search_is_one_row() {
    for unit in [1.0f32, 1.5] {
        let px = |n: f32| (n * unit) as u32;
        let mut view = RgbImage::from_pixel(px(700.0), px(860.0), image::Rgb([255; 3]));
        let mut draw = |x: f32, y: f32, w: f32, h: f32| {
            for (y, x) in (px(y)..px(y + h)).flat_map(|y| (px(x)..px(x + w)).map(move |x| (y, x))) {
                view.put_pixel(x, y, image::Rgb([90, 120, 160]));
            }
        };
        draw(20.0, 13.0, 44.0, 44.0);
        draw(80.0, 20.0, 60.0, 12.0);
        draw(20.0, 83.0, 44.0, 44.0);
        let rows = picture_rows(&view, unit).unwrap();
        assert_eq!(rows.len(), 2);
        assert!(rows[1].0.abs_diff(px(83.0)) <= 1);
        // A row at the lower edge: more rooms may follow.
        for (y, x) in (px(845.0)..px(860.0)).flat_map(|y| (px(20.0)..px(64.0)).map(move |x| (y, x))) {
            view.put_pixel(x, y, image::Rgb([90, 120, 160]));
        }
        assert_eq!(picture_rows(&view, unit), None);
    }
    let mut view = RgbImage::from_pixel(700, 860, image::Rgb([255; 3]));
    assert_eq!(picture_rows(&view, 1.0), Some(vec![]));
    view.put_pixel(90, 30, image::Rgb([0; 3]));
    assert_eq!(picture_rows(&view, 1.0), None);
}
/// The two parts of the Chats pane, 채팅 and 오픈채팅, one of them shown. The part that was shown
/// before comes back when this is dropped.
struct Half<'a> {
    main: &'a Window,
    chats_before: bool,
}
impl<'a> Half<'a> {
    fn keep(main: &'a Window) -> Option<Self> {
        let chats_before = (0..4).find_map(|n| {
            if n > 0 {
                std::thread::sleep(Duration::from_millis(250));
            }
            halves(main)
        })?;
        Some(Self { main, chats_before: chats_before.chats_shown })
    }
    /// KakaoTalk ignores the click while it still clears a search, so the header is looked at
    /// after each one.
    fn show(&self, chats: bool) -> Result<()> {
        for _ in 0..12 {
            if let Some(now) = halves(self.main) {
                if now.chats_shown == chats {
                    return Ok(());
                }
                post_click(now.view, if chats { now.chats } else { now.open }, 1)?;
            }
            std::thread::sleep(Duration::from_millis(250));
        }
        bail!(UNREAD)
    }
}
impl Drop for Half<'_> {
    fn drop(&mut self) {
        let _dpi = Dpi::aware();
        let _ = self.show(self.chats_before);
    }
}
struct Halves {
    view: HWND,
    chats: POINT,
    open: POINT,
    chats_shown: bool,
}
/// Where the two labels are and which one is shown: it stands out more from the background.
fn halves(main: &Window) -> Option<Halves> {
    let _dpi = Dpi::aware();
    if list_pane(main) != Some(Pane::Chat) {
        return None;
    }
    let view = chats_view(main)?;
    let bounds = rect(view).ok()?;
    let frame = capture(main).ok()?;
    let scale = frame.width() as f32 / main.rect[2].max(1) as f32;
    let left = (bounds[0] - main.rect[0]) as f32 * scale;
    let top = (bounds[1] - main.rect[1]) as f32 * scale;
    // Their places in pixels at 100 % from the corner of the view (26.11); the space beside a
    // label tells the background.
    let unit = left / 66.0;
    let contrast = |from: f32, to: f32| {
        let at = |n: f32, start: f32, end: u32| ((start + n * unit) as u32).min(end - 1);
        let (width, height) = frame.dimensions();
        let base = frame.get_pixel(at(from - 6.0, left, width), at(25.0, top, height)).0;
        (at(17.0, top, height)..at(35.0, top, height))
            .flat_map(|y| (at(from, left, width)..at(to, left, width)).map(move |x| (x, y)))
            .map(|(x, y)| {
                let pixel = frame.get_pixel(x, y).0;
                pixel.iter().zip(base).map(|(a, b)| u32::from(a.abs_diff(b))).sum::<u32>()
            })
            .max()
            .unwrap_or(0)
    };
    let (chats, open) = (contrast(20.0, 53.0), contrast(85.0, 152.0));
    // Both labels are there, and one is clearly the stronger.
    if chats.min(open) < 120 || chats.abs_diff(open) < 120 {
        return None;
    }
    let point = |x: f32| POINT {
        x: main.rect[0] + ((left + x * unit) / scale) as i32,
        y: main.rect[1] + ((top + 26.0 * unit) / scale) as i32,
    };
    Some(Halves { view, chats: point(36.0), open: point(118.0), chats_shown: chats > open })
}
/// The native view of the Chats pane, which draws its own header.
fn chats_view(main: &Window) -> Option<HWND> {
    let field = list_search_field(main)?;
    unsafe { GetParent(field) }.ok()
}
/// The window part that holds the search field's first result row (26.10/26.11: header at
/// y 0.09, first result from 0.17).
const FIRST_RESULT: [f32; 4] = [0.2, 0.06, 1.0, 0.34];
/// Open the first room the search shows. For the self chat (`me`) that row has to carry its "나"
/// badge, so a friend or room with the same name is never opened instead.
fn open_first_result(main: &Window, p: &Profile, name: &str, me: bool) -> Result<Window> {
    let _dpi = Dpi::aware();
    let field = list_search_field(main).context("no KakaoTalk search field is available")?;
    ensure!(
        control_text(field)?.trim().is_empty(),
        "the KakaoTalk search field already holds text; left it untouched"
    );
    // Another pane's first row is no search result, and Enter would open whatever chat is first.
    let chats_shown = || list_pane(main) == Some(Pane::Chat);
    ensure!(chats_shown(), "the Chats tab is not shown");
    let person = foreground_window();
    let before: Vec<_> = windows()?.iter().map(|w| w.id).collect();
    let result = (|| -> Result<Window> {
        // 26.11 can hide the list control while showing search results.
        let layout = if me { list_view_bounds(main).ok() } else { None };
        let typed = std::time::Instant::now();
        set_control_text(field, name)?;
        let wanted = crate::fold(name);
        // The names start right of the pictures, at a fixed distance: in a wide window that is
        // further left than a quarter of it (measured at 784 px, 2026-12-24).
        let sidebar = chats_view(main).and_then(|v| rect(v).ok()).map_or(0, |r| r[0] - main.rect[0]);
        let names = (2 * sidebar) as f32 / main.rect[2].max(1) as f32;
        let left = if sidebar > 0 { names.min(0.25) } else { 0.25 };
        let region = [left.min(FIRST_RESULT[0]), FIRST_RESULT[1], FIRST_RESULT[2], FIRST_RESULT[3]];
        let mut first = String::new();
        let mut verified_self = false;
        let mut shown = false;
        // Only the first result row is read (a crop reads in a fraction of the whole
        // window's time), as soon as KakaoTalk has filtered the list.
        while typed.elapsed() < Duration::from_millis(3000) {
            std::thread::sleep(Duration::from_millis(100));
            let frame = capture(main)?;
            let lines = ocr_region(&frame, region)?;
            first = without_count(&first_search_result(lines.clone(), left));
            shown |= !first.is_empty();
            // An empty list a second after the text was set stays empty.
            if !shown && typed.elapsed() > Duration::from_millis(1000) {
                break;
            }
            if search_result_is(&first, &wanted) {
                if me {
                    let marker = self_marker(main, &frame, layout, true)?;
                    verified_self = first_result_row(&lines, left)
                        .iter()
                        .any(|piece| marked_row(marker.as_ref(), &lines, piece));
                }
                break;
            }
        }
        crate::timing::lap("search_result", typed);
        ensure!(
            search_result_is(&first, &wanted),
            "the first search result is {first:?}"
        );
        ensure!(!me || verified_self, "the first search result is not the self chat");
        ensure!(chats_shown(), "the Chats tab is not shown any more");
        let entered = std::time::Instant::now();
        press_enter(field)?;
        if let Some(open) = wait_for_room(p, name, 24) {
            crate::timing::lap("room_open", entered);
            return Ok(open);
        }
        for other in windows()?.iter().filter(|w| crate::is_room(p, &w.title) && !before.contains(&w.id)) {
            let _ = close_window(other);
        }
        bail!("the search result did not open the room")
    })();
    let _ = set_control_text(field, "");
    if result.is_err() {
        // The full list comes back a moment after the search is cleared; a capture taken
        // before that still shows search results (26.11), outside the list control.
        std::thread::sleep(Duration::from_millis(600));
    }
    if std::env::var_os("KATOKBRIDGE_DEBUG").is_some()
        && let Err(e) = &result
    {
        eprintln!("search: {e:#}");
    }
    put_back(person);
    result
}
/// The topmost text in the result list, below the 채팅/오픈채팅 header.
fn first_search_result(lines: Vec<Line>, left: f32) -> String {
    first_result_row(&lines, left).into_iter().map(|l| l.text).collect::<Vec<_>>().join(" ")
}
/// The pieces of the topmost result row, left to right.
fn first_result_row(lines: &[Line], left: f32) -> Vec<Line> {
    // 26.11 keeps the 채팅/오픈채팅 header above the results (y 0.09, results from 0.17),
    // so the header labels themselves are not results.
    let header = |text: &str| {
        let text: String = text.chars().filter(|c| !c.is_whitespace()).collect();
        matches!(
            text.trim_end_matches(['v', 'V', '▾', '▼']),
            "채팅" | "오픈채팅" | "Chats" | "OpenChat" | "OpenChats"
        )
    };
    let cy = |l: &Line| l.rect[1] + l.rect[3] / 2.0;
    // The whole header row goes, also a label OCR misread ("오픈치1팅" next to "채팅v").
    let header_rows: Vec<f32> = lines.iter().filter(|l| header(&l.text)).map(cy).collect();
    let mut candidates: Vec<_> = lines
        .iter()
        .filter(|l| {
            l.rect[1] >= 0.085
                && (left..0.60).contains(&l.rect[0])
                && !l.text.trim().is_empty()
                && !header_rows.iter().any(|y| (cy(l) - y).abs() <= 0.012)
        })
        .cloned()
        .collect();
    let Some(top) = candidates.iter().map(cy).min_by(f32::total_cmp) else {
        return Vec::new();
    };
    // The first row's pieces, left to right: the self chat's row starts with its badge
    // ("0") and the name follows on the same row.
    candidates.retain(|l| (cy(l) - top).abs() <= 0.015);
    candidates.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    candidates
}
/// Whether the first result is the wanted room rather than a longer name containing it.
///
/// KakaoTalk already filtered by the full name, so this only has to tolerate a misread letter
/// ("El Fenómeno" came back as "0 다 Fen6meno"), the self badge and a member count.
fn search_result_is(seen: &str, wanted: &str) -> bool {
    let tight = |s: &str| s.chars().filter(|c| !c.is_whitespace()).collect::<Vec<_>>();
    let wanted = tight(wanted);
    [crate::fold(seen), crate::fold(&seen.replace('6', "o"))].iter().any(|s| {
        let seen = tight(s);
        let common = (0..seen.len())
            .flat_map(|a| (0..wanted.len()).map(move |b| (a, b)))
            .map(|(a, b)| seen[a..].iter().zip(&wanted[b..]).take_while(|(x, y)| x == y).count())
            .max()
            .unwrap_or(0);
        // Two misread letters far apart ("[개발모임1 주말스타디 …") leave only short runs.
        let mut row = vec![0; wanted.len() + 1];
        for a in &seen {
            let mut above = 0;
            for (i, b) in wanted.iter().enumerate() {
                let here = if a == b { above + 1 } else { row[i + 1].max(row[i]) };
                above = std::mem::replace(&mut row[i + 1], here);
            }
        }
        let in_order = row[wanted.len()];
        seen.len() <= wanted.len() + 3
            && (common * 10 >= wanted.len() * 6 && common > 0
                || wanted.len() >= 8 && in_order * 10 >= wanted.len() * 8)
    })
}
#[cfg(test)]
#[test]
fn a_misread_search_result_is_still_the_wanted_room() {
    let is = |seen: &str, wanted: &str| search_result_is(seen, &crate::fold(wanted));
    assert!(is("0 다 Fen6meno", "El Fenómeno"));
    assert!(is("0 [개발모임1 주말스타디 x 러스트 입문", "[개발모임] 주말스터디 x 러스트 입문"));
    assert!(!is("[개발모임] 주말스터디 x 러스트 입문 심화반", "[개발모임] 주말스터디 x 러스트"));
    assert!(!is("", "개발모임") && !is("다른 방 이름입니다", "[개발모임] 주말스터디"));
}
enum RowMatch {
    None,
    One(Line),
    Many,
}
/// The one row in this page whose text matches the folded room name.
fn unique_match(lines: Vec<Line>, pane: Pane, wanted: &str) -> Option<Line> {
    match unique_match_owned(list_rows(lines, pane), wanted) {
        RowMatch::One(row) => Some(row),
        _ => None,
    }
}
fn row_matches(text: &str, wanted: &str) -> bool {
    // The native OCR sometimes reads an accented o as 6. Only use this for
    // locating a unique row; the opened window still needs exact_room.
    let seen = crate::fold(text);
    let candidate_matches = |candidate: &str| {
        candidate == wanted
            || (candidate.chars().count() >= 3
                && wanted
                    .strip_suffix(candidate)
                    .is_some_and(|prefix| prefix.ends_with(' ')))
    };
    candidate_matches(&seen) || candidate_matches(&seen.replace('6', "o"))
}
fn unique_match_owned(rows: Vec<Line>, wanted: &str) -> RowMatch {
    let mut hits = rows.into_iter().filter(|l| row_matches(&l.text, wanted));
    match (hits.next(), hits.next()) {
        (None, _) => RowMatch::None,
        (Some(row), None) => RowMatch::One(row),
        (Some(_), Some(_)) => RowMatch::Many,
    }
}
/// A room below the visible page still opens without asking the person: the list is
/// scrolled with posted wheel messages and re-read, top to bottom, until it is found.
fn find_row_by_scrolling(main: &Window, pane: Pane, wanted: &str, name: &str) -> Result<Line> {
    scroll_list(main, 60)?;
    for _ in 0..MAX_LIST_PAGES {
        let lines = ocr(&capture(main)?)?;
        if let Some(row) = unique_match(lines, pane, wanted) {
            return Ok(row);
        }
        scroll_list(main, -3)?;
    }
    // Leave the person's list at the top, where the search started.
    let _ = scroll_list(main, 60);
    bail!(
        "no chat row matches {}; check the name or refresh the index with `katokbridge index --refresh`",
        crate::visible_text(name)
    )
}

/// Keep the search inside the list, never in a profile photo, advert or message.
fn self_marker(
    main: &Window,
    frame: &RgbImage,
    layout: Option<[i32; 4]>,
    search: bool,
) -> Result<Option<Line>> {
    let Some([x, y, _, h]) = layout else {
        return Ok(None);
    };
    let [left, top, width, height] = main.rect;
    let scaled = |n: i32, pixels: u32, extent: i32| {
        u32::try_from(i64::from(n) * i64::from(pixels) / i64::from(extent)).unwrap_or(0)
    };
    let sidebar = scaled(x - left, frame.width(), width);
    let (first, end) = if search {
        (frame.height() * 6 / 100, frame.height() * 34 / 100)
    } else {
        (
            scaled(y - top, frame.height(), height),
            scaled(y + h - top, frame.height(), height),
        )
    };
    let Some([x, y, d]) = crate::index::self_marker(frame, sidebar, first, end)? else {
        return Ok(None);
    };
    let (w, h) = (frame.width() as f32, frame.height() as f32);
    Ok(Some(Line {
        text: String::new(),
        rect: [x as f32 / w, y as f32 / h, d as f32 / w, d as f32 / h],
        score: None,
    }))
}

fn marked_row(marker: Option<&Line>, lines: &[Line], row: &Line) -> bool {
    let Some(badge) = marker else {
        return ocr::self_badge(lines, row);
    };
    let center = |l: &Line| l.rect[1] + l.rect[3] * 0.5;
    (center(badge) - center(row)).abs() <= badge.rect[3] * 0.65
}

fn visible_self_row(main: &Window) -> Result<Option<Line>> {
    let bounds = list_view_bounds(main)?;
    let frame = capture(main)?;
    let badge = self_marker(main, &frame, Some(bounds), false)?;
    // Keep the previous OCR route on compact layouts where the name after a
    // badge (about 2.6 sidebar widths) can reach its 42% threshold.
    let sidebar = bounds[0] - main.rect[0];
    if badge.is_some() || sidebar * 26 * 10 < main.rect[2] * 42 {
        return Ok(badge);
    }
    let lines = ocr(&frame)?;
    let mut mine = list_rows(lines.clone(), Pane::Chat)
        .into_iter()
        .filter(|row| ocr::self_badge(&lines, row));
    let found = mine.next();
    ensure!(
        mine.next().is_none(),
        "more than one chat row shows the self badge"
    );
    Ok(found)
}

/// Open the self chat (나와의 채팅) from the Chats list by its "나" badge. OCR misreads
/// the name ("Fen6meno"), so the row is found by the badge and the room is the one
/// window that appears after the click; its real title comes from Windows.
fn open_self_row(main: &Window, p: &Profile) -> Result<Window> {
    const SELF_CHAT_PAGES: usize = 40;
    let _dpi = Dpi::aware();
    let started = std::time::Instant::now();
    let current = list_pane(main).context("select the KakaoTalk Chats or Friends tab")?;
    if current != Pane::Chat {
        switch_pane(main, current, Pane::Chat)?;
    }
    let before: Vec<usize> = windows()?.into_iter().map(|w| w.id).collect();
    // A previous scan may have left the list well below the first page.
    scroll_list(main, 120)?;
    let mut steps = 0;
    let opened = (|| {
        for _ in 0..SELF_CHAT_PAGES {
            if let Some(row) = visible_self_row(main)? {
                crate::timing::lap("self_find", started);
                let clicked = std::time::Instant::now();
                let (list, point) = row_target(main, &row)?;
                let container = unsafe { GetParent(list) }.ok();
                for control in std::iter::once(list).chain(container) {
                    // Do not click a replacement row if the list moves after capture.
                    ensure!(
                        visible_self_row(main)?.is_some_and(|fresh| fresh.rect == row.rect),
                        "the self chat moved; nothing clicked"
                    );
                    if post_click(control, point, 2).is_err() {
                        continue;
                    }
                    for _ in 0..30 {
                        let mut fresh = windows()?
                            .into_iter()
                            .filter(|w| crate::is_room(p, &w.title) && !before.contains(&w.id));
                        if let Some(room) = fresh.next() {
                            ensure!(
                                fresh.next().is_none(),
                                "several rooms opened at once; nothing was read"
                            );
                            crate::timing::lap("room_open", clicked);
                            return Ok(room);
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
                bail!("KakaoTalk did not open the self chat");
            }
            scroll_list(main, -3)?;
            steps += 3;
        }
        bail!("no chat row shows KakaoTalk's self badge")
    })();
    if steps > 0 {
        let _ = scroll_list(main, steps);
    }
    opened
}
fn switch_pane(main: &Window, from: Pane, to: Pane) -> Result<Vec<Line>> {
    if from != to {
        if let Ok(lines) = switch_pane_background(main, to) {
            return Ok(lines);
        }
        let [x, y] = tab_point(main, to)?;
        click_window(main, [x, y], 0, 1)?;
        std::thread::sleep(Duration::from_millis(220));
    }
    ensure!(
        list_pane(main) == Some(to),
        "KakaoTalk did not show the expected tab"
    );
    ocr(&capture(main)?)
}
pub fn list_index(main: &Window, p: &Profile, _idle: u64) -> Result<(Vec<Room>, Vec<Pane>)> {
    let _dpi = Dpi::aware();
    let Some(current) = list_pane(main) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let frame = capture(main)?;
    let lines = ocr(&frame)?;
    let mut views = vec![current];
    let badge = if current == Pane::Chat {
        self_marker(main, &frame, list_view_bounds(main).ok(), false)?
    } else {
        None
    };
    let mut rooms: Vec<_> = list_rows(lines.clone(), current)
        .into_iter()
        .map(|l| Room {
            me: current == Pane::Chat && marked_row(badge.as_ref(), &lines, &l),
            name: normal(&l.text),
            pane: current,
        })
        .collect();
    if p.input_y.is_some() {
        let other = if current == Pane::Friend {
            Pane::Chat
        } else {
            Pane::Friend
        };
        // Posted tab clicks need no focus; the foreground route is the fallback inside.
        let lines = switch_pane(main, current, other)?;
        let badge = if other == Pane::Chat {
            self_marker(main, &capture(main)?, list_view_bounds(main).ok(), false)?
        } else {
            None
        };
        rooms.extend(list_rows(lines.clone(), other).into_iter().map(|l| Room {
            me: other == Pane::Chat && marked_row(badge.as_ref(), &lines, &l),
            name: normal(&l.text),
            pane: other,
        }));
        views.push(other);
        switch_pane(main, other, current)?;
    }
    Ok((rooms, views))
}
/// `strict`, for a send: a chat is opened only when it is the only one of its name.
pub fn open_indexed(
    main: &Window,
    p: &Profile,
    target: &Room,
    idle: u64,
    strict: bool,
) -> Result<Window> {
    ensure!(
        p.input_y.is_some(),
        "opening rooms needs a verified Windows KakaoTalk layout"
    );
    if target.me {
        let _chats = ChatsPane::show(main)?;
        // It is never in the 오픈채팅 part, where a room can have the same name.
        let half = Half::keep(main);
        if let Some(half) = &half {
            half.show(true)?;
        }
        // The title remembered from the last open finds the row by search at once; the
        // badge check keeps a friend or room with the same name out.
        if !target.name.is_empty()
            && let Ok(open) = open_first_result(main, p, &target.name, true)
        {
            return Ok(open);
        }
        return open_self_row(main, p);
    }
    let open = if strict { open_via_search } else { open_for_read };
    match open(main, p, &target.name) {
        // A friend without a chat yet is no search result.
        Err(e) if !e.is::<Unclear>() && (!strict || target.pane == Pane::Friend) => {}
        done => return done,
    }
    let _dpi = Dpi::aware();
    // Read the list exactly as it is. Nothing is raised or focused before the
    // first attempt; the clicked tab and row are then posted to the window.
    let current = list_pane(main).context("select the KakaoTalk Chats or Friends tab")?;
    let pane = if target.pane == Pane::Friend {
        Pane::Friend
    } else {
        Pane::Chat
    };
    let lines = if current == pane {
        ocr(&capture(main)?)?
    } else {
        switch_pane(main, current, pane)?
    };
    let rows = list_rows(lines, pane);
    let wanted = crate::fold(&target.name);
    let row = match unique_match_owned(rows, &wanted) {
        RowMatch::One(row) => row,
        RowMatch::Many => bail!("multiple exact room rows; open the correct room manually"),
        RowMatch::None => find_row_by_scrolling(main, pane, &wanted, &target.name)?,
    };
    let room_name = target.name.clone();
    // Method 2: the row click posted to the list control, in its client space, with
    // DBLCLK. The pointer stays with the person and no window is activated.
    let (list, point) = row_target(main, &row)?;
    let container = unsafe { GetParent(list) }.ok();
    for control in std::iter::once(Some(list)).chain(container.map(Some)).flatten() {
        if post_click(control, point, 2).is_ok()
            && let Some(open) = wait_for_room(p, &room_name, 14)
        {
            return Ok(open);
        }
    }
    // Method 3: real input, for a control that ignores posted messages. The front
    // window and the pointer are held for the whole attempt and restored only after
    // the room appears or the wait ends: restoring them first let KakaoTalk process
    // the click in the background, where its list ignores it.
    let person_window = foreground_window();
    let opened; 
    {
        let _front = focus_main(main, idle)?;
        std::thread::sleep(Duration::from_millis(180));
        let fresh = ocr(&capture(main)?)?;
        let row = unique_match(fresh, pane, &wanted)
            .context("the room row moved after KakaoTalk came to the front; nothing clicked")?;
        click_window(
            main,
            [
                f64::from(row.rect[0] + row.rect[2] / 2.0),
                f64::from(row.rect[1] + row.rect[3] / 2.0),
            ],
            0,
            2,
        )?;
        opened = wait_for_room(p, &room_name, 30);
    }
    // The `Focus` guard has put the person's window and pointer back; verify it,
    // because leaving their window behind is itself a refusal.
    let restored = person_window.is_none_or(|id| is_foreground(id) || restore_foreground(id));
    if let Some(open) = opened {
        return Ok(open);
    }
    ensure!(
        restored,
        "KakaoTalk did not open the exact conversation window, and the previous window could not be put back in front"
    );
    bail!("KakaoTalk did not open the exact conversation window")
}

/// The opened room with that exact title, once KakaoTalk exposes it.
fn wait_for_room(p: &Profile, name: &str, polls: usize) -> Option<Window> {
    // Checked every 25 ms over the same time as `polls` checks 100 ms apart.
    for _ in 0..polls * 4 {
        let found: Vec<Window> = windows()
            .ok()?
            .into_iter()
            .filter(|w| exact_room(p, name, w, true))
            .collect();
        if found.len() > 1 {
            return None;
        }
        if let Some(open) = found.into_iter().next() {
            return Some(open);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    None
}

/// The visible Edit/RichEdit control at the bottom of the conversation window.
/// KakaoTalk keeps its composer as a real edit control, so the input is found
/// from the live window instead of a per-version coordinate table.
fn composer_control(h: HWND) -> Option<HWND> {
    unsafe extern "system" fn visit(child: HWND, ptr: LPARAM) -> BOOL {
        if !unsafe { IsWindowVisible(child) }.as_bool() {
            return BOOL(1);
        }
        let mut name = [0u16; 128];
        let n = unsafe { GetClassNameW(child, &mut name) }.max(0) as usize;
        let class = String::from_utf16_lossy(&name[..n]).to_ascii_lowercase();
        if class == "edit"
            || class.starts_with("richedit")
            || class.starts_with("windowsforms10.richedit")
        {
            let fields = unsafe { &mut *(ptr.0 as *mut Vec<HWND>) };
            fields.push(child);
        }
        BOOL(1)
    }
    let mut fields = Vec::new();
    unsafe {
        let _ = EnumChildWindows(
            Some(h),
            Some(visit),
            LPARAM((&mut fields as *mut Vec<HWND>) as isize),
        );
    }
    fields
        .into_iter()
        .filter(|f| rect(*f).is_ok_and(|[_, _, w, height]| w > 80 && height > 8))
        .max_by_key(|f| rect(*f).map_or(0, |[_, y, _, _]| y))
}
fn composer_point(w: &Window, h: HWND) -> Result<POINT> {
    if let Some(edit) = composer_control(h) {
        let [x, y, width, height] = rect(edit)?;
        return Ok(POINT {
            x: x + width / 2,
            y: y + height / 2,
        });
    }
    // No exposed edit control: read the bottom band and use the lowest text line
    // (the cue or a draft). This still needs no version table.
    if let Ok(frame) = capture(w)
        && let Ok(lines) = ocr(&frame)
        && let Some(line) = lines
            .into_iter()
            .filter(|l| l.rect[1] + l.rect[3] > 0.84 && l.rect[0] > 0.10)
            .max_by(|a, b| (a.rect[1] + a.rect[3]).total_cmp(&(b.rect[1] + b.rect[3])))
    {
        let [wx, wy, ww, wh] = w.rect;
        return Ok(POINT {
            x: wx + (f64::from(line.rect[0] + line.rect[2] / 2.0) * f64::from(ww)) as i32,
            y: wy + (f64::from(line.rect[1] + line.rect[3] / 2.0) * f64::from(wh)) as i32,
        });
    }
    bail!("KakaoTalk message input was not found; open the exact chat and unlock the PC")
}
/// The empty message field of the exact room with the keyboard in it. The person's window and
/// pointer come back when the `Focus` is dropped.
fn compose(w: &Window, min_idle: u64) -> Result<(Focus, HWND)> {
    guard(min_idle)?;
    let h = checked_window(w)?;
    let mut focus = Focus {
        old: unsafe { GetForegroundWindow() },
        current: h,
        cursor: None,
    };
    if focus.old != h {
        take_foreground(h)?;
    }
    check_send_focus(w)?;
    let point = composer_point(w, h)?;
    let hit = unsafe { WindowFromPoint(point) };
    ensure!(
        hit == h || unsafe { IsChild(h, hit) }.as_bool(),
        "conversation input is obscured by another window"
    );
    guard(min_idle)?;
    let mut cursor = POINT::default();
    unsafe {
        GetCursorPos(&mut cursor)?;
        SetCursorPos(point.x, point.y)?;
    }
    focus.cursor = Some((cursor, point));
    inject(&[mouse(MOUSEEVENTF_LEFTDOWN), mouse(MOUSEEVENTF_LEFTUP)])?;
    std::thread::sleep(Duration::from_millis(70));
    let edit = focused_edit(check_send_focus(w)?)?;
    ensure!(
        composer_empty(w, edit)?,
        "the message field already has a draft; stopped"
    );
    Ok((focus, edit))
}
/// Put a text into the empty message field of the exact room, read it back and, unless it is a
/// `draft`, press Enter.
pub fn send(w: &Window, text: &str, draft: bool, min_idle: u64) -> Result<()> {
    let _dpi = Dpi::aware();
    let (_focus, edit) = compose(w, min_idle)?;
    let last = last_input()?;
    let mut clip = Clipboard::new()?;
    // A rich clipboard is never overwritten. Type the text instead; this also
    // removes the clipboard from the send path when it holds an image or files.
    let mut pasted = false;
    let lines = text.replace('\n', "\r\n");
    match clip.install(&lines) {
        Ok(()) => pasted = true,
        Err(error) if format!("{error:#}").contains("not plain text") => {
            if text.contains('\n') {
                // A typed line break would be the Enter that sends. The field takes the whole text as
                // one change; after a WM_SETTEXT KakaoTalk still counted it as empty.
                insert_text(edit, &lines)?;
            } else {
                unicode_text(text)?;
            }
            std::thread::sleep(Duration::from_millis(120));
        }
        Err(error) => return Err(error),
    }
    ensure!(
        focused_edit(check_send_focus(w)?)? == edit,
        "conversation input changed before typing"
    );
    if pasted {
        ensure!(
            focused_edit(check_send_focus(w)?)? == edit
                && composer_empty(w, edit)?
                && last_input()? == last,
            "message field or input activity changed before paste"
        );
        let v = VIRTUAL_KEY(b'V' as u16);
        inject(&[
            key(VK_CONTROL, false),
            key(v, false),
            key(v, true),
            key(VK_CONTROL, true),
        ])?;
        std::thread::sleep(Duration::from_millis(200));
        ensure!(
            focused_edit(check_send_focus(w)?)? == edit && edit_text(edit)? == text,
            "paste was not verified in the exact conversation; Enter was not sent"
        );
        clip.restore()
            .context("clipboard restore failed; Enter was not sent")?;
    }
    ensure!(
        focused_edit(check_send_focus(w)?)? == edit && edit_text(edit)? == text,
        "message field changed before Enter"
    );
    if !draft {
        inject(&[key(VK_RETURN, false), key(VK_RETURN, true)]).context(crate::MaybeSent)?;
    }
    Ok(())
}

/// KakaoTalk's own "파일 전송" dialog with the files in it. Nothing is sent before its button.
pub struct FileDialog {
    room: HWND,
    window: Window,
    button: Option<[f64; 2]>,
    /// The number on its button, when it could be read.
    pub count: Option<usize>,
    /// The names it shows, as OCR read them.
    pub names: Vec<String>,
}
/// Windows KakaoTalk has open over the room, by class.
fn owned_by(room: HWND) -> Vec<(HWND, String)> {
    unsafe extern "system" fn visit(h: HWND, data: LPARAM) -> BOOL {
        let (room, found) = unsafe { &mut *(data.0 as *mut (HWND, Vec<(HWND, String)>)) };
        if unsafe { IsWindowVisible(h) }.as_bool()
            && unsafe { GetWindow(h, GW_OWNER) }.is_ok_and(|owner| owner == *room)
        {
            let mut name = [0u16; 128];
            let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
            found.push((h, String::from_utf16_lossy(&name[..n])));
        }
        BOOL(1)
    }
    let mut state = (room, Vec::new());
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut state as *mut _ as isize));
    }
    state.1
}
fn wait_until<T>(limit: Duration, mut look: impl FnMut() -> Option<T>) -> Option<T> {
    let started = std::time::Instant::now();
    loop {
        if let Some(found) = look() {
            return Some(found);
        }
        if started.elapsed() >= limit {
            return None;
        }
        std::thread::sleep(Duration::from_millis(40));
    }
}
/// The file picker of Windows that KakaoTalk opened; it is cancelled unless it was answered.
struct Picker(HWND);
impl Picker {
    const NAME_FIELD: i32 = 1148;
    fn press(&self, id: i32) -> Result<()> {
        unsafe { PostMessageW(Some(self.0), WM_COMMAND, WPARAM(id as usize), LPARAM(0))? };
        Ok(())
    }
    fn open(&self) -> bool {
        unsafe { IsWindow(Some(self.0)).as_bool() && IsWindowVisible(self.0).as_bool() }
    }
    fn name_field(&self) -> Option<HWND> {
        let combo = unsafe { GetDlgItem(Some(self.0), Self::NAME_FIELD) }.ok()?;
        let inner = unsafe { FindWindowExW(Some(combo), None, w!("ComboBox"), None) }.unwrap_or(combo);
        unsafe { FindWindowExW(Some(inner), None, w!("Edit"), None) }.ok()
    }
}
impl Drop for Picker {
    fn drop(&mut self) {
        // Its own message ("file not found") lies over it and goes first.
        for (message, _) in owned_by(self.0) {
            let _ = unsafe { PostMessageW(Some(message), WM_CLOSE, WPARAM(0), LPARAM(0)) };
            wait_until(Duration::from_secs(1), || owned_by(self.0).is_empty().then_some(()));
        }
        if self.open() {
            let _ = self.press(IDCANCEL.0);
            wait_until(Duration::from_secs(1), || (!self.open()).then_some(()));
        }
    }
}
/// Give KakaoTalk the files through its own Ctrl+T and stop at its "파일 전송" dialog.
///
/// A pasted file list is not used: KakaoTalk 26.10 took Ctrl+V with files and did nothing
/// (measured 2026-12-24 with four forms of the list, sent as keys and as messages), and
/// `WM_PASTE` puts an object into the message field. This way needs no clipboard either.
pub fn attach(w: &Window, files: &[PathBuf], min_idle: u64) -> Result<FileDialog> {
    let list = match files {
        [one] => one.display().to_string(),
        many => many.iter().map(|f| format!("\"{}\"", f.display())).collect::<Vec<_>>().join(" "),
    };
    ensure!(
        list.encode_utf16().count() <= 4000,
        "the file paths are too long for one KakaoTalk file window; send fewer at a time"
    );
    let _dpi = Dpi::aware();
    let (_focus, edit) = compose(w, min_idle)?;
    let room = checked_window(w)?;
    ensure!(
        owned_by(room).is_empty(),
        "KakaoTalk already shows a dialog over the room; close it first"
    );
    ensure!(
        focused_edit(check_send_focus(w)?)? == edit,
        "conversation input changed before the files"
    );
    let t = VIRTUAL_KEY(b'T' as u16);
    inject(&[key(VK_CONTROL, false), key(t, false), key(t, true), key(VK_CONTROL, true)])?;
    let picker = wait_until(Duration::from_secs(4), || {
        owned_by(room).into_iter().find(|(_, class)| class == "#32770")
    })
    .map(|(h, _)| Picker(h))
    .context("KakaoTalk did not open its file window; nothing was sent")?;
    let field = wait_until(Duration::from_secs(2), || picker.name_field())
        .context("KakaoTalk's file window has no name field; nothing was sent")?;
    set_control_text(field, &list)?;
    ensure!(
        control_text(field)? == list,
        "KakaoTalk's file window did not take the file names; nothing was sent"
    );
    picker.press(IDOK.0)?;
    let shown = wait_until(Duration::from_secs(5), || {
        if !owned_by(picker.0).is_empty() {
            return Some(None);
        }
        owned_by(room).into_iter().find(|(_, class)| class.starts_with("EVA_Window")).map(Some)
    })
    .flatten();
    ensure!(
        !picker.open(),
        "KakaoTalk's file window did not accept the files; nothing was sent"
    );
    let (dialog, _) = shown.context(
        "KakaoTalk showed no \"파일 전송\" dialog after it took the files; look at the room, they may have been sent",
    )?;
    // It grows to its size while it opens.
    let mut size = [0; 4];
    wait_until(Duration::from_secs(1), || {
        std::thread::sleep(Duration::from_millis(120));
        let now = rect(dialog).ok()?;
        (std::mem::replace(&mut size, now) == now).then_some(())
    });
    let window = Window { id: dialog.0 as usize, pid: w.pid, title: window_title(dialog), rect: size, front: true };
    let lines = capture(&window).and_then(|frame| ocr(&frame)).unwrap_or_default();
    let (count, button) = send_button(&lines);
    let names = shown_names(&lines);
    let dialog = FileDialog { room, window, button, count, names };
    if let Some(n) = dialog.count.filter(|n| *n != files.len()) {
        dialog.cancel();
        bail!("KakaoTalk's dialog shows {n} files instead of {}; it was cancelled and nothing was sent", files.len());
    }
    Ok(dialog)
}
/// The number and the place of the "2개 전송" button.
fn send_button(lines: &[Line]) -> (Option<usize>, Option<[f64; 2]>) {
    lines
        .iter()
        .rev()
        .find_map(|line| {
            let text: String = line.text.chars().filter(|c| !c.is_whitespace()).collect();
            let count = text.strip_suffix("전송")?.strip_suffix('개')?.parse().ok()?;
            let [x, y, width, height] = line.rect.map(f64::from);
            Some((Some(count), Some([x + width / 2.0, y + height / 2.0])))
        })
        .unwrap_or_default()
}
/// The lines between the heading and the button that are no file size.
fn shown_names(lines: &[Line]) -> Vec<String> {
    let text = |line: &Line| line.text.trim().to_string();
    // "4KB", "439bytes", also when OCR misreads the end.
    let size = |s: &str| {
        let number = |c: char| c.is_ascii_digit() || ".,".contains(c) || c.is_whitespace();
        s.starts_with(|c: char| c.is_ascii_digit())
            && s.trim_start_matches(number).starts_with(['K', 'M', 'G', 'B', 'k', 'm', 'g', 'b'])
    };
    let mut rows: Vec<&Line> = lines.iter().filter(|line| (0.18..0.80).contains(&line.rect[1])).collect();
    rows.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    rows.into_iter()
        .filter(|line| send_button(std::slice::from_ref(*line)).0.is_none())
        .map(text)
        .filter(|s| s.chars().count() > 2 && !size(s) && s.replace(' ', "") != "파일전송")
        .collect()
}
#[cfg(test)]
#[test]
fn the_file_dialog_tells_its_number_and_names() {
    let line = |text: &str, y: f32| Line { text: text.into(), rect: [0.1, y, 0.4, 0.05], score: None };
    let lines = [
        line("파일 전송", 0.12), line("표 1.pdf", 0.29), line("4KB", 0.37), line("표 2.pdf", 0.53),
        line("439b)es", 0.62), line("2 개 전송", 0.78),
    ];
    let (count, at) = send_button(&lines);
    assert_eq!(count, Some(2));
    assert!(at.is_some_and(|[_, y]| y > 0.78));
    assert_eq!(shown_names(&lines), ["표 1.pdf", "표 2.pdf"]);
    // The heading is no button.
    assert_eq!(send_button(&lines[..1]).0, None);
}
impl FileDialog {
    fn gone(&self) -> bool {
        let h = hwnd(self.window.id);
        !unsafe { IsWindow(Some(h)).as_bool() && IsWindowVisible(h).as_bool() }
    }
    pub fn cancel(&self) {
        let _ = unsafe { PostMessageW(Some(hwnd(self.window.id)), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        wait_until(Duration::from_secs(1), || self.gone().then_some(()));
    }
    /// Press its send button once.
    pub fn send(self) -> Result<()> {
        let Some([x, y]) = self.button else {
            self.cancel();
            bail!("the send button of KakaoTalk's file dialog could not be read; it was cancelled and nothing was sent");
        };
        // It ignores a posted click (measured 2026-12-24).
        click_window(&self.window, [x, y], 0, 1).context(
            "the send button of KakaoTalk's file dialog was not pressed for certain; look at the room before you send the files again",
        )?;
        ensure!(
            wait_until(Duration::from_secs(3), || self.gone().then_some(())).is_some(),
            "KakaoTalk's file dialog is still open after its send button was pressed; the files may have been sent, look at the room"
        );
        // Several pictures: "사진 묶어보내기" asks for a setting of the person, once.
        let more = wait_until(Duration::from_millis(700), || {
            (!owned_by(self.room).is_empty()).then_some(())
        });
        ensure!(
            more.is_none(),
            "KakaoTalk asks one more question over the room (for several pictures: 사진 묶어보내기); the files wait for the person's answer there"
        );
        Ok(())
    }
}

/// The account KakaoTalk last signed in on this PC.
///
/// KakaoTalk keeps a small account list beside its per-user folders:
/// `users\login_list.dat` maps a phone number to the account email and
/// `users\last_pc_login.dat` starts with the account last signed in here. This
/// is app account metadata, not chat history, and it needs no window or input.
type AccountDetails = (Option<String>, Option<String>, Option<String>, &'static str);
pub fn account(_main_titles: &[&str], _idle: u64) -> Option<AccountDetails> {
    let users = PathBuf::from(std::env::var_os("LOCALAPPDATA")?)
        .join("Kakao")
        .join("KakaoTalk")
        .join("users");
    let last = std::fs::read(users.join("last_pc_login.dat")).ok()?;
    let last = String::from_utf8_lossy(&last);
    let list = std::fs::read(users.join("login_list.dat"))
        .map(|raw| String::from_utf8_lossy(&raw).into_owned())
        .unwrap_or_default();
    let (email, phone) = crate::account::pc_login(&last, &list)?;
    Some((None, email, phone, "pc_login"))
}

/// A KakaoTalk sign-in screen is open: the process shows a visible password field.
/// The login sheet has no stable window title, so the secure edit is the evidence.
/// Whether a KakaoTalk main window shows its chat list (the signed-in view) and no
/// sign-in form is open: then nothing needs to be read off the screen to know it.
pub fn chat_list_shown(main: &Window) -> bool {
    // The search Edit itself stays hidden until it is used (26.11); its list is shown.
    list_search_field(main).is_some()
        && list_view(main).is_ok_and(|(list, _)| unsafe { IsWindowVisible(list) }.as_bool())
        && !login_required()
}
/// KakaoTalk's sign-in form, shown or hidden in the tray: a top-level `EVA_Window` holding a
/// password field. The signed-in main window is `EVA_Window_Dblclk`; a tray-only app has no
/// visible window, so `status` guessed "signed in" from the stored account while the form
/// waited hidden (three Windows PCs, 2026-12-19).
pub fn sign_in_form_present() -> bool {
    unsafe extern "system" fn child(h: HWND, ptr: LPARAM) -> BOOL {
        let mut name = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
        let class = String::from_utf16_lossy(&name[..n]).to_ascii_lowercase();
        let style = unsafe { GetWindowLongPtrW(h, GWL_STYLE) } as u32;
        if (class == "edit" || class.starts_with("richedit")) && style & ES_PASSWORD as u32 != 0 {
            unsafe { *(ptr.0 as *mut bool) = true };
            return BOOL(0);
        }
        BOOL(1)
    }
    unsafe extern "system" fn top(h: HWND, arg: LPARAM) -> BOOL {
        let (pids, found) = unsafe { &mut *(arg.0 as *mut (Vec<u32>, bool)) };
        let mut pid = 0;
        unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
        let mut name = [0u16; 64];
        let n = unsafe { GetClassNameW(h, &mut name) }.max(0) as usize;
        if pids.contains(&pid) && String::from_utf16_lossy(&name[..n]) == "EVA_Window" {
            unsafe {
                let _ = EnumChildWindows(Some(h), Some(child), LPARAM(found as *mut bool as isize));
            }
            if *found {
                return BOOL(0);
            }
        }
        BOOL(1)
    }
    let Ok(pids) = app_pids() else {
        return false;
    };
    let mut state = (pids, false);
    unsafe {
        let _ = EnumWindows(Some(top), LPARAM(&mut state as *mut (Vec<u32>, bool) as isize));
    }
    state.1
}
/// The Windows session KakaoTalk runs in (the active console session when it is not
/// running) and whether this process runs in it too. Windows belong to their session: from
/// another one, such as an SSH service shell in session 0, no KakaoTalk window, the sign-in
/// form included, is visible, so the sign-in state cannot be read from there.
pub fn app_session() -> Option<(u32, bool)> {
    use windows::Win32::System::RemoteDesktop::WTSGetActiveConsoleSessionId;
    let mut app = 0;
    let found = app_pids()
        .ok()
        .and_then(|pids| pids.first().copied())
        .is_some_and(|pid| unsafe { ProcessIdToSessionId(pid, &mut app) }.is_ok());
    if !found {
        app = unsafe { WTSGetActiveConsoleSessionId() };
        if app == u32::MAX {
            return None;
        }
    }
    let mut own = 0;
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut own) }.ok()?;
    Some((app, app == own))
}
/// Whether a Windows session shows its lock screen, from the session manager. Since Windows 8
/// the lock screen runs on the Default desktop, so the input desktop's name reads a locked
/// PC as unlocked.
pub fn session_locked(session: u32) -> Option<bool> {
    use windows::Win32::System::RemoteDesktop::{
        WTS_CURRENT_SERVER_HANDLE, WTSFreeMemory, WTSINFOEXW, WTSQuerySessionInformationW,
        WTSSessionInfoEx,
    };
    let mut buffer = PWSTR::null();
    let mut size = 0u32;
    unsafe {
        WTSQuerySessionInformationW(
            Some(WTS_CURRENT_SERVER_HANDLE),
            session,
            WTSSessionInfoEx,
            &mut buffer,
            &mut size,
        )
    }
    .ok()?;
    let flags = if size as usize >= size_of::<WTSINFOEXW>() {
        // SAFETY: the call returned a WTSINFOEXW of `size` bytes; level 1 is the only level.
        let info = unsafe { &*(buffer.0 as *const WTSINFOEXW) };
        if info.Level == 1 {
            unsafe { info.Data.WTSInfoExLevel1.SessionFlags }
        } else {
            -1
        }
    } else {
        -1
    };
    unsafe { WTSFreeMemory(buffer.0 as *mut c_void) };
    // WTS_SESSIONSTATE_LOCK is 0 and WTS_SESSIONSTATE_UNLOCK is 1 (Windows 8 and later).
    match flags {
        0 => Some(true),
        1 => Some(false),
        _ => None,
    }
}
pub fn login_required() -> bool {
    windows().is_ok_and(|windows| {
        windows
            .iter()
            .any(|w| !login_fields(hwnd(w.id)).secure.is_empty())
    })
}

/// Restrict a fallback key file to its owner (Windows DACL).
pub fn make_private_key_file(path: &Path, _: &std::fs::File) -> Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows::{
        Win32::{
            Foundation::{HLOCAL, LocalFree},
            Security::{
                Authorization::ConvertStringSecurityDescriptorToSecurityDescriptorW,
                DACL_SECURITY_INFORMATION, PROTECTED_DACL_SECURITY_INFORMATION,
                PSECURITY_DESCRIPTOR, SetFileSecurityW,
            },
        },
        core::{PCWSTR, w},
    };
    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the descriptor is initialized by the call and freed below; the path
    // is a NUL-terminated wide string that outlives both calls.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;;FA;;;OW)"),
            1,
            &mut descriptor,
            None,
        )?;
        let result = SetFileSecurityW(
            PCWSTR(wide.as_ptr()),
            DACL_SECURITY_INFORMATION | PROTECTED_DACL_SECURITY_INFORMATION,
            descriptor,
        )
        .ok();
        LocalFree(Some(HLOCAL(descriptor.0)));
        result.context("cannot restrict fallback key file")
    }
}
