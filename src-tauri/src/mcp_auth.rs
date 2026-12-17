//! Signing in to remote MCP servers (OAuth 2.1 as the MCP specification asks): a server that answers
//! 401 is discovered (protected resource + authorization server metadata), the app registers itself,
//! the user signs in in the browser (PKCE, the answer comes back to a port on 127.0.0.1) and the
//! tokens are kept in the system's credential store.
//!
//! Tokens belong to the server's address: they are never sent anywhere else, and another address
//! means signing in again.

use crate::cancel::CancelToken;
use crate::sync::LockExt;
use base64::Engine;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use url::Url;

/// Discovery, registration and token requests.
const TIMEOUT: Duration = Duration::from_secs(20);
/// How long the app waits for the user to finish in the browser.
const LOGIN_TIMEOUT: Duration = Duration::from_secs(600);
/// A token this close to its end is refreshed first.
const REFRESH_BEFORE_MS: i64 = 60_000;
/// Characters in one credential-store entry (Windows allows 2560 bytes of UTF-16).
const PART_CHARS: usize = 1_200;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Tokens {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    /// `None` = the server did not say.
    #[serde(default)]
    expires_at_ms: Option<i64>,
    token_endpoint: String,
    client: Client,
    resource: String,
}

/// The app as registered with the authorization server.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Client {
    id: String,
    #[serde(default)]
    secret: Option<String>,
    /// The secret goes in the `Authorization` header instead of the form.
    #[serde(default)]
    basic: bool,
}

/// What a 401 said about signing in.
#[derive(Debug, Clone, Default, PartialEq)]
struct Challenge {
    metadata: Option<String>,
    scope: Option<String>,
}

/// Tokens by server address; `None` = looked for, not there.
static TOKENS: LazyLock<Mutex<HashMap<String, Option<Tokens>>>> = LazyLock::new(Mutex::default);
/// Servers that refused the app until the user signs in.
static REFUSED: LazyLock<Mutex<HashMap<String, Challenge>>> = LazyLock::new(Mutex::default);
/// One refresh at a time: a refresh token often works only once.
static REFRESHING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The server's last answer was "sign in".
pub fn needs_login(url: &str) -> bool {
    REFUSED.lock_ok().contains_key(url.trim())
}

pub fn signed_in(url: &str) -> bool {
    tokens(url).is_some()
}

/// The token for the server, refreshed when it is about to end.
pub async fn bearer(url: &str) -> Option<String> {
    let t = tokens(url)?;
    if t.expires_at_ms.is_none_or(|at| at > now_ms() + REFRESH_BEFORE_MS) {
        return Some(t.access_token);
    }
    refresh(url, &t.access_token).await
}

/// The server answered 401 to a request sent with `used`: another token to try once, if any.
pub async fn rejected(url: &str, header: Option<&str>, used: Option<&str>) -> Option<String> {
    let fresh = match used {
        Some(used) => refresh(url, used).await,
        None => None,
    };
    if fresh.is_none() {
        REFUSED.lock_ok().insert(url.trim().to_string(), challenge(header.unwrap_or_default()));
    }
    fresh
}

/// A request got through.
pub fn accepted(url: &str) {
    REFUSED.lock_ok().remove(url.trim());
}

/// Signs out: the tokens are gone from memory and from the credential store.
pub fn forget(url: &str) {
    let url = url.trim();
    TOKENS.lock_ok().insert(url.to_string(), None);
    REFUSED.lock_ok().remove(url);
    store::save(url, None);
}

fn tokens(url: &str) -> Option<Tokens> {
    let url = url.trim();
    if let Some(known) = TOKENS.lock_ok().get(url) {
        return known.clone();
    }
    let saved: Option<Tokens> = store::load(url).and_then(|text| serde_json::from_str(&text).ok());
    TOKENS.lock_ok().insert(url.to_string(), saved.clone());
    saved
}

fn keep(url: &str, tokens: &Tokens) {
    let url = url.trim();
    TOKENS.lock_ok().insert(url.to_string(), Some(tokens.clone()));
    REFUSED.lock_ok().remove(url);
    store::save(url, serde_json::to_string(tokens).ok().as_deref());
}

/// A new token in place of `used`; `None` = the user has to sign in again.
async fn refresh(url: &str, used: &str) -> Option<String> {
    let _one = REFRESHING.lock().await;
    let t = tokens(url)?;
    if t.access_token != used {
        return Some(t.access_token); // refreshed by another request meanwhile
    }
    let refresh_token = t.refresh_token.clone()?;
    let form =
        [("grant_type", "refresh_token"), ("refresh_token", refresh_token.as_str()), ("resource", t.resource.as_str())];
    match ask_token(&t.token_endpoint, &t.client, &form).await {
        Ok(answer) => {
            let next = Tokens { refresh_token: answer.refresh_token.or(Some(refresh_token)), ..t }
                .with(answer.access_token, answer.expires_in);
            keep(url, &next);
            Some(next.access_token)
        }
        Err(e) => {
            log::warn!("MCP sign-in: token not refreshed: {e}");
            None
        }
    }
}

impl Tokens {
    fn with(mut self, access_token: String, expires_in: Option<i64>) -> Self {
        self.access_token = access_token;
        self.expires_at_ms = expires_in.map(|s| now_ms() + s.saturating_mul(1000));
        self
    }
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<i64>,
}

async fn ask_token(endpoint: &str, client: &Client, form: &[(&str, &str)]) -> Result<TokenAnswer, String> {
    let mut form: Vec<(&str, &str)> = form.to_vec();
    let mut req = http()?.post(endpoint).header("Accept", "application/json");
    match &client.secret {
        Some(secret) if client.basic => req = req.basic_auth(&client.id, Some(secret)),
        Some(secret) => form.extend([("client_id", client.id.as_str()), ("client_secret", secret.as_str())]),
        None => form.push(("client_id", client.id.as_str())),
    }
    let res = req.form(&form).send().await.map_err(|e| tr!("mcp.connection-error", e))?;
    serde_json::from_value(json_of(res).await?).map_err(|e| tr!("mcp.login-bad-answer", e))
}

/// The answer's JSON; an OAuth error as its text (never the request, which holds secrets).
async fn json_of(res: reqwest::Response) -> Result<Value, String> {
    let status = res.status();
    let body: Value = serde_json::from_str(&res.text().await.unwrap_or_default()).unwrap_or_default();
    if status.is_success() && body["error"].is_null() {
        return Ok(body);
    }
    let said = body["error_description"].as_str().or(body["error"].as_str()).unwrap_or_default();
    Err(format!("HTTP {} {}", status.as_u16(), said.chars().take(200).collect::<String>()).trim().to_string())
}

fn http() -> Result<reqwest::Client, String> {
    reqwest::ClientBuilder::new()
        .no_proxy()
        .connect_timeout(crate::client::CONNECT_TIMEOUT)
        .timeout(TIMEOUT)
        .build()
        .map_err(|e| e.to_string())
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// `WWW-Authenticate: Bearer resource_metadata="…", scope="…"`.
fn challenge(header: &str) -> Challenge {
    let field = |name: &str| {
        let re = regex::Regex::new(&format!(r#"(?i)\b{name}\s*=\s*(?:"([^"]*)"|([^\s,]+))"#)).ok()?;
        let found = re.captures(header)?;
        found.get(1).or(found.get(2)).map(|m| m.as_str().to_string()).filter(|v| !v.is_empty())
    };
    Challenge { metadata: field("resource_metadata"), scope: field("scope") }
}

/// Addresses that may see secrets: HTTPS, or this computer.
fn safe(url: &str) -> Result<Url, String> {
    let parsed = Url::parse(url).map_err(|_| tr!("mcp.bad-url", url))?;
    let here = match parsed.host() {
        Some(url::Host::Domain(d)) => d == "localhost",
        Some(url::Host::Ipv4(ip)) => ip.is_loopback(),
        Some(url::Host::Ipv6(ip)) => ip.is_loopback(),
        None => false,
    };
    match parsed.scheme() {
        "https" => Ok(parsed),
        "http" if here => Ok(parsed),
        _ => Err(tr!("mcp.login-not-https", url)),
    }
}

/// Everything needed to sign in to one server.
struct Plan {
    authorize: Url,
    token: String,
    register: Option<String>,
    resource: String,
    scope: Option<String>,
}

async fn get_json(http: &reqwest::Client, url: Url) -> Option<Value> {
    let res = http.get(url).header("Accept", "application/json").send().await.ok()?;
    json_of(res).await.ok().filter(Value::is_object)
}

/// `/.well-known/<name><path>` of an address (the path goes after the name, RFC 8414).
fn well_known(base: &Url, name: &str, with_path: bool) -> Url {
    let path = if with_path { base.path().trim_end_matches('/') } else { "" };
    let mut url = base.clone();
    url.set_query(None);
    url.set_fragment(None);
    url.set_path(&format!("/.well-known/{name}{path}"));
    url
}

async fn discover(url: &str, server: &Url) -> Result<Plan, String> {
    let http = http()?;
    let said = REFUSED.lock_ok().get(url.trim()).cloned().unwrap_or_default();
    let mut places: Vec<Url> = said.metadata.iter().filter_map(|m| safe(m).ok()).collect();
    places.extend([true, false].map(|path| well_known(server, "oauth-protected-resource", path)));
    let mut about = Value::Null;
    for place in places {
        if let Some(found) = get_json(&http, place).await {
            about = found;
            break;
        }
    }
    let resource = match about["resource"].as_str().map(Url::parse) {
        // Metadata of another server would make the app hand this one's token to a stranger.
        Some(Ok(r)) if r.origin() == server.origin() => r.to_string(),
        Some(_) => return Err(tr!("mcp.login-other-resource")),
        None => server.to_string(),
    };
    let scope = said.scope.or_else(|| {
        let all = about["scopes_supported"].as_array()?;
        let words: Vec<&str> = all.iter().filter_map(Value::as_str).collect();
        (!words.is_empty()).then(|| words.join(" "))
    });

    let issuer = match about["authorization_servers"][0].as_str() {
        Some(issuer) => safe(issuer)?,
        None => safe(server.as_str())?,
    };
    let mut openid = issuer.clone();
    openid.set_path(&format!("{}/.well-known/openid-configuration", issuer.path().trim_end_matches('/')));
    let mut meta = Value::Null;
    for place in [
        well_known(&issuer, "oauth-authorization-server", true),
        well_known(&issuer, "openid-configuration", true),
        openid,
        well_known(&issuer, "oauth-authorization-server", false),
    ] {
        if let Some(found) = get_json(&http, place).await.filter(|m| m["token_endpoint"].is_string()) {
            meta = found;
            break;
        }
    }
    if meta.is_null() && about.is_null() {
        return Err(tr!("mcp.login-unsupported"));
    }
    let methods = meta["code_challenge_methods_supported"].as_array();
    if methods.is_some_and(|all| !all.iter().any(|m| m == "S256")) {
        return Err(tr!("mcp.login-unsupported"));
    }
    let endpoint = |name: &str| meta[name].as_str().map(|u| safe(u).map(String::from)).transpose();
    let missing = || tr!("mcp.login-unsupported");
    Ok(Plan {
        authorize: safe(&endpoint("authorization_endpoint")?.ok_or_else(missing)?)?,
        token: endpoint("token_endpoint")?.ok_or_else(missing)?,
        register: endpoint("registration_endpoint")?,
        resource,
        scope,
    })
}

async fn register(plan: &Plan, redirect: &str) -> Result<Client, String> {
    let endpoint = plan.register.as_deref().ok_or_else(|| tr!("mcp.login-no-registration"))?;
    let mut about = json!({
        "client_name": "lLLM Desktop",
        "redirect_uris": [redirect],
        "grant_types": ["authorization_code", "refresh_token"],
        "response_types": ["code"],
        "token_endpoint_auth_method": "none",
    });
    if let Some(scope) = &plan.scope {
        about["scope"] = json!(scope);
    }
    let res = http()?.post(endpoint).json(&about).send().await.map_err(|e| tr!("mcp.connection-error", e))?;
    let answer = json_of(res).await.map_err(|e| tr!("mcp.login-not-registered", e))?;
    Ok(Client {
        id: answer["client_id"].as_str().ok_or_else(|| tr!("mcp.login-bad-answer", e = "client_id"))?.to_string(),
        secret: answer["client_secret"].as_str().filter(|s| !s.is_empty()).map(str::to_string),
        basic: answer["token_endpoint_auth_method"] == "client_secret_basic",
    })
}

/// 64 random characters (two v4 UUIDs come from the system's random generator).
fn random() -> String {
    format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple())
}

/// Signs in: `open` shows the authorization page in the browser.
pub async fn login(url: &str, open: impl Fn(&str) -> Result<(), String>, cancel: &CancelToken) -> Result<(), String> {
    let work = async {
        let server = safe(url.trim())?;
        let plan = discover(url, &server).await?;
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?;
        let port = listener.local_addr().map_err(|e| e.to_string())?.port();
        let redirect = format!("http://127.0.0.1:{port}/callback");
        let client = register(&plan, &redirect).await?;

        let (verifier, state) = (random(), random());
        let hash = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut page = plan.authorize.clone();
        page.query_pairs_mut()
            .append_pair("response_type", "code")
            .append_pair("client_id", &client.id)
            .append_pair("redirect_uri", &redirect)
            .append_pair("code_challenge", &hash)
            .append_pair("code_challenge_method", "S256")
            .append_pair("state", &state)
            .append_pair("resource", &plan.resource);
        if let Some(scope) = &plan.scope {
            page.query_pairs_mut().append_pair("scope", scope);
        }
        open(page.as_str())?;

        let code = tokio::time::timeout(LOGIN_TIMEOUT, wait_for_code(listener, &state))
            .await
            .map_err(|_| tr!("mcp.login-timeout"))??;
        let form = [
            ("grant_type", "authorization_code"),
            ("code", code.as_str()),
            ("redirect_uri", redirect.as_str()),
            ("code_verifier", verifier.as_str()),
            ("resource", plan.resource.as_str()),
        ];
        let answer = ask_token(&plan.token, &client, &form).await.map_err(|e| tr!("mcp.login-refused", e))?;
        let tokens = Tokens {
            access_token: String::new(),
            refresh_token: answer.refresh_token,
            expires_at_ms: None,
            token_endpoint: plan.token,
            client,
            resource: plan.resource,
        };
        keep(url, &tokens.with(answer.access_token, answer.expires_in));
        Ok(())
    };
    tokio::select! {
        biased;
        _ = cancel.cancelled() => Err(tr!("mcp.login-cancelled")),
        done = work => done,
    }
}

/// Waits for the browser to come back with the code. Anything else that knocks on the port
/// (a wrong `state`, another path) is turned away and the waiting goes on.
async fn wait_for_code(listener: tokio::net::TcpListener, state: &str) -> Result<String, String> {
    let (tx, mut rx) = tokio::sync::mpsc::channel::<Result<String, String>>(1);
    loop {
        tokio::select! {
            Some(answer) = rx.recv() => return answer,
            socket = listener.accept() => {
                let Ok((socket, _)) = socket else { continue };
                // Browsers open spare connections: each is read on its own.
                let (tx, state) = (tx.clone(), state.to_string());
                tokio::spawn(async move {
                    let answer = tokio::time::timeout(Duration::from_secs(10), callback(socket, &state)).await;
                    if let Ok(Some(answer)) = answer {
                        let _ = tx.send(answer).await;
                    }
                });
            }
        }
    }
}

/// One request to the local port; `None` = not the answer the app waits for.
async fn callback(mut socket: tokio::net::TcpStream, state: &str) -> Option<Result<String, String>> {
    let mut head = Vec::new();
    let mut buf = [0u8; 2048];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") && head.len() < 16_384 {
        match socket.read(&mut buf).await {
            Ok(n) if n > 0 => head.extend_from_slice(&buf[..n]),
            _ => return None,
        }
    }
    let head = String::from_utf8_lossy(&head);
    let target = head.lines().next()?.strip_prefix("GET ")?.split(' ').next()?.to_string();
    let answer = answer_in(&target, state);
    let (status, text) = match &answer {
        Some(Ok(_)) => ("200 OK", tr!("mcp.login-page-done")),
        Some(Err(_)) => ("200 OK", tr!("mcp.login-page-failed")),
        None => ("404 Not Found", String::new()),
    };
    let page = format!(
        "<!doctype html><meta charset=\"utf-8\"><title>lLLM</title>\
         <body style=\"font:16px system-ui;margin:15vh auto;max-width:28em;text-align:center\"><p>{text}</p>"
    );
    let reply = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\n\
         Connection: close\r\nReferrer-Policy: no-referrer\r\n\r\n{page}",
        page.len()
    );
    let _ = socket.write_all(reply.as_bytes()).await;
    let _ = socket.shutdown().await;
    answer
}

/// The code (or the refusal) in the address the browser was sent back to.
fn answer_in(target: &str, state: &str) -> Option<Result<String, String>> {
    let url = Url::parse("http://127.0.0.1").ok()?.join(target).ok()?;
    if url.path() != "/callback" {
        return None;
    }
    let query: HashMap<String, String> = url.query_pairs().into_owned().collect();
    if query.get("state").map(String::as_str) != Some(state) {
        return None;
    }
    if let Some(code) = query.get("code") {
        return Some(Ok(code.clone()));
    }
    let error = query.get("error_description").or(query.get("error"))?;
    Some(Err(tr!("mcp.login-refused", e = error.chars().take(200).collect::<String>())))
}

/// The credential store: long tokens are cut into parts (Windows limits one entry).
mod store {
    use super::*;

    fn entry(url: &str, part: usize) -> String {
        let hash: String = Sha256::digest(url.as_bytes()).iter().take(12).map(|b| format!("{b:02x}")).collect();
        format!("mcp-login:{}:{hash}:{part}", crate::config::data_dir().display())
    }

    #[cfg(not(test))]
    fn read(name: &str) -> Option<String> {
        use crate::secret::SecretStore;
        crate::secret::KeyringSecret::new(name).get().ok().flatten()
    }

    #[cfg(not(test))]
    fn write(name: &str, value: &str) -> Result<(), String> {
        use crate::secret::SecretStore;
        crate::secret::KeyringSecret::new(name).set(value)
    }

    // Tests never touch the real credential store.
    #[cfg(test)]
    static FAKE: LazyLock<Mutex<HashMap<String, String>>> = LazyLock::new(Mutex::default);
    #[cfg(test)]
    fn read(name: &str) -> Option<String> {
        FAKE.lock_ok().get(name).cloned()
    }
    #[cfg(test)]
    fn write(name: &str, value: &str) -> Result<(), String> {
        assert!(value.encode_utf16().count() <= 1_280, "Windows refuses longer ones");
        match value {
            "" => FAKE.lock_ok().remove(name),
            v => FAKE.lock_ok().insert(name.into(), v.into()),
        };
        Ok(())
    }

    /// The first part starts with the number of parts: `3|…`.
    pub fn load(url: &str) -> Option<String> {
        let first = read(&entry(url, 0))?;
        let (count, start) = first.split_once('|')?;
        let mut text = start.to_string();
        for part in 1..count.parse().ok()? {
            text.push_str(&read(&entry(url, part))?);
        }
        Some(text)
    }

    pub fn save(url: &str, text: Option<&str>) {
        let old = read(&entry(url, 0)).and_then(|f| f.split_once('|')?.0.parse().ok()).unwrap_or(0usize);
        let chars: Vec<char> = text.unwrap_or_default().chars().collect();
        let mut parts: Vec<String> = chars.chunks(PART_CHARS).map(|c| c.iter().collect()).collect();
        let count = parts.len();
        if let Some(first) = parts.first_mut() {
            *first = format!("{count}|{first}");
        }
        for part in 0..count.max(old) {
            if let Err(e) = write(&entry(url, part), parts.get(part).map_or("", String::as_str)) {
                // The tokens still work until the app closes.
                log::warn!("MCP sign-in: the credential store refused the token: {e}");
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::McpServer;
    use crate::mcp_client::McpClient;
    use wiremock::matchers::{body_string_contains, header, method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    #[test]
    fn a_refusal_names_the_metadata_and_the_scope() {
        let c = challenge(r#"Bearer error="invalid_token", resource_metadata="https://a.pl/x", scope="read write""#);
        assert_eq!(c.metadata.as_deref(), Some("https://a.pl/x"));
        assert_eq!(c.scope.as_deref(), Some("read write"));
        assert_eq!(challenge("Basic realm=x"), Challenge::default());
    }

    #[test]
    fn secrets_go_only_over_https_or_to_this_computer() {
        for ok in ["https://mcp.example.com/x", "http://127.0.0.1:80/x", "http://localhost/x", "http://[::1]/"] {
            assert!(safe(ok).is_ok(), "{ok}");
        }
        for bad in ["http://mcp.example.com/", "http://192.168.0.5/", "file:///c:/x", "javascript:alert(1)", "x"] {
            assert!(safe(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn only_the_answer_with_our_state_counts() {
        assert_eq!(answer_in("/callback?code=abc&state=s1", "s1"), Some(Ok("abc".into())));
        assert_eq!(answer_in("/callback?code=zly&state=inny", "s1"), None);
        assert_eq!(answer_in("/favicon.ico", "s1"), None);
        let refused = answer_in("/callback?error=access_denied&state=s1", "s1").unwrap().unwrap_err();
        assert!(refused.contains("access_denied"));
    }

    #[test]
    fn a_long_token_is_kept_in_parts_and_removed_with_all_of_them() {
        let long = "ą".repeat(PART_CHARS * 2 + 5);
        store::save("https://dlugi", Some(&long));
        assert_eq!(store::load("https://dlugi").as_deref(), Some(long.as_str()));
        store::save("https://dlugi", Some("krótki"));
        assert_eq!(store::load("https://dlugi").as_deref(), Some("krótki"));
        store::save("https://dlugi", None);
        assert_eq!(store::load("https://dlugi"), None);
    }

    /// An MCP server behind a login, with its own authorization server.
    async fn guarded() -> (MockServer, McpServer) {
        let srv = MockServer::start().await;
        let base = srv.uri();
        Mock::given(method("GET"))
            .and(path("/.well-known/oauth-protected-resource/mcp"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "resource": format!("{base}/mcp"), "authorization_servers": [format!("{base}/auth")],
                "scopes_supported": ["narzedzia"]
            })))
            .mount(&srv)
            .await;
        Mock::given(method("GET"))
            .and(path("/.well-known/oauth-authorization-server/auth"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "authorization_endpoint": format!("{base}/auth/authorize"),
                "token_endpoint": format!("{base}/auth/token"),
                "registration_endpoint": format!("{base}/auth/register"),
                "code_challenge_methods_supported": ["S256"]
            })))
            .mount(&srv)
            .await;
        Mock::given(method("POST"))
            .and(path("/auth/register"))
            .respond_with(ResponseTemplate::new(201).set_body_json(json!({ "client_id": "lllm-1" })))
            .mount(&srv)
            .await;
        Mock::given(method("POST"))
            .and(path("/auth/token"))
            .and(body_string_contains("grant_type=authorization_code"))
            .and(body_string_contains("code=kod-1"))
            .and(body_string_contains("client_id=lllm-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "access_token": "stary", "refresh_token": "odnow-1", "expires_in": 3600
            })))
            .mount(&srv)
            .await;
        Mock::given(method("POST"))
            .and(path("/auth/token"))
            .and(body_string_contains("grant_type=refresh_token"))
            .and(body_string_contains("refresh_token=odnow-1"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "access_token": "nowy", "expires_in": 3600 })),
            )
            .expect(0..=1)
            .mount(&srv)
            .await;
        for token in ["Bearer stary", "Bearer nowy"] {
            Mock::given(method("POST"))
                .and(path("/mcp"))
                .and(header("authorization", token))
                .respond_with(|req: &wiremock::Request| {
                    let msg: Value = serde_json::from_slice(&req.body).unwrap();
                    let tools = json!({ "tools": [{ "name": "szukaj" }] });
                    ResponseTemplate::new(200)
                        .set_body_json(json!({ "jsonrpc": "2.0", "id": msg["id"], "result": tools }))
                })
                .mount(&srv)
                .await;
        }
        Mock::given(method("POST")).and(path("/mcp")).respond_with(ResponseTemplate::new(401)).mount(&srv).await;
        let server = McpServer {
            name: "firmowy".into(),
            transport: "http".into(),
            url: format!("{base}/mcp"),
            ..Default::default()
        };
        (srv, server)
    }

    /// The browser: goes straight back with a code (a stranger knocks with a wrong state first).
    fn browser(page: &str) -> Result<(), String> {
        let page = Url::parse(page).unwrap();
        let q: HashMap<String, String> = page.query_pairs().into_owned().collect();
        assert_eq!((q["code_challenge_method"].as_str(), q["code_challenge"].len()), ("S256", 43));
        assert_eq!(q["scope"], "narzedzia");
        assert!(q["resource"].ends_with("/mcp"));
        tokio::spawn(async move {
            for state in ["obcy", q["state"].as_str()] {
                let url = format!("{}?code=kod-1&state={state}", q["redirect_uri"]);
                reqwest::get(url).await.unwrap();
            }
        });
        Ok(())
    }

    #[tokio::test]
    async fn a_guarded_server_works_after_signing_in_and_stops_after_signing_out() {
        let (_srv, server) = guarded().await;
        let refused = McpClient::connect(&server).await.err().unwrap();
        assert!(refused.contains(&tr!("mcp.needs-login")), "{refused}");
        assert!(needs_login(&server.url) && !signed_in(&server.url));

        login(&server.url, browser, &CancelToken::default()).await.unwrap();
        assert!(signed_in(&server.url) && !needs_login(&server.url));
        let client = McpClient::connect(&server).await.unwrap();
        assert_eq!(client.list_tools().await.unwrap()[0].name, "szukaj");

        // The token is about to end: the next request refreshes it first.
        let old = tokens(&server.url).unwrap();
        keep(&server.url, &Tokens { expires_at_ms: Some(now_ms()), ..old });
        assert_eq!(bearer(&server.url).await.as_deref(), Some("nowy"));
        assert_eq!(tokens(&server.url).unwrap().refresh_token.as_deref(), Some("odnow-1"), "kept");

        forget(&server.url);
        assert!(!signed_in(&server.url));
        assert!(McpClient::connect(&server).await.is_err());
    }

    #[tokio::test]
    async fn a_login_can_be_given_up_and_a_server_without_oauth_says_so() {
        let (_srv, server) = guarded().await;
        let cancel = CancelToken::default();
        let stop = cancel.clone();
        let given_up = login(
            &server.url,
            move |_| {
                stop.cancel();
                Ok(())
            },
            &cancel,
        );
        assert_eq!(given_up.await, Err(tr!("mcp.login-cancelled")));

        let plain = MockServer::start().await;
        let url = format!("{}/mcp", plain.uri());
        let refused = login(&url, |_| Ok(()), &CancelToken::default()).await;
        assert_eq!(refused, Err(tr!("mcp.login-unsupported")));
    }

    #[tokio::test]
    async fn metadata_of_another_server_is_refused() {
        let srv = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/.well-known/oauth-protected-resource/mcp"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "resource": "https://obcy.example/mcp" })))
            .mount(&srv)
            .await;
        let refused = login(&format!("{}/mcp", srv.uri()), |_| Ok(()), &CancelToken::default()).await;
        assert_eq!(refused, Err(tr!("mcp.login-other-resource")));
    }
}
