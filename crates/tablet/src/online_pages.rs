//! A user-initiated handoff to a provider's own website. The app has no
//! access to the page, its sign-in session, track data, or playback.
use std::fmt::Write;

const LINK_ERROR: &str = "Use a public HTTPS music link from the selected service.";
const SEARCH_ERROR: &str =
    "Enter a track or artist name, without links, sign-in details or tokens.";

/// Call on the UI thread only after the user taps Open or Search.
pub fn open(provider: i32, input: &str) -> Result<(), String> {
    let url = destination(provider, input).map_err(str::to_owned)?;
    #[cfg(target_os = "ios")]
    return safari::present(&url);
    #[cfg(not(target_os = "ios"))]
    {
        let _ = url;
        Err("Service pages are available on iPad.".into())
    }
}

/// This fixed policy URL is independent of provider search and playback.
pub fn privacy() -> Result<(), String> {
    #[cfg(target_os = "ios")]
    return safari::present("https://barometer.bar/privacy/fr-os");
    #[cfg(not(target_os = "ios"))]
    Err("Privacy policy at https://barometer.bar/privacy/fr-os".into())
}

fn destination(provider: i32, input: &str) -> Result<String, &'static str> {
    let home = match provider {
        0 => "https://tidal.com/",
        1 => "https://soundcloud.com/",
        _ => return Err("Choose TIDAL or SoundCloud."),
    };
    let text = input.trim();
    if text.is_empty() {
        return Ok(home.to_owned());
    }
    if text.len() > 2048 || text.chars().any(char::is_control) {
        return Err(SEARCH_ERROR);
    }
    if text
        .get(..8)
        .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
    {
        // Never fall through to a web search when a pasted URL is invalid.
        return public_link(provider, &text[8..]).ok_or(LINK_ERROR);
    }
    if !is_search(text) {
        return Err(SEARCH_ERROR);
    }
    let mut url = format!("{home}search?q=");
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            url.push(char::from(b));
        } else {
            let _ = write!(url, "%{b:02X}");
        }
    }
    Ok(url)
}

// Reject URL-like inputs and common accidental pastes of login material
// before constructing a search. Never put the original input in errors.
fn is_search(text: &str) -> bool {
    if text.chars().count() > 200
        || text.contains([':', '@', '=', '\\', '%', '<', '>', '＠', '：', '／'])
        || text.contains("//")
        || text.starts_with(['/', '~', '?'])
    {
        return false;
    }
    for word in text.split_whitespace() {
        let value = word
            .trim_matches(|c: char| !c.is_alphanumeric())
            .to_ascii_lowercase();
        if matches!(
            value.replace('-', "_").as_str(),
            "authorization"
                | "bearer"
                | "basic_auth"
                | "password"
                | "passwd"
                | "access_token"
                | "refresh_token"
                | "client_secret"
                | "api_key"
                | "apikey"
                | "private_key"
                | "secret_token"
                | "session_token"
                | "id_token"
                | "private_token"
                | "client_credentials"
                | "localhost"
                | "oauth"
                | "oauth2"
                | "token"
        ) {
            return false;
        }
        // Accept artist initials like B.I.G. but reject a pasted bare host,
        // IP address or path containing a host, even in a sharing message.
        let host = value.split(['/', '?', '#']).next().unwrap_or_default();
        if host.contains(['。', '．', '｡'])
            || host.split('.').skip(1).any(|part| {
                part.len() >= 2 && part.chars().all(|c| c.is_alphanumeric() || c == '-')
            })
            || value.starts_with("www.")
            || value.split('.').count() >= 4
                && value.bytes().all(|b| b == b'.' || b.is_ascii_digit())
            || value.len() >= 32
                && value
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
        {
            return false;
        }
    }
    true
}

fn public_link(provider: i32, rest: &str) -> Option<String> {
    // Build a fresh URL from an exact host and a fixed set of public route
    // shapes. Discard referral parameters, query strings and fragments.
    let clean = rest.split(['?', '#']).next()?;
    let (host, path) = clean.split_once('/').unwrap_or((clean, ""));
    if path.starts_with('/') || rest.chars().any(char::is_whitespace) {
        return None;
    }
    let host = host.to_ascii_lowercase();
    let path = path.strip_suffix('/').unwrap_or(path);
    let parts: Vec<_> = path.split('/').collect();
    let allowed = match (provider, host.as_str()) {
        (0, "tidal.com" | "www.tidal.com" | "listen.tidal.com") => {
            path.is_empty() || tidal_route(parts.strip_prefix(&["browse"]).unwrap_or(&parts))
        }
        (1, "soundcloud.com" | "www.soundcloud.com" | "m.soundcloud.com") => {
            path.is_empty() || soundcloud_route(&parts)
        }
        (1, "on.soundcloud.com") => parts.len() == 1 && slug(path),
        _ => false,
    };
    allowed.then(|| format!("https://{host}/{path}"))
}

fn slug(value: &str) -> bool {
    (1..=255).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn tidal_route(parts: &[&str]) -> bool {
    let numeric = |s: &str| !s.is_empty() && s.len() <= 20 && s.bytes().all(|b| b.is_ascii_digit());
    match parts {
        ["track" | "album" | "artist" | "video", id] => numeric(id),
        ["album", album, "track", id] => numeric(album) && numeric(id),
        ["playlist" | "mix", id] => slug(id),
        _ => false,
    }
}

fn soundcloud_route(parts: &[&str]) -> bool {
    let Some(owner) = parts.first() else {
        return false;
    };
    if matches!(
        owner.to_ascii_lowercase().as_str(),
        "connect"
            | "oauth"
            | "oauth2"
            | "authorize"
            | "login"
            | "signin"
            | "logout"
            | "signup"
            | "settings"
            | "password"
            | "reset-password"
            | "redirect"
            | "search"
            | "account"
            | "auth"
            | "api"
    ) {
        return false;
    }
    // Public profiles, tracks and sets only. Extra private-link components
    // (including /s-... tokens) cannot match a public track route.
    matches!(parts, [_] | [_, _] | [_, "sets", _]) && parts.iter().all(|s| slug(s))
}

#[cfg(target_os = "ios")]
mod safari {
    use objc2::rc::Retained;
    use objc2::{extern_class, msg_send, MainThreadMarker, MainThreadOnly};
    use objc2_foundation::{NSObject, NSString, NSURL};
    use objc2_ui_kit::{UIApplication, UIResponder, UIViewController, UIWindowScene};

    #[link(name = "SafariServices", kind = "framework")]
    unsafe extern "C" {}

    extern_class!(
        // SAFETY: SafariServices declares this exact UIKit superclass chain.
        #[unsafe(super(UIViewController, UIResponder, NSObject))]
        #[thread_kind = MainThreadOnly]
        struct SFSafariViewController;
    );

    pub(super) fn present(page: &str) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("Open the service from the iPad screen.")?;
        let url = NSURL::URLWithString(&NSString::from_str(page)).ok_or(super::LINK_ERROR)?;
        let app = UIApplication::sharedApplication(mtm);
        for scene in app.connectedScenes().iter() {
            let Ok(scene) = scene.downcast::<UIWindowScene>() else {
                continue;
            };
            for window in scene.windows().iter() {
                if !window.isKeyWindow() {
                    continue;
                }
                let Some(root) = window.rootViewController() else {
                    continue;
                };
                if root.presentedViewController().is_some() {
                    return Err("Close the current sheet before opening a music service.".into());
                }
                // SAFETY: -initWithURL: takes a nonnull HTTP(S) NSURL. The
                // URL builder above produces only HTTPS. UIKit retains the
                // visible modal until Done. No delegate or script is installed.
                let browser: Retained<SFSafariViewController> =
                    unsafe { msg_send![mtm.alloc::<SFSafariViewController>(), initWithURL: &*url] };
                root.presentViewController_animated_completion(&browser, true, None);
                return Ok(());
            }
        }
        Err("Bring FR-OS to the foreground and try again.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_opens_home_and_unknown_provider_fails() {
        assert_eq!(destination(0, "   "), Ok("https://tidal.com/".into()));
        assert_eq!(destination(1, ""), Ok("https://soundcloud.com/".into()));
        assert!(destination(-1, "test").is_err());
        assert!(destination(2, "").is_err());
    }

    #[test]
    fn search_encodes_exactly_one_utf8_query() {
        for (provider, domain) in [(0, "tidal.com"), (1, "soundcloud.com")] {
            assert_eq!(
                destination(provider, " Björk & AC/DC #1 + B.I.G. "),
                Ok(format!(
                    "https://{domain}/search?q=Bj%C3%B6rk%20%26%20AC%2FDC%20%231%20%2B%20B.I.G."
                ))
            );
        }
    }

    #[test]
    fn public_links_keep_only_the_provider_and_resource() {
        for (provider, route) in [
            (0, "tidal.com/browse/track/123"),
            (0, "listen.tidal.com/album/123/track/456"),
            (0, "tidal.com/playlist/1234-abcd"),
            (1, "soundcloud.com/artist/track"),
            (1, "m.soundcloud.com/artist/sets/mix-2"),
            (1, "on.soundcloud.com/Abcd123"),
        ] {
            let link = format!("HTTPS://{route}/?utm_source=share#fragment");
            assert_eq!(destination(provider, &link), Ok(format!("https://{route}")));
            assert_eq!(destination(1 - provider, &link), Err(LINK_ERROR));
        }
    }

    #[test]
    fn untrusted_links_never_become_searches() {
        for link in [
            "https://evil.test/music",
            "https://tidal.com.evil.test/track/1",
            "https://evil.test@tidal.com/track/1",
            "https://tidal.com@evil.test/track/1",
            "https://soundcloud.com:443/user",
            "https://soundcloud.com/user/../song",
            "https://soundcloud.com/%2F%2Ffoo",
            "https://soundcloud.com/login",
            "https://soundcloud.com/user/song/s-private",
            "https://soundcloud.com//",
            "https://tidal.com/track/abc",
            "https://listen.tidal.com/oauth",
            "http://tidal.com/track/1",
            "//example.org",
            "example.org/song",
            "www.example.net",
            "shared via example.org/path",
            "https%3A%2F%2Fevil.test",
            "127.0.0.1",
            "example。com",
            "javascript:alert(1)",
            "file:///example",
            "ftp://example.net",
        ] {
            for provider in [0, 1] {
                assert!(destination(provider, link).is_err(), "{link}");
            }
        }
    }

    #[test]
    fn reject_login_material_and_overlong_or_multiline_queries() {
        for text in [
            "name@host.test",
            "user:password",
            "password hello",
            "Bearer sample",
            "access_token=abc",
            "api-key redacted",
            "session_token sample",
            "ghp_1234567890abcdef1234567890abcdef",
            "a\tb",
            "a\nb",
            &"a ".repeat(120),
        ] {
            assert_eq!(destination(0, text), Err(SEARCH_ERROR));
        }
    }

    #[test]
    #[cfg(not(target_os = "ios"))]
    fn desktop_never_dispatches_a_url() {
        assert!(open(0, "test").is_err());
    }
}
