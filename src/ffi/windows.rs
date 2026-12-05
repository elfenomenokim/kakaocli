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
        SystemInformation::GetTickCount, Threading::*, WinRT::*,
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
pub fn guard(min_idle: u64) -> Result<()> {
    let (unlocked, idle) = idle_state()?;
    ensure!(
        unlocked,
        "screen is locked, secure, or not in this interactive desktop"
    );
    ensure!(
        idle >= min_idle as f64,
        "screen has been used within the last {min_idle} seconds"
    );
    Ok(())
}
fn checked_window(w: &Window) -> Result<HWND> {
    let h = hwnd(w.id);
    let mut pid = 0;
    unsafe {
        GetWindowThreadProcessId(h, Some(&mut pid));
    }
    ensure!(
        pid == w.pid && pid != 0 && window_title(h) == w.title,
        "the exact KakaoTalk window is no longer available"
    );
    ensure!(
        !unsafe { IsIconic(h).as_bool() },
        "restore the minimized chat window first"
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
    let target = big.saturating_mul(2).min(max);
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
    installed: Option<u32>,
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
            installed: None,
        })
    }
    fn install(&mut self, text: &str) -> Result<()> {
        let _open = ClipboardOpen::open(self.owner)?;
        let mut format = 0;
        let history = unsafe { RegisterClipboardFormatW(w!("CanIncludeInClipboardHistory")) };
        let cloud = unsafe { RegisterClipboardFormatW(w!("CanUploadToCloudClipboard")) };
        ensure!(
            history != 0 && cloud != 0,
            "clipboard privacy formats unavailable"
        );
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
                [1, 7, 13, 16, history, cloud].contains(&format),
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
        let utf16: Vec<_> = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        unsafe {
            EmptyClipboard()?;
        }
        let result = Self::put(history, &[0; 4])
            .and_then(|()| Self::put(cloud, &[0; 4]))
            .and_then(|()| Self::put(13, &utf16));
        self.installed = Some(unsafe { GetClipboardSequenceNumber() });
        result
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
    fn restore(&mut self) -> Result<()> {
        if let Some(seq) = self.installed {
            let _open = ClipboardOpen::open(self.owner)?;
            if seq == unsafe { GetClipboardSequenceNumber() } {
                unsafe {
                    EmptyClipboard()?;
                }
                self.installed = Some(unsafe { GetClipboardSequenceNumber() });
                for (id, bytes) in &self.original {
                    Self::put(*id, bytes)?;
                    self.installed = Some(unsafe { GetClipboardSequenceNumber() });
                }
            }
            self.installed = None;
        }
        Ok(())
    }
}
impl Drop for Clipboard {
    fn drop(&mut self) {
        let _ = self.restore();
        unsafe {
            let _ = DestroyWindow(self.owner);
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
        unsafe {
            if unlocked() && GetForegroundWindow() == self.current {
                if let Some((old, set)) = self.cursor {
                    let mut cur = POINT::default();
                    if GetCursorPos(&mut cur).is_ok() && cur == set {
                        let _ = SetCursorPos(old.x, old.y);
                    }
                }
                if !self.old.0.is_null() && self.old != self.current {
                    let _ = SetForegroundWindow(self.old);
                }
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
fn no_modifiers() -> bool {
    [
        VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_LBUTTON, VK_RBUTTON,
    ]
    .into_iter()
    .all(|k| unsafe { GetAsyncKeyState(k.0 as i32) } >= 0)
}
fn check_send_focus(w: &Window) -> Result<HWND> {
    let h = checked_window(w)?;
    ensure!(
        unlocked() && unsafe { GetForegroundWindow() } == h && no_modifiers(),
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
fn edit_text(focus: HWND) -> Result<String> {
    let mut buf = vec![0u16; 4097];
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
    Ok(String::from_utf16_lossy(&buf[..n]))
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

pub fn login_click(w: &Window, xy: [f64; 2], min_idle: u64) -> Result<()> {
    click_window(w, xy, min_idle, 1)
}
fn click_window(w: &Window, xy: [f64; 2], min_idle: u64, count: usize) -> Result<()> {
    let _dpi = Dpi::aware();
    let h = checked_window(w)?;
    guard(min_idle)?;
    ensure!(
        unsafe { GetForegroundWindow() } == h,
        "focus the verified KakaoTalk window first"
    );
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
    let _focus = Focus {
        old: h,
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
fn list_pane(lines: &[Line]) -> Option<Pane> {
    // The capture includes the window chrome, so the tab header sits a little
    // lower on a taller window (26.10: about 0.09 of the frame).
    let header = lines
        .iter()
        .filter(|l| l.rect[1] < 0.13 && (0.12..0.45).contains(&l.rect[0]));
    if header.clone().any(|l| {
        let text = l.text.trim();
        text.starts_with("친구") || text == "Friends"
    }) {
        return Some(Pane::Friend);
    }
    let has_filter = lines.iter().any(|l| {
        (0.06..0.20).contains(&l.rect[1]) && matches!(l.text.trim(), "전체" | "All")
    });
    if header.into_iter().any(|l| {
        let text = l.text.trim();
        text.starts_with("채팅") || text == "Chats"
    }) || has_filter
        && lines
            .iter()
            .any(|l| l.rect[1] < 0.13 && matches!(l.text.trim(), "오픈채팅" | "Open Chat"))
    {
        return Some(Pane::Chat);
    }
    None
}
fn list_rows(lines: Vec<Line>, pane: Pane) -> Vec<Line> {
    if pane == Pane::Chat {
        return ocr::chat_rows(&lines)
            .into_iter()
            .map(|l| Line {
                text: normal(&l.text),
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
pub fn login_fill(window: &Window, creds: &crate::keys::KakaoCredentials, idle: u64) -> Result<()> {
    let _dpi = Dpi::aware();
    let _front = focus_main(window, idle)?;
    let h = checked_window(window)?;
    struct Fields {
        plain: Vec<HWND>,
        secure: Vec<HWND>,
    }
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
    let mut fields = Fields {
        plain: Vec::new(),
        secure: Vec::new(),
    };
    unsafe {
        let _ = EnumChildWindows(
            Some(h),
            Some(visit),
            LPARAM((&mut fields as *mut Fields) as isize),
        );
    }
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
            focused_edit(check_send_focus(window)?)? == field && last_input()? == last,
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
            let mut length = 0usize;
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
            status.0 != 0 && length == text.encode_utf16().count()
        } else {
            edit_text(field)? == text
        };
        ensure!(verified, "KakaoTalk did not verify the login field");
        Ok(())
    };
    paste(id, &creds.id, false)?;
    paste(*password, &creds.password, true)?;
    ensure!(
        focused_edit(check_send_focus(window)?)? == *password,
        "KakaoTalk login field focus changed before submit"
    );
    inject(&[key(VK_RETURN, false), key(VK_RETURN, true)])
}

fn focus_main(main: &Window, idle: u64) -> Result<Focus> {
    guard(idle)?;
    let h = checked_window(main)?;
    let old = unsafe { GetForegroundWindow() };
    if h != old {
        unsafe {
            let _ = SetForegroundWindow(h);
        }
    }
    ensure!(
        unsafe { GetForegroundWindow() } == h,
        "cannot focus the KakaoTalk list; activate it first"
    );
    Ok(Focus {
        old,
        current: h,
        cursor: None,
    })
}
fn switch_pane(main: &Window, from: Pane, to: Pane) -> Result<Vec<Line>> {
    if from != to {
        // KakaoTalk may retain its prior monitor's UI scale after moving displays.
        // Measure the visible list view in physical coordinates rather than assuming
        // that its internal scale equals either the current monitor or system DPI.
        unsafe extern "system" fn list_view(h: HWND, data: LPARAM) -> BOOL {
            let name = window_title(h);
            if (name.starts_with("ContactListView_") || name.starts_with("ChatRoomListView_"))
                && unsafe { IsWindowVisible(h) }.as_bool()
                && let Ok(bounds) = rect(h)
                && bounds[2] > 0
                && bounds[3] > 0
            {
                unsafe { &mut *(data.0 as *mut Vec<[i32; 4]>) }.push(bounds);
            }
            BOOL(1)
        }
        let h = checked_window(main)?;
        let mut views = Vec::<[i32; 4]>::new();
        unsafe {
            let _ = EnumChildWindows(Some(h), Some(list_view), LPARAM(&mut views as *mut _ as isize));
        }
        let [view] = views.as_slice() else {
            bail!("cannot uniquely measure the KakaoTalk list layout");
        };
        let sidebar = f64::from(view[0] - main.rect[0]);
        let x = sidebar / 2.0 / f64::from(main.rect[2]);
        let y = sidebar * (if to == Pane::Friend { 57.0 } else { 118.0 })
            / 64.0
            / f64::from(main.rect[3]);
        ensure!(
            (0.04..0.16).contains(&x) && (0.03..0.30).contains(&y),
            "unrecognized KakaoTalk tab layout"
        );
        click_window(main, [x, y], 0, 1)?;
        std::thread::sleep(Duration::from_millis(220));
    }
    let lines = ocr(&capture(main)?)?;
    ensure!(
        list_pane(&lines) == Some(to),
        "KakaoTalk did not show the expected tab"
    );
    Ok(lines)
}
pub fn list_index(main: &Window, p: &Profile, idle: u64) -> Result<(Vec<Room>, Vec<Pane>)> {
    let _dpi = Dpi::aware();
    let lines = ocr(&capture(main)?)?;
    let Some(current) = list_pane(&lines) else {
        return Ok((Vec::new(), Vec::new()));
    };
    let mut views = vec![current];
    let mut rooms: Vec<_> = list_rows(lines, current)
        .into_iter()
        .map(|l| Room {
            name: normal(&l.text),
            pane: current,
        })
        .collect();
    if p.input_y.is_some() && guard(idle).is_ok() {
        let _front = focus_main(main, idle)?;
        let other = if current == Pane::Friend {
            Pane::Chat
        } else {
            Pane::Friend
        };
        let lines = switch_pane(main, current, other)?;
        rooms.extend(list_rows(lines, other).into_iter().map(|l| Room {
            name: normal(&l.text),
            pane: other,
        }));
        views.push(other);
        switch_pane(main, other, current)?;
    }
    Ok((rooms, views))
}
pub fn open_indexed(main: &Window, p: &Profile, target: &Room, idle: u64) -> Result<Window> {
    ensure!(
        p.input_y.is_some(),
        "opening rooms needs a verified Windows KakaoTalk layout"
    );
    let _dpi = Dpi::aware();
    let _front = focus_main(main, idle)?;
    let initial = ocr(&capture(main)?)?;
    let current = list_pane(&initial).context("select the KakaoTalk Chats or Friends tab")?;
    let pane = if target.pane == Pane::Friend {
        Pane::Friend
    } else {
        Pane::Chat
    };
    let lines = if current == pane {
        initial
    } else {
        switch_pane(main, current, pane)?
    };
    let rows = list_rows(lines, pane);
    let wanted = crate::fold(&target.name);
    let mut matches = rows.iter().filter(|l| {
        // The native OCR sometimes reads an accented o as 6. Only use this
        // for locating a unique row; the opened window still needs exact_room.
        let seen = crate::fold(&l.text);
        let candidate_matches = |candidate: &str| {
            candidate == wanted
                || (candidate.chars().count() >= 3
                    && wanted
                        .strip_suffix(candidate)
                        .is_some_and(|prefix| prefix.ends_with(' ')))
        };
        candidate_matches(&seen) || candidate_matches(&seen.replace('6', "o"))
    });
    let row = matches
        .next()
        .context("the exact room is not visible; open it in KakaoTalk first")?;
    ensure!(
        matches.next().is_none(),
        "multiple exact room rows; open the correct room manually"
    );
    click_window(
        main,
        [
            f64::from(row.rect[0] + row.rect[2] / 2.0),
            f64::from(row.rect[1] + row.rect[3] / 2.0),
        ],
        0,
        2,
    )?;
    for _ in 0..20 {
        let mut found: Vec<Window> = windows()?
            .into_iter()
            .filter(|w| exact_room(p, &target.name, w, true))
            .collect();
        ensure!(
            found.len() <= 1,
            "multiple windows have that exact title; refusing to choose"
        );
        if let Some(open) = found.pop() {
            if let Ok(h) = checked_window(&open) {
                unsafe {
                    let _ = SetForegroundWindow(h);
                }
            }
            return Ok(open);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    bail!("KakaoTalk did not open the exact conversation window")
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
pub fn send(w: &Window, text: &str, min_idle: u64) -> Result<()> {
    guard(min_idle)?;
    let _dpi = Dpi::aware();
    let h = checked_window(w)?;
    let mut focus = Focus {
        old: unsafe { GetForegroundWindow() },
        current: h,
        cursor: None,
    };
    if focus.old != h {
        unsafe {
            let _ = SetForegroundWindow(h);
        }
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
    let last = last_input()?;
    let mut clip = Clipboard::new()?;
    // A rich clipboard is never overwritten. Type the text instead; this also
    // removes the clipboard from the send path when it holds an image or files.
    let mut pasted = false;
    match clip.install(text) {
        Ok(()) => pasted = true,
        Err(error) if format!("{error:#}").contains("not plain text") => {
            unicode_text(text)?;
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
    inject(&[key(VK_RETURN, false), key(VK_RETURN, true)])?;
    Ok(())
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
    let phone = last.split('|').nth(1)?.trim();
    if phone.is_empty() || phone.chars().any(char::is_control) {
        return None;
    }
    let list = std::fs::read(users.join("login_list.dat"))
        .map(|raw| String::from_utf8_lossy(&raw).into_owned())
        .unwrap_or_default();
    let tokens: Vec<&str> = list.split('|').map(str::trim).collect();
    let email = tokens
        .iter()
        .position(|token| *token == phone)
        .and_then(|index| tokens.get(index + 1))
        .filter(|token| token.contains('@'))
        .map(|token| (*token).to_string());
    Some((None, email, Some(phone.to_string()), "pc_login"))
}

/// A KakaoTalk sign-in screen is open: the process shows a visible password field.
/// The login sheet has no stable window title, so the secure edit is the evidence.
pub fn login_required() -> bool {
    unsafe extern "system" fn visit(child: HWND, ptr: LPARAM) -> BOOL {
        if unsafe { IsWindowVisible(child) }.as_bool() {
            let mut name = [0u16; 128];
            let n = unsafe { GetClassNameW(child, &mut name) }.max(0) as usize;
            let class = String::from_utf16_lossy(&name[..n]).to_ascii_lowercase();
            let style = unsafe { GetWindowLongPtrW(child, GWL_STYLE) } as u32;
            if (class == "edit" || class.starts_with("richedit")) && style & ES_PASSWORD as u32 != 0 {
                let found = unsafe { &mut *(ptr.0 as *mut bool) };
                *found = true;
            }
        }
        BOOL(1)
    }
    let Ok(windows) = windows() else {
        return false;
    };
    for w in windows {
        let mut found = false;
        unsafe {
            let _ = EnumChildWindows(
                Some(hwnd(w.id)),
                Some(visit),
                LPARAM((&mut found as *mut bool) as isize),
            );
        }
        if found {
            return true;
        }
    }
    false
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
