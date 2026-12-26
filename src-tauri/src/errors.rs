//! Error text for people. Errors carry whatever helps fix a bug (the plugin function that failed,
//! its script and line, Java class names); Android shows `user_text` instead and keeps the full
//! error in the app log.

/// The text the app shows for `e`. Android: readable, with the full error in the log when
/// something was left out. Elsewhere: the full error.
pub fn user_text(e: &anyhow::Error) -> String {
    let raw = format!("{e:#}");
    if !cfg!(target_os = "android") {
        return raw;
    }
    let text = readable(&raw);
    if text != raw {
        crate::log_warn!("error", "{raw}");
    }
    text
}

/// "novelDetails() failed: Error: Couldn't reach x.net: the site is down (HTTP 522)\n    at
/// fetchPage (x.js:147:25)" -> "Couldn't reach x.net: the site is down".
pub fn readable(raw: &str) -> String {
    // Stack frames are lines of their own.
    let mut s = raw.lines().filter(|l| !is_frame(l)).collect::<Vec<_>>().join("\n").trim().to_string();
    let mut script_bug = false;
    while let Some(at) = s.find("() failed: ") {
        let start = s[..at].rfind(|c: char| !c.is_alphanumeric() && c != '_').map_or(0, |i| i + s[i..].chars().next().map_or(1, char::len_utf8));
        let rest = s[at + "() failed: ".len()..].to_string();
        let rest = match rest.split_once(": ") {
            Some((class, msg)) if class.ends_with("Error") && class.chars().all(char::is_alphanumeric) => {
                script_bug |= class != "Error";
                msg.to_string()
            }
            _ => rest,
        };
        s = format!("{}{rest}", &s[..start]);
        if script_bug {
            // "cannot read property 'text' of undefined" says nothing to a reader.
            s = format!("{}the source couldn't read the site's page (the site may have changed)", &s[..start]);
            break;
        }
    }
    // "java.io.IOException: HTTP error 403" -> "HTTP error 403"
    let parts: Vec<&str> = s.split(": ").collect();
    let kept: Vec<&str> = parts.iter().copied().filter(|p| !is_java_class(p)).collect();
    s = kept.join(": ");
    if let Some(i) = s.find("the site is down (HTTP ") {
        let after = i + "the site is down".len();
        if let Some(end) = s[after..].find(')') {
            s.replace_range(after..after + end + 1, "");
        }
    }
    let s = s.trim();
    if s.is_empty() { "Something went wrong".into() } else { s.to_string() }
}

/// "    at fetchPage (novelfire.js:147:25)"
fn is_frame(line: &str) -> bool {
    line.trim_start().strip_prefix("at ").is_some_and(|rest| {
        let rest = rest.trim_end().trim_end_matches(')');
        rest.rsplit_once(':').is_some_and(|(_, n)| !n.is_empty() && n.chars().all(|c| c.is_ascii_digit()))
            || rest.ends_with("(native") || rest.ends_with("(Native Method") || rest.ends_with("(Unknown Source")
    })
}

fn is_java_class(s: &str) -> bool {
    let Some((package, class)) = s.trim().rsplit_once('.') else { return false };
    (class.ends_with("Exception") || class.ends_with("Error"))
        && class.chars().all(|c| c.is_alphanumeric() || c == '$' || c == '_')
        && package.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '.' || c == '_')
}

/// Why a title's update check failed, for the app's message.
pub fn update_failure_kind(raw: &str) -> &'static str {
    let low = raw.to_lowercase();
    let has = |s: &str| low.contains(s);
    let http_5xx = ["http error 5", "http 5"].iter().any(|p| low.split(p).skip(1).any(|r| r.len() >= 2 && r.as_bytes()[..2].iter().all(u8::is_ascii_digit)));
    if has("is not installed") {
        "notInstalled"
    } else if has("cloudflare") {
        "check"
    } else if http_5xx {
        "down"
    } else if has("skipped: the site") || has("timed out") || has("timeout") {
        "noAnswer"
    } else if has("couldn't look up the address") || has("unable to resolve host") {
        "offline"
    } else {
        "other"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaves_out_the_code() {
        let raw = "novelDetails() failed: Error: Couldn't reach novelfire.net: the site is down (HTTP 522)\n    at fetchPage (novelfire.js:147:25)\n    at novelDetails (novelfire.js:225:26)\n";
        assert_eq!(readable(raw), "Couldn't reach novelfire.net: the site is down");
        assert_eq!(
            readable("NovelFire couldn't open this link: novelDetails() failed: Error: no such page\n    at x.js:1:2"),
            "NovelFire couldn't open this link: no such page"
        );
        assert_eq!(
            readable("chapterList() failed: TypeError: cannot read property 'text' of undefined\n    at chapterList (x.js:3:9)"),
            "the source couldn't read the site's page (the site may have changed)"
        );
        assert_eq!(readable("java.io.IOException: HTTP error 403"), "HTTP error 403");
        assert_eq!(
            readable("java.net.UnknownHostException: Unable to resolve host \"a.com\": No address"),
            "Unable to resolve host \"a.com\": No address"
        );
        assert_eq!(readable("java.lang.NullPointerException"), "Something went wrong");
    }

    #[test]
    fn keeps_readable_errors() {
        for s in [
            "The backup file is damaged",
            "Couldn't look at this: try again at 10:30",
            "https://a.com/index.min.json: not a repo",
            "é() failed",
            "two\nlines",
        ] {
            assert_eq!(readable(s), s);
        }
        assert_eq!(readable("“é() failed: no"), "“no");
    }

    #[test]
    fn sorts_update_failures() {
        for (raw, kind) in [
            ("novelDetails() failed: Error: Couldn't reach a.net: the site is down (HTTP 522)", "down"),
            ("java.lang.Exception: HTTP error 503", "down"),
            ("HTTP error 404", "other"),
            ("Couldn't reach a.net: connection timed out", "noAnswer"),
            ("skipped: the site isn't answering", "noAnswer"),
            ("skipped: the site didn't answer 4 min ago (a site that times out is tried again after 3 h)", "noAnswer"),
            ("Couldn't reach a.net: couldn't look up the address (offline?)", "offline"),
            ("source 5 is not installed", "notInstalled"),
            ("a.net still shows a Cloudflare check", "check"),
        ] {
            assert_eq!(update_failure_kind(raw), kind, "{raw}");
        }
    }
}
