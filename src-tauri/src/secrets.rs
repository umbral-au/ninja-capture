//! Whether text looks like something that should not be kept. It errs towards
//! yes, and it cannot recognise a passphrase made of ordinary words.

pub fn looks_secret(text: &str) -> bool {
    let text = text.trim();
    let lower = text.to_lowercase();
    has_label(&lower)
        || (text.contains("-----BEGIN ") && text.contains("PRIVATE KEY"))
        || lower.contains("otpauth://")
        || has_login_in_address(text)
        || text
            .split(|c: char| !(c.is_ascii_alphanumeric() || "-_.".contains(c)))
            .any(|word| is_token(word) || is_signed_token(word))
        || is_code(text)
        || has_card_number(text)
        || is_password(text)
        || is_recovery_phrase(text)
}

/// `password: …`, `API_KEY=…` and the like, with something behind it.
fn has_label(lower: &str) -> bool {
    const LABELS: [&str; 12] = [
        "api_key",
        "api-key",
        "apikey",
        "access_key",
        "access-key",
        "accesskey",
        "secret",
        "token",
        "password",
        "passwd",
        "pwd",
        "passphrase",
    ];
    let value = |rest: &str, least: usize| {
        rest.trim_start()
            .chars()
            .take_while(|c| !c.is_whitespace())
            .count()
            >= least
    };
    LABELS.iter().any(|label| {
        lower.match_indices(label).any(|(at, _)| {
            lower[at + label.len()..]
                .trim_start_matches(['"', '\''])
                .trim_start()
                .strip_prefix([':', '='])
                .is_some_and(|rest| value(rest, 6))
        })
    }) || lower
        .match_indices("bearer ")
        .any(|(at, found)| value(&lower[at + found.len()..], 16))
}

/// `scheme://name:password@host`
fn has_login_in_address(text: &str) -> bool {
    text.match_indices("://").any(|(at, found)| {
        let host = text[at + found.len()..]
            .split(|c: char| c.is_whitespace() || c == '/')
            .next()
            .unwrap_or_default();
        host.rsplit_once('@')
            .is_some_and(|(login, _)| login.contains(':'))
    })
}

/// A key whose issuer gave it a recognisable beginning.
fn is_token(word: &str) -> bool {
    const PREFIXES: [&str; 24] = [
        "sk-",
        "sk_",
        "pk_",
        "rk_",
        "ghp_",
        "gho_",
        "ghs_",
        "ghu_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxa-",
        "xoxb-",
        "xoxp-",
        "xoxr-",
        "xoxs-",
        "npm_",
        "hf_",
        "shpat_",
        "dop_v1_",
        "ya29.",
        "AKIA",
        "ASIA",
        "AIza",
    ];
    PREFIXES.iter().any(|prefix| {
        word.strip_prefix(prefix)
            .is_some_and(|rest| rest.len() >= 16)
    })
}

/// A JSON Web Token.
fn is_signed_token(word: &str) -> bool {
    let parts: Vec<_> = word.split('.').collect();
    word.starts_with("eyJ") && parts.len() >= 3 && parts[..2].iter().all(|part| part.len() >= 10)
}

/// Six to eight digits and nothing else, perhaps with a gap after the third.
fn is_code(text: &str) -> bool {
    let joined = match text.split_once([' ', '-']) {
        Some((first, rest)) if first.len() == 3 => format!("{first}{rest}"),
        _ => text.to_string(),
    };
    (6..=8).contains(&joined.len()) && joined.bytes().all(|b| b.is_ascii_digit())
}

/// 13 to 19 digits that pass the check cards use, in groups or not. Other
/// digits may stand next to them, such as an expiry date.
fn has_card_number(text: &str) -> bool {
    text.split(|c: char| !(c.is_ascii_digit() || c == ' ' || c == '-'))
        .any(|run| {
            let groups: Vec<&str> = run.split([' ', '-']).filter(|g| !g.is_empty()).collect();
            (0..groups.len()).any(|from| {
                let mut digits = String::new();
                groups[from..].iter().any(|group| {
                    digits.push_str(group);
                    (13..=19).contains(&digits.len()) && passes_luhn(&digits)
                })
            })
        })
}

fn passes_luhn(digits: &str) -> bool {
    let sum: u32 = digits
        .bytes()
        .rev()
        .enumerate()
        .map(|(at, digit)| {
            let value = u32::from(digit - b'0') * if at % 2 == 1 { 2 } else { 1 };
            if value > 9 { value - 9 } else { value }
        })
        .sum();
    sum % 10 == 0
}

/// One word that a person would hardly write: every kind of character, the
/// pattern Apple generates, or a long mix of cases and digits.
fn is_password(text: &str) -> bool {
    if text.contains(char::is_whitespace) || !text.is_ascii() || text.contains("://") {
        return false;
    }
    let count = |kind: fn(&u8) -> bool| text.bytes().filter(kind).count();
    let (upper, lower, digits) = (
        count(u8::is_ascii_uppercase),
        count(u8::is_ascii_lowercase),
        count(u8::is_ascii_digit),
    );
    if upper == 0 || lower == 0 || digits == 0 {
        return false;
    }
    let is_address = text
        .split_once('@')
        .is_some_and(|(_, host)| host.contains('.') && !host.contains('@'));
    let marks = text
        .chars()
        .filter(|&c| "!#$%^&*?+=~".contains(c) || (c == '@' && !is_address))
        .count();
    let groups: Vec<_> = text.split('-').collect();
    let generated = groups.len() == 3
        && groups
            .iter()
            .all(|g| g.len() == 6 && g.bytes().all(|b| b.is_ascii_alphanumeric()));
    let long = text.len() >= 20
        && upper >= 2
        && lower >= 2
        && digits >= 2
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+=_-".contains(&b));
    (text.len() >= 8 && marks > 0) || generated || long
}

/// The words that restore a wallet: 12 to 24 short ones, all in lower case.
fn is_recovery_phrase(text: &str) -> bool {
    let words: Vec<_> = text.split_whitespace().collect();
    [12, 15, 18, 21, 24].contains(&words.len())
        && words.iter().all(|word| {
            (3..=8).contains(&word.len()) && word.bytes().all(|b| b.is_ascii_lowercase())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Made-up values in the right shape. The joins keep secret scanners from
    /// taking them for real ones.
    #[test]
    fn it_recognises_keys_codes_cards_and_generated_passwords() {
        for text in [
            "password: correcthorse",
            "\"apiKey\": \"abc123def\"",
            "DB_PASSWORD=swordfish9",
            "export AWS_SECRET_ACCESS_KEY = abcdefghij",
            "Authorization: Bearer abcdefghijklmnopqrst",
            &["-----BEGIN RSA PRIVATE", " KEY-----\nabc"].concat(),
            &["ghp", "_0123456789abcdefghij"].concat(),
            &["use sk", "_live_0123456789abcdefghij now"].concat(),
            &["AKI", "A0123456789ABCDEF"].concat(),
            &["eyJ", "hbGciOiJub25l.eyJzdWIiOiJmYWtl.c2lnbmF0dXJl"].concat(),
            "123456",
            " 123 456 ",
            "123-45678",
            "4111 1111 1111 1111",
            "4111-1111-1111-1111",
            "Card 4111111111111111, thanks",
            "4111 1111 1111 1111 12/27",
            "378282246310005",
            "kQ9#vT2$xL",
            "hoqmyk-3tabku-Cexvap",
            "Zm9vYmFy1234QUJDREVGxyz",
            "otpauth://totp/Example?issuer=Example",
            "postgres://someone:hunter2@db.example/app",
            "legal winner thank year wave sausage worth useful legal winner thank yellow",
        ] {
            assert!(looks_secret(text), "{text}");
        }
    }

    #[test]
    fn it_lets_ordinary_text_through() {
        for text in [
            "",
            "Lunch at 12:30 on 2026-12-23?",
            "The password field is empty",
            "Reset your password: now",
            "https://example.com/a/b?page=2&sort=Name#top",
            "someone@example.com",
            "Pictures/Axio Capture/capture-20261223-194200.png",
            "7e05ca1f2b3c4d5e6f708192a3b4c5d6e7f80912",
            "iPhone16Pro",
            "+61 400 000 000",
            "1234",
            "4111 1111 1111 1112",
            "const total = items.length + 1;",
            "déjà vu 你好 🙂",
            "a task list for the token bucket limiter",
            "please send the notes from the meeting before you leave the office today",
        ] {
            assert!(!looks_secret(text), "{text}");
        }
    }
}
