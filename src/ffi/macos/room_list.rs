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
/// A point (kind 1) or a size (kind 2) from an AXValue.
fn ax_value<T: Default>(value: &CFType, kind: u32) -> Option<T> {
    if CFGetTypeID(Some(value)) != unsafe { AXValueGetTypeID() } {
        return None;
    }
    let mut out = T::default();
    unsafe { ax_value_get_value(value, kind, (&mut out as *mut T).cast()) }.then_some(out)
}
fn ax_rect(e: &CFType) -> Option<CGRect> {
    Some(CGRect {
        origin: ax_value(&*ax_get(e, "AXPosition")?, 1)?,
        size: ax_value(&*ax_get(e, "AXSize")?, 2)?,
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
    ensure!(
        is_unlocked() == Some(true)
            && front_app()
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
        previous: front_app(),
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
    let start = std::time::Instant::now();
    while start.elapsed() < Duration::from_secs(4) {
        if focused(ax, main, pid).is_ok() {
            return Ok(previous);
        }
        sleep(Duration::from_millis(40));
        // Coming from another app, KakaoTalk activates with the room window it last had in
        // front, after the raise above; the main window has to be raised again then.
        if front_app()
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
        for _ in 0..50 {
            if front_app()
                .is_some_and(|a| a.processIdentifier() == pid)
            {
                break;
            }
            sleep(Duration::from_millis(40));
        }
        sleep(Duration::from_millis(90));
        ensure!(
            is_unlocked() == Some(true)
                && front_app()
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
        for _ in 0..50 {
            let front = front_app()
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
        front_app()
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

/// The message rows of one room window, read from its Accessibility tree from the newest upward.
pub struct RoomRows {
    window: CFRetained<CFType>,
    viewport: CFRetained<CFType>,
    list: CFRetained<CFType>,
    /// Missing while the whole conversation fits the window.
    bar: Option<CFRetained<CFType>>,
    names: CFRetained<CFArray>,
    /// The loaded rows, oldest first, and how many of them are not read yet.
    rows: Vec<CFRetained<CFType>>,
    unread: usize,
    /// KakaoTalk loads nothing above the first loaded row.
    at_start: bool,
    restore_needed: bool,
}

/// A row and its distances in points from the end of the conversation.
pub struct PlacedRow {
    pub row: Row,
    pub index: usize,
    pub top: f64,
    pub bottom: f64,
}

impl RoomRows {
    pub fn new(window: &Window) -> Option<Self> {
        let app = app_ax(window).ok()?;
        let window = room_window(&app, window)?;
        let (viewport, list) = table(&window)?;
        let bar = ax_get(&viewport, "AXVerticalScrollBar");
        let names = [
            "AXRole",
            "AXTitle",
            "AXDescription",
            "AXValue",
            "AXPosition",
            "AXSize",
        ]
        .map(CFString::from_static_str);
        let names = CFArray::from_retained_objects(&names);
        Some(Self {
            window,
            viewport,
            list,
            bar,
            names: names.as_opaque().retain(),
            rows: vec![],
            unread: 0,
            at_start: false,
            restore_needed: false,
        })
    }

    pub fn view_height(&self) -> Option<f64> {
        Some(ax_rect(&self.viewport)?.size.height)
    }

    fn set(&self, position: f64) -> Result<()> {
        navigation_guard(0)?;
        let Some(bar) = &self.bar else { return Ok(()) };
        let value = CFNumber::new_f64(position);
        // The scrollbar belongs to the verified room's AXScrollArea, not to the focused app.
        ensure!(
            unsafe { AXUIElementSetAttributeValue(bar, &CFString::from_str("AXValue"), &value) }
                == 0,
            "could not move the conversation scrollbar"
        );
        Ok(())
    }

    /// A room with unread messages opens at the first unread one, and each time the end is
    /// reached KakaoTalk adds the next 50 rows below it. The bottom counts once it stays.
    fn bottom(&self) -> Result<()> {
        let Some(bar) = &self.bar else { return Ok(()) };
        let at_end = || {
            ax_get(bar, "AXValue")
                .and_then(|v| v.downcast::<CFNumber>().ok()?.as_f64())
                .is_some_and(|p| p >= 1.0 - 1e-6)
        };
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

    /// Go to the end of the conversation and take its loaded rows. False when the room cannot
    /// be scrolled: the rows are then the ones KakaoTalk has loaded now.
    pub fn begin(&mut self) -> bool {
        let ended = self.bottom().is_ok();
        self.rows = rows(&self.list);
        self.unread = self.rows.len();
        ended
    }

    /// The next older loaded row; nothing at the end of the loaded ones. KakaoTalk puts a date
    /// above the first loaded row whether or not a day starts there, so that one counts only
    /// when nothing older exists.
    pub fn next(&mut self) -> Option<PlacedRow> {
        let index = self.unread.checked_sub(1)?;
        let row = &self.rows[index];
        let read = self.item(row)?;
        if index == 0 && matches!(read, Row::Divider) && !self.at_start {
            return None;
        }
        self.unread = index;
        let end = ax_rect(self.rows.last()?).map_or(0.0, lower);
        let (top, bottom) = ax_rect(row).map_or((0.0, 0.0), |r| (end - r.origin.y, end - lower(r)));
        Some(PlacedRow {
            row: read,
            index,
            top,
            bottom,
        })
    }

    /// KakaoTalk fills the controls of a row it just built one after the other. A row is read
    /// until two reads agree and the name it leaves room for is there; else the message would
    /// go to the person above.
    fn item(&self, row: &CFType) -> Option<Row> {
        let mut last = None;
        for attempt in 0..12 {
            let parts = self.parts(row);
            let parts_or_none = parts.as_deref().unwrap_or_default();
            let mut item = row_item(parts_or_none, ax_rect(&self.viewport)?);
            if let Row::Message { from: from @ Sender::Above, .. } = &mut item
                && ax_rect(row).is_some_and(|r| room_for_name(parts_or_none, r))
            {
                *from = Sender::Unknown;
            }
            let named = !matches!(&item, Row::Message { from: Sender::Unknown, .. });
            if parts.is_some() && named && last.as_ref() == Some(&item) {
                return last;
            }
            last = Some(item);
            if attempt > 0 {
                sleep(Duration::from_millis(25));
            }
        }
        last
    }

    pub fn at_start(&self) -> bool {
        self.at_start
    }

    /// Scroll to the top once so KakaoTalk loads older rows. False when the last read row is
    /// not found among them again.
    pub fn load_older(&mut self) -> Result<bool> {
        let count = self.rows.len();
        self.restore_needed = true;
        self.set(0.0)?;
        let started = std::time::Instant::now();
        let mut loaded = rows(&self.list);
        while loaded.len() == count && started.elapsed() < Duration::from_millis(1500) {
            sleep(Duration::from_millis(50));
            loaded = rows(&self.list);
        }
        if loaded.len() == count {
            self.at_start = true;
            return Ok(true);
        }
        sleep(Duration::from_millis(150));
        loaded = rows(&self.list);
        let last_read = self.rows.get(self.unread);
        let Some(at) = last_read.and_then(|row| loaded.iter().position(|r| **r == **row)) else {
            return Ok(false);
        };
        self.rows = loaded;
        self.unread = at;
        Ok(true)
    }

    /// Where a row of the last `begin` or `load_older` is in the window, in points.
    pub fn place(&self, index: usize) -> Option<CGRect> {
        let window = ax_rect(&self.window)?;
        let mut row = ax_rect(self.rows.get(index)?)?;
        row.origin.x -= window.origin.x;
        row.origin.y -= window.origin.y;
        Some(row)
    }

    /// Bring a row into view, away from the notice that can cover the top of the conversation.
    pub fn show(&mut self, index: usize) -> Result<()> {
        const NOTICE: f64 = 60.0;
        let rects = || {
            let row = ax_rect(self.rows.get(index)?)?;
            Some((row, ax_rect(&self.viewport)?, ax_rect(&self.list)?))
        };
        let (row, view, list) = rects().context("conversation row disappeared")?;
        if row.origin.y >= view.origin.y + NOTICE && lower(row) <= lower(view) {
            return Ok(());
        }
        let span = list.size.height - view.size.height;
        if span <= 0.0 {
            return Ok(());
        }
        self.restore_needed = true;
        let above = row.origin.y - list.origin.y - (view.size.height - row.size.height) / 2.0;
        self.set((above.clamp(0.0, span)).round() / span)?;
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

    /// The controls of a row, with one request for each: KakaoTalk builds a row that was not
    /// drawn yet when it is asked, and single requests kept it busy for seconds.
    /// Nothing when a control vanished meanwhile.
    fn parts(&self, row: &CFType) -> Option<Vec<Part>> {
        row_controls(row)
            .iter()
            .map(|control| {
                let mut out = std::ptr::null_mut();
                let status = unsafe {
                    AXUIElementCopyMultipleAttributeValues(control, &self.names, 0, &mut out)
                };
                let values = unsafe { CFRetained::from_raw(NonNull::new(out)?) };
                if status != 0 {
                    return None;
                }
                let value = |i: isize| unsafe {
                    (i < values.count())
                        .then(|| values.value_at_index(i).cast::<CFType>().as_ref())
                        .flatten()
                };
                let text = |i| {
                    let text = value(i)?.downcast_ref::<CFString>()?.to_string();
                    (!text.is_empty()).then_some(text)
                };
                Some(Part {
                    role: text(0)?,
                    label: text(1).or_else(|| text(2)),
                    text: text(3),
                    rect: CGRect {
                        origin: ax_value(value(4)?, 1)?,
                        size: ax_value(value(5)?, 2)?,
                    },
                })
            })
            .collect()
    }
}

impl Drop for RoomRows {
    fn drop(&mut self) {
        if self.restore_needed {
            let _ = self.bottom();
        }
    }
}

/// One control of a row.
#[derive(Clone)]
struct Part {
    role: String,
    label: Option<String>,
    text: Option<String>,
    rect: CGRect,
}

#[derive(Debug, PartialEq)]
pub enum Row {
    Message {
        from: Sender,
        time: Option<String>,
        /// More than one for a picture with text below it.
        texts: Vec<String>,
    },
    /// Looks like a date divider; KakaoTalk does not tell the date.
    Divider,
    /// The read marker, a join or leave notice, the space at the end.
    Other,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Sender {
    Me,
    Name(String),
    /// A further row of the person above, without a name of its own.
    Above,
    /// A profile picture without a name: somebody else than above.
    Unknown,
}

fn lower(r: CGRect) -> f64 {
    r.origin.y + r.size.height
}

/// Text on one line, as the rows are printed.
fn one_line(text: &str) -> String {
    let mut lines = text.split(['\n', '\r', '\u{2028}', '\u{2029}']);
    let mut out = lines.next().unwrap_or_default().to_string();
    for line in lines.map(str::trim_start).filter(|line| !line.is_empty()) {
        out.truncate(out.trim_end().len());
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(line);
    }
    out
}

/// A name takes about 30 points above the message; without one the message starts at 5 to 10.
fn room_for_name(parts: &[Part], row: CGRect) -> bool {
    parts
        .iter()
        .filter(|p| p.role == "AXTextArea" || p.role == "AXImage" && p.label.is_none())
        .map(|p| p.rect.origin.y - row.origin.y)
        .min_by(f64::total_cmp)
        .is_some_and(|gap| gap > 26.0)
}

/// What one row says, from its controls (KakaoTalk 26.9).
///
/// A bubble is an image without a label and with its text in it. Photos and emoticons are such
/// images without text; only a photo has a share button. A shared file has no image at all.
fn row_item(parts: &[Part], view: CGRect) -> Row {
    let left = |r: CGRect| r.origin.x - view.origin.x;
    let of = |role: &'static str| parts.iter().filter(move |p| p.role == role);
    let labeled = |p: &Part, names: [&str; 2]| p.label.as_deref().is_some_and(|l| names.contains(&l));
    if let [only] = parts
        && only.role == "AXButton"
        && only.label.is_none()
        && (100.0..=240.0).contains(&only.rect.size.width)
        && (20.0..=40.0).contains(&only.rect.size.height)
        && (center(only.rect).x - center(view).x).abs() < 6.0
    {
        return Row::Divider;
    }

    let media = |p: &Part| match p.label.as_deref()?.trim().to_ascii_lowercase().as_str() {
        "이모티콘" | "이모티콘 보기" | "emoticon" | "sticker" => Some("[이모티콘]"),
        "사진" | "사진 보기" | "photo" | "view photo" => Some("[사진]"),
        _ => None,
    };
    let mut images: Vec<_> = of("AXImage")
        .filter(|p| p.label.is_none() && p.rect.size.width >= 28.0 && p.rect.size.height >= 24.0)
        .map(|p| p.rect)
        .collect();
    images.sort_by(|a, b| a.origin.y.total_cmp(&b.origin.y));
    let within = |p: &Part, r: CGRect| in_rect(center(p.rect), r);
    // The name is the first text of a row with a profile picture, above everything else.
    let profile = of("AXButton")
        .any(|p| left(p.rect) < 20.0 && (30.0..=48.0).contains(&p.rect.size.width));
    let mut words: Vec<&Part> = of("AXStaticText")
        .filter(|p| !images.iter().any(|image| within(p, *image)))
        .collect();
    words.sort_by(|a, b| a.rect.origin.y.total_cmp(&b.rect.origin.y));
    let name = words
        .first()
        .filter(|p| profile && (48.0..=64.0).contains(&left(p.rect)))
        .and_then(|p| p.text.clone());
    if name.is_some() {
        words.remove(0);
    }
    // "99\n오전 7:48": unread count and time, or one of the two.
    let count = |line: &str| line.chars().all(|c| c.is_ascii_digit() || matches!(c, ',' | '+'));
    let stamp = words.iter().position(|p| {
        p.text.as_deref().is_some_and(|text| {
            text.lines()
                .all(|line| count(line.trim()) || crate::ocr::is_time(line))
        })
    });
    let stamp = stamp.map(|i| words.remove(i));

    let shared = of("AXButton").find(|p| labeled(p, ["공유", "Share"]));
    let text_in = |image: CGRect| of("AXTextArea").find(|p| within(p, image));
    let mut texts = Vec::new();
    let mut content = Vec::new();
    for image in &images {
        let text = if let Some(area) = text_in(*image) {
            let text = one_line(area.text.as_deref().unwrap_or_default());
            // Above the answer the bubble shows the message it answers, as a picture only.
            if area.rect.origin.y - image.origin.y > 30.0 {
                format!("[답장] {text}")
            } else {
                text
            }
        } else {
            let mut card: Vec<_> = of("AXStaticText").filter(|p| within(p, *image)).collect();
            card.sort_by(|a, b| a.rect.origin.y.total_cmp(&b.rect.origin.y));
            let card: Vec<_> = card.iter().filter_map(|p| p.text.as_deref()).map(one_line).collect();
            let inner = images.iter().any(|r| {
                r != image && r.size.width >= image.size.width && in_rect(center(*image), *r)
            });
            if !card.is_empty() {
                card.join(" ")
            } else if inner || image.size.width < 40.0 || image.size.height < 40.0 {
                continue;
            } else {
                // The button is beside the photo; beside a lower link preview it is not its own.
                let photo = shared.is_some_and(|p| {
                    (image.origin.y..lower(*image)).contains(&center(p.rect).y)
                        || !images.iter().any(|r| text_in(*r).is_some())
                });
                if photo { "[사진]" } else { "[이모티콘]" }.to_string()
            }
        };
        if !text.trim().is_empty() {
            texts.push(text);
            content.push(*image);
        }
    }
    for (kind, picture) in of("AXImage").filter_map(|p| Some((media(p)?, p.rect))) {
        texts.push(kind.to_string());
        content.push(picture);
    }
    if texts.is_empty()
        && of("AXButton").any(|p| labeled(p, ["저장", "Save"]))
        && let Some(file) = words.first()
    {
        texts.push(format!("[파일] {}", one_line(file.text.as_deref().unwrap_or_default())));
        content.extend(words.iter().map(|p| p.rect));
    }
    if texts.is_empty() {
        if name.is_none() && stamp.is_none() {
            return Row::Other;
        }
        // Somebody sent something this version does not know: show that it is there.
        let words: Vec<_> = words.iter().filter_map(|p| p.text.as_deref()).map(one_line).collect();
        texts.push(if words.is_empty() { "[알 수 없는 메시지]".into() } else { words.join(" ") });
        content.extend(parts.iter().map(|p| p.rect).filter(|r| left(*r) >= 48.0 && stamp.is_none_or(|p| p.rect != *r)));
    }
    let start = content.iter().map(|r| r.origin.x).fold(f64::MAX, f64::min);
    let end = content.iter().map(|r| r.origin.x + r.size.width).fold(0.0, f64::max);
    // Mine end at the right edge. The time is left of the bubble, or below it with a link preview.
    let mine = !content.is_empty()
        && start - view.origin.x > 64.0
        && (view.origin.x + view.size.width - end < 16.0
            || stamp.is_some_and(|p| center(p.rect).x < start));
    let from = match name {
        Some(name) => Sender::Name(one_line(&name)),
        None if profile => Sender::Unknown,
        None if mine => Sender::Me,
        None => Sender::Above,
    };
    let time = stamp
        .and_then(|p| p.text.as_deref()?.lines().find(|line| crate::ocr::is_time(line)))
        .map(|time| time.trim().to_string());
    Row::Message { from, time, texts }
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

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::CGSize;

    const VIEW: CGRect = CGRect::new(CGPoint::new(0., 0.), CGSize::new(380., 432.));

    fn part(role: &str, content: &str, r: [f64; 4]) -> Part {
        let content = (!content.is_empty()).then(|| content.to_string());
        let shown = matches!(role, "AXTextArea" | "AXStaticText");
        Part {
            role: role.into(),
            label: content.clone().filter(|_| !shown),
            text: content.filter(|_| shown),
            rect: CGRect::new(CGPoint::new(r[0], r[1]), CGSize::new(r[2], r[3])),
        }
    }
    fn message(from: Sender, time: Option<&str>, texts: &[&str]) -> Row {
        Row::Message {
            from,
            time: time.map(str::to_string),
            texts: texts.iter().map(|t| t.to_string()).collect(),
        }
    }
    fn item(parts: &[Part]) -> Row {
        row_item(parts, VIEW)
    }

    // Rows as KakaoTalk 26.9 exposed them on 2026-12-24, in a room 380 points wide.
    #[test]
    fn a_row_names_its_sender_or_continues_the_one_above() {
        let named = [
            part("AXButton", "", [95., 34., 24., 24.]),
            part("AXButton", "", [121., 34., 24., 24.]),
            part("AXButton", "프로필", [10., 10., 36., 36.]),
            part("AXStaticText", "99\n오전 9:26", [165., 36., 49., 30.]),
            part("AXImage", "badge openchat profile", [32., 30., 17., 17.]),
            part("AXStaticText", "민수 12:30", [55., 9., 167., 18.]),
            part("AXImage", "", [52., 34., 109., 31.]),
            part("AXTextArea", "첫 줄 \n\n둘째  줄", [60., 42., 96., 16.]),
        ];
        assert_eq!(
            item(&named),
            message(Sender::Name("민수 12:30".into()), Some("오전 9:26"), &["첫 줄 둘째  줄"])
        );
        let next = [
            part("AXStaticText", "99", [215., 21., 17., 16.]),
            part("AXImage", "", [52., 5., 159., 31.]),
            part("AXTextArea", "99", [60., 13., 146., 16.]),
        ];
        assert_eq!(item(&next), message(Sender::Above, None, &["99"]));
        let row = CGRect::new(CGPoint::new(0., 0.), CGSize::new(380., 65.));
        assert!(!room_for_name(&next, row));
        // Rows still being built: they are not the message of the person above.
        assert!(room_for_name(&named[6..], row));
        assert_eq!(
            item(&[&named[2..3], &named[6..]].concat()),
            message(Sender::Unknown, None, &["첫 줄 둘째  줄"])
        );
    }

    #[test]
    fn my_rows_are_at_the_right_with_the_time_before_them() {
        let link = [
            part("AXStaticText", "오후 6:19", [86., 125., 47., 16.]),
            part("AXButton", "공유", [86., 85., 32., 32.]),
            part("AXImage", "", [84., 10., 286., 47.]),
            part("AXTextArea", "https://example.com/#q1", [89., 18., 273., 32.]),
        ];
        assert_eq!(
            item(&link),
            message(Sender::Me, Some("오후 6:19"), &["https://example.com/#q1"])
        );
        let bare = [
            part("AXImage", "", [229., 10., 141., 31.]),
            part("AXTextArea", "네", [234., 18., 128., 16.]),
        ];
        assert_eq!(item(&bare), message(Sender::Me, None, &["네"]));
    }

    #[test]
    fn pictures_are_told_from_bubbles_by_their_controls() {
        let photo = [
            part("AXButton", "프로필", [10., 269., 36., 36.]),
            part("AXStaticText", "99", [269., 402., 17., 16.]),
            part("AXButton", "공유", [284., 341., 32., 32.]),
            part("AXStaticText", "민수", [55., 268., 123., 18.]),
            part("AXImage", "", [54., 297., 212., 121.]),
        ];
        assert_eq!(item(&photo), message(Sender::Name("민수".into()), None, &["[사진]"]));
        let mut emoticon_and_text = vec![
            part("AXImage", "", [52., 280., 244., 45.]),
            part("AXImage", "", [54., 154., 122., 122.]),
            part("AXTextArea", "좋아요", [60., 288., 231., 30.]),
        ];
        let both = message(Sender::Above, None, &["[이모티콘]", "좋아요"]);
        assert_eq!(item(&emoticon_and_text), both);
        // The share button of a link preview below the text.
        emoticon_and_text.push(part("AXButton", "공유", [304., 400., 32., 32.]));
        assert_eq!(item(&emoticon_and_text), both);
    }

    #[test]
    fn replies_files_and_cards() {
        let reply = [
            part("AXButton", "", [54., 84., 56., 24.]),
            part("AXStaticText", "99\n오전 8:50", [199., 84., 49., 30.]),
            part("AXImage", "", [52., 34., 143., 79.]),
            part("AXTextArea", "헐", [60., 91., 130., 14.]),
        ];
        assert_eq!(item(&reply), message(Sender::Above, Some("오전 8:50"), &["[답장] 헐"]));
        let file = [
            part("AXStaticText", "오전 11:11", [84., 113., 49., 16.]),
            part("AXButton", "공유", [86., 53., 32., 32.]),
            part("AXStaticText", "통장사본 (1).pdf", [146., 22., 160., 34.]),
            part("AXStaticText", "유효기간: ~2026. 12. 9.", [146., 62., 116., 17.]),
            part("AXStaticText", "용량: 320.7KB", [146., 79., 72., 17.]),
            part("AXStaticText", "· ", [172., 101., 9., 17.]),
            part("AXButton", "저장", [146., 101., 27., 18.]),
            part("AXButton", "다른 이름으로 저장", [180., 101., 96., 18.]),
        ];
        assert_eq!(
            item(&file),
            message(Sender::Me, Some("오전 11:11"), &["[파일] 통장사본 (1).pdf"])
        );
        let card = [
            part("AXButton", "프로필", [10., 10., 36., 36.]),
            part("AXStaticText", "봇", [55., 9., 20., 18.]),
            part("AXStaticText", "99\n오전 9:00", [300., 150., 49., 30.]),
            part("AXImage", "", [52., 34., 240., 150.]),
            part("AXStaticText", "안내", [64., 44., 200., 18.]),
            part("AXStaticText", "본문 줄", [64., 70., 200., 18.]),
            part("AXButton", "버튼", [64., 140., 200., 30.]),
        ];
        assert_eq!(
            item(&card),
            message(Sender::Name("봇".into()), Some("오전 9:00"), &["안내 본문 줄"])
        );
    }

    #[test]
    fn a_message_of_an_unknown_kind_is_not_dropped() {
        let mut unknown = vec![
            part("AXButton", "프로필", [10., 10., 36., 36.]),
            part("AXStaticText", "민수", [55., 9., 80., 18.]),
            part("AXStaticText", "99\n오전 9:26", [165., 36., 49., 30.]),
        ];
        let from = || Sender::Name("민수".into());
        assert_eq!(item(&unknown), message(from(), Some("오전 9:26"), &["[알 수 없는 메시지]"]));
        unknown.push(part("AXStaticText", "보이스톡 0:31", [60., 42., 90., 16.]));
        assert_eq!(item(&unknown), message(from(), Some("오전 9:26"), &["보이스톡 0:31"]));
    }

    #[test]
    fn dividers_and_rows_without_a_message() {
        assert_eq!(item(&[part("AXButton", "", [103., 9., 174., 28.])]), Row::Divider);
        // "여기까지 읽었습니다", a join notice and the space at the end.
        assert_eq!(item(&[part("AXButton", "", [-1., 9., 382., 27.])]), Row::Other);
        let joined = part("AXTextArea", "춘식이님이 들어왔습니다.", [107., 15., 166., 15.]);
        assert_eq!(item(&[joined]), Row::Other);
        assert_eq!(item(&[]), Row::Other);
    }
}
