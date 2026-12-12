//! Browser sign-in and token refresh behind one interface per provider.

use std::future::Future;
use std::pin::Pin;

use alcedo_core::{OAuthProvider, OAuthTokens, Result};

use crate::google::GoogleFlow;
use crate::microsoft::MicrosoftFlow;
use crate::{OAuthConfig, ProviderOAuthConfig};

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Opens the provider's authorization page in the user's browser.
pub type OpenAuthUrl = Box<dyn FnOnce(String) + Send>;

/// How one provider signs a mail account in and renews its tokens.
pub trait OAuthFlow: Send + Sync {
    /// This provider's client from `config`, or a message saying what to configure.
    fn client_config(
        &self,
        config: &OAuthConfig,
    ) -> std::result::Result<ProviderOAuthConfig, String>;

    /// Run the browser sign-in for mail access.
    fn sign_in<'a>(
        &'a self,
        config: &'a ProviderOAuthConfig,
        open_auth_url: OpenAuthUrl,
    ) -> BoxFuture<'a, Result<OAuthTokens>>;

    /// Exchange a refresh token for new tokens.
    fn refresh<'a>(
        &'a self,
        config: &'a ProviderOAuthConfig,
        refresh_token: &'a str,
    ) -> BoxFuture<'a, Result<OAuthTokens>>;
}

/// The sign-in flow for `provider`.
pub fn oauth_flow(provider: OAuthProvider) -> &'static dyn OAuthFlow {
    match provider {
        OAuthProvider::Google => &GoogleFlow,
        OAuthProvider::Microsoft => &MicrosoftFlow,
    }
}

/// The provider's authorization endpoint: the page a browser sign-in opens.
pub fn authorization_endpoint(provider: OAuthProvider) -> &'static str {
    match provider {
        OAuthProvider::Google => crate::google::GOOGLE_AUTH_URL,
        OAuthProvider::Microsoft => crate::microsoft::MICROSOFT_AUTH_URL,
    }
}

/// `url` as the browser should get it, when it is `provider`'s own sign-in
/// page: `https`, the endpoint's host on the default port, no user name or
/// password, the endpoint's path and no fragment (the query is the flow's).
/// It comes back as parsed, so the browser reads the address that was
/// checked. Anything else is `None`.
pub fn sign_in_page(provider: OAuthProvider, url: &str) -> Option<String> {
    let endpoint = url::Url::parse(authorization_endpoint(provider)).ok()?;
    let page = url::Url::parse(url).ok()?;
    let is_own_page = page.scheme() == "https"
        && page.username().is_empty()
        && page.password().is_none()
        && page.host_str() == endpoint.host_str()
        && page.port().is_none()
        && page.path() == endpoint.path()
        && page.fragment().is_none();
    is_own_page.then(|| page.into())
}

/// Message for a provider with no client configured.
pub(crate) fn missing_client_message(provider_name: &str) -> String {
    format!(
        "Add {provider_name} client_id to {}",
        crate::oauth_config_path_display()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn client(secret: Option<&str>) -> ProviderOAuthConfig {
        ProviderOAuthConfig {
            client_id: "id".into(),
            client_secret: secret.map(str::to_string),
        }
    }

    #[test]
    fn missing_clients_say_which_provider_to_configure() {
        let config = OAuthConfig::default();
        let google = oauth_flow(OAuthProvider::Google).client_config(&config);
        let microsoft = oauth_flow(OAuthProvider::Microsoft).client_config(&config);
        assert!(google.expect_err("google").contains("Add Google client_id"));
        assert!(
            microsoft
                .expect_err("microsoft")
                .contains("Add Microsoft client_id")
        );
    }

    #[test]
    fn google_client_requires_a_secret() {
        let config = OAuthConfig {
            google: Some(client(None)),
            microsoft: None,
        };
        let message = oauth_flow(OAuthProvider::Google)
            .client_config(&config)
            .expect_err("secret required");
        assert!(message.contains("client_secret"), "{message}");
    }

    #[test]
    fn microsoft_client_needs_no_secret() {
        let config = OAuthConfig {
            google: None,
            microsoft: Some(client(None)),
        };
        let found = oauth_flow(OAuthProvider::Microsoft)
            .client_config(&config)
            .expect("public client");
        assert_eq!(found.client_id, "id");
    }

    const PROVIDERS: [OAuthProvider; 2] = [OAuthProvider::Google, OAuthProvider::Microsoft];

    /// The address the provider's flow builds, without binding a listener.
    fn page_the_flow_builds(provider: OAuthProvider) -> String {
        let client = crate::build_oauth_client::<oauth2::basic::BasicTokenResponse>(
            &client(Some("secret")),
            authorization_endpoint(provider),
            "https://token.invalid/token",
            oauth2::RedirectUrl::new("http://127.0.0.1:49152/".into()).unwrap(),
        )
        .unwrap();
        let (challenge, _verifier) = crate::pkce::new_pkce_pair();
        let (url, _state) = client
            .authorize_url(oauth2::CsrfToken::new_random)
            .add_scope(oauth2::Scope::new("https://mail.google.com/".into()))
            .set_pkce_challenge(challenge)
            .url();
        url.to_string()
    }

    #[test]
    fn each_providers_own_sign_in_page_may_open_as_the_flow_builds_it() {
        for provider in PROVIDERS {
            let page = page_the_flow_builds(provider);
            assert_eq!(
                sign_in_page(provider, &page),
                Some(page.clone()),
                "{provider:?}"
            );
        }
    }

    #[test]
    fn the_page_comes_back_as_parsed() {
        let page = "https://LOGIN.microsoftonline.com:443/common/oauth2/v2.0/authorize?state=a";
        assert_eq!(
            sign_in_page(OAuthProvider::Microsoft, page).as_deref(),
            Some("https://login.microsoftonline.com/common/oauth2/v2.0/authorize?state=a")
        );
    }

    #[test]
    fn look_alike_and_disguised_addresses_never_open() {
        for provider in PROVIDERS {
            let endpoint = url::Url::parse(authorization_endpoint(provider)).unwrap();
            let host = endpoint.host_str().unwrap();
            let path = endpoint.path();
            for refused in [
                format!("http://{host}{path}"),
                format!("https://{host}.evil.example{path}"),
                format!("https://evil-{host}{path}"),
                format!("https://evil.example/{host}{path}"),
                format!("https://{host}@evil.example{path}"),
                format!("https://{host}:443@evil.example{path}"),
                format!("https://user@{host}{path}"),
                format!("https://user:password@{host}{path}"),
                format!("https://{host}:8443{path}"),
                format!("https://{host}.{path}"),
                format!("https://{host}\\@evil.example{path}"),
                format!("https://{host}/logout"),
                format!("https://{host}{path}/../../logout"),
                format!("https://{host}{path}#token"),
                format!("javascript://{host}{path}"),
                format!("file://{host}{path}"),
                "data:text/html,<p>sign in</p>".to_string(),
                "about:blank".to_string(),
                "not an address".to_string(),
                String::new(),
            ] {
                assert_eq!(
                    sign_in_page(provider, &refused),
                    None,
                    "{provider:?}: {refused}"
                );
            }
        }
    }

    #[test]
    fn one_providers_page_never_opens_for_the_other() {
        let google = page_the_flow_builds(OAuthProvider::Google);
        let microsoft = page_the_flow_builds(OAuthProvider::Microsoft);
        assert_eq!(sign_in_page(OAuthProvider::Microsoft, &google), None);
        assert_eq!(sign_in_page(OAuthProvider::Google, &microsoft), None);
    }
}
