//! Zero-"SSO tax" authentication: Free OIDC (Google, Authentik, Keycloak, Pocket ID)
//! + separate GitHub OAuth2 + optional Bearer/Token auth. Zero OpenSSL C deps (rustls).

use axum::http::{HeaderMap, header};
use serde::Deserialize;
use serde_json::Value;
use uuid::Uuid;

#[derive(Clone, Default)]
pub struct AuthConfig {
    pub disable_auth: bool,
    pub api_token: Option<String>,
    pub public_url: String,
    pub github_client_id: Option<String>,
    pub github_client_secret: Option<String>,
    pub github_webhook_secret: Option<String>,
    pub oidc_issuer: Option<String>,
    pub oidc_client_id: Option<String>,
    pub oidc_client_secret: Option<String>,
}

impl AuthConfig {
    pub fn from_env() -> Self {
        let env_opt = |k: &str| {
            std::env::var(k)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
        };
        let disable_auth = matches!(
            env_opt("KVIKK_NO_AUTH").as_deref(),
            Some("1" | "true" | "TRUE" | "yes")
        );
        Self {
            disable_auth,
            api_token: env_opt("KVIKK_API_TOKEN"),
            public_url: env_opt("KVIKK_PUBLIC_URL")
                .unwrap_or_else(|| "http://127.0.0.1:8080".into())
                .trim_end_matches('/')
                .to_string(),
            github_client_id: env_opt("KVIKK_GITHUB_CLIENT_ID"),
            github_client_secret: env_opt("KVIKK_GITHUB_CLIENT_SECRET"),
            github_webhook_secret: env_opt("KVIKK_GITHUB_WEBHOOK_SECRET"),
            oidc_issuer: env_opt("KVIKK_OIDC_ISSUER").map(|s| s.trim_end_matches('/').to_string()),
            oidc_client_id: env_opt("KVIKK_OIDC_CLIENT_ID"),
            oidc_client_secret: env_opt("KVIKK_OIDC_CLIENT_SECRET"),
        }
    }

    pub fn github_enabled(&self) -> bool {
        self.github_client_id.is_some() && self.github_client_secret.is_some()
    }

    pub fn oidc_enabled(&self) -> bool {
        self.oidc_issuer.is_some()
            && self.oidc_client_id.is_some()
            && self.oidc_client_secret.is_some()
    }

    pub fn any_auth_enabled(&self) -> bool {
        !self.disable_auth
    }

    pub fn cookie_header(&self, name: &str, value: &str, max_age: i64) -> String {
        let secure = if self.public_url.starts_with("https://") {
            "; Secure"
        } else {
            ""
        };
        format!("{name}={value}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}")
    }
}

#[derive(Deserialize)]
pub struct OAuthCallbackQuery {
    pub code: String,
    pub state: String,
}

#[derive(Deserialize)]
pub struct OidcDiscovery {
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub userinfo_endpoint: String,
}

pub fn extract_cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    let prefix = format!("{name}=");
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    for part in raw.split(';') {
        if let Some(val) = part.trim().strip_prefix(&prefix)
            && !val.is_empty()
        {
            return Some(val.to_string());
        }
    }
    None
}

pub fn new_oauth_state() -> String {
    Uuid::new_v4().to_string()
}

pub async fn discover_oidc(issuer: &str) -> Result<OidcDiscovery, String> {
    let url = format!("{issuer}/.well-known/openid-configuration");
    let client = reqwest::Client::new();
    client
        .get(&url)
        .send()
        .await
        .map_err(|e| format!("OIDC discovery failed: {e}"))?
        .json::<OidcDiscovery>()
        .await
        .map_err(|e| format!("invalid OIDC discovery JSON: {e}"))
}

pub async fn exchange_github_code(
    cfg: &AuthConfig,
    code: &str,
) -> Result<(String, Option<String>, String), String> {
    let client_id = cfg
        .github_client_id
        .as_deref()
        .ok_or("GitHub OAuth not configured")?;
    let client_secret = cfg
        .github_client_secret
        .as_deref()
        .ok_or("GitHub OAuth not configured")?;
    let redirect_uri = format!("{}/api/auth/github/callback", cfg.public_url);

    let client = reqwest::Client::new();
    let token_res: Value = client
        .post("https://github.com/login/oauth/access_token")
        .header(header::ACCEPT, "application/json")
        .form(&[
            ("client_id", client_id),
            ("client_secret", client_secret),
            ("code", code),
            ("redirect_uri", redirect_uri.as_str()),
        ])
        .send()
        .await
        .map_err(|e| format!("GitHub token exchange failed: {e}"))?
        .json()
        .await
        .map_err(|e| format!("invalid GitHub token response: {e}"))?;

    let access_token = token_res
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or("GitHub did not return access_token")?;

    let user: Value = client
        .get("https://api.github.com/user")
        .header(header::USER_AGENT, "kvikk")
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("GitHub user fetch failed: {e}"))?
        .json()
        .await
        .map_err(|e| format!("invalid GitHub user response: {e}"))?;

    let sub = user
        .get("id")
        .and_then(Value::as_i64)
        .map(|n| n.to_string())
        .ok_or("GitHub user missing id")?;
    let email = user
        .get("email")
        .and_then(Value::as_str)
        .map(str::to_string);
    let name = user
        .get("name")
        .or_else(|| user.get("login"))
        .and_then(Value::as_str)
        .unwrap_or("github-user")
        .to_string();

    Ok((sub, email, name))
}

pub async fn exchange_oidc_code(
    cfg: &AuthConfig,
    code: &str,
) -> Result<(String, String, Option<String>, String), String> {
    let issuer = cfg.oidc_issuer.as_deref().ok_or("OIDC not configured")?;
    let client_id = cfg.oidc_client_id.as_deref().ok_or("OIDC not configured")?;
    let client_secret = cfg
        .oidc_client_secret
        .as_deref()
        .ok_or("OIDC not configured")?;
    let redirect_uri = format!("{}/api/auth/oidc/callback", cfg.public_url);

    let disc = discover_oidc(issuer).await?;
    let client = reqwest::Client::new();
    let token_res: Value = client
        .post(&disc.token_endpoint)
        .form(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", redirect_uri.as_str()),
            ("client_id", client_id),
            ("client_secret", client_secret),
        ])
        .send()
        .await
        .map_err(|e| format!("OIDC token exchange failed: {e}"))?
        .json()
        .await
        .map_err(|e| format!("invalid OIDC token response: {e}"))?;

    let access_token = token_res
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or("OIDC provider did not return access_token")?;

    let user: Value = client
        .get(&disc.userinfo_endpoint)
        .bearer_auth(access_token)
        .send()
        .await
        .map_err(|e| format!("OIDC userinfo failed: {e}"))?
        .json()
        .await
        .map_err(|e| format!("invalid OIDC userinfo JSON: {e}"))?;

    let sub = user
        .get("sub")
        .and_then(Value::as_str)
        .ok_or("OIDC userinfo missing sub")?
        .to_string();
    let email = user
        .get("email")
        .and_then(Value::as_str)
        .map(str::to_string);
    let name = user
        .get("name")
        .or_else(|| user.get("preferred_username"))
        .or_else(|| user.get("email"))
        .and_then(Value::as_str)
        .unwrap_or(&sub)
        .to_string();

    Ok((issuer.to_string(), sub, email, name))
}
