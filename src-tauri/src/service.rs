//! The cloud a session is for: O2 Cloud, or Movistar Cloud (experimental,
//! CLI 2.3.0). Both are Telefónica's same platform on their own hosts, with
//! their own accounts, and both log in through Telefónica's
//! `apiseg.telefonica.es`, each from its own page.
//!
//! What the app needs of each, as the CLI 2.3.0 has it (`src/service.rs`,
//! `src/api.rs`, `src/webview.rs` there): the host (`base_url`), where the
//! web login starts (`/sapi/oauth/pkce/authorize?platform=web&deviceid=web-…`:
//! the service makes the PKCE challenge and sends the browser on to
//! Telefónica), where a refused login ends (`login_error_url`), and the two
//! cookies its `/sapi/login/oauth` sets at the end, `JSESSIONID` and
//! `validationKey`, on its own host. The web login has no client ID of its
//! own. The mobile-app login (`login_app`, the session that renews itself
//! without SMS; O2 Cloud's only until CLI 2.6.0) uses the OAuth client id
//! and secret the user writes in the app, passed to the CLI in its
//! environment (see `commands::login`).
//!
//! The CLI is told the service at the login (`--service`); the session
//! remembers it, and the runs the window asks for use it with no flag (the
//! CLI's `service::adopt`). The runs of a queued job or a library sync say
//! theirs (`cli::for_service`): the CLI then refuses a session of the other
//! service instead of using it.

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Service {
    /// O2 Cloud (cloud.o2online.es).
    #[default]
    O2,
    /// Movistar Cloud (micloud.movistar.es); experimental.
    Movistar,
}

impl Service {
    /// The service of the CLI's word for it (`o2`, `movistar`): `status
    /// --json`'s `service`, and `--service`.
    pub fn from_id(id: &str) -> Option<Service> {
        match id {
            "o2" => Some(Service::O2),
            "movistar" => Some(Service::Movistar),
            _ => None,
        }
    }

    /// The CLI's word for it.
    pub fn id(self) -> &'static str {
        match self {
            Service::O2 => "o2",
            Service::Movistar => "movistar",
        }
    }

    /// Its name, as its users know it.
    pub fn name(self) -> &'static str {
        match self {
            Service::O2 => "O2 Cloud",
            Service::Movistar => "Movistar Cloud",
        }
    }

    /// How the app's shorter texts name it («O2 no acepta…»): O2, as they
    /// always have, for O2 Cloud; Movistar Cloud by its whole name
    /// («Movistar» alone is the company). As the front's `serviceShort`.
    pub fn short(self) -> &'static str {
        match self {
            Service::O2 => "O2",
            Service::Movistar => "Movistar Cloud",
        }
    }

    /// The website and its API.
    pub fn base_url(self) -> &'static str {
        match self {
            Service::O2 => "https://cloud.o2online.es",
            Service::Movistar => "https://micloud.movistar.es",
        }
    }

    /// Whether `url` is one of this service's own HTTPS links.
    pub fn owns_url(self, url: &str) -> bool {
        url.strip_prefix(self.base_url())
            .is_some_and(|rest| rest.starts_with('/'))
    }

    /// The host that sets the session's cookies at the end of the login.
    fn host(self) -> &'static str {
        match self {
            Service::O2 => "cloud.o2online.es",
            Service::Movistar => "micloud.movistar.es",
        }
    }

    /// The domain of that host. A cookie set for the whole domain reaches
    /// the host too; one set by another of its hosts (Telefónica's login page
    /// for the service, `t3.…`) is that host's, not the service's.
    fn domain(self) -> &'static str {
        match self {
            Service::O2 => "o2online.es",
            Service::Movistar => "movistar.es",
        }
    }

    /// Where the web login starts, for a new web device ID (`web-…`).
    pub fn authorize_url(self, device_id: &str) -> String {
        format!(
            "{}/sapi/oauth/pkce/authorize?platform=web&deviceid={device_id}",
            self.base_url()
        )
    }

    /// Where the service sends the browser when the login fails.
    pub fn login_error_url(self) -> &'static str {
        match self {
            Service::O2 => "https://cloud.o2online.es/ui/html/oauth.html",
            Service::Movistar => "https://micloud.movistar.es/ui/html/oauth.html",
        }
    }

    /// The CLI's login with the cookies of the app's login window (in the
    /// environment): for this service, whatever a `config.toml` or
    /// `O2CLOUD_SERVICE` says, since those cookies are only good there.
    pub fn login_args(self) -> Vec<String> {
        ["--service", self.id(), "login", "--json"]
            .map(String::from)
            .to_vec()
    }

    /// Of the cookies `(name, domain, value)` of the login window, the value
    /// of `name` this service's host set (its `/sapi/login/oauth` sets the
    /// session's there); only if the host has none of that name, one set for
    /// the whole domain (`o2online.es`, `movistar.es`). Never one of another
    /// host: Telefónica's login pages set a `JSESSIONID` too, on their own
    /// hosts (`t3.o2online.es`, `t3.movistar.es`, `apiseg.telefonica.es`),
    /// and the CLI must get the service's. One of the host's still empty is
    /// waited for (`None`: the window is polled again), not replaced by
    /// another's, as up to 1.0.1.
    ///
    /// O2 Cloud keeps exactly 1.0.1's fallback when its host has none: the
    /// first of that name set anywhere in `o2online.es`. The session's come
    /// from the host (as the CLI reads them), so it shouldn't matter, but
    /// O2's login is what every user does daily and it must not change
    /// untested; the stricter rule is for Movistar Cloud, which is new.
    pub fn cookie<'a>(
        self,
        cookies: impl IntoIterator<Item = (&'a str, Option<&'a str>, &'a str)>,
        name: &str,
    ) -> Option<String> {
        let named: Vec<(String, &str)> = cookies
            .into_iter()
            .filter(|(n, _, _)| *n == name)
            .filter_map(|(_, domain, value)| {
                Some((domain?.trim_start_matches('.').to_ascii_lowercase(), value))
            })
            .collect();
        let set_for = |domain: &str| -> Vec<&str> {
            named
                .iter()
                .filter(|(d, _)| d == domain)
                .map(|(_, value)| *value)
                .collect()
        };
        let host = set_for(self.host());
        if !host.is_empty() {
            return host
                .into_iter()
                .find(|value| !value.is_empty())
                .map(str::to_string);
        }
        match self {
            // As 1.0.1: the first set anywhere in the domain, if not empty.
            Service::O2 => named
                .iter()
                .find(|(d, _)| d == self.domain() || d.ends_with(&format!(".{}", self.domain())))
                .map(|(_, value)| *value)
                .filter(|value| !value.is_empty())
                .map(str::to_string),
            Service::Movistar => set_for(self.domain())
                .into_iter()
                .find(|value| !value.is_empty())
                .map(str::to_string),
        }
    }
}

/// The service of the session, as the last `status` said (O2 Cloud until
/// one says otherwise): for the backend's own words that name it (the root
/// of a move in parts, Música's root folder).
static CURRENT: AtomicU8 = AtomicU8::new(0);

pub fn set_current(service: Service) {
    let n = match service {
        Service::O2 => 0,
        Service::Movistar => 1,
    };
    CURRENT.store(n, Ordering::Relaxed);
}

pub fn current() -> Service {
    match CURRENT.load(Ordering::Relaxed) {
        1 => Service::Movistar,
        _ => Service::O2,
    }
}

/// The service the work running now is for (a queued job's: its words name
/// its own account), else the session's.
pub fn of_work() -> Service {
    crate::cli::run_service().unwrap_or_else(current)
}

/// Whether `url` is one of the services' own HTTPS links (signed links to
/// thumbnails, previews and songs): only those reach the page, and only
/// those hosts are in the CSP's `img-src` and `media-src`.
pub fn is_cloud_url(url: &str) -> bool {
    [Service::O2, Service::Movistar]
        .iter()
        .any(|s| s.owns_url(url))
        || is_test_url(url)
}

/// A link of the made-up O2 of `scripts/ios-sim`, whose address the CLI
/// takes from the same variable. Only in a debug build for the simulator
/// or for Android.
#[cfg(all(debug_assertions, any(target_os = "android", all(target_os = "ios", target_abi = "sim"))))]
fn is_test_url(url: &str) -> bool {
    std::env::var("O2CLOUD_TEST_SERVER")
        .is_ok_and(|server| !server.is_empty() && url.starts_with(&format!("{server}/")))
}

#[cfg(not(all(debug_assertions, any(target_os = "android", all(target_os = "ios", target_abi = "sim")))))]
fn is_test_url(_url: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_clis_word_for_each_service() {
        assert_eq!(Service::from_id("o2"), Some(Service::O2));
        assert_eq!(Service::from_id("movistar"), Some(Service::Movistar));
        assert_eq!(Service::from_id("Movistar"), None);
        assert_eq!(Service::from_id(""), None);
        for s in [Service::O2, Service::Movistar] {
            assert_eq!(Service::from_id(s.id()), Some(s));
        }
        assert_eq!(Service::default(), Service::O2);
        assert_eq!(Service::Movistar.name(), "Movistar Cloud");
        assert_eq!(
            serde_json::to_value(Service::Movistar).unwrap(),
            serde_json::json!("movistar")
        );
    }

    #[test]
    fn opens_each_services_own_login() {
        // As CLI 2.3.0's `Service::base_url`, `login_error_url` and
        // `O2Client::start_oauth_login` have them.
        assert_eq!(
            Service::O2.authorize_url("web-1"),
            "https://cloud.o2online.es/sapi/oauth/pkce/authorize?platform=web&deviceid=web-1"
        );
        assert_eq!(
            Service::Movistar.authorize_url("web-1"),
            "https://micloud.movistar.es/sapi/oauth/pkce/authorize?platform=web&deviceid=web-1"
        );
        assert_eq!(
            Service::Movistar.login_error_url(),
            "https://micloud.movistar.es/ui/html/oauth.html"
        );
        for s in [Service::O2, Service::Movistar] {
            assert!(s.login_error_url().starts_with(s.base_url()));
            assert!(s.authorize_url("x").starts_with(s.base_url()));
        }
    }

    #[test]
    fn tells_the_cli_the_service_at_the_login() {
        assert_eq!(
            Service::Movistar.login_args(),
            ["--service", "movistar", "login", "--json"]
        );
        assert_eq!(
            Service::O2.login_args(),
            ["--service", "o2", "login", "--json"]
        );
    }

    #[test]
    fn takes_the_session_cookies_of_the_services_own_host() {
        let cookies = [
            ("JSESSIONID", Some("apiseg.telefonica.es"), "apiseg"),
            ("JSESSIONID", Some(".t3.movistar.es"), "t3-movistar"),
            ("JSESSIONID", Some("micloud.movistar.es"), "micloud"),
            (
                "validationKey",
                Some(".micloud.movistar.es"),
                "key-movistar",
            ),
            ("JSESSIONID", Some("cloud.o2online.es"), "o2"),
            ("validationKey", Some("cloud.o2online.es"), "key-o2"),
        ];
        let m = |name| Service::Movistar.cookie(cookies, name);
        assert_eq!(m("JSESSIONID").as_deref(), Some("micloud"));
        assert_eq!(m("validationKey").as_deref(), Some("key-movistar"));
        let o = |name| Service::O2.cookie(cookies, name);
        assert_eq!(o("JSESSIONID").as_deref(), Some("o2"));
        assert_eq!(o("validationKey").as_deref(), Some("key-o2"));
        // Only another domain's: none. Of the domain, if not the host's.
        let only_other = [("JSESSIONID", Some("apiseg.telefonica.es"), "apiseg")];
        assert_eq!(Service::Movistar.cookie(only_other, "JSESSIONID"), None);
        let of_domain = [("JSESSIONID", Some(".movistar.es"), "domain")];
        assert_eq!(
            Service::Movistar.cookie(of_domain, "JSESSIONID").as_deref(),
            Some("domain")
        );
        assert_eq!(Service::O2.cookie(of_domain, "JSESSIONID"), None);
        // Never a lookalike, an empty value or one without a domain.
        let tricky = [
            ("JSESSIONID", Some("notmovistar.es"), "lookalike"),
            (
                "JSESSIONID",
                Some("micloud.movistar.es.evil.example"),
                "suffix",
            ),
            ("JSESSIONID", Some("micloud.movistar.es"), ""),
            ("JSESSIONID", None, "nodomain"),
        ];
        assert_eq!(Service::Movistar.cookie(tricky, "JSESSIONID"), None);
    }

    #[test]
    fn never_takes_the_login_pages_cookies() {
        for s in [Service::O2, Service::Movistar] {
            let host = s.host();
            let domain = s.domain();
            let t3 = format!("t3.{domain}");
            let dotted_t3 = format!(".t3.{domain}");
            let dotted_domain = format!(".{domain}");
            // Telefónica's pages only (the login going on): none, so the
            // window is polled again.
            let login_pages = [
                ("JSESSIONID", Some(t3.as_str()), "t3"),
                ("JSESSIONID", Some(dotted_t3.as_str()), "t3-dotted"),
                ("JSESSIONID", Some("apiseg.telefonica.es"), "apiseg"),
                ("JSESSIONID", Some(".apiseg.telefonica.es"), "apiseg-dotted"),
            ];
            // O2 keeps 1.0.1's fallback (anything in its domain, here the
            // login page's); Movistar takes none, and the window is polled
            // again.
            let expected = match s {
                Service::O2 => Some("t3"),
                Service::Movistar => None,
            };
            assert_eq!(s.cookie(login_pages, "JSESSIONID").as_deref(), expected, "{s:?}");
            // The host's, whatever else is there, with or without the dot.
            for host_domain in [host.to_string(), format!(".{host}")] {
                let cookies = [
                    ("JSESSIONID", Some(t3.as_str()), "t3"),
                    ("JSESSIONID", Some("apiseg.telefonica.es"), "apiseg"),
                    ("JSESSIONID", Some(dotted_domain.as_str()), "domain"),
                    ("JSESSIONID", Some(host_domain.as_str()), "host"),
                ];
                assert_eq!(s.cookie(cookies, "JSESSIONID").as_deref(), Some("host"));
            }
            // The whole domain's, when the host has none of that name; never
            // a page's of it.
            for set_for in [domain, dotted_domain.as_str()] {
                let cookies = [
                    ("JSESSIONID", Some(t3.as_str()), "t3"),
                    ("JSESSIONID", Some("apiseg.telefonica.es"), "apiseg"),
                    ("JSESSIONID", Some(set_for), "domain"),
                ];
                let expected = match s {
                    // 1.0.1: the first in the domain, in the order given.
                    Service::O2 => "t3",
                    Service::Movistar => "domain",
                };
                assert_eq!(s.cookie(cookies, "JSESSIONID").as_deref(), Some(expected));
            }
            // The host's still empty: waited for, as up to 1.0.1, not
            // replaced by the domain's nor the pages'.
            let empty_host = [
                ("JSESSIONID", Some(host), ""),
                ("JSESSIONID", Some(domain), "domain"),
                ("JSESSIONID", Some(t3.as_str()), "t3"),
                ("JSESSIONID", Some("apiseg.telefonica.es"), "apiseg"),
            ];
            assert_eq!(s.cookie(empty_host, "JSESSIONID"), None, "{s:?}");
            // A cookie of another name doesn't count as the host's.
            let other_name = [
                ("validationKey", Some(host), "key"),
                ("JSESSIONID", Some(domain), "domain"),
            ];
            assert_eq!(
                s.cookie(other_name, "JSESSIONID").as_deref(),
                Some("domain")
            );
        }
    }

    #[test]
    fn lets_only_the_services_links_through() {
        assert!(is_cloud_url(
            "https://cloud.o2online.es/sapi/download/picture?k=1"
        ));
        assert!(is_cloud_url(
            "https://micloud.movistar.es/sapi/download/picture?k=1"
        ));
        assert!(!is_cloud_url("http://cloud.o2online.es/x"));
        assert!(!is_cloud_url("https://micloud.movistar.es.evil.example/x"));
        assert!(!is_cloud_url(
            "https://evil.example/https://cloud.o2online.es/"
        ));
        assert!(!is_cloud_url("https://cloud.o2online.es"));
    }
}
