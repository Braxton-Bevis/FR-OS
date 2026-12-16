//! A user-initiated handoff to a provider's own website. The app has no
//! access to page content, sign-in data or playback. A user may explicitly
//! share a public track link from Safari’s native Share sheet.
use std::collections::VecDeque;
use std::fmt::Write;
use std::sync::Mutex;

// Only explicit Send to FRipper actions enter this in-memory FIFO. The
// application decides how to handle them and can revalidate before writing.
static SHARED: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

pub fn take_shared() -> Option<String> {
    SHARED.lock().ok()?.pop_front()
}

#[cfg(any(target_os = "ios", test))]
fn enqueue(queue: &Mutex<VecDeque<String>>, track: String) -> bool {
    let Ok(mut pending) = queue.lock() else {
        return false;
    };
    if pending.len() >= 16 {
        return false;
    }
    pending.push_back(track);
    true
}

/// Accept only an explicit track URL from Share or Paste. Return a new
/// canonical URL without referral parameters. Never expand short links or
/// resolve a SoundCloud privacy token. The caller handles a rejected link.
pub(super) fn track_url(input: &str) -> Option<String> {
    let input = input.trim();
    if input.len() > 2048
        || !input.bytes().all(|b| b.is_ascii_graphic())
        || input.contains(['@', '#', '\\'])
        || !input.get(..8)?.eq_ignore_ascii_case("https://")
    {
        return None;
    }
    let rest = &input[8..];
    let path = if let Some((base, query)) = rest.split_once('?') {
        // Drop known public share parameters, reject login/private URLs
        // rather than accidentally submitting a stripped private link.
        for pair in query.split('&') {
            let (key, _) = pair.split_once('=').unwrap_or((pair, ""));
            if !matches!(
                key,
                "utm_source"
                    | "utm_medium"
                    | "utm_campaign"
                    | "utm_content"
                    | "utm_term"
                    | "si"
                    | "u"
                    | "s"
                    | "t"
                    | "ref"
                    | "share"
            ) {
                return None;
            }
        }
        base
    } else {
        rest
    };
    let (host, path) = path.split_once('/')?;
    let path = path.strip_suffix('/').unwrap_or(path);
    let parts: Vec<_> = path.split('/').collect();
    match host.to_ascii_lowercase().as_str() {
        "tidal.com" | "listen.tidal.com" | "www.tidal.com" => {
            let route = parts.strip_prefix(&["browse"]).unwrap_or(&parts);
            if !tidal_route(route) {
                return None;
            }
            let id = match route {
                ["track", id] | ["album", _, "track", id] => id.parse::<u64>().ok()?,
                _ => return None,
            };
            (id != 0).then(|| format!("https://tidal.com/track/{id}"))
        }
        "soundcloud.com" | "m.soundcloud.com" | "www.soundcloud.com" => {
            let [owner, track] = parts.as_slice() else {
                return None;
            };
            if !soundcloud_route(&parts)
                || matches!(
                    owner.to_ascii_lowercase().as_str(),
                    "discover"
                        | "you"
                        | "stream"
                        | "stations"
                        | "charts"
                        | "groups"
                        | "upload"
                        | "messages"
                        | "notifications"
                        | "library"
                        | "playlists"
                        | "tracks"
                        | "tags"
                        | "people"
                        | "pages"
                        | "jobs"
                        | "terms"
                        | "legal"
                        | "help"
                        | "premium"
                        | "subscriptions"
                        | "artists"
                        | "for-artists"
                        | "settings"
                        | "oauth2"
                        | "reset"
                        | "password-reset"
                        | "verify"
                )
                || matches!(
                    track.to_ascii_lowercase().as_str(),
                    "sets"
                        | "albums"
                        | "reposts"
                        | "likes"
                        | "followers"
                        | "following"
                        | "tracks"
                        | "popular-tracks"
                        | "comments"
                        | "spotlight"
                        | "station"
                        | "stations"
                        | "recommended"
                        | "playlists"
                        | "private"
                        | "edit"
                )
                || track.to_ascii_lowercase().starts_with("s-")
            {
                return None;
            }
            Some(format!("https://soundcloud.com/{owner}/{track}"))
        }
        _ => None,
    }
}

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

fn destination(provider: i32, input: &str) -> Result<String, &'static str> {
    let home = match provider {
        0 => "https://listen.tidal.com/",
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
    use objc2::{
        class, define_class, extern_class, extern_protocol, msg_send, AnyThread, DefinedClass,
        MainThreadMarker, MainThreadOnly,
    };
    use objc2_foundation::{NSArray, NSObject, NSObjectProtocol, NSString, NSURL};
    use objc2_ui_kit::{UIApplication, UIResponder, UIViewController, UIWindowScene};

    #[link(name = "SafariServices", kind = "framework")]
    unsafe extern "C" {}

    extern_class!(
        // SAFETY: SafariServices declares this exact UIKit superclass chain.
        #[unsafe(super(UIViewController, UIResponder, NSObject))]
        #[thread_kind = MainThreadOnly]
        struct SFSafariViewController;
    );

    // UIKit exposes this NSObject subclass even when the generated
    // objc2-ui-kit binding was compiled without its UIActivity feature.
    extern_class!(
        #[unsafe(super(NSObject))]
        struct UIActivity;
    );
    extern_class!(
        #[unsafe(super(NSObject))]
        struct UIImage;
    );

    type SharePayload = std::sync::Mutex<Option<String>>;
    define_class!(
        // SAFETY: UIActivity is explicitly subclassable. Only this
        // activity's canonical link is kept, and it can be sent once.
        #[unsafe(super(UIActivity, NSObject))]
        #[name = "FROSFRipperShareActivity"]
        #[ivars = SharePayload]
        struct SendTrack;

        impl SendTrack {
            #[unsafe(method_id(activityType))]
            fn activity_type(&self) -> Retained<NSString> {
                NSString::from_str("com.fundravers.fros.send-to-fripper")
            }

            #[unsafe(method_id(activityTitle))]
            fn title(&self) -> Retained<NSString> {
                NSString::from_str("Send to FRipper")
            }

            #[unsafe(method_id(activityImage))]
            fn image(&self) -> Option<Retained<UIImage>> {
                // SAFETY: +systemImageNamed: returns an autoreleased UIImage.
                let name = NSString::from_str("paperplane.fill");
                unsafe { msg_send![class!(UIImage), systemImageNamed: &*name] }
            }

            #[unsafe(method(canPerformWithActivityItems:))]
            fn can_perform(&self, _items: &NSArray) -> bool {
                // Safari only receives an action for a validated page URL.
                // Ignore the title, cookies and other items in the sheet.
                self.ivars().lock().is_ok_and(|link| link.is_some())
            }

            #[unsafe(method(performActivity))]
            fn perform(&self) {
                let track = self.ivars().lock().ok().and_then(|mut link| link.take());
                let accepted = track.is_some_and(|link| super::enqueue(&super::SHARED, link));
                // SAFETY: UIActivity requires exactly one completion per run.
                let _: () = unsafe { msg_send![self, activityDidFinish: accepted] };
            }
        }
    );

    extern_protocol!(
        // SAFETY: We implement only the optional share sheet callback.
        unsafe trait SFSafariViewControllerDelegate: NSObjectProtocol + MainThreadOnly {}
    );

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "FROSFRipperSafariDelegate"]
        struct ShareDelegate;

        unsafe impl NSObjectProtocol for ShareDelegate {}
        unsafe impl SFSafariViewControllerDelegate for ShareDelegate {}

        impl ShareDelegate {
            // Safari calls this only when the user opens its system Share
            // sheet. Do not observe navigation, login, redirects or titles.
            #[unsafe(method_id(safariViewController:activityItemsForURL:title:))]
            fn activities(
                &self,
                _controller: &SFSafariViewController,
                url: &NSURL,
                _title: Option<&NSString>,
            ) -> Retained<NSArray<UIActivity>> {
                if let Some(track) = url.absoluteString()
                    .and_then(|u| super::track_url(&u.to_string())) {
                    let this = SendTrack::alloc().set_ivars(SharePayload::new(Some(track)));
                    // SAFETY: UIActivity has NSObject's default initializer.
                    let action: Retained<SendTrack> = unsafe { msg_send![super(this), init] };
                    NSArray::from_slice(&[&*action as &UIActivity])
                } else {
                    NSArray::new()
                }
            }
        }
    );

    thread_local! {
        // The Safari delegate property is weak. This stateless object owns
        // no per-page data and can outlive a dismissed browser.
        static DELEGATE: std::cell::OnceCell<Retained<ShareDelegate>> = const { std::cell::OnceCell::new() };
    }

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
                // visible modal until Done. Only its explicit Share action is delegated.
                let browser: Retained<SFSafariViewController> =
                    unsafe { msg_send![mtm.alloc::<SFSafariViewController>(), initWithURL: &*url] };
                DELEGATE.with(|cell| {
                    // SAFETY: NSObject initialization and SafariServices' weak
                    // SFSafariViewControllerDelegate property on the UI thread.
                    let delegate = cell
                        .get_or_init(|| unsafe { msg_send![mtm.alloc::<ShareDelegate>(), init] });
                    let _: () = unsafe { msg_send![&*browser, setDelegate: &**delegate] };
                });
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
    fn track_sharing_outputs_canonical_links_only() {
        for url in [
            "https://tidal.com/track/123",
            "https://listen.tidal.com/track/123?u",
            "HTTPS://TIDAL.COM/browse/track/123/",
            "https://www.tidal.com/browse/album/99/track/123",
            "https://tidal.com/album/99/track/123?utm_source=mobile",
        ] {
            assert_eq!(
                track_url(url).as_deref(),
                Some("https://tidal.com/track/123")
            );
        }
        for url in [
            "https://soundcloud.com/dj_1/track-2",
            "https://www.soundcloud.com/dj_1/track-2/?si=abc&utm_source=share",
            "https://m.soundcloud.com/dj_1/track-2?utm_medium=text&utm_campaign=social_sharing",
        ] {
            assert_eq!(
                track_url(url).as_deref(),
                Some("https://soundcloud.com/dj_1/track-2")
            );
        }
    }

    #[test]
    fn share_action_excludes_profiles_private_links_redirects_and_non_tracks() {
        for input in [
            "",
            "Artist - Song",
            "https://tidal.com",
            "https://tidal.com/browse/",
            "https://tidal.com/browse/playlist/abc",
            "https://tidal.com/artist/22",
            "https://tidal.com/album/22",
            "https://tidal.com/track/0",
            "https://tidal.com/track/abc",
            "https://tidal.com/track/123#access_token=private",
            "https://soundcloud.com/dj",
            "https://soundcloud.com/dj/sets",
            "https://soundcloud.com/dj/sets/list",
            "https://soundcloud.com/dj/likes",
            "https://soundcloud.com/stream/following",
            "https://soundcloud.com/discover/sets",
            "https://soundcloud.com/login/abc",
            "https://soundcloud.com/settings/apps",
            "https://soundcloud.com/dj/track/s-private",
            "https://soundcloud.com/dj/s-private",
            "https://soundcloud.com/dj/track?secret_token=s-hidden",
            "https://soundcloud.com/dj/track?utm_source=share&access_token=private",
            "https://soundcloud.com/dj/track%2Fs-private",
            "https://user:pass@soundcloud.com/dj/track",
            "https://soundcloud.com@evil.test/dj/track",
            "https://evil.soundcloud.com/dj/track",
            "https://soundcloud.com/dj/../track",
            "http://soundcloud.com/dj/track",
            "https://on.soundcloud.com/Xyz",
        ] {
            assert_eq!(track_url(input), None, "{input}");
        }
        // Short URLs may still be opened in Safari to reveal the track page.
        assert!(destination(1, "https://on.soundcloud.com/Xyz").is_ok());
    }

    #[test]
    fn explicit_shares_drain_in_order_once() {
        let first = track_url("https://tidal.com/browse/track/123?u").unwrap();
        let second = track_url("https://soundcloud.com/dj/title?si=abc").unwrap();
        assert!(take_shared().is_none());
        assert!(enqueue(&SHARED, first.clone()));
        assert!(enqueue(&SHARED, second.clone()));
        assert_eq!(take_shared(), Some(first));
        assert_eq!(take_shared(), Some(second));
        assert!(take_shared().is_none());
        let queue = Mutex::new(VecDeque::new());
        for _ in 0..16 {
            assert!(enqueue(&queue, "https://tidal.com/track/123".into()));
        }
        assert!(!enqueue(&queue, "https://tidal.com/track/456".into()));
    }

    #[test]
    fn blank_opens_home_and_unknown_provider_fails() {
        assert_eq!(
            destination(0, "   "),
            Ok("https://listen.tidal.com/".into())
        );
        assert_eq!(destination(1, ""), Ok("https://soundcloud.com/".into()));
        assert!(destination(-1, "test").is_err());
        assert!(destination(2, "").is_err());
    }

    #[test]
    fn search_encodes_exactly_one_utf8_query() {
        for (provider, domain) in [(0, "listen.tidal.com"), (1, "soundcloud.com")] {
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
