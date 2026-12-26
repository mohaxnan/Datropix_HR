//! The mail texts: the S0 templates of claude-ux (`ai-workspace/specs/ux/email-templates/`, copied
//! unchanged into `templates/email/`) rendered with minijinja into subject, plain text and HTML (E4).
//!
//! E1 by construction: [`render`] takes a closed [`MailRequest`] — purpose, kind codes with counts,
//! the person's mode and language, the company display name, ids for the links. There is no field
//! through which a name, amount, date, reason or document of a person could reach a mail.
//!
//! The HTML is auto-escaped (template name `*.html.j2`): the company display name is text the
//! company typed. Control characters are removed from it first, and a subject that still holds a
//! line break is refused, so the `Subject` header stays one line.

use minijinja::{AutoEscape, Environment, Value, context};
use uuid::Uuid;

use super::{EMAIL_KINDS, MailLanguage};
use crate::NotificationKind;

/// The product name the footer shows ("Sent by … on behalf of …"). The web shows the same name
/// (`app.productName`); the final product name is not chosen yet (CONSTRAINTS header).
pub const PRODUCT_NAME: &str = "Datropix HR";

const TEMPLATES: [(&str, &str); 5] = [
    (
        "subject.txt.j2",
        include_str!("../../templates/email/subject.txt.j2"),
    ),
    (
        "body.txt.j2",
        include_str!("../../templates/email/body.txt.j2"),
    ),
    (
        "body.html.j2",
        include_str!("../../templates/email/body.html.j2"),
    ),
    (
        "ar/_strings.j2",
        include_str!("../../templates/email/ar/_strings.j2"),
    ),
    (
        "en/_strings.j2",
        include_str!("../../templates/email/en/_strings.j2"),
    ),
];

/// Why the mail is sent (outbox `purpose`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MailPurpose {
    Notice,
    Digest(DigestPeriod),
    Test,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DigestPeriod {
    Daily,
    Weekly,
}

/// The person's e-mail mode (`email_preferences.mode`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PersonMode {
    Instant,
    Daily,
    Weekly,
    Off,
}

impl PersonMode {
    pub const fn code(self) -> &'static str {
        match self {
            PersonMode::Instant => "INSTANT",
            PersonMode::Daily => "DAILY",
            PersonMode::Weekly => "WEEKLY",
            PersonMode::Off => "OFF",
        }
    }
}

/// Everything a mail may say (the closed context of the S0 README).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MailRequest<'a> {
    pub purpose: MailPurpose,
    /// Kind counts; kinds that cannot go by e-mail and zero counts are left out. Empty for TEST.
    pub kinds: Vec<(NotificationKind, u32)>,
    /// The notice of a one-notice mail (the link opens it).
    pub notification_id: Option<Uuid>,
    pub mode: PersonMode,
    pub language: MailLanguage,
    /// The company display name in the mail's language; `None` = not set.
    pub company_name: Option<&'a str>,
    pub has_reply_to: bool,
    /// `WEB_ORIGIN`, without a trailing slash.
    pub web_origin: &'a str,
    pub tenant_id: Uuid,
}

/// A rendered mail.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderedMail {
    pub subject: String,
    pub text: String,
    pub html: String,
}

/// A template failed, or the subject was not one line (a programming error: the texts are fixed).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RenderError;

/// The company name as the templates get it: control characters (line breaks included) removed,
/// spaces trimmed; a fallback when nothing is left.
pub fn clean_company_name(name: Option<&str>, language: MailLanguage) -> String {
    let cleaned: String = name
        .unwrap_or_default()
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        match language {
            MailLanguage::Ar => "شركتك".to_owned(),
            MailLanguage::En => "your company".to_owned(),
        }
    } else {
        cleaned.to_owned()
    }
}

/// The subject render without its one trailing newline; refused when a line break is left.
pub fn one_line_subject(rendered: &str) -> Result<String, RenderError> {
    let subject = rendered.strip_suffix('\n').unwrap_or(rendered);
    let subject = subject.strip_suffix('\r').unwrap_or(subject);
    if subject.contains(['\r', '\n']) {
        tracing::error!("mail subject with a line break refused");
        return Err(RenderError);
    }
    Ok(subject.to_owned())
}

fn environment() -> Result<Environment<'static>, RenderError> {
    let mut env = Environment::new();
    env.set_auto_escape_callback(|name| {
        if name.ends_with(".html.j2") {
            AutoEscape::Html
        } else {
            AutoEscape::None
        }
    });
    for (name, source) in TEMPLATES {
        env.add_template(name, source).map_err(|error| {
            tracing::error!(kind = ?error.kind(), "mail template does not parse");
            RenderError
        })?;
    }
    Ok(env)
}

/// Renders `request` into subject, plain text and HTML.
pub fn render(request: &MailRequest<'_>) -> Result<RenderedMail, RenderError> {
    let kinds: Vec<(NotificationKind, u32)> = EMAIL_KINDS
        .iter()
        .filter_map(|(kind, _)| {
            let n: u32 = request
                .kinds
                .iter()
                .filter(|(one, _)| one == kind)
                .map(|(_, n)| *n)
                .sum();
            (n > 0 && request.purpose != MailPurpose::Test).then_some((*kind, n))
        })
        .collect();
    let total: u64 = kinds.iter().map(|(_, n)| u64::from(*n)).sum();
    let tenant = request.tenant_id;
    let origin = request.web_origin;
    let link = match (request.purpose, kinds.as_slice(), request.notification_id) {
        (MailPurpose::Test, _, _) => format!("{origin}/admin/settings/email?company={tenant}"),
        (MailPurpose::Notice, [(_, 1)], Some(id)) => {
            format!("{origin}/open/notifications/{id}?company={tenant}")
        }
        _ => format!("{origin}/notifications?company={tenant}"),
    };
    let (purpose, period) = match request.purpose {
        MailPurpose::Notice => ("NOTICE", None),
        MailPurpose::Digest(DigestPeriod::Daily) => ("DIGEST", Some("DAILY")),
        MailPurpose::Digest(DigestPeriod::Weekly) => ("DIGEST", Some("WEEKLY")),
        MailPurpose::Test => ("TEST", None),
    };
    let prefs_link = format!("{origin}/me/email-preferences?company={tenant}");
    let kind_values: Vec<Value> = kinds
        .iter()
        .map(|(kind, n)| context! { code => kind.db_value(), n => *n })
        .collect();
    let ctx = context! {
        lang => request.language.tag(),
        purpose => purpose,
        period => period,
        mode => request.mode.code(),
        kinds => kind_values,
        total => total,
        company => clean_company_name(request.company_name, request.language),
        product => PRODUCT_NAME,
        // Built only from WEB_ORIGIN (deployment config) and ids: no tenant text, so not escaped (the escaper
        // would turn every "/" into "&#x2f;").
        link => Value::from_safe_string(link),
        prefs_link => Value::from_safe_string(prefs_link),
        has_reply_to => request.has_reply_to,
    };
    let env = environment()?;
    let render_one = |name: &str| {
        env.get_template(name)
            .and_then(|template| template.render(ctx.clone()))
            .map_err(|error| {
                tracing::error!(kind = ?error.kind(), "mail template failed");
                RenderError
            })
    };
    Ok(RenderedMail {
        subject: one_line_subject(&render_one("subject.txt.j2")?)?,
        text: render_one("body.txt.j2")?,
        html: render_one("body.html.j2")?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORIGIN: &str = "https://hr.example.test";
    const COUNTS: [u32; 8] = [1, 2, 3, 10, 11, 99, 100, 102];
    const COMPANY: &str = "MARKER<Co & \"Sons\">";

    fn request(
        purpose: MailPurpose,
        kinds: Vec<(NotificationKind, u32)>,
        mode: PersonMode,
        language: MailLanguage,
    ) -> MailRequest<'static> {
        MailRequest {
            purpose,
            kinds,
            notification_id: Some(Uuid::from_u128(42)),
            mode,
            language,
            company_name: Some(COMPANY),
            has_reply_to: false,
            web_origin: ORIGIN,
            tenant_id: Uuid::from_u128(7),
        }
    }

    /// Every shape of the S0 matrix: one notice, several of one kind, several kinds, the daily and
    /// weekly digest, the test mail — for every kind and count.
    fn shapes() -> Vec<(MailPurpose, Vec<(NotificationKind, u32)>)> {
        let mut all = vec![(MailPurpose::Test, Vec::new())];
        for (kind, _) in EMAIL_KINDS {
            for n in COUNTS {
                all.push((MailPurpose::Notice, vec![(kind, n)]));
                all.push((
                    MailPurpose::Notice,
                    vec![(kind, n), (NotificationKind::LetterReady, 2)],
                ));
                all.push((MailPurpose::Digest(DigestPeriod::Daily), vec![(kind, n)]));
                all.push((MailPurpose::Digest(DigestPeriod::Weekly), vec![(kind, n)]));
            }
        }
        all
    }

    /// E1 + the S0 README rules: in every language, mode and shape the parts render, the subject is
    /// one line, no template syntax is left, the company name is escaped in the HTML, the HTML says
    /// its language and direction, no image is linked, and the link holds ids only.
    #[test]
    fn the_whole_matrix_renders_clean() {
        let mut renders = 0;
        for language in [MailLanguage::Ar, MailLanguage::En] {
            for mode in [PersonMode::Instant, PersonMode::Off] {
                for (purpose, kinds) in shapes() {
                    let mail = render(&request(purpose, kinds.clone(), mode, language))
                        .unwrap_or_else(|_| panic!("{purpose:?} {kinds:?} {language:?}"));
                    renders += 1;
                    assert!(!mail.subject.contains(['\r', '\n']));
                    assert!(mail.subject.ends_with(COMPANY), "{}", mail.subject);
                    for part in [&mail.subject, &mail.text, &mail.html] {
                        assert!(!part.contains("{{") && !part.contains("{%"), "{part}");
                        assert!(!part.contains("{#"), "{part}");
                    }
                    assert!(!mail.text.contains(['#']), "{}", mail.text);
                    assert!(mail.text.contains(COMPANY));
                    assert!(!mail.html.contains(COMPANY), "the name is not escaped");
                    assert!(
                        mail.html
                            .contains("MARKER&lt;Co &amp; &quot;Sons&quot;&gt;")
                    );
                    assert!(!mail.html.contains("<img"));
                    let dir = if language == MailLanguage::Ar {
                        "rtl"
                    } else {
                        "ltr"
                    };
                    assert!(
                        mail.html
                            .contains(&format!("<html lang=\"{}\" dir=\"{dir}\">", language.tag()))
                    );
                    let tenant = Uuid::from_u128(7);
                    let link = match (purpose, kinds.as_slice()) {
                        (MailPurpose::Test, _) => {
                            format!("{ORIGIN}/admin/settings/email?company={tenant}")
                        }
                        (MailPurpose::Notice, [(_, 1)]) => format!(
                            "{ORIGIN}/open/notifications/{}?company={tenant}",
                            Uuid::from_u128(42)
                        ),
                        _ => format!("{ORIGIN}/notifications?company={tenant}"),
                    };
                    assert!(mail.text.contains(&link), "{purpose:?} {kinds:?}");
                    assert!(mail.html.contains(&link));
                }
            }
        }
        assert!(renders > 1000);
    }

    /// The renderer has no input for personal data; the counts and codes it gets are all it can
    /// show. Marker strings of a notification (names, params, entity) cannot be passed at all, so the
    /// check here is that only the given numbers appear.
    #[test]
    fn counts_and_plurals_follow_the_catalog() {
        let mail = render(&request(
            MailPurpose::Notice,
            vec![
                (NotificationKind::ApprovalWaiting, 10),
                (NotificationKind::LetterReady, 2),
            ],
            PersonMode::Instant,
            MailLanguage::En,
        ))
        .unwrap();
        assert_eq!(
            mail.subject,
            format!("Action needed: 12 new notifications · {COMPANY}")
        );
        assert!(
            mail.text
                .contains("• 10 approval requests are waiting for your decision")
        );
        assert!(mail.text.contains("• 2 letters are ready to download"));
        let one = render(&request(
            MailPurpose::Notice,
            vec![(NotificationKind::LetterReady, 1)],
            PersonMode::Instant,
            MailLanguage::En,
        ))
        .unwrap();
        assert_eq!(
            one.subject,
            format!("A letter is ready to download · {COMPANY}")
        );
    }

    #[test]
    fn a_subject_with_a_line_break_is_refused() {
        assert_eq!(one_line_subject("Test · Co\n"), Ok("Test · Co".to_owned()));
        assert_eq!(
            one_line_subject("Test\r\nBcc: x@example.test"),
            Err(RenderError)
        );
        assert_eq!(one_line_subject("Test\nInjected\n"), Err(RenderError));
        assert_eq!(one_line_subject("Test\rInjected"), Err(RenderError));
    }

    #[test]
    fn control_characters_never_reach_the_templates() {
        assert_eq!(
            clean_company_name(Some(" Co\r\nBcc: x\u{7}"), MailLanguage::En),
            "CoBcc: x"
        );
        assert_eq!(clean_company_name(Some("\n"), MailLanguage::Ar), "شركتك");
        assert_eq!(clean_company_name(None, MailLanguage::En), "your company");
        let mut injected = request(
            MailPurpose::Test,
            Vec::new(),
            PersonMode::Instant,
            MailLanguage::En,
        );
        injected.company_name = Some("Co\r\nBcc: victim@example.test");
        let mail = render(&injected).unwrap();
        assert!(!mail.subject.contains(['\r', '\n']));
    }
}
