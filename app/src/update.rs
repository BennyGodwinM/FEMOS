//! The opt-in check for a newer release. It is off unless the user (or a
//! company defaults file) turns it on. When on, one anonymous HTTPS GET of the
//! project's release list is made per run, through Windows' own WinHTTP (system
//! proxy and certificate store). Nothing about the user, the PC or the model is
//! sent, nothing is downloaded or installed: a newer version is only announced,
//! with a link.

use eframe::egui;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::cmp::Ordering;
use std::sync::mpsc;
use std::sync::Mutex;

/// The only thing sent besides the address: the API refuses requests without it.
const AGENT: &str = "Stressfield";
/// A release list larger than this is not read.
const LIMIT: usize = 4 * 1024 * 1024;

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct UpdateSettings {
    /// Ask once per run whether a newer release exists.
    pub check: bool,
    /// Announce pre-releases too.
    pub include_prereleases: bool,
    /// Address of the release list, `https` only; empty uses the project's own.
    pub url: String,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        UpdateSettings {
            check: false,
            include_prereleases: true,
            url: String::new(),
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Notice {
    pub version: String,
    pub page: String,
}

/// A semantic version, ordered by the precedence rules of semver.org.
#[derive(PartialEq, Eq, Debug)]
pub struct Version {
    core: [u64; 3],
    pre: Vec<Ident>,
}

/// Numbers sort before words, so the order of the variants matters.
#[derive(PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Ident {
    Number(u64),
    Word(String),
}

impl Version {
    /// `1.2.3`, `v1.2.3-rc.1`, `1.2.3+build`; `None` for anything else.
    pub fn parse(text: &str) -> Option<Version> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = text.split_once('+').map_or(text, |(v, _)| v);
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) => (core, Some(pre)),
            None => (text, None),
        };
        let number = |s: &str| {
            s.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| s.parse::<u64>().ok())
                .flatten()
        };
        let mut parts = core.split('.');
        let core = [
            number(parts.next()?)?,
            number(parts.next()?)?,
            number(parts.next()?)?,
        ];
        if parts.next().is_some() {
            return None;
        }
        let pre = match pre {
            None => Vec::new(),
            Some(pre) => pre
                .split('.')
                .map(|s| {
                    let legal =
                        !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
                    legal.then(|| number(s).map_or_else(|| Ident::Word(s.into()), Ident::Number))
                })
                .collect::<Option<_>>()?,
        };
        Some(Version { core, pre })
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.core.cmp(&other.core).then_with(|| {
            match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                // A release comes after its own pre-releases.
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => self.pre.cmp(&other.pre),
            }
        })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The newest release of the list that is newer than `current`. The link is
/// taken only if it points into the project's own release pages.
pub fn newer(
    body: &str,
    current: &str,
    include_prereleases: bool,
    repository: &str,
) -> Result<Option<Notice>, String> {
    let list: Value = serde_json::from_str(body).map_err(|e| format!("not JSON: {e}"))?;
    let list = list.as_array().ok_or("not a list of releases")?;
    let current = Version::parse(current).ok_or("this build's version is not understood")?;
    let releases = format!("{}/releases/", repository.trim_end_matches('/'));
    let flag = |r: &Value, key: &str| r.get(key).and_then(Value::as_bool).unwrap_or(false);
    let text = |r: &Value, key: &str| r.get(key).and_then(Value::as_str).map(str::to_string);
    Ok(list
        .iter()
        .filter(|r| !flag(r, "draft"))
        .filter(|r| include_prereleases || !flag(r, "prerelease"))
        .filter_map(|r| {
            let tag = text(r, "tag_name")?;
            let version = Version::parse(&tag)?;
            let page = text(r, "html_url").filter(|u| u.starts_with(&releases))?;
            let shown = tag.trim().trim_start_matches('v').to_string();
            (include_prereleases || version.pre.is_empty()).then_some((
                version,
                Notice {
                    version: shown,
                    page,
                },
            ))
        })
        .filter(|(v, _)| *v > current)
        .max_by(|a, b| a.0.cmp(&b.0))
        .map(|(_, notice)| notice))
}

/// The configured address, else the release list of `repository` on GitHub.
pub fn list_url(configured: &str, repository: &str) -> Option<String> {
    let configured = configured.trim();
    if !configured.is_empty() {
        return Some(configured.to_string());
    }
    let project = repository
        .trim_end_matches('/')
        .strip_prefix("https://github.com/")?;
    Some(format!(
        "https://api.github.com/repos/{project}/releases?per_page=30"
    ))
}

/// Host, port and path of an `https` address. Anything else is refused.
fn split_url(url: &str) -> Result<(&str, u16, &str), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or("the update address must begin with https://")?;
    let (host, path) = rest.find('/').map_or((rest, "/"), |at| rest.split_at(at));
    let (host, port) = match host.split_once(':') {
        Some((h, p)) => (h, p.parse().map_err(|_| "bad port in the update address")?),
        None => (host, 443),
    };
    if host.is_empty() || host.contains('@') {
        return Err("bad host in the update address".into());
    }
    Ok((host, port, path))
}

fn check(settings: &UpdateSettings) -> Result<Option<Notice>, String> {
    let repository = env!("CARGO_PKG_REPOSITORY");
    let url = list_url(&settings.url, repository).ok_or("no release list is known")?;
    let body = http::get(&url)?;
    newer(
        &body,
        env!("CARGO_PKG_VERSION"),
        settings.include_prereleases,
        repository,
    )
}

#[derive(Default)]
struct Run {
    started: bool,
    pending: Option<mpsc::Receiver<Result<Option<Notice>, String>>>,
    notice: Option<Notice>,
}

static RUN: Mutex<Option<Run>> = Mutex::new(None);

/// Called every frame of a window a person is using (`interactive`): starts
/// the check once if it is turned on, and shows what it found. A failure is
/// written to the log, never put in the user's way.
pub fn show(
    ctx: &egui::Context,
    settings: &UpdateSettings,
    log: &mut crate::log::MessageLog,
    interactive: bool,
) {
    if !interactive || cfg!(test) {
        return;
    }
    let Ok(mut guard) = RUN.lock() else { return };
    let run = guard.get_or_insert_with(Run::default);
    if settings.check && !run.started {
        run.started = true;
        let (send, receive) = mpsc::channel();
        let (settings, ctx) = (settings.clone(), ctx.clone());
        let spawned = std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                // The window may be gone by now; then nobody needs the answer.
                let _ = send.send(check(&settings));
                ctx.request_repaint();
            });
        match spawned {
            Ok(_) => run.pending = Some(receive),
            Err(e) => log.warn(format!("Update check not started: {e}")),
        }
    }
    if let Some(answer) = run.pending.as_ref().and_then(|r| r.try_recv().ok()) {
        run.pending = None;
        match answer {
            Ok(Some(n)) => {
                log.info(format!(
                    "Stressfield {} is available: {}",
                    n.version, n.page
                ));
                run.notice = Some(n);
            }
            Ok(None) => log.info("Update check: no newer release."),
            Err(e) => log.warn(format!("Update check failed: {e}")),
        }
    }
    let Some(notice) = &run.notice else { return };
    let (mut open, mut dismissed) = (true, false);
    egui::Window::new("A newer version is available")
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::RIGHT_BOTTOM, [-12.0, -36.0])
        .show(ctx, |ui| {
            ui.label(format!(
                "Stressfield {} has been released. You have {}.",
                notice.version,
                env!("CARGO_PKG_VERSION")
            ));
            ui.hyperlink_to("Open the release page", &notice.page);
            dismissed = ui.button("Dismiss").clicked();
        });
    if !open || dismissed {
        run.notice = None;
    }
}

/// The opt-in, on the General page of Preferences.
pub fn preferences(ui: &mut egui::Ui, d: &mut UpdateSettings) {
    ui.separator();
    crate::theme::checkbox(ui, &mut d.check, "Check for a newer version at start-up")
        .on_hover_text(
            "Asks the release list once per run. Nothing about you or your models is sent, \
             and nothing is downloaded.",
        );
    ui.add_enabled(
        d.check,
        crate::theme::Check::new(&mut d.include_prereleases, "Include pre-releases"),
    );
}

#[cfg(windows)]
mod http {
    //! A GET through WinHTTP. `raw-dylib` needs no import library, which the
    //! gnullvm toolchain lacks for this DLL.

    use std::ffi::c_void;
    use std::ptr::{null, null_mut};

    type Handle = *mut c_void;

    const ACCESS_AUTOMATIC_PROXY: u32 = 4;
    const FLAG_SECURE: u32 = 0x0080_0000;
    const OPTION_DISABLE_FEATURE: u32 = 63;
    const DISABLE_COOKIES: u32 = 1;
    const DISABLE_AUTHENTICATION: u32 = 4;
    const OPTION_REDIRECT_POLICY: u32 = 88;
    const REDIRECT_NEVER: u32 = 0;
    const QUERY_STATUS_NUMBER: u32 = 19 | 0x2000_0000;

    #[link(name = "winhttp", kind = "raw-dylib")]
    extern "system" {
        fn WinHttpOpen(
            agent: *const u16,
            access: u32,
            proxy: *const u16,
            bypass: *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpSetTimeouts(h: Handle, resolve: i32, connect: i32, send: i32, recv: i32) -> i32;
        fn WinHttpConnect(session: Handle, host: *const u16, port: u16, reserved: u32) -> Handle;
        fn WinHttpOpenRequest(
            connect: Handle,
            verb: *const u16,
            path: *const u16,
            version: *const u16,
            referrer: *const u16,
            types: *const *const u16,
            flags: u32,
        ) -> Handle;
        fn WinHttpSetOption(h: Handle, option: u32, value: *const c_void, length: u32) -> i32;
        fn WinHttpSendRequest(
            request: Handle,
            headers: *const u16,
            headers_length: u32,
            body: *const c_void,
            body_length: u32,
            total: u32,
            context: usize,
        ) -> i32;
        fn WinHttpReceiveResponse(request: Handle, reserved: *mut c_void) -> i32;
        fn WinHttpQueryHeaders(
            request: Handle,
            info: u32,
            name: *const u16,
            buffer: *mut c_void,
            length: *mut u32,
            index: *mut u32,
        ) -> i32;
        fn WinHttpReadData(request: Handle, buffer: *mut c_void, size: u32, read: *mut u32) -> i32;
        fn WinHttpCloseHandle(h: Handle) -> i32;
    }

    struct Owned(Handle);

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: the handle came from WinHTTP and is closed only here.
            unsafe { WinHttpCloseHandle(self.0) };
        }
    }

    fn owned(handle: Handle, what: &str) -> Result<Owned, String> {
        if handle.is_null() {
            Err(fail(what))
        } else {
            Ok(Owned(handle))
        }
    }

    fn fail(what: &str) -> String {
        format!("{what}: {}", std::io::Error::last_os_error())
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain([0]).collect()
    }

    pub fn get(url: &str) -> Result<String, String> {
        let (host, port, path) = super::split_url(url)?;
        let (agent, host, path, verb) = (wide(super::AGENT), wide(host), wide(path), wide("GET"));
        // SAFETY: every string is NUL-terminated and outlives the call it is
        // passed to; lengths passed are those of the buffers passed; handles
        // are checked for null and closed by `Owned`, children first.
        unsafe {
            let session = owned(
                WinHttpOpen(agent.as_ptr(), ACCESS_AUTOMATIC_PROXY, null(), null(), 0),
                "cannot start WinHTTP",
            )?;
            WinHttpSetTimeouts(session.0, 10_000, 10_000, 10_000, 15_000);
            let connect = owned(
                WinHttpConnect(session.0, host.as_ptr(), port, 0),
                "cannot connect",
            )?;
            let request = owned(
                WinHttpOpenRequest(
                    connect.0,
                    verb.as_ptr(),
                    path.as_ptr(),
                    null(),
                    null(),
                    null(),
                    FLAG_SECURE,
                ),
                "cannot make the request",
            )?;
            // No cookies, no sign-in with the user's account, no redirects.
            for (option, value) in [
                (
                    OPTION_DISABLE_FEATURE,
                    DISABLE_COOKIES | DISABLE_AUTHENTICATION,
                ),
                (OPTION_REDIRECT_POLICY, REDIRECT_NEVER),
            ] {
                if WinHttpSetOption(request.0, option, (&raw const value).cast(), 4) == 0 {
                    return Err(fail("cannot restrict the request"));
                }
            }
            if WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
                || WinHttpReceiveResponse(request.0, null_mut()) == 0
            {
                return Err(fail("no answer"));
            }
            let (mut status, mut length) = (0u32, 4u32);
            if WinHttpQueryHeaders(
                request.0,
                QUERY_STATUS_NUMBER,
                null(),
                (&raw mut status).cast(),
                &mut length,
                null_mut(),
            ) == 0
            {
                return Err(fail("no status"));
            }
            if status != 200 {
                return Err(format!("the server answered {status}"));
            }
            let mut body = Vec::new();
            let mut chunk = [0u8; 8192];
            loop {
                let mut read = 0u32;
                if WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr().cast(),
                    chunk.len() as u32,
                    &mut read,
                ) == 0
                {
                    return Err(fail("the answer broke off"));
                }
                if read == 0 {
                    break;
                }
                body.extend_from_slice(chunk.get(..read as usize).ok_or("bad read length")?);
                if body.len() > super::LIMIT {
                    return Err("the answer is too large".into());
                }
            }
            String::from_utf8(body).map_err(|_| "the answer is not text".into())
        }
    }
}

#[cfg(not(windows))]
mod http {
    pub fn get(_url: &str) -> Result<String, String> {
        Err("the update check is made on Windows only".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPO: &str = "https://github.com/o/p";

    fn release(tag: &str, pre: bool, draft: bool) -> String {
        format!(
            r#"{{"tag_name":"{tag}","prerelease":{pre},"draft":{draft},"html_url":"{REPO}/releases/tag/{tag}"}}"#
        )
    }

    fn found(list: &[String], current: &str, pre: bool) -> Option<String> {
        let body = format!("[{}]", list.join(","));
        newer(&body, current, pre, REPO)
            .ok()
            .flatten()
            .map(|n| n.version)
    }

    #[test]
    fn versions_order_as_semver_says() {
        let order = [
            "0.1.0",
            "0.2.0-alpha",
            "0.2.0-alpha.1",
            "0.2.0-alpha.beta",
            "0.2.0-beta.2",
            "0.2.0-beta.11",
            "0.2.0-rc.1",
            "v0.2.0",
            "0.10.0",
            "1.0.0",
        ];
        for pair in order.windows(2) {
            assert!(
                Version::parse(pair[0]) < Version::parse(pair[1]),
                "{pair:?}"
            );
            assert!(Version::parse(pair[0]).is_some(), "{pair:?}");
        }
        assert_eq!(Version::parse("1.2.3+abc"), Version::parse("v1.2.3"));
        for bad in [
            "", "1", "1.2", "1.2.3.4", "1.2.x", "+1.2.3", "1.2.3-", "latest",
        ] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_newest_published_release_is_announced() {
        let list = [
            release("v0.3.0", false, true),
            release("v0.2.0", false, false),
            release("v0.2.1-rc.1", true, false),
            release("nightly", false, false),
            release("v0.1.0", false, false),
        ];
        assert_eq!(found(&list, "0.1.0", true), Some("0.2.1-rc.1".into()));
        assert_eq!(found(&list, "0.1.0", false), Some("0.2.0".into()));
        assert_eq!(found(&list, "0.2.1", true), None);
        assert_eq!(found(&[], "0.1.0", true), None);
    }

    #[test]
    fn answers_that_are_not_a_release_list_are_errors_or_nothing() {
        assert!(newer("<html>", "0.1.0", true, REPO).is_err());
        assert!(newer(r#"{"message":"rate limit"}"#, "0.1.0", true, REPO).is_err());
        assert_eq!(newer(r#"[1,{},null]"#, "0.1.0", true, REPO), Ok(None));
        // A link leading anywhere else is not offered.
        let other = r#"[{"tag_name":"v9.0.0","html_url":"https://evil.example/releases/x"}]"#;
        assert_eq!(newer(other, "0.1.0", true, REPO), Ok(None));
    }

    #[test]
    fn off_by_default_and_https_only() {
        assert!(!UpdateSettings::default().check);
        assert_eq!(
            list_url("", REPO).as_deref(),
            Some("https://api.github.com/repos/o/p/releases?per_page=30")
        );
        assert_eq!(list_url("", "https://example.com/x"), None);
        assert_eq!(split_url("https://h:8443/a?b=1"), Ok(("h", 8443, "/a?b=1")));
        for bad in ["http://h/a", "file:///c:/x", "https://", "https://u@h/"] {
            assert!(split_url(bad).is_err(), "{bad}");
        }
    }

    /// Makes a real request; run by hand only:
    /// `cargo test -p stressfield live_release_list -- --ignored`.
    #[test]
    #[ignore = "uses the network"]
    fn live_release_list() {
        let settings = UpdateSettings::default();
        assert_eq!(check(&settings).map(|_| ()), Ok(()));
    }
}
