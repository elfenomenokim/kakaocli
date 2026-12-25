use crate::{
    Profile, Settings, Window, exact_room, is_room, native, normal, provider, save, state_file,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::BTreeMap,
    io::Read,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Pane {
    Open,
    OpenChat,
    Chat,
    Friend,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct Room {
    pub name: String,
    pub pane: Pane,
    /// The self chat (나와의 채팅), marked by KakaoTalk's "me" badge in the Chats list.
    #[serde(default, skip_serializing_if = "is_false")]
    pub me: bool,
}
#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_false(value: &bool) -> bool {
    !*value
}

/// Names that mean the person's own chat rather than a room title.
const SELF_ALIASES: [&str; 8] = [
    "나와의 채팅", "나와의채팅", "나", "나에게", "내 채팅", "me", "self", "myself",
];
pub fn is_self_alias(query: &str) -> bool {
    let query = crate::fold(query);
    SELF_ALIASES.iter().any(|alias| crate::fold(alias) == query)
}

#[derive(Default, Serialize, Deserialize)]
pub struct Index {
    rooms: Vec<Room>,
    recent: BTreeMap<String, u64>,
    views: Vec<Pane>,
}
impl Index {
    pub fn read(dir: &Path) -> Result<Option<Self>> {
        if !dir.join("room-index.json").is_file() {
            return Ok(None);
        }
        let mut f = state_file(dir, "room-index.json")?;
        let mut bytes = Vec::new();
        (&mut f).take(2 * 1024 * 1024 + 1).read_to_end(&mut bytes)?;
        if bytes.is_empty() {
            return Ok(None);
        }
        ensure!(bytes.len() <= 2 * 1024 * 1024, "room index too large");
        serde_json::from_slice(&bytes)
            .map(Some)
            .context("invalid room index; run katokbridge index --refresh")
    }
    fn write(&self, dir: &Path) -> Result<()> {
        let mut f = state_file(dir, "room-index.json")?;
        save(&mut f, &serde_json::to_string(self)?)
    }
    pub fn count(&self, pane: Pane) -> usize {
        self.rooms.iter().filter(|r| r.pane == pane).count()
    }
    pub fn views(&self) -> &[Pane] {
        &self.views
    }
    /// Chats-list names, the ones used most recently through this tool first,
    /// then in the list's own order (KakaoTalk lists newest first).
    pub fn chat_names(&self) -> Vec<String> {
        let mut names: Vec<_> = self
            .rooms
            .iter()
            .filter(|r| matches!(r.pane, Pane::Chat | Pane::OpenChat))
            .map(|r| r.name.clone())
            .collect();
        names.sort_by_key(|name| std::cmp::Reverse(self.recent.get(&normal(name)).copied().unwrap_or(0)));
        let mut seen = std::collections::BTreeSet::new();
        names.retain(|name| seen.insert(crate::fold(name)));
        names
    }
    /// The signed-in person's name as KakaoTalk shows it: the title of the self chat.
    #[cfg(windows)]
    pub fn own_name(dir: &Path) -> Option<String> {
        let name = Self::read(dir).ok()??.me()?.name.clone();
        (!name.is_empty()).then_some(name).or_else(|| crate::account::name(dir))
    }
    /// The self chat recorded by the last Chats-list scan.
    pub fn me(&self) -> Option<&Room> {
        self.rooms.iter().find(|r| r.me)
    }
    fn has_exact(&self, query: &str) -> bool {
        let query = crate::fold(query);
        self.rooms.iter().any(|r| crate::fold(&r.name) == query)
    }
    /// Record the self chat's real window title, so the next read finds it by search
    /// instead of paging the whole Chats list for its badge (Windows).
    #[cfg_attr(not(windows), allow(dead_code))]
    fn remember_me(&mut self, dir: &Path, name: &str) -> Result<()> {
        let name = normal(name);
        if name.is_empty() || self.me().is_some_and(|me| normal(&me.name) == name) {
            return Ok(());
        }
        for room in &mut self.rooms {
            room.me = false;
        }
        match self
            .rooms
            .iter_mut()
            .find(|r| r.pane == Pane::Chat && normal(&r.name) == name)
        {
            Some(room) => room.me = true,
            None => self.rooms.push(Room {
                name,
                pane: Pane::Chat,
                me: true,
            }),
        }
        self.write(dir)
    }
    fn mark_recent(&mut self, dir: &Path, name: &str) -> Result<()> {
        if !self.rooms.iter().any(|r| normal(&r.name) == normal(name)) {
            self.rooms.push(Room {
                name: name.to_owned(),
                pane: Pane::Open,
                me: false,
            });
        }
        let time = u64::try_from(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis()).unwrap_or(u64::MAX);
        self.recent.insert(normal(name), time);
        if self.recent.len() > 500
            && let Some(oldest) = self
                .recent
                .iter()
                .min_by_key(|(_, time)| *time)
                .map(|(name, _)| name.clone())
        {
            self.recent.remove(&oldest);
        }
        self.write(dir)
    }
}

pub fn refresh(dir: &Path, p: &Profile, settings: &Settings, idle: u64) -> Result<Index> {
    let windows = native::windows()?;
    let mut rooms: Vec<_> = windows
        .iter()
        .filter(|w| is_room(p, &w.title))
        .map(|w| Room {
            name: normal(&w.title),
            pane: Pane::Open,
            me: false,
        })
        .collect();
    let mut views = vec![Pane::Open];
    if let Some(main) = windows.iter().find(|w| p.main.contains(&w.title.as_str())) {
        #[cfg(target_os = "macos")]
        {
            let (found, scanned) = native::list_index(main, idle)?;
            rooms.extend(found);
            views.extend(scanned);
        }
        #[cfg(target_os = "windows")]
        {
            let (found, scanned) = native::list_index(main, p, idle)?;
            rooms.extend(found);
            views.extend(scanned);
        }
        let _ = (main, settings, idle);
    }
    let previous = Index::read(dir).unwrap_or(None).unwrap_or_default();
    // Windows sees one page of the Chats list; the self chat found on an earlier read
    // stays known when it is not on that page.
    if cfg!(windows)
        && !rooms.iter().any(|r| r.me)
        && let Some(me) = previous.me().cloned()
    {
        rooms.push(me);
    }
    // A locked/busy desktop can expose only one pane. Retain the prior other pane.
    rooms.extend(
        previous
            .rooms
            .into_iter()
            .filter(|room| !views.contains(&room.pane)),
    );
    // Keep each list in KakaoTalk's own order (the Chats list is newest first).
    rooms.sort_by_key(|room| room.pane);
    let mut seen = std::collections::BTreeSet::new();
    rooms.retain(|room| seen.insert((room.pane, room.name.clone(), room.me)));
    let index = Index {
        rooms,
        views,
        recent: previous.recent,
    };
    index.write(dir)?;
    Ok(index)
}

pub fn refresh_android(dir: &Path, device: &crate::android::Device) -> Result<Index> {
    let lists = [
        (Pane::Chat, device.recent_chats()?),
        (Pane::Friend, device.friends()?),
        (Pane::OpenChat, device.open_chats()?),
    ];
    let index = Index {
        views: lists.iter().map(|(pane, _)| *pane).collect(),
        rooms: lists
            .into_iter()
            .flat_map(|(pane, names)| {
                names.into_iter().map(move |name| Room {
                    name,
                    pane,
                    me: false,
                })
            })
            .collect(),
        recent: BTreeMap::new(),
    };
    index.write(dir)?;
    Ok(index)
}

const INITIAL: [char; 19] = [
    'ㄱ', 'ㄲ', 'ㄴ', 'ㄷ', 'ㄸ', 'ㄹ', 'ㅁ', 'ㅂ', 'ㅃ', 'ㅅ', 'ㅆ', 'ㅇ', 'ㅈ', 'ㅉ', 'ㅊ', 'ㅋ',
    'ㅌ', 'ㅍ', 'ㅎ',
];

fn initials(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_whitespace())
        .map(|c| {
            let u = c as u32;
            if (0xac00..=0xd7a3).contains(&u) {
                INITIAL[((u - 0xac00) / 588) as usize]
            } else if (0x1100..=0x1112).contains(&u) {
                INITIAL[(u - 0x1100) as usize]
            } else {
                c
            }
        })
        .collect()
}

fn rank(name: &str, query: &str) -> u8 {
    if normal(name) == query {
        return 4;
    }
    let name = normal(name).to_lowercase();
    let q = query.to_lowercase();
    if name.starts_with(&q) {
        return 3;
    }
    if name.contains(&q) {
        return 2;
    }
    let q = initials(&q);
    if !q.is_empty() && q.chars().all(|c| INITIAL.contains(&c)) && initials(&name).contains(&q) {
        return 1;
    }
    0
}

fn choose<'a>(
    index: &'a Index,
    query: &str,
    settings: &Settings,
) -> Result<Option<(&'a Room, &'static str)>> {
    // Same display name on multiple surfaces is one candidate, preferring existing chats.
    let mut by_name = BTreeMap::<String, &Room>::new();
    for r in &index.rooms {
        by_name
            .entry(normal(&r.name))
            .and_modify(|old| {
                if r.pane < old.pane {
                    *old = r;
                }
            })
            .or_insert(r);
    }
    let mut candidates: Vec<_> = by_name
        .into_iter()
        .filter_map(|(name, r)| {
            let score = rank(&name, query);
            (score > 0).then(|| (r, score, *index.recent.get(&name).unwrap_or(&0)))
        })
        .collect();
    candidates.sort_by_key(|(_, score, recent)| std::cmp::Reverse((*score, *recent)));
    let Some((first, score, recent)) = candidates.first().copied() else {
        return Ok(None);
    };
    let tied: Vec<_> = candidates
        .into_iter()
        .filter(|(_, s, r)| *s == score && *r == recent)
        .map(|(entry, _, _)| entry)
        .collect();
    if tied.len() == 1 {
        return Ok(Some((first, if score == 4 { "exact" } else { "local" })));
    }
    if tied.len() <= 4 {
        let ids = ["0", "1", "2", "3"];
        let mut options = ids[..tied.len()].to_vec();
        options.push("unknown");
        // Only anonymous match/placement evidence leaves the device, never roster names or the query.
        let query_initials = initials(&query.to_lowercase());
        let state: Vec<_> = tied
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let pattern = initials(&r.name.to_lowercase());
                json!({
                    "id":ids[i], "surface":r.pane, "match":score,
                    "starts_at_first_initial":pattern.starts_with(&query_initials),
                    "full_initial_match":pattern == query_initials
                })
            })
            .collect();
        if let Some((choice, source)) = provider::decision(
            settings,
            json!(state),
            "Disambiguate room selection using match placement. Prefer a full initial match, then a first-initial match. If evidence does not distinguish candidates, choose unknown. Do not guess.",
            &options,
        ) && let Ok(i) = choice.parse::<usize>()
        {
            return Ok(tied.get(i).map(|&r| (r, source)));
        }
    }
    bail!(
        "ambiguous chat; use an exact name: {}",
        tied.iter()
            .take(8)
            .map(|r| crate::visible_text(&r.name))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn romanize(token: &str) -> String {
    const ONSET: [&str; 19] = [
        "g", "kk", "n", "d", "tt", "r", "m", "b", "pp", "s", "ss", "", "j", "jj", "ch", "k", "t",
        "p", "h",
    ];
    const VOWEL: [&str; 21] = [
        "a", "ae", "ya", "yae", "eo", "e", "yeo", "ye", "o", "wa", "wae", "oe", "yo", "u", "wo",
        "we", "wi", "yu", "eu", "ui", "i",
    ];
    const END: [&str; 28] = [
        "", "k", "k", "k", "n", "n", "n", "t", "l", "k", "m", "l", "l", "l", "p", "l", "m", "p",
        "p", "t", "t", "ng", "t", "t", "k", "t", "p", "t",
    ];
    let mut out = String::new();
    for c in token.chars() {
        let u = c as usize;
        if (0xac00..=0xd7a3).contains(&u) {
            let s = u - 0xac00;
            out.push_str(ONSET[s / 588]);
            out.push_str(VOWEL[s / 28 % 21]);
            out.push_str(END[s % 28]);
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

// After an exact/substring/initials miss, send only shortlist features, not names or the search.
fn semantic_miss<'a>(
    index: &'a Index,
    query: &str,
    settings: &Settings,
) -> Option<(&'a Room, &'static str)> {
    let tokens: Vec<_> = query
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| s.chars().count() >= 2)
        .map(|s| (s.to_lowercase(), romanize(s)))
        .collect();
    if tokens.is_empty() {
        return None;
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut shortlist: Vec<_> = index
        .rooms
        .iter()
        .filter_map(|r| {
            if !seen.insert(&r.name) {
                return None;
            }
            let words: Vec<_> = r
                .name
                .split(|c: char| !c.is_alphanumeric())
                .filter(|s| !s.is_empty())
                .map(|s| (s.to_lowercase(), romanize(s)))
                .collect();
            let direct = tokens
                .iter()
                .filter(|(q, _)| words.iter().any(|(w, _)| w.starts_with(q)))
                .count();
            let phonetic = tokens
                .iter()
                .filter(|(q, p)| {
                    !words.iter().any(|(w, _)| w.starts_with(q))
                        && words.iter().any(|(_, w)| w.starts_with(p))
                })
                .count();
            (direct + phonetic > 0).then_some((r, direct, phonetic))
        })
        .collect();
    shortlist.sort_by_key(|(_, d, p)| std::cmp::Reverse((d + p, *d)));
    let ids = ["0", "1", "2", "3"];
    let full_match_count = shortlist
        .iter()
        .filter(|(_, d, p)| d + p == tokens.len())
        .count();
    if full_match_count != 1 {
        return None;
    }
    shortlist.truncate(ids.len());
    let evidence: Vec<_> = shortlist
        .iter()
        .enumerate()
        .map(|(i, (r, d, p))| {
            json!({
                "id": ids[i], "query_token_count": tokens.len(), "direct_prefix_matches": d,
                "korean_romanized_prefix_matches": p, "all_query_tokens_match": d + p == tokens.len(), "surface": r.pane
            })
        })
        .collect();
    let mut choices = ids[..evidence.len()].to_vec();
    choices.push("unknown");
    let (choice, source) = provider::decision(
        settings,
        json!({"candidates": evidence, "full_match_count": full_match_count}),
        "Choose the single room whose verified all_query_tokens_match is true. Both spelling and Korean romanization count as verified matches. This step matches a search alias and does not require the exact display title. Choose unknown only when no candidate fully and uniquely matches.",
        &choices,
    )?;
    let (room, d, p) = shortlist.get(choice.parse::<usize>().ok()?)?;
    (d + p == tokens.len()).then_some((*room, source))
}

/// The Windows title column is fixed in UI units, not a fraction of the
/// resizable window. The badge is a 15-unit disk with a white 나, not the
/// similar two-bubble Open Chat icon. The baseline below is at 200% DPI.
#[cfg(any(windows, test))]
pub fn self_marker(
    frame: &image::RgbImage,
    sidebar: u32,
    top: u32,
    bottom: u32,
) -> Result<Option<[u32; 3]>> {
    if !(32..=520).contains(&sidebar) {
        return Ok(None);
    }
    let size = (sidebar * 30 + 65) / 131;
    let left = (sidebar * 291 + 65) / 131;
    let margin = size / 4;
    let mut found: Option<[u32; 3]> = None;
    for y in top..bottom.min(frame.height()).saturating_sub(size) {
        for x in left - margin..=(left + margin).min(frame.width().saturating_sub(size)) {
            let tone = |u: u32, v: u32| {
                let [r, g, b] = frame.get_pixel(x + u * size / 30, y + v * size / 30).0;
                (u16::from(r) + u16::from(g) + u16::from(b)) / 3
            };
            let disk = tone(15, 4);
            if disk > 150 || tone(9, 11) < disk + 85 || tone(19, 11) < disk + 85 {
                continue;
            }
            // Ring, gap between the strokes, and the ㄴ and ㅏ crossbars.
            if ![(3, 15), (26, 15), (15, 25), (14, 12), (14, 14), (22, 10)]
                .into_iter()
                .all(|(u, v)| tone(u, v).abs_diff(disk) < 38)
                || ![(9, 16), (14, 17), (19, 18), (22, 14), (2, 2), (27, 27)]
                    .into_iter()
                    .all(|(u, v)| tone(u, v) > disk + 65)
            {
                continue;
            }
            if let Some([_, prev, _]) = found {
                ensure!(
                    y - prev < size / 2,
                    "more than one chat row shows the self badge"
                );
            } else {
                found = Some([x, y, size]);
            }
            break;
        }
    }
    Ok(found)
}

fn open_self(
    p: &Profile,
    settings: &Settings,
    dir: &Path,
    index: Option<Index>,
    idle: u64,
) -> Result<(Window, &'static str, &'static str)> {
    let stored = index.is_some();
    let mut index = match index {
        Some(state) if state.me().is_some() => state,
        // Windows reads its list by OCR one page at a time, so the self chat is rarely on
        // the indexed page; the native side pages through the list for its badge.
        Some(state) if cfg!(windows) => state,
        None if cfg!(windows) => Index::default(),
        _ => refresh(dir, p, settings, idle)?,
    };
    let me = match index.me().cloned() {
        Some(me) => me,
        None if cfg!(windows) => Room {
            name: String::new(),
            pane: Pane::Chat,
            me: true,
        },
        None => bail!(
            "KakaoTalk's Chats list shows no 나와의 채팅 (self chat); open it once in KakaoTalk and retry"
        ),
    };
    let windows = native::windows()?;
    if !me.name.is_empty() && windows.iter().any(|w| exact_room(p, &me.name, w, true)) {
        let _ = index.mark_recent(dir, &me.name);
        return Ok((
            crate::read_target(p, settings, &me.name, windows)?,
            "open_self_chat",
            "self",
        ));
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let main = windows
            .iter()
            .find(|w| p.main.contains(&w.title.as_str()))
            .context("KakaoTalk main window is not open")?;
        #[cfg(windows)]
        let opened = native::open_indexed(main, p, &me, idle, false)?;
        #[cfg(target_os = "macos")]
        let opened = native::open_indexed(main, p, &me, idle)?;
        if cfg!(windows) && stored {
            let _ = index.remember_me(dir, &opened.title);
        }
        if !me.name.is_empty() {
            let _ = index.mark_recent(dir, &me.name);
        }
        Ok((opened, "self_chat", "self"))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (&mut index, idle);
        bail!("open the self chat in KakaoTalk first: {}", crate::visible_text(&me.name))
    }
}

pub fn resolve(
    p: &Profile,
    settings: &Settings,
    dir: &Path,
    query: &str,
    idle: u64,
    aliases: bool,
) -> Result<(Window, &'static str, &'static str)> {
    let query = normal(query);
    ensure!(!query.is_empty(), "chat must not be empty");
    let windows = native::windows()?;
    if windows.iter().any(|w| exact_room(p, &query, w, true)) {
        #[cfg(windows)]
        if native::minimized().iter().any(|w| exact_room(p, &query, w, true)) {
            bail!(native::SAME_NAME);
        }
        let target = crate::read_target(p, settings, &query, windows)?;
        if let Ok(Some(mut index)) = Index::read(dir) {
            let _ = index.mark_recent(dir, &query);
        }
        return Ok((target, "open_exact", "exact"));
    }
    // A minimized room can be read as it is, by KakaoTalk's own copy of it.
    #[cfg(windows)]
    if aliases {
        let me = is_self_alias(&query)
            .then(|| Some(Index::read(dir).ok()??.me()?.name.clone()))
            .flatten()
            .filter(|name| !name.is_empty() && !windows.iter().any(|w| exact_room(p, name, w, true)));
        let title = me.as_deref().unwrap_or(&query);
        let mut same = native::minimized().into_iter().filter(|w| exact_room(p, title, w, true));
        if let (Some(room), None) = (same.next(), same.next()) {
            return Ok((room, "open_minimized", if me.is_some() { "self" } else { "exact" }));
        }
    }
    // Reads also accept the person's own chat by alias ("나와의 채팅", "나") or by the
    // signed-in account name when no room or friend has that exact name.
    if aliases {
        let index = Index::read(dir).unwrap_or(None);
        let own_name = crate::account::name(dir)
            .is_some_and(|name| crate::fold(&name) == crate::fold(&query))
            && !index.as_ref().is_some_and(|state| state.has_exact(&query));
        if is_self_alias(&query) || own_name {
            return open_self(p, settings, dir, index, idle);
        }
    }
    // An exact name opens at once; the list scan below is for partial names.
    #[cfg(windows)]
    if let Some(main) = windows.iter().find(|w| p.main.contains(&w.title.as_str())) {
        let open = if aliases { native::open_for_read } else { native::open_via_search };
        match open(main, p, &query) {
            Err(e) if !e.is::<native::Unclear>() => {}
            done => return Ok((done?, "search", "exact")),
        }
    }
    let mut index = Index::read(dir)?;
    let cached = index
        .as_ref()
        .map(|state| choose(state, &query, settings))
        .transpose()?
        .flatten()
        .or_else(|| {
            index
                .as_ref()
                .and_then(|state| semantic_miss(state, &query, settings))
        })
        .map(|(room, source)| (room.clone(), source));
    let (target, source, open_idle) = if let Some((room, source)) = cached {
        (room, source, idle)
    } else {
        let updated = refresh(dir, p, settings, idle)?;
        let (room, source) = choose(&updated, &query, settings)?
            .or_else(|| {
                index
                    .as_ref()
                    .is_none_or(|state| state.rooms != updated.rooms)
                    .then(|| semantic_miss(&updated, &query, settings))
                    .flatten()
            })
            .map(|(room, source)| (room.clone(), source))
            .unwrap_or((
                Room {
                    name: query.clone(),
                    pane: Pane::Chat,
                    me: false,
                },
                "exact_search",
            ));
        // Windows's guarded tab clicks count as input. Keep the same guarded operation
        // for the subsequent open, but do not weaken the next command's idle check.
        let open_idle = if cfg!(windows)
            && updated.views.contains(&Pane::Chat)
            && updated.views.contains(&Pane::Friend)
        {
            0
        } else {
            idle
        };
        index = Some(updated);
        (room, source, open_idle)
    };
    let windows = native::windows()?;
    if windows.iter().any(|w| exact_room(p, &target.name, w, true)) {
        if let Some(index) = &mut index {
            let _ = index.mark_recent(dir, &target.name);
        }
        return Ok((
            crate::read_target(p, settings, &target.name, windows)?,
            "open_index_match",
            source,
        ));
    }
    #[cfg(any(windows, target_os = "macos"))]
    {
        let main = windows
            .iter()
            .find(|w| p.main.contains(&w.title.as_str()))
            .context("KakaoTalk main window is not open")?;
        #[cfg(windows)]
        let opened = native::open_indexed(main, p, &target, open_idle, !aliases)?;
        #[cfg(target_os = "macos")]
        let opened = native::open_indexed(main, p, &target, open_idle)?;
        if let Some(index) = &mut index {
            let _ = index.mark_recent(dir, &target.name);
        }
        Ok((
            opened,
            if target.pane == Pane::Friend {
                "friend_list"
            } else {
                "chat_list"
            },
            source,
        ))
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        let _ = (index, open_idle);
        bail!(
            "open the exact room in KakaoTalk first: {}",
            crate::visible_text(&target.name)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Settings;

    fn room(name: &str, pane: Pane) -> Room {
        Room {
            name: name.into(),
            pane,
            me: false,
        }
    }

    #[test]
    fn rank_exact_prefix_contains_and_initials() {
        assert_eq!(rank("Fenok", "Fenok"), 4);
        assert_eq!(rank("Fenok", "fen"), 3);
        assert_eq!(rank("My Fenok", "fen"), 2);
        assert_eq!(rank("홍길동", "ㅎㄱㄷ"), 1);
        assert_eq!(rank("홍길동", "zz"), 0);
    }

    #[test]
    fn same_display_name_prefers_the_chat_pane() {
        let index = Index {
            rooms: vec![room("El Fenómeno", Pane::Friend), room("El Fenómeno", Pane::Chat)],
            recent: BTreeMap::new(),
            views: vec![],
        };
        let (found, source) = choose(&index, "El Fenómeno", &Settings::default())
            .unwrap()
            .expect("one deduplicated candidate");
        assert_eq!(found.pane, Pane::Chat);
        assert_eq!(source, "exact");
    }

    #[test]
    fn self_marker_distinguishes_the_two_round_badges_on_a_wide_list() {
        let mut frame = image::RgbImage::from_pixel(916, 480, image::Rgb([255; 3]));
        let mut draw = |y0: u32, mine: bool| {
            for y in 0..30i32 {
                for x in 0..30i32 {
                    let circle = |a, b, r| (x - a) * (x - a) + (y - b) * (y - b) <= r * r;
                    let white = if mine {
                        (8..11).contains(&x) && (9..20).contains(&y)
                            || (8..20).contains(&x) && (17..19).contains(&y)
                            || (18..21).contains(&x) && (8..22).contains(&y)
                            || (19..24).contains(&x) && (13..16).contains(&y)
                    } else {
                        circle(10, 16, 5) || circle(18, 13, 5)
                    };
                    if circle(15, 15, 15) && !white {
                        frame.put_pixel(
                            291 + x.unsigned_abs(),
                            y0 + y.unsigned_abs(),
                            image::Rgb([74, 82, 92]),
                        );
                    }
                }
            }
        };
        draw(180, false);
        draw(350, true);
        assert_eq!(self_marker(&frame, 131, 150, 300).unwrap(), None);
        let [x, y, _] = self_marker(&frame, 131, 150, 450).unwrap().unwrap();
        assert!(x.abs_diff(291) <= 2 && y.abs_diff(350) <= 2);
    }

    #[test]
    fn self_aliases_fold_case_and_spacing() {
        assert!(is_self_alias("나와의 채팅"));
        assert!(is_self_alias(" 나와의채팅 "));
        assert!(is_self_alias("Me"));
        assert!(!is_self_alias("나비"));
        assert!(!is_self_alias("Fenok"));
    }

    #[test]
    fn chat_names_keep_list_order_after_recent_use() {
        let mut me = room("Me", Pane::Chat);
        me.me = true;
        let index = Index {
            rooms: vec![
                room("Newest", Pane::Chat),
                me.clone(),
                room("Older", Pane::Chat),
                room("Friend only", Pane::Friend),
                room("Older", Pane::OpenChat),
            ],
            recent: BTreeMap::from([("Older".to_owned(), 5)]),
            views: vec![],
        };
        assert_eq!(index.chat_names(), ["Older", "Newest", "Me"]);
        assert_eq!(index.me(), Some(&me));
        let saved = serde_json::to_string(&index.rooms[0]).unwrap();
        assert!(!saved.contains("\"me\""), "plain rooms keep the old file shape: {saved}");
    }

    #[test]
    fn an_unresolvable_tie_is_ambiguous() {
        let index = Index {
            rooms: vec![room("A 가방", Pane::Chat), room("B 가방", Pane::Chat)],
            recent: BTreeMap::new(),
            views: vec![],
        };
        assert!(choose(&index, "가방", &Settings::default()).is_err());
    }
}
