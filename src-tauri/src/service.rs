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
//! own (the mobile-app login, `--oauth-client-id`, is O2 Cloud's only, and
//! the app doesn't use it).
//!
//! The CLI is told the service once, at the login (`--service`); the
//! session remembers it, and every later run uses it with no flag (the
//! CLI's `service::adopt`), so no other command passes it.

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

    /// The website and its API.
    pub fn base_url(self) -> &'static str {
        match self {
            Service::O2 => "https://cloud.o2online.es",
            Service::Movistar => "https://micloud.movistar.es",
        }
    }

    /// The host that sets the session's cookies at the end of the login.
    fn host(self) -> &'static str {
        match self {
            Service::O2 => "cloud.o2online.es",
            Service::Movistar => "micloud.movistar.es",
        }
    }

    /// The domain of that host, whose other pages (Telefónica's login page
    /// for the service, `t3.…`) may set cookies of the same names.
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
    /// of `name` this service's host set; failing that, one of its domain's.
    /// Telefónica's login pages on other domains (`apiseg.telefonica.es`)
    /// set a `JSESSIONID` too, and the CLI must get the service's.
    pub fn cookie<'a>(
        self,
        cookies: impl IntoIterator<Item = (&'a str, Option<&'a str>, &'a str)>,
        name: &str,
    ) -> Option<String> {
        let named: Vec<(&str, &str)> = cookies
            .into_iter()
            .filter(|(n, _, value)| *n == name && !value.is_empty())
            .filter_map(|(_, domain, value)| Some((domain?.trim_start_matches('.'), value)))
            .collect();
        let host = self.host();
        let domain = self.domain();
        named
            .iter()
            .find(|(d, _)| d.eq_ignore_ascii_case(host))
            .or_else(|| {
                named.iter().find(|(d, _)| {
                    let d = d.to_ascii_lowercase();
                    d == domain || d.ends_with(&format!(".{domain}"))
                })
            })
            .map(|(_, value)| value.to_string())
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

/// Whether `url` is one of the services' own HTTPS links (signed links to
/// thumbnails, previews and songs): only those reach the page, and only
/// those hosts are in the CSP's `img-src` and `media-src`.
pub fn is_cloud_url(url: &str) -> bool {
    [Service::O2, Service::Movistar]
        .iter()
        .any(|s| url.starts_with(&format!("{}/", s.base_url())))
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
