//! Saved read-back captures for the desktop delivery matcher.
//!
//! Each constant is the message list one visible conversation produced after
//! OCR and bubble assembly (the `messages` array of `katokbridge read --json`),
//! newest last. The shapes are copied from captures; the bubble text, times and
//! sender names are replaced with a neutral sample, so no real conversation is
//! stored here. A `me` sender is a bubble on our side of the room.

/// A long own line that the OCR wrapped inside one bubble (join uses a line break).
pub const MAC_WRAPPED_LINE: &str = r#"[
  {"sender": "other", "time": "오후 2:58", "text": "빌드는 돌아가고 있어"},
  {"sender": "me", "time": "오후 3:00", "text": "회의는 3시에\n회의실 B에서 합니다"}
]"#;

/// A reply arrived after the sent line; the newest own line is still the sent one.
pub const MAC_REPLY_AFTER: &str = r#"[
  {"sender": "me", "time": "오후 3:00", "text": "지금 갑니다"},
  {"sender": "other", "time": "오후 3:01", "text": "네"}
]"#;

/// The same short text was sent earlier; a newer own line exists, so this is not it.
pub const MAC_OLDER_IDENTICAL: &str = r#"[
  {"sender": "me", "time": "오후 1:00", "text": "네"},
  {"sender": "other", "time": "오후 1:05", "text": "확인했습니다"},
  {"sender": "me", "time": "오후 1:10", "text": "다른 답"}
]"#;

/// The sent text was said by the other person, not by us.
pub const MAC_OTHER_SAID_IT: &str = r#"[
  {"sender": "other", "time": "오후 1:00", "text": "테스트 통과"},
  {"sender": "me", "time": "오후 1:02", "text": "좋아요"}
]"#;

/// Windows OCR put a space between a word and its particle inside one bubble.
pub const WINDOWS_SPACED_WRAP: &str = r#"[
  {"sender": "other", "time": "3:00 PM", "text": "확인했습니다"},
  {"sender": "me", "time": "3:01 PM", "text": "배포는 내일 아침 에 합니다"}
]"#;

/// The newest row's side was not recognized (no sender), so delivery stays unproven.
pub const WINDOWS_UNKNOWN_SIDE: &str = r#"[
  {"sender": "other", "time": "3:00 PM", "text": "회의 시작합니다"},
  {"sender": null, "time": "3:01 PM", "text": "참석합니다"}
]"#;
