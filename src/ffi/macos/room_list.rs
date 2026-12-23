// Pixel geometry is bounded by the window size and process ids fit i32; the
// integer casts are intentional and the coordinates come from AX rectangles.
#![allow(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss
)]

use super::*;
use objc2_core_foundation::{CFGetTypeID, Type};
use std::thread::sleep;

fn children(e: &CFType, key: &str) -> Vec<CFRetained<CFType>> {
    let Some(array) = ax_get(e, key).and_then(|a| a.downcast::<CFArray>().ok()) else {
        return Vec::new();
    };
    (0..array.count().min(10_000))
        .filter_map(|i| unsafe {
            array
                .value_at_index(i)
                .cast::<CFType>()
                .as_ref()
                .map(CFType::retain)
        })
        .collect()
}
fn role(e: &CFType, expected: &str) -> bool {
    ax_string(e, "AXRole").as_deref() == Some(expected)
}
fn content(e: &CFType) -> Option<String> {
    ax_string(e, "AXValue")
        .filter(|s| !s.is_empty())
        .or_else(|| ax_string(e, "AXTitle").filter(|s| !s.is_empty()))
}
fn ax_rect(e: &CFType) -> Option<CGRect> {
    unsafe fn get<T: Default>(e: &CFType, key: &str, kind: u32) -> Option<T> {
        let value = ax_get(e, key)?;
        if CFGetTypeID(Some(&value)) != unsafe { AXValueGetTypeID() } {
            return None;
        }
        let mut out = T::default();
        unsafe { ax_value_get_value(&value, kind, (&mut out as *mut T).cast()) }.then_some(out)
    }
    Some(CGRect {
        origin: unsafe { get(e, "AXPosition", 1)? },
        size: unsafe { get(e, "AXSize", 2)? },
    })
}
fn center(rect: CGRect) -> CGPoint {
    CGPoint::new(
        rect.origin.x + rect.size.width / 2.0,
        rect.origin.y + rect.size.height / 2.0,
    )
}
fn in_rect(point: CGPoint, rect: CGRect) -> bool {
    point.x > rect.origin.x
        && point.y > rect.origin.y
        && point.x < rect.origin.x + rect.size.width
        && point.y < rect.origin.y + rect.size.height
}
fn pane(children: &[CFRetained<CFType>]) -> Option<Pane> {
    children
        .iter()
        .filter(|e| role(e, "AXStaticText"))
        .filter_map(|e| content(e))
        .find_map(|s| match s.as_str() {
            "채팅" | "Chats" => Some(Pane::Chat),
            "친구" | "Friends" => Some(Pane::Friend),
            _ => None,
        })
}
fn matching_window(ax: &CFType, w: &Window) -> Option<CFRetained<CFType>> {
    children(ax, "AXWindows").into_iter().find(|e| {
        ax_string(e, "AXTitle").as_deref() == Some(w.title.as_str())
            && ax_rect(e).is_some_and(|r| {
                (r.origin.x - f64::from(w.rect[0])).abs() < 2.0
                    && (r.origin.y - f64::from(w.rect[1])).abs() < 2.0
            })
    })
}
/// A room window by its title and place, or by its title alone when it moved since it was listed.
fn room_window(ax: &CFType, w: &Window) -> Option<CFRetained<CFType>> {
    matching_window(ax, w).or_else(|| {
        let mut same = children(ax, "AXWindows")
            .into_iter()
            .filter(|e| ax_string(e, "AXTitle").as_deref() == Some(w.title.as_str()));
        same.next().filter(|_| same.next().is_none())
    })
}
fn app_ax(main: &Window) -> Result<CFRetained<CFType>> {
    ensure!(
        unsafe { AXIsProcessTrusted() },
        "enable Accessibility to index KakaoTalk"
    );
    unsafe {
        Ok(CFRetained::from_raw(
            NonNull::new(AXUIElementCreateApplication(main.pid as i32))
                .context("no KakaoTalk Accessibility object")?,
        ))
    }
}
fn focused(ax: &CFType, main: &CFType, pid: i32) -> Result<()> {
    refresh_front_app();
    ensure!(
        is_unlocked() == Some(true)
            && workspace()
                .frontmostApplication()
                .is_some_and(|r| r.processIdentifier() == pid)
            && ax_get(ax, "AXFocusedWindow").is_some_and(|w| *w == *main),
        "KakaoTalk main window is not the active window; stopped opening"
    );
    Ok(())
}
fn raise(ax: &CFType, main: &CFType, pid: i32, idle: u64) -> Result<Foreground> {
    navigation_guard(idle)?;
    ensure!(ax_allowed(), "enable Accessibility to navigate KakaoTalk");
    let previous = Foreground {
        previous: workspace().frontmostApplication(),
        pid,
    };
    let a = apps()
        .iter()
        .find(|r| r.processIdentifier() == pid)
        .context("KakaoTalk exited")?;
    a.activateWithOptions(NSApplicationActivationOptions::empty());
    ensure!(
        unsafe { AXUIElementPerformAction(main, &CFString::from_str("AXRaise")) } == 0,
        "could not raise KakaoTalk main window"
    );
    for _ in 0..25 {
        if focused(ax, main, pid).is_ok() {
            return Ok(previous);
        }
        sleep(Duration::from_millis(40));
        // Coming from another app, KakaoTalk activates with the room window it last had in
        // front, after the raise above; the main window has to be raised again then.
        if workspace()
            .frontmostApplication()
            .is_some_and(|a| a.processIdentifier() == pid)
        {
            let _ = unsafe { AXUIElementPerformAction(main, &CFString::from_str("AXRaise")) };
        }
    }
    focused(ax, main, pid)?;
    Ok(previous)
}
fn click(
    ax: &CFType,
    main: &CFType,
    pid: i32,
    element: &CFType,
    count: i64,
    bounds: CGRect,
) -> Result<()> {
    focused(ax, main, pid)?;
    let point = center(ax_rect(element).context("control has no visible bounds")?);
    ensure!(
        in_rect(point, bounds)
            && in_rect(
                point,
                ax_rect(main).context("main window bounds unavailable")?
            ),
        "KakaoTalk control is not visible; no click sent"
    );
    let system = unsafe {
        CFRetained::from_raw(
            NonNull::new(AXUIElementCreateSystemWide())
                .context("cannot verify the topmost desktop control")?,
        )
    };
    let mut hit = std::ptr::null_mut();
    ensure!(
        unsafe {
            AXUIElementCopyElementAtPosition(&system, point.x as f32, point.y as f32, &mut hit)
        } == 0,
        "cannot verify the topmost desktop control"
    );
    let mut hit = NonNull::new(hit).map(|p| unsafe { CFRetained::from_raw(p) });
    let verified = (0..7).any(|_| {
        let Some(node) = &hit else {
            return false;
        };
        if **node == *element {
            return true;
        }
        hit = ax_get(node, "AXParent");
        false
    });
    ensure!(
        verified,
        "KakaoTalk control is covered or moved; no click sent"
    );
    focused(ax, main, pid)?;
    for n in 1..=count {
        for kind in [CGEventType::LeftMouseDown, CGEventType::LeftMouseUp] {
            let event = CGEvent::new_mouse_event(None, kind, point, CGMouseButton::Left)
                .context("could not create selection event")?;
            CGEvent::set_integer_value_field(Some(&event), CGEventField::MouseEventClickState, n);
            CGEvent::set_flags(Some(&event), CGEventFlags::empty());
            CGEvent::post(CGEventTapLocation::HIDEventTap, Some(&event));
        }
    }
    Ok(())
}
fn switch(ax: &CFType, window: &CFType, pid: i32, to: Pane) -> Result<()> {
    let elements = children(window, "AXChildren");
    // The window may be on the More pane (for example after an account read or a
    // fresh sign-in). The tab buttons are still in the sidebar, so select the
    // target tab directly instead of requiring a known current pane.
    if pane(&elements) == Some(to) {
        return Ok(());
    }
    let bounds = ax_rect(window).context("main window bounds unavailable")?;
    let mut sidebar: Vec<_> = elements
        .iter()
        .filter(|e| role(e, "AXButton"))
        .filter_map(|e| {
            let r = ax_rect(e)?;
            let p = center(r);
            (r.size.width > 25.0
                && p.x < bounds.origin.x + 77.0
                && p.y > bounds.origin.y + 45.0
                && p.y < bounds.origin.y + 200.0)
                .then_some((p.y, e))
        })
        .collect();
    sidebar.sort_by(|a, b| a.0.total_cmp(&b.0));
    ensure!(
        sidebar.len() >= 2 && sidebar.len() <= 4,
        "unrecognized KakaoTalk tab layout"
    );
    click(
        ax,
        window,
        pid,
        sidebar[usize::from(to == Pane::Chat)].1,
        1,
        bounds,
    )?;
    sleep(Duration::from_millis(100));
    ensure!(
        pane(&children(window, "AXChildren")) == Some(to),
        "KakaoTalk did not select the expected tab"
    );
    Ok(())
}
fn table(window: &CFType) -> Option<(CFRetained<CFType>, CFRetained<CFType>)> {
    children(window, "AXChildren")
        .into_iter()
        .filter(|e| role(e, "AXScrollArea"))
        .find_map(|scroll| {
            let table = children(&scroll, "AXChildren")
                .into_iter()
                .find(|e| role(e, "AXTable") || role(e, "AXOutline"))?;
            Some((scroll, table))
        })
}
/// Check the existing list only; status never changes tabs for this probe.
pub fn chat_list_shown(main: &Window) -> bool {
    let Ok(ax) = app_ax(main) else { return false };
    matching_window(&ax, main).is_some_and(|win| {
        pane(&children(&win, "AXChildren")).is_some() && table(&win).is_some()
    })
}

pub fn login_controls(window: &Window) -> Option<Vec<Line>> {
    fn collect(e: &CFType, origin: [i32; 4], depth: u8, out: &mut Vec<Line>) {
        let role = ax_string(e, "AXRole").unwrap_or_default();
        if matches!(role.as_str(), "AXButton" | "AXStaticText") {
            if let Some((text, rect)) = label(e).or_else(|| content(e)).zip(ax_rect(e)) {
                let [x, y, w, h] = origin.map(|v| v as f32);
                out.push(Line {
                    text,
                    rect: [
                        (rect.origin.x as f32 - x) / w,
                        (rect.origin.y as f32 - y) / h,
                        rect.size.width as f32 / w,
                        rect.size.height as f32 / h,
                    ],
                    score: None,
                });
            }
        } else if depth > 0
            && matches!(
                role.as_str(),
                "AXWindow" | "AXSheet" | "AXGroup" | "AXSplitGroup"
            )
        {
            for child in children(e, "AXChildren") {
                collect(&child, origin, depth - 1, out);
            }
        }
    }
    let app = app_ax(window).ok()?;
    let win = matching_window(&app, window)?;
    let mut labels = Vec::new();
    collect(&win, window.rect, 5, &mut labels);
    (!labels.is_empty()).then_some(labels)
}

fn login_paste(ax: &CFType, win: &CFType, pid: i32, field: &CFType, text: &str) -> Result<()> {
    use objc2_app_kit::{NSPasteboard, NSPasteboardTypeString};
    let board = NSPasteboard::generalPasteboard();
    let kind = unsafe { NSPasteboardTypeString };
    ensure!(
        board
            .types()
            .is_none_or(|types| types.iter().all(|t| *t == *kind)),
        "cannot preserve a non-text clipboard for login"
    );
    let saved = board.stringForType(kind);
    click(
        ax,
        win,
        pid,
        field,
        1,
        ax_rect(win).context("login bounds unavailable")?,
    )?;
    sleep(Duration::from_millis(45));
    let check = || -> Result<()> {
        focused(ax, win, pid)?;
        ensure!(
            ax_get(ax, "AXFocusedUIElement").is_some_and(|e| *e == *field),
            "KakaoTalk login field focus changed"
        );
        Ok(())
    };
    check()?;
    key(pid, 0, CGEventFlags::MaskCommand)?;
    check()?;
    board.clearContents();
    let concealed = NSString::from_str("org.nspasteboard.ConcealedType");
    let transient = NSString::from_str("org.nspasteboard.TransientType");
    let marker = objc2_foundation::NSData::new();
    let installed = board.setData_forType(Some(&marker), &concealed)
        && board.setData_forType(Some(&marker), &transient)
        && board.setString_forType(&NSString::from_str(text), kind);
    let sequence = board.changeCount();
    let result = (|| {
        ensure!(installed, "could not prepare the login clipboard");
        check()?;
        key(pid, 9, CGEventFlags::MaskCommand)?;
        sleep(Duration::from_millis(140));
        check()
    })();
    ensure!(
        board.changeCount() == sequence,
        "the clipboard changed before it could be restored"
    );
    board.clearContents();
    if let Some(saved) = saved {
        ensure!(
            board.setString_forType(&saved, kind),
            "could not restore the login clipboard"
        );
    }
    result
}

/// The lock view has one secure field and a confirmation button, not
/// the account + password pair of the sign-in view.
pub fn unlock(window: &Window, store: &crate::keys::Store, idle: u64) -> Result<bool> {
    navigation_guard(idle)?;
    let ax = app_ax(window)?;
    let win = matching_window(&ax, window).context("KakaoTalk lock window not found")?;
    let controls = children(&win, "AXChildren");
    let fields: Vec<_> = controls.iter().filter(|e| role(e, "AXTextField")).collect();
    let [field] = fields.as_slice() else {
        return Ok(false);
    };
    if ax_string(field, "AXSubrole").as_deref() != Some("AXSecureTextField")
        || !controls.iter().any(|e| {
            role(e, "AXStaticText")
                && content(e).is_some_and(|s| {
                    crate::login::lock_text(&s.to_lowercase().replace(char::is_whitespace, ""))
                })
        })
    {
        return Ok(false);
    }
    let Some(secret) = ax_string(field, "AXPlaceholderValue").and_then(|s| store.unlock_secret(&s))
    else {
        return Ok(false);
    };
    let submit = controls
        .iter()
        .find(|e| {
            role(e, "AXButton")
                && matches!(
                    label(e).as_deref(),
                    Some("확인" | "잠금 해제" | "OK" | "Unlock")
                )
        })
        .context("KakaoTalk unlock button not found")?;
    let pid = i32::try_from(window.pid)?;
    let _front = raise(&ax, &win, pid, idle)?;
    // Lock mode focuses its own secure field. Don't take the pointer or
    // put a secret on the pasteboard. Stop if that focus ever changes.
    let check = || -> Result<()> {
        focused(&ax, &win, pid)?;
        ensure!(
            ax_get(&ax, "AXFocusedUIElement").is_some_and(|e| *e == ***field)
                && ax_string(field, "AXSubrole").as_deref() == Some("AXSecureTextField"),
            "KakaoTalk unlock field focus changed"
        );
        Ok(())
    };
    check()?;
    key(pid, 0, CGEventFlags::MaskCommand)?;
    for ch in secret.chars() {
        check()?;
        unicode(pid, ch.encode_utf16(&mut [0; 2]))?;
    }
    sleep(Duration::from_millis(140));
    check()?;
    ensure!(
        unsafe { AXUIElementPerformAction(&**submit, &CFString::from_str("AXPress")) } == 0,
        "KakaoTalk did not accept the unlock action"
    );
    Ok(true)
}

pub fn login_fill(
    window: &Window,
    creds: &crate::keys::KakaoCredentials,
    idle: u64,
    _activate: bool,
) -> Result<()> {
    navigation_guard(idle)?;
    let ax = app_ax(window)?;
    let win = matching_window(&ax, window).context("KakaoTalk login window not found")?;
    let pid = window.pid as i32;
    let controls = children(&win, "AXChildren");
    if let Some(sheet) = controls.iter().find(|n| role(n, "AXSheet")) {
        let app = apps()
            .iter()
            .find(|a| a.processIdentifier() == pid)
            .context("KakaoTalk is no longer running")?;
        app.activateWithOptions(NSApplicationActivationOptions::empty());
        sleep(Duration::from_millis(90));
        ensure!(
            is_unlocked() == Some(true)
                && workspace()
                    .frontmostApplication()
                    .is_some_and(|a| a.processIdentifier() == pid)
                && ax_get(&ax, "AXFocusedWindow")
                    .is_some_and(|active| *active == **sheet || *active == *win),
            "focus the KakaoTalk signed-out notice first"
        );
        let nodes = children(sheet, "AXChildren");
        ensure!(
            nodes.iter().any(|e| role(e, "AXStaticText")
                && content(e).is_some_and(|s| s.contains("로그아웃 되었습니다"))),
            "dismiss the current KakaoTalk login alert before retrying"
        );
        let ok = nodes
            .iter()
            .find(|e| role(e, "AXButton") && label(e).as_deref() == Some("확인"))
            .context("signed-out alert button unavailable")?;
        ensure!(
            unsafe { AXUIElementPerformAction(&**ok, &CFString::from_str("AXPress")) } == 0,
            "could not dismiss the signed-out notice"
        );
        sleep(Duration::from_millis(130));
    }
    let _front = raise(&ax, &win, pid, idle)?;
    let controls = children(&win, "AXChildren");
    let fields: Vec<_> = controls.iter().filter(|e| role(e, "AXTextField")).collect();
    ensure!(
        fields.len() == 2
            && ax_string(fields[1], "AXSubrole").as_deref() == Some("AXSecureTextField")
            && ax_string(fields[0], "AXSubrole").as_deref() != Some("AXSecureTextField"),
        "KakaoTalk did not expose the expected ID and secure password fields"
    );
    let submit = controls
        .iter()
        .find(|e| {
            role(e, "AXButton")
                && matches!(label(e).as_deref(), Some("로그인" | "Log in" | "Sign in"))
        })
        .context("KakaoTalk login button not found")?;
    login_paste(&ax, &win, pid, fields[0], &creds.id)?;
    ensure!(
        ax_string(fields[0], "AXValue").as_deref() == Some(creds.id.as_str()),
        "KakaoTalk did not verify the account ID"
    );
    login_paste(&ax, &win, pid, fields[1], &creds.password)?;
    focused(&ax, &win, pid)?;
    ensure!(
        unsafe { AXUIElementPerformAction(&**submit, &CFString::from_str("AXPress")) } == 0,
        "KakaoTalk did not accept the login action"
    );
    Ok(())
}

pub fn login_click(window: &Window, _xy: [f64; 2], idle: u64, activate: bool) -> Result<()> {
    navigation_guard(idle)?;
    ensure!(
        ax_allowed(),
        "enable Accessibility to confirm KakaoTalk login"
    );
    let pid = window.pid as i32;
    let ax = app_ax(window)?;
    let win = matching_window(&ax, window).context("KakaoTalk login window moved")?;
    let sheet = children(&win, "AXChildren")
        .into_iter()
        .find(|e| role(e, "AXSheet"))
        .context("KakaoTalk confirmation is no longer visible")?;
    let nodes = children(&sheet, "AXChildren");
    let text = nodes
        .iter()
        .filter(|e| role(e, "AXStaticText"))
        .filter_map(|e| content(e))
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    ensure!(
        (text.contains("다른 기기") && text.contains("로그아웃하고"))
            || (text.contains("another device")
                && (text.contains("log out and") || text.contains("sign out and"))),
        "not a verified KakaoTalk other-device prompt"
    );
    if activate {
        // Only on a computer nobody is using: bring KakaoTalk and this login
        // window forward so the verified prompt can be confirmed.
        let app = apps()
            .iter()
            .find(|r| r.processIdentifier() == pid)
            .context("KakaoTalk exited")?;
        app.activateWithOptions(NSApplicationActivationOptions::empty());
        let _ = unsafe { AXUIElementPerformAction(&*win, &CFString::from_str("AXRaise")) };
        for _ in 0..25 {
            let front = workspace()
                .frontmostApplication()
                .is_some_and(|a| a.processIdentifier() == pid);
            if front
                && ax_get(&ax, "AXFocusedWindow").is_some_and(|a| *a == *win || *a == *sheet)
            {
                break;
            }
            sleep(Duration::from_millis(40));
        }
    }
    let focused = ax_get(&ax, "AXFocusedWindow");
    ensure!(
        workspace()
            .frontmostApplication()
            .is_some_and(|a| a.processIdentifier() == pid)
            && focused.is_some_and(|active| *active == *win || *active == *sheet),
        "focus the KakaoTalk login confirmation first"
    );
    let accept = nodes
        .iter()
        .find(|e| {
            role(e, "AXButton") && matches!(label(e).as_deref(), Some("확인" | "OK" | "Confirm"))
        })
        .context("login confirmation button is not verifiable")?;
    ensure!(
        unsafe { AXUIElementPerformAction(&**accept, &CFString::from_str("AXPress")) } == 0,
        "KakaoTalk did not accept confirmation"
    );
    Ok(())
}

/// Bounds in window points, plus whether the verified table has no visible rows there.
pub fn conversation_bounds(window: &Window) -> Option<(u32, u32, bool)> {
    let ax = app_ax(window).ok()?;
    let win = matching_window(&ax, window)?;
    let (viewport, list) = table(&win)?;
    let history = ax_rect(&viewport)?;
    let origin = f64::from(window.rect[1]);
    let mut top = history.origin.y;
    let bottom = top + history.size.height;
    let controls = children(&win, "AXChildren");
    if controls
        .iter()
        .any(|e| role(e, "AXImage") && label(e).as_deref() == Some("chatroom icon noti"))
    {
        let notice = controls
            .iter()
            .filter(|e| role(e, "AXStaticText") || role(e, "AXImage"))
            .filter_map(|e| ax_rect(e))
            .filter(|r| r.origin.y >= top && r.origin.y < top + 32.0);
        top = notice
            .map(|r| r.origin.y + r.size.height + 10.0)
            .fold(top, f64::max);
    }
    if top < origin || bottom <= top || bottom > origin + f64::from(window.rect[3]) {
        return None;
    }
    // The notice/spacer rows can be present in AX even when there are no messages.
    // A row whose bounds aren't available is not evidence of emptiness.
    let visible = rows(&list);
    let verified_empty = top > history.origin.y
        && !visible.is_empty()
        && visible.iter().all(|row| {
            ax_rect(row).is_some_and(|r| r.origin.y + r.size.height <= top || r.origin.y >= bottom)
        });
    Some((
        (top - origin).round() as u32,
        (bottom - origin).round() as u32,
        verified_empty,
    ))
}

pub struct HistoryScroll {
    viewport: CFRetained<CFType>,
    list: CFRetained<CFType>,
    bar: CFRetained<CFType>,
    restore_needed: bool,
}

impl HistoryScroll {
    pub fn new(window: &Window) -> Option<Self> {
        let app = app_ax(window).ok()?;
        let win = room_window(&app, window)?;
        let (viewport, list) = table(&win)?;
        let bar = ax_get(&viewport, "AXVerticalScrollBar")?;
        let scroll = Self {
            viewport,
            list,
            bar,
            restore_needed: false,
        };
        scroll.position()?;
        Some(scroll)
    }

    fn position(&self) -> Option<f64> {
        ax_get(&self.bar, "AXValue")?
            .downcast::<CFNumber>()
            .ok()?
            .as_f64()
            .filter(|v| (0.0..=1.0).contains(v))
    }

    /// Points of conversation hidden above the view, and below it.
    pub fn hidden(&self) -> Option<(f64, f64)> {
        let span = ax_rect(&self.list)?.size.height - ax_rect(&self.viewport)?.size.height;
        let position = self.position()?;
        (span > 0.0).then_some((position * span, (1.0 - position) * span))
    }

    fn set(&self, position: f64) -> Result<()> {
        navigation_guard(0)?;
        let value = CFNumber::new_f64(position);
        // The scrollbar belongs to the verified room's AXScrollArea, not to the focused app.
        ensure!(
            unsafe {
                AXUIElementSetAttributeValue(&self.bar, &CFString::from_str("AXValue"), &value)
            } == 0,
            "could not move the conversation scrollbar"
        );
        Ok(())
    }

    /// A room with unread messages opens at the first unread one, and each time the end is
    /// reached KakaoTalk adds the next 50 rows below it. The bottom counts once it stays.
    fn bottom(&self) -> Result<()> {
        let at_end = || self.position().is_some_and(|p| p >= 1.0 - 1e-6);
        let deadline = std::time::Instant::now() + Duration::from_secs(30);
        while std::time::Instant::now() < deadline {
            self.set(1.0)?;
            if (0..8).all(|_| {
                sleep(Duration::from_millis(50));
                at_end()
            }) {
                return Ok(());
            }
        }
        anyhow::bail!("conversation scrollbar did not reach the bottom")
    }

    pub fn begin(&mut self) -> Result<()> {
        // Establish that the exact scrollbar supports restoration before moving it.
        navigation_guard(0)?;
        let mut settable = 0;
        // AX's Darwin Boolean out parameter is one byte.
        ensure!(
            unsafe {
                AXUIElementIsAttributeSettable(
                    &self.bar,
                    &CFString::from_str("AXValue"),
                    &mut settable,
                )
            } == 0
                && settable != 0,
            "conversation scrollbar is not writable"
        );
        self.bottom()
    }

    /// Scroll toward older messages by about `step` points; false at the top of the room.
    pub fn page_up(&mut self, step: f64) -> Result<bool> {
        let (above, below) = self
            .hidden()
            .context("conversation scrollbar disappeared")?;
        if above < 1.0 {
            return Ok(false);
        }
        self.restore_needed = true;
        // Whole points keep the text rows of two captures on the same pixel grid.
        self.set((above - step).max(0.0).round() / (above + below))?;
        sleep(Duration::from_millis(280));
        // Older rows may load above and change the ratio; the distance to the end still grows.
        ensure!(
            self.hidden().is_some_and(|(_, now)| now > below + 1.0),
            "conversation did not scroll up"
        );
        Ok(true)
    }

    /// Return part of the last step, so the view shares more rows with the newer one.
    pub fn page_back(&mut self, step: f64) -> Result<()> {
        let (above, below) = self
            .hidden()
            .context("conversation scrollbar disappeared")?;
        self.set((above + step.min(below)).round() / (above + below))?;
        sleep(Duration::from_millis(280));
        Ok(())
    }

    pub fn finish(mut self) -> Result<()> {
        if self.restore_needed {
            self.bottom()?;
            self.restore_needed = false;
        }
        Ok(())
    }

    pub fn media(&self) -> Vec<(&'static str, CGRect)> {
        fn collect(
            e: &CFType,
            bounds: CGRect,
            depth: usize,
            out: &mut Vec<(&'static str, CGRect)>,
        ) {
            if let Some(r) = ax_rect(e)
                && r.origin.y < bounds.origin.y + bounds.size.height
                && r.origin.y + r.size.height > bounds.origin.y
                && (role(e, "AXImage") || role(e, "AXButton"))
                && let Some(kind) = ["AXDescription", "AXTitle", "AXHelp"]
                    .into_iter()
                    .filter_map(|key| ax_string(e, key))
                    .find_map(|s| crate::ocr::media_label(&s))
            {
                out.push((kind, r));
                return;
            }
            if depth > 0 {
                for child in children(e, "AXChildren") {
                    collect(&child, bounds, depth - 1, out);
                }
            }
        }
        let mut out = Vec::new();
        if let Some(viewport) = ax_rect(&self.viewport) {
            let visible = children(&self.list, "AXVisibleRows");
            let visible = if visible.is_empty() {
                rows(&self.list)
            } else {
                visible
            };
            for row in visible {
                if ax_rect(&row).is_some_and(|r| {
                    r.origin.y < viewport.origin.y + viewport.size.height
                        && r.origin.y + r.size.height > viewport.origin.y
                }) {
                    collect(&row, viewport, 4, &mut out);
                }
            }
        }
        out
    }
}

impl Drop for HistoryScroll {
    fn drop(&mut self) {
        if self.restore_needed {
            let _ = self.bottom();
        }
    }
}

fn row_controls(row: &CFType) -> Vec<CFRetained<CFType>> {
    let items = children(row, "AXChildren");
    if let Some(cell) = items.iter().find(|e| role(e, "AXCell")) {
        children(cell, "AXChildren")
    } else {
        items
    }
}
fn row_name(text: &[CFRetained<CFType>], pane: Pane) -> Option<String> {
    // The first direct label is the title. Never descend into the preview or profile status.
    let name = text
        .iter()
        .find(|e| role(e, "AXStaticText"))
        .and_then(|e| content(e))?;
    let name = normal(&name);
    let header = [
        "친구",
        "친구 목록",
        "생일인 친구",
        "즐겨찾기",
        "채널",
        "추천친구",
        "Friends",
        "Favorites",
        "Channels",
    ];
    (!name.is_empty()
        && name.len() <= 512
        && !name.chars().any(char::is_control)
        && (pane != Pane::Friend || !header.contains(&name.as_str())))
    .then_some(name)
}
/// KakaoTalk marks the self chat (나와의 채팅) in the Chats list with a "me" badge.
fn is_me_row(controls: &[CFRetained<CFType>]) -> bool {
    controls.iter().any(|e| {
        role(e, "AXImage") && label(e).is_some_and(|s| s.trim().eq_ignore_ascii_case("badge me"))
    })
}
fn rows(table: &CFType) -> Vec<CFRetained<CFType>> {
    let rows = children(table, "AXRows");
    if !rows.is_empty() {
        return rows;
    }
    children(table, "AXChildren")
        .into_iter()
        .filter(|row| role(row, "AXRow"))
        .collect()
}
fn label(e: &CFType) -> Option<String> {
    ax_string(e, "AXTitle")
        .filter(|s| !s.is_empty())
        .or_else(|| ax_string(e, "AXDescription"))
}
fn search_field(window: &CFType) -> Option<CFRetained<CFType>> {
    children(window, "AXChildren")
        .into_iter()
        .filter(|e| role(e, "AXTextField"))
        .find(|field| {
            children(field, "AXChildren").iter().any(|c| {
                role(c, "AXButton") && matches!(label(c).as_deref(), Some("검색" | "Search"))
            })
        })
}
fn toggle_search(ax: &CFType, win: &CFType, pid: i32) -> Result<()> {
    let button = children(win, "AXChildren")
        .into_iter()
        .find(|e| role(e, "AXButton") && matches!(label(e).as_deref(), Some("검색" | "Search")))
        .context("KakaoTalk search button is not verifiable")?;
    click(
        ax,
        win,
        pid,
        &button,
        1,
        ax_rect(win).context("main window bounds unavailable")?,
    )?;
    sleep(Duration::from_millis(80));
    Ok(())
}
fn clear_search(ax: &CFType, win: &CFType, pid: i32, field: &CFType) -> Result<()> {
    let cancel = children(field, "AXChildren")
        .into_iter()
        .find(|e| role(e, "AXButton") && matches!(label(e).as_deref(), Some("취소" | "Cancel")))
        .context("search cancel is not verifiable")?;
    focused(ax, win, pid)?;
    ensure!(
        unsafe { AXUIElementPerformAction(&*cancel, &CFString::from_str("AXPress")) } == 0,
        "cannot clear the search for indexing"
    );
    sleep(Duration::from_millis(120));
    if let Some(field) = search_field(win) {
        ensure!(
            ax_string(&field, "AXValue").as_deref() == Some(""),
            "KakaoTalk search did not clear"
        );
        toggle_search(ax, win, pid)?;
    }
    ensure!(
        search_field(win).is_none(),
        "turn off the active KakaoTalk search to index the full list"
    );
    Ok(())
}
fn verified_field(ax: &CFType, win: &CFType, pid: i32, field: &CFType) -> Result<()> {
    focused(ax, win, pid)?;
    ensure!(
        ax_get(ax, "AXFocusedUIElement").is_some_and(|e| *e == *field)
            && search_field(win).is_some_and(|e| *e == *field),
        "focus is not the verified KakaoTalk search field"
    );
    Ok(())
}
fn key(pid: i32, code: u16, flags: CGEventFlags) -> Result<()> {
    for down in [true, false] {
        let event = CGEvent::new_keyboard_event(None, code, down)
            .context("could not create search key event")?;
        CGEvent::set_flags(Some(&event), flags);
        CGEvent::post_to_pid(pid, Some(&event));
    }
    Ok(())
}
fn set_search(ax: &CFType, win: &CFType, pid: i32, target: &str) -> Result<()> {
    if search_field(win).is_none() {
        toggle_search(ax, win, pid)?;
    }
    let field = search_field(win).context("could not identify KakaoTalk search field")?;
    if ax_string(&field, "AXValue").as_deref() == Some(target) {
        return Ok(());
    }
    click(
        ax,
        win,
        pid,
        &field,
        1,
        ax_rect(win).context("main window bounds unavailable")?,
    )?;
    sleep(Duration::from_millis(40));
    verified_field(ax, win, pid, &field)?;
    key(pid, 0, CGEventFlags::MaskCommand)?; // select all in search, never in a composer
    if target.is_empty() {
        key(pid, 51, CGEventFlags::empty())?;
    } else {
        let units: Vec<_> = target.encode_utf16().collect();
        for chunk in units.chunks(16) {
            verified_field(ax, win, pid, &field)?;
            unicode(pid, chunk)?;
        }
    }
    sleep(Duration::from_millis(120));
    ensure!(
        ax_string(&field, "AXValue").as_deref() == Some(target),
        "KakaoTalk search text did not verify"
    );
    Ok(())
}

pub fn list_index(main: &Window, idle: u64) -> Result<(Vec<Room>, Vec<Pane>)> {
    let ax = app_ax(main)?;
    let win =
        matching_window(&ax, main).context("KakaoTalk main Accessibility window not found")?;
    let pid = main.pid as i32;
    let mut rooms = Vec::new();
    let mut views = Vec::new();
    let original = pane(&children(&win, "AXChildren"));
    let can_switch = navigation_guard(idle).is_ok() && ax_allowed();
    ensure!(
        original.is_some() || can_switch,
        "select the Friends or Chats tab in KakaoTalk before indexing"
    );
    let first = original.unwrap_or(Pane::Chat);
    let _front = if can_switch {
        Some(raise(&ax, &win, pid, idle)?)
    } else {
        None
    };
    for which in [
        first,
        if first == Pane::Chat {
            Pane::Friend
        } else {
            Pane::Chat
        },
    ] {
        if Some(which) != original && !can_switch {
            break;
        }
        switch(&ax, &win, pid, which)?;
        if let Some(field) = search_field(&win) {
            let query = ax_string(&field, "AXValue").unwrap_or_default();
            if !query.is_empty() {
                // Never replace an unfiltered cache with search results.
                if !can_switch {
                    continue;
                }
                clear_search(&ax, &win, pid, &field)?;
                sleep(Duration::from_millis(360)); // Let KakaoTalk replace its debounced search rows.
                scan(&win, which, &mut rooms, &mut views);
                set_search(&ax, &win, pid, &query)?;
                continue;
            }
        }
        scan(&win, which, &mut rooms, &mut views);
    }
    if can_switch {
        switch(&ax, &win, pid, original.unwrap_or(Pane::Chat))?;
    }
    Ok((rooms, views))
}

fn scan(win: &CFType, which: Pane, rooms: &mut Vec<Room>, views: &mut Vec<Pane>) {
    if let Some((_, table)) = table(win) {
        let mut tagged = false;
        for row in rows(&table) {
            let controls = row_controls(&row);
            let Some(name) = row_name(&controls, which) else {
                continue;
            };
            // An Open Chat badge is app UI, not a title or a description from a message preview.
            if which == Pane::Chat
                && controls.iter().any(|e| {
                    (role(e, "AXImage") || role(e, "AXButton"))
                        && label(e).is_some_and(|s| {
                            let label = s.to_lowercase().replace(' ', "");
                            matches!(
                                label.as_str(),
                                "오픈채팅"
                                    | "오픈채팅방"
                                    | "오픈채팅프로필"
                                    | "openchat"
                                    | "openchatprofile"
                            )
                        })
                })
            {
                rooms.push(Room {
                    name: name.clone(),
                    pane: Pane::OpenChat,
                    me: false,
                });
                tagged = true;
            }
            let me = which == Pane::Chat && is_me_row(&controls);
            rooms.push(Room {
                name,
                pane: which,
                me,
            });
        }
        views.push(which);
        if tagged {
            views.push(Pane::OpenChat);
        }
    }
}

/// Close one conversation window that this invocation opened.
///
/// `quit` terminates the app, which would close the person's own rooms too. This
/// presses only the exact window's close button and leaves KakaoTalk running.
pub fn close_window(w: &Window) -> Result<()> {
    let ax = app_ax(w)?;
    let win = room_window(&ax, w).context("the conversation window is already gone")?;
    let button =
        ax_get(&win, "AXCloseButton").context("the conversation window exposes no close button")?;
    ensure!(
        unsafe { AXUIElementPerformAction(&*button, &CFString::from_str("AXPress")) } == 0,
        "KakaoTalk did not accept the window close"
    );
    for _ in 0..25 {
        if !windows().is_ok_and(|all| {
            all.iter()
                .any(|open| open.id == w.id && open.title == w.title)
        }) {
            return Ok(());
        }
        sleep(Duration::from_millis(60));
    }
    anyhow::bail!("KakaoTalk did not close the conversation window it opened")
}
pub fn open_indexed(main: &Window, p: &Profile, target: &Room, idle: u64) -> Result<Window> {
    ensure!(
        !target.name.is_empty()
            && target.name.encode_utf16().count() <= 256
            && !target.name.chars().any(char::is_control),
        "invalid room name"
    );
    let ax = app_ax(main)?;
    let win =
        matching_window(&ax, main).context("KakaoTalk main Accessibility window not found")?;
    let pid = main.pid as i32;
    let _front = raise(&ax, &win, pid, idle)?;
    let mut searched = false;
    let opened = open_in_lists(&ax, &win, pid, p, target, &mut searched);
    // Leave no search text behind in the main window, whether or not the room opened.
    // After a successful open the room is in front, so the reset uses AX presses that
    // need no focus.
    if searched && let Some(field) = search_field(&win) {
        if opened.is_err() {
            let _ = clear_search(&ax, &win, pid, &field);
        } else {
            let _ = reset_search_in_background(&win, &field);
        }
    }
    opened
}

/// Empty and close the main window's search without focus or pointer input.
fn reset_search_in_background(win: &CFType, field: &CFType) -> Result<()> {
    let cancel = children(field, "AXChildren")
        .into_iter()
        .find(|e| role(e, "AXButton") && matches!(label(e).as_deref(), Some("취소" | "Cancel")))
        .context("search cancel is not verifiable")?;
    ensure!(
        unsafe { AXUIElementPerformAction(&*cancel, &CFString::from_str("AXPress")) } == 0,
        "cannot clear the KakaoTalk search"
    );
    for _ in 0..10 {
        sleep(Duration::from_millis(40));
        match search_field(win) {
            None => return Ok(()),
            Some(field) if ax_string(&field, "AXValue").as_deref() == Some("") => break,
            Some(_) => {}
        }
    }
    let field = search_field(win);
    ensure!(
        field.as_ref().is_none_or(|f| ax_string(f, "AXValue").as_deref() == Some("")),
        "KakaoTalk search did not clear"
    );
    if field.is_some()
        && let Some(button) = children(win, "AXChildren")
            .into_iter()
            .find(|e| role(e, "AXButton") && matches!(label(e).as_deref(), Some("검색" | "Search")))
    {
        let _ = unsafe { AXUIElementPerformAction(&*button, &CFString::from_str("AXPress")) };
        sleep(Duration::from_millis(80));
    }
    Ok(())
}

/// The room window a double click opens. A busy Mac can take over a second to show it, and it
/// may still move then: wait until its history is exposed and its place is the same twice.
fn opened_room(p: &Profile, name: &str) -> Result<Option<Window>> {
    let start = std::time::Instant::now();
    let mut last = None::<Window>;
    while start.elapsed() < Duration::from_secs(4) {
        let room = windows()?
            .into_iter()
            .find(|w| w.front && exact_room(p, name, w, true));
        if let (Some(room), Some(before)) = (&room, &last)
            && room.id == before.id
            && room.rect == before.rect
            && conversation_bounds(room).is_some()
        {
            return Ok(Some(room.clone()));
        }
        last = room.or(last);
        sleep(Duration::from_millis(55));
    }
    Ok(last)
}

fn open_in_lists(
    ax: &CFType,
    win: &CFType,
    pid: i32,
    p: &Profile,
    target: &Room,
    searched: &mut bool,
) -> Result<Window> {
    // The self chat (`me`) is a Chats row with KakaoTalk's "me" badge; a chat or
    // friend with the same display name is a different room.
    let wanted = |row: &CFType, which: Pane| {
        let controls = row_controls(row);
        row_name(&controls, which).as_deref() == Some(target.name.as_str())
            && (!target.me || is_me_row(&controls))
    };
    let panes: &[Pane] = if target.pane == Pane::Friend {
        &[Pane::Friend]
    } else if target.me {
        &[Pane::Chat]
    } else {
        &[Pane::Chat, Pane::Friend]
    };
    for &which in panes {
        switch(ax, win, pid, which)?;
        // A visible exact row opens without a search. Search results can mix a
        // chat room and a friend with the same name, which is ambiguous; the
        // rendered list in the target pane is not.
        if let Some((scroll, list)) = table(win) {
            let visible: Vec<_> = children(&list, "AXChildren")
                .into_iter()
                .filter(|row| role(row, "AXRow") && wanted(row, which))
                .collect();
            let viewport = ax_rect(&scroll).context("list viewport unavailable")?;
            if visible.len() == 1
                && ax_rect(&visible[0]).is_some_and(|r| in_rect(center(r), viewport))
            {
                click(ax, win, pid, &visible[0], 2, viewport)?;
                if let Some(room) = opened_room(p, &target.name)? {
                    return Ok(room);
                }
            }
        }
        *searched = true;
        set_search(ax, win, pid, &target.name)?;
        for _ in 0..6 {
            focused(ax, win, pid)?;
            if let Some((scroll, list)) = table(win) {
                // Use the rendered rows for clicks: AXRows may return virtual or stale rows
                // before the asynchronous search updates the viewport.
                let matches: Vec<_> = children(&list, "AXChildren")
                    .into_iter()
                    .filter(|row| role(row, "AXRow") && wanted(row, which))
                    .collect();
                // Kakao search lists Chats before Friends, and a chat room and a
                // friend can share a display name. Prefer the first rendered exact
                // row rather than refusing both.
                let _ = matches.len();
                let viewport = ax_rect(&scroll).context("list viewport unavailable")?;
                if let Some(row) = matches
                    .first()
                    .filter(|r| ax_rect(r).is_some_and(|r| in_rect(center(r), viewport)))
                {
                    click(ax, win, pid, row, 2, viewport)?;
                    if let Some(room) = opened_room(p, &target.name)? {
                        return Ok(room);
                    }
                    anyhow::bail!(
                        "KakaoTalk did not open an exact conversation window; no message was entered"
                    );
                }
            }
            sleep(Duration::from_millis(70));
        }
    }
    anyhow::bail!("no exact chat or friend entry matched; open the room in KakaoTalk first")
}

/// The signed-in account, read from the 더보기 pane's profile block.
///
/// The pane is opened over Accessibility only on an idle, frontmost-able
/// desktop, read, and closed again. Nothing is typed, sent or scrolled.
pub type AccountInfo = (Option<String>, Option<String>, Option<String>, &'static str);
pub fn account(main_titles: &[&str], idle: u64) -> Option<AccountInfo> {
    fn collect(e: &CFType, depth: u8, out: &mut Vec<String>) {
        if depth > 14 || out.len() >= 80 {
            return;
        }
        for child in children(e, "AXChildren") {
            if role(&child, "AXStaticText")
                && let Some(text) = content(&child)
            {
                let text = text.trim().to_string();
                if !text.is_empty() && !out.contains(&text) {
                    out.push(text);
                }
            }
            collect(&child, depth + 1, out);
        }
    }
    let main = windows()
        .ok()?
        .into_iter()
        .find(|w| main_titles.contains(&w.title.as_str()))?;
    let ax = app_ax(&main).ok()?;
    let win = matching_window(&ax, &main)?;
    let pid = main.pid as i32;
    let original = pane(&children(&win, "AXChildren"))?;
    let _front = raise(&ax, &win, pid, idle).ok()?;
    let bounds = ax_rect(&win)?;
    let elements = children(&win, "AXChildren");
    let mut sidebar: Vec<_> = elements
        .iter()
        .filter(|e| role(e, "AXButton"))
        .filter_map(|e| {
            let rect = ax_rect(e)?;
            let point = center(rect);
            (rect.size.width > 20.0
                && point.x < bounds.origin.x + 77.0
                && point.y > bounds.origin.y + 45.0
                && point.y < bounds.origin.y + 210.0)
                .then_some((point.y, e))
        })
        .collect();
    sidebar.sort_by(|a, b| a.0.total_cmp(&b.0));
    let more = sidebar.get(2)?.1;
    click(&ax, &win, pid, more, 1, bounds).ok()?;
    sleep(Duration::from_millis(360));
    let mut texts = Vec::new();
    collect(&win, 0, &mut texts);
    let _ = switch(&ax, &win, pid, original);
    let email = texts.iter().position(|t| t.len() <= 120 && crate::account::is_email(t));
    let contact = email.or_else(|| texts.iter().position(|t| crate::account::is_phone(t)))?;
    let labels = [
        "더보기", "친구", "채팅", "메일", "캘린더", "톡캘린더", "이모티콘", "선물하기", "톡딜",
        "실험실", "내 결제", "공지사항", "환경설정", "도움말", "카카오톡 정보", "업데이트",
    ];
    let name = texts[..contact]
        .iter()
        .rev()
        .find(|t| {
            !t.contains('@')
                && !crate::account::is_phone(t)
                && t.len() <= 40
                && !labels.contains(&t.as_str())
                && !t.chars().all(|c| c.is_ascii_digit())
        })
        .cloned();
    let phone = email.is_none().then(|| texts[contact].clone());
    Some((name, email.map(|i| texts[i].clone()), phone, "more_pane"))
}

/// The conversation composer's center, found in the live Accessibility tree.
///
/// KakaoTalk exposes the composer as an AXTextArea; send never depends on a
/// per-version coordinate. The bottom-most text field is the composer (the
/// search field sits in the header).
pub fn composer_point(w: &Window) -> Option<CGPoint> {
    fn walk(e: &CFType, depth: u8, found: &mut Vec<CGRect>) {
        if depth > 14 || found.len() >= 40 {
            return;
        }
        for child in children(e, "AXChildren") {
            let role = ax_string(&child, "AXRole").unwrap_or_default();
            if matches!(role.as_str(), "AXTextArea" | "AXTextField")
                && let Some(rect) = ax_rect(&child)
                && rect.size.width > 40.0
                && rect.size.height > 10.0
            {
                found.push(rect);
            }
            walk(&child, depth + 1, found);
        }
    }
    let ax = app_ax(w).ok()?;
    let win = matching_window(&ax, w)?;
    let mut found = Vec::new();
    walk(&win, 0, &mut found);
    let rect = found.into_iter().max_by(|a, b| a.origin.y.total_cmp(&b.origin.y))?;
    Some(center(rect))
}
