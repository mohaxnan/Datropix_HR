//! Privacy notices (PDPL IR 4(1) + L 13): what the employee is told before the data is collected. The text is fixed
//! here (Arabic first, card T-0242 §4a, claude-ux); the values come from the company's settings and the policy, never
//! hard-coded. The **version** of a notice is the SHA-256 of its key, every text and the values it shows: a new text, a
//! lowered retention period or a changed contact is a new version, and an employee who acknowledged an older one is
//! shown the notice again ([`crate::acks`]).

use ring::digest::{SHA256, digest};
use serde::Serialize;

/// The notice shown before the first self-punch (T-0242).
pub const SELF_PUNCH: &str = "time.self_punch";

/// One text of a notice; `{…}` is filled by the client from [`SelfPunchValues`] (ICU message format).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoticeText {
    /// The i18n key the web and the app show it under.
    pub key: &'static str,
    pub ar: &'static str,
    pub en: &'static str,
}

pub const SELF_PUNCH_TEXTS: [NoticeText; 9] = [
    NoticeText {
        key: "me.punch.notice.title",
        ar: r#"قبل أول تسجيل حضور: كيف نستخدم موقعك"#,
        en: r#"Before your first check-in: how we use your location"#,
    },
    NoticeText {
        key: "me.punch.notice.what",
        ar: r#"نقرأ موقعك مرة واحدة فقط لحظة ضغطك على «تسجيل الحضور» أو «تسجيل الانصراف». ما نتابع موقعك في الخلفية أبداً."#,
        en: r#"We read your location once, only when you tap "Check in" or "Check out". We never track it in the background."#,
    },
    NoticeText {
        key: "me.punch.notice.why",
        ar: r#"الغرض: التحقق من حضورك في مكان العمل تنفيذاً لعقد العمل. وإذا كان التسجيل خارج نطاق مواقع العمل نحتفظ بالإحداثيات للتحقق منه ومنع التلاعب (مصلحة مشروعة لصاحب العمل)."#,
        en: r#"Purpose: checking your attendance at the place of work under your employment contract. If a punch is outside the work locations, we keep its coordinates to check it and prevent misuse (the employer's legitimate interest)."#,
    },
    NoticeText {
        key: "me.punch.notice.kept",
        ar: r#"داخل نطاق الموقع: نحفظ اسم الموقع فقط بدون إحداثيات. خارج النطاق: نحفظ الإحداثيات (بدقة تقارب ١١ متر) لمدة {days, plural, few {# أيام} many {# يوماً} other {# يوم}} ثم تُحذف، إلا إذا ارتبطت بقضية أو تظلّم مفتوح."#,
        en: r#"Inside a location: we keep only the location name, no coordinates. Outside: we keep the coordinates (to about 11 m) for {days, plural, one {# day} other {# days}}, then delete them, unless they are tied to an open case or grievance."#,
    },
    NoticeText {
        key: "me.punch.notice.kept_none",
        ar: r#"خارج النطاق: نحفظ أنه خارج النطاق والمسافة لأقرب موقع فقط، بدون إحداثيات."#,
        en: r#"Outside: we keep only that it was outside and the distance to the nearest location, no coordinates."#,
    },
    NoticeText {
        key: "me.punch.notice.who",
        ar: r#"يطّلع عليها موظفو الموارد البشرية المخوّلون في {company} فقط، وتُحفظ داخل المملكة، ومحميّة بصلاحية خاصة وسجل لكل اطّلاع."#,
        en: r#"Only authorised HR staff of {company} can see them; they are stored in Saudi Arabia, protected by a dedicated permission and a log of every view."#,
    },
    NoticeText {
        key: "me.punch.notice.required",
        ar: r#"الموقع شرط لتسجيل الحضور بنفسك. إذا ما سمحت بقراءته ما تقدر تسجّل من هنا، وتسجّل الموارد البشرية حضورك بالطرق الأخرى."#,
        en: r#"Your location is required to check in yourself. If you don't allow it you can't punch here, and HR records your attendance in the other ways."#,
    },
    NoticeText {
        key: "me.punch.notice.rights",
        ar: r#"لك حق الاطلاع على بياناتك ونسخة منها وتصحيحها وطلب إتلافها. للتواصل: {privacy_contact}{dpo_line}"#,
        en: r#"You may see your data, get a copy, correct it and ask for its destruction. Contact: {privacy_contact}{dpo_line}"#,
    },
    NoticeText {
        key: "me.punch.notice.ack",
        ar: r#"اطلعت"#,
        en: r#"I have read this"#,
    },
];

/// The values the self-punch notice shows (from company settings and the employee's location policy).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SelfPunchValues {
    /// The company's display name in the notice's language pair (Arabic / English).
    pub company_name_ar: String,
    pub company_name_en: String,
    /// `privacy.contact`; empty when the company has not set it.
    pub privacy_contact: String,
    /// `privacy.dpo_contact`; `None` hides the DPO line.
    pub dpo_contact: Option<String>,
    /// `time.punch.position.retention_days` (30–180).
    pub retention_days: u16,
    /// The policy keeps the coordinates of a punch outside every fence; `false` shows the "none kept" line instead.
    pub keeps_outside_position: bool,
}

/// The texts of `key`, or `None` for an unknown key.
pub fn texts(key: &str) -> Option<&'static [NoticeText]> {
    (key == SELF_PUNCH).then_some(&SELF_PUNCH_TEXTS[..])
}

/// The version of the self-punch notice with these values: 32 lowercase hex characters.
pub fn self_punch_version(values: &SelfPunchValues) -> String {
    version_of(SELF_PUNCH, &SELF_PUNCH_TEXTS, values)
}

fn version_of(key: &str, texts: &[NoticeText], values: &impl Serialize) -> String {
    let mut input = Vec::new();
    push(&mut input, key.as_bytes());
    for text in texts {
        push(&mut input, text.key.as_bytes());
        push(&mut input, text.ar.as_bytes());
        push(&mut input, text.en.as_bytes());
    }
    // serde_json writes the struct fields in declaration order: the same values give the same bytes.
    let values = serde_json::to_vec(values).unwrap_or_default();
    push(&mut input, &values);
    let hash = digest(&SHA256, &input);
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut version = String::with_capacity(32);
    for byte in &hash.as_ref()[..16] {
        version.push(char::from(HEX[usize::from(byte >> 4)]));
        version.push(char::from(HEX[usize::from(byte & 0x0f)]));
    }
    version
}

/// Length-prefixed, so no two different inputs run together into the same bytes.
fn push(input: &mut Vec<u8>, part: &[u8]) {
    input.extend_from_slice(&(part.len() as u64).to_be_bytes());
    input.extend_from_slice(part);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values() -> SelfPunchValues {
        SelfPunchValues {
            company_name_ar: "شركة تجريبية".into(),
            company_name_en: "Synthetic Co".into(),
            privacy_contact: "privacy@example.test".into(),
            dpo_contact: None,
            retention_days: 180,
            keeps_outside_position: true,
        }
    }

    #[test]
    fn the_version_is_stable_and_follows_every_value() {
        let base = self_punch_version(&values());
        assert_eq!(base.len(), 32);
        assert!(
            base.bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
        );
        assert_eq!(base, self_punch_version(&values()));
        let changes: [fn(&mut SelfPunchValues); 6] = [
            |v| v.retention_days = 90,
            |v| v.privacy_contact = "hr@example.test".into(),
            |v| v.dpo_contact = Some("dpo@example.test".into()),
            |v| v.keeps_outside_position = false,
            |v| v.company_name_ar = "شركة أخرى".into(),
            |v| v.company_name_en = "Other Co".into(),
        ];
        for change in changes {
            let mut changed = values();
            change(&mut changed);
            assert_ne!(self_punch_version(&changed), base);
        }
    }

    #[test]
    fn the_text_is_a_notice_never_a_consent() {
        let all = texts(SELF_PUNCH).unwrap_or_default();
        assert!(!all.is_empty());
        assert!(texts("other.notice").is_none());
        let ack = all.iter().find(|t| t.key == "me.punch.notice.ack");
        assert_eq!(ack.map(|t| t.ar), Some("اطلعت"));
        for text in all {
            assert!(!text.ar.contains("أوافق"), "{}", text.key);
            assert!(!text.en.to_lowercase().contains("consent"), "{}", text.key);
            assert!(!text.en.to_lowercase().contains("withdraw"), "{}", text.key);
        }
    }
}
