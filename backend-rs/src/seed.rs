use regex::Regex;
use std::sync::OnceLock;

pub use standly_storage::seed::{load_seed_if_exists, reset_and_seed};

static EMAIL_RE: OnceLock<Regex> = OnceLock::new();
static PHONE_RE: OnceLock<Regex> = OnceLock::new();
static LONG_DIGITS_RE: OnceLock<Regex> = OnceLock::new();

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

fn redact_phones(text: &str) -> String {
    let phone_re =
        PHONE_RE.get_or_init(|| Regex::new(r"\+?\d[\d\s().-]{7,}\d").expect("phone regex"));
    let mut out = String::with_capacity(text.len());
    let mut last_copied = 0;
    let mut search_from = 0;

    while search_from < text.len() {
        let Some(m) = phone_re.find_at(text, search_from) else {
            break;
        };
        let start = m.start();
        let prev_ok = text[..start]
            .chars()
            .next_back()
            .is_none_or(|c| !is_word_char(c));

        if prev_ok {
            // Emulate `(?<!\w)\+?\d[\d\s().-]{7,}\d(?!\w)` with greedy backtracking on the right boundary.
            let mut candidate_end = m.end();
            let mut matched_end = None;
            while candidate_end > start {
                let next_ok = text[candidate_end..]
                    .chars()
                    .next()
                    .is_none_or(|c| !is_word_char(c));
                if next_ok {
                    if let Some(sub) = phone_re.find(&text[start..candidate_end]) {
                        if sub.start() == 0 && sub.end() == candidate_end - start {
                            matched_end = Some(candidate_end);
                            break;
                        }
                    }
                }
                let prev_char_len = text[start..candidate_end]
                    .chars()
                    .next_back()
                    .map_or(1, |c| c.len_utf8());
                candidate_end -= prev_char_len;
            }
            if let Some(end) = matched_end {
                out.push_str(&text[last_copied..start]);
                out.push_str("[phone]");
                last_copied = end;
                search_from = end;
                continue;
            }
        }
        let step = text[start..].chars().next().map_or(1, |c| c.len_utf8());
        search_from = start + step;
    }

    out.push_str(&text[last_copied..]);
    out
}

pub fn redact_pii(text: &str) -> String {
    let email =
        EMAIL_RE.get_or_init(|| Regex::new(r"[\w.+-]+@[\w-]+\.[\w.-]+").expect("email regex"));
    let digits = LONG_DIGITS_RE.get_or_init(|| Regex::new(r"\b\d{9,}\b").expect("digits regex"));
    let s1 = email.replace_all(text, "[email]");
    let s2 = redact_phones(&s1);
    digits.replace_all(&s2, "[number]").to_string()
}
