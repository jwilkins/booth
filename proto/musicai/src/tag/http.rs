//! Shared HTTP plumbing for the metadata services.
//!
//! Both AcoustID and MusicBrainz publish rate limits and both ask for a
//! User-Agent that identifies the application and gives them a way to get in
//! touch. MusicBrainz in particular will start returning 503 and eventually
//! block clients that ignore either rule, so the limiter here is not a
//! politeness nicety — it is what keeps the service usable.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use anyhow::{bail, Context, Result};

/// When each host was last called, shared across every client in the process.
///
/// The limit belongs to the remote service, not to any one client object, so
/// tracking it per instance would let a caller sail past it just by
/// constructing a second client — which is exactly what happened the first
/// time these clients were tested. Keying on the host makes that impossible.
static LAST_REQUEST: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());

/// Until when each host asked to be left alone, shared for the same reason.
///
/// Several lookups can be under way at once, and a service that turns one
/// away with a `Retry-After` means the program, not that request: without
/// this the others would go on asking while the one it answered waited.
static HELD_UNTIL: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());

/// How many times to retry a request the service asked us to back off from.
const MAX_RETRIES: u32 = 3;

/// Identifies this application to the services, per MusicBrainz' requirement
/// that the agent name a real application and a contact address.
pub fn user_agent() -> String {
    format!(
        "{}/{} ( https://github.com/jwilkins/booth )",
        env!("CARGO_PKG_NAME"),
        env!("CARGO_PKG_VERSION")
    )
}

/// A rate-limited HTTP client for one service.
pub struct Http {
    agent: ureq::Agent,
    user_agent: String,
    min_interval: Duration,
}

impl Http {
    /// Build a client that issues at most one request per `min_interval`.
    pub fn new(min_interval: Duration) -> Self {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            // Honour HTTPS_PROXY and friends, so this works behind a corporate
            // or sandboxed network the same way curl does.
            .proxy(ureq::Proxy::try_from_env())
            .timeout_global(Some(Duration::from_secs(30)))
            // Handle error statuses ourselves rather than letting ureq turn
            // them into errors that have already discarded the body. These
            // services put the useful part of the message in the body — an
            // AcoustID rejection is a bare "HTTP 400" without it.
            .http_status_as_error(false)
            .build()
            .into();

        Self { agent, user_agent: user_agent(), min_interval }
    }

    /// Block until enough time has passed since the last call to this host.
    fn throttle(&self, url: &str) {
        let host = host_of(url);
        loop {
            let wait = {
                let mut last_request = LAST_REQUEST.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                let held = HELD_UNTIL
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .get(&host)
                    .and_then(|until| until.checked_duration_since(now))
                    .filter(|left| !left.is_zero());
                match last_request.get(&host) {
                    _ if held.is_some() => held.unwrap_or_default(),
                    Some(last) if now.duration_since(*last) < self.min_interval => {
                        self.min_interval - now.duration_since(*last)
                    }
                    _ => {
                        last_request.insert(host, now);
                        return;
                    }
                }
            };
            // The lock is released before sleeping, so other threads waiting
            // on a different host are not held up by this one.
            std::thread::sleep(wait);
        }
    }

    /// Leave this host alone for `wait`, whoever in the program asks next.
    fn hold(&self, url: &str, wait: Duration) {
        let until = Instant::now() + wait;
        let mut held = HELD_UNTIL.lock().unwrap_or_else(|e| e.into_inner());
        let at = held.entry(host_of(url)).or_insert(until);
        *at = (*at).max(until);
    }

    /// GET a URL and parse the response as JSON.
    pub fn get_json(&self, url: &str) -> Result<serde_json::Value> {
        let body = self.get_string(url)?;
        serde_json::from_str(&body).with_context(|| format!("parsing the response from {url}"))
    }

    /// Issue a request, waiting out the rate limit and retrying with backoff
    /// when the service tells us to slow down.
    ///
    /// MusicBrainz answers with 503 rather than 429 when it wants a client to
    /// back off, and expects the client to wait and try again rather than
    /// treat it as a hard failure. Each wait is at least what the service's
    /// `Retry-After` asked for: see [`wait_before_retry`].
    fn with_retry(
        &self,
        url: &str,
        mut attempt: impl FnMut() -> Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    ) -> Result<ureq::http::Response<ureq::Body>> {
        let mut backoff = Duration::from_millis(500);
        let mut last = (0, String::new());

        for tried in 0..=MAX_RETRIES {
            self.throttle(url);
            let mut response =
                attempt().map_err(|e| anyhow::anyhow!("could not reach {url}: {e}"))?;

            let status = response.status().as_u16();
            if (200..300).contains(&status) {
                return Ok(response);
            }
            if is_backoff(status) {
                let asked = retry_after(
                    response.headers().get("retry-after").and_then(|value| value.to_str().ok()),
                );
                // Kept for the error, since what the service says is the only
                // way to tell one asking to be asked less often from one that
                // is down.
                last = (status, response.body_mut().read_to_string().unwrap_or_default());
                // Not after the last try, which nothing follows.
                if tried < MAX_RETRIES {
                    let Some(wait) = wait_before_retry(asked, backoff) else {
                        return Err(asked_to_wait(url, status, asked.unwrap_or_default(), &last.1));
                    };
                    // Waited out by the throttle, along with anybody else
                    // about to ask the same host.
                    self.hold(url, wait);
                    backoff *= 2;
                }
                continue;
            }
            return Err(status_error(url, status, &mut response));
        }

        Err(gave_up(url, last.0, &last.1))
    }

    /// GET a URL and return the body as text.
    pub fn get_string(&self, url: &str) -> Result<String> {
        let mut response = self.with_retry(url, || {
            self.agent
                .get(url)
                .header("User-Agent", &self.user_agent)
                .header("Accept", "application/json")
                .call()
        })?;
        response
            .body_mut()
            .read_to_string()
            .with_context(|| format!("reading the response body from {url}"))
    }

    /// GET a URL and return the raw bytes, for cover art.
    ///
    /// `max_bytes` caps what will be read, so a surprisingly large image
    /// cannot exhaust memory.
    pub fn get_bytes(&self, url: &str, max_bytes: usize) -> Result<Vec<u8>> {
        let mut response = self.with_retry(url, || {
            self.agent.get(url).header("User-Agent", &self.user_agent).call()
        })?;

        let bytes = response
            .body_mut()
            .with_config()
            .limit(max_bytes as u64)
            .read_to_vec()
            .with_context(|| format!("reading the response body from {url}"))?;
        Ok(bytes)
    }

    /// GET raw bytes, treating "not found" as an ordinary absence.
    ///
    /// Plenty of releases simply have no cover art, and that is not a failure
    /// worth aborting a run over.
    pub fn get_bytes_optional(&self, url: &str, max_bytes: usize) -> Result<Option<Vec<u8>>> {
        match self.get_bytes(url, max_bytes) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(e) if is_not_found(&e) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// POST form fields and parse the response as JSON.
    ///
    /// Fingerprints run to several kilobytes, which is past what many servers
    /// accept in a query string, so the AcoustID lookup goes in a body.
    pub fn post_form_json(&self, url: &str, fields: &[(&str, &str)]) -> Result<serde_json::Value> {
        let mut response = self.with_retry(url, || {
            self.agent
                .post(url)
                .header("User-Agent", &self.user_agent)
                .header("Accept", "application/json")
                .send_form(fields.iter().copied())
        })?;

        let body = response
            .body_mut()
            .read_to_string()
            .with_context(|| format!("reading the response body from {url}"))?;
        serde_json::from_str(&body).with_context(|| format!("parsing the response from {url}"))
    }
}

/// Marker put on 404 errors so callers can treat them as absence: what
/// [`status_error`] writes after the URL.
///
/// With the word before it, because the URL comes first in the same message
/// and a URL can hold `404` — in a port, or in a track called "Error 404" — but
/// not a space, which it carries as `%20`.
const NOT_FOUND_MARKER: &str = " returned HTTP 404";

/// Whether an error is a service saying it has nothing at that address,
/// which for a lookup is an answer rather than a failure.
pub fn is_not_found(error: &anyhow::Error) -> bool {
    error.to_string().contains(NOT_FOUND_MARKER)
}

/// Statuses that mean "try again later" rather than "this failed".
fn is_backoff(status: u16) -> bool {
    matches!(status, 429 | 503)
}

/// The longest a service can ask to be left alone and still be waited for
/// before the next try: a minute.
///
/// A batch asks one track at a time, so every second waited is a second every
/// track behind it waits too. A service asking for longer than this is not
/// retried at all, which honours what it asked as well as waiting would, and
/// leaves the caller to decide whether to come back.
const LONGEST_WAIT: Duration = Duration::from_secs(60);

/// What a `Retry-After` header asks for, where it gives a number of seconds.
///
/// The header may instead give a date, which none of these services sends:
/// that, or anything unreadable, is taken as nothing asked, and the backoff
/// alone decides.
fn retry_after(value: Option<&str>) -> Option<Duration> {
    let secs: f64 = value?.trim().parse().ok()?;
    (secs.is_finite() && secs >= 0.0).then(|| Duration::from_secs_f64(secs))
}

/// How long to wait before trying again, or `None` where the service asked
/// for longer than [`LONGEST_WAIT`].
///
/// At least what it asked, and at least the backoff, and then up to a third
/// longer again. LRCLIB's documentation, read on 6 November 2026, says a
/// client must wait at least `Retry-After` and should add up to 30% at random
/// "so that many clients throttled at the same moment do not retry in a
/// synchronized wave", and that one that does not may be banned for a while.
/// Retrying after half a second, which this did whatever the service said,
/// was a retry before a 503's `Retry-After: 1`.
fn wait_before_retry(asked: Option<Duration>, backoff: Duration) -> Option<Duration> {
    if asked.is_some_and(|asked| asked > LONGEST_WAIT) {
        return None;
    }
    let wait = asked.unwrap_or_default().max(backoff);
    Some(wait.mul_f64(1.0 + JITTER * spread()))
}

/// The most a wait is lengthened at random, as a fraction of it.
const JITTER: f64 = 0.3;

/// A number from 0 up to 1 that differs from one call to the next.
///
/// From the clock rather than a random number generator, which would be a
/// dependency for one number nobody needs to be unpredictable: two copies of
/// this program throttled in the same instant read different nanoseconds.
fn spread() -> f64 {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|since| since.subsec_nanos())
        .unwrap_or(0);
    f64::from(nanos % 1_000) / 1_000.0
}

/// What to say when a service asked to be left alone for longer than this
/// will wait: see [`LONGEST_WAIT`].
fn asked_to_wait(url: &str, status: u16, asked: Duration, body: &str) -> anyhow::Error {
    let secs = asked.as_secs();
    match service_message(body) {
        Some(message) => anyhow::anyhow!(
            "{url} answered HTTP {status} and asked not to be asked again for {secs} s: {message}"
        ),
        None => {
            anyhow::anyhow!(
                "{url} answered HTTP {status} and asked not to be asked again for {secs} s"
            )
        }
    }
}

/// Build an error for a failed status, keeping whatever the service said.
///
/// The status alone is close to useless for diagnosis: AcoustID answers a bad
/// key with HTTP 400 and puts "invalid API key" in the body, and reporting
/// only the 400 sends you looking for a malformed request instead.
fn status_error(
    url: &str,
    status: u16,
    response: &mut ureq::http::Response<ureq::Body>,
) -> anyhow::Error {
    let body = response.body_mut().read_to_string().unwrap_or_default();
    // Formatted so `is_not_found` can recognise a 404 downstream.
    match service_message(&body) {
        Some(message) => anyhow::anyhow!("{url} returned HTTP {status}: {message}"),
        None => anyhow::anyhow!("{url} returned HTTP {status}"),
    }
}

/// What to say when a service is still turning a request away after every
/// retry.
///
/// Not "still rate limiting us", which is what this said of every 503, and
/// not to raise the interval between requests, which nothing lets anybody
/// do. MusicBrainz answers 503 when it wants a client to slow down; LRCLIB
/// answers 503 when it is overloaded, which slowing down does not help. On 31
/// October 2026 it gave every lookup it had not cached that answer for over
/// ten minutes, a made-up song included, with `retry-after: 1` and the body
/// `{"message":"The server is busy, please retry in a moment",
/// "name":"ServerOverloaded","statusCode":503}`. What the service said tells
/// the two apart, so that is what is reported.
fn gave_up(url: &str, status: u16, body: &str) -> anyhow::Error {
    let tries = MAX_RETRIES + 1;
    match service_message(body) {
        Some(message) => {
            anyhow::anyhow!("{url} answered HTTP {status} {tries} times in a row: {message}")
        }
        None if status == 429 => anyhow::anyhow!(
            "{url} answered HTTP 429, too many requests, {tries} times in a row; try again later"
        ),
        None => anyhow::anyhow!(
            "{url} answered HTTP {status} {tries} times in a row, which is a service that is busy \
             or turning requests away; try again later"
        ),
    }
}

/// Pull a human-readable message out of a JSON error body.
///
/// AcoustID nests it as `{"error": {"message": ...}}`, MusicBrainz uses a
/// plain `{"error": "..."}`, and LRCLIB puts it at the top, beside a name for
/// it: `{"name": "ServerOverloaded", "message": "..."}`. All three are read.
fn service_message(body: &str) -> Option<String> {
    let value: serde_json::Value = serde_json::from_str(body).ok()?;
    let message = match value.get("error") {
        Some(error) => error.get("message").and_then(|m| m.as_str()).or_else(|| error.as_str()),
        None => value.get("message").and_then(|m| m.as_str()),
    }?;

    let message = message.trim();
    if message.is_empty() {
        None
    } else {
        Some(message.to_string())
    }
}

/// Host part of a URL, used as the rate-limiting key. Anything unparseable
/// falls back to the whole string, which is conservative: it just means that
/// URL gets its own bucket.
fn host_of(url: &str) -> String {
    url.split_once("://")
        .map(|(_, rest)| rest.split(['/', '?', '#']).next().unwrap_or(rest))
        .unwrap_or(url)
        .to_ascii_lowercase()
}

/// Read a JSON string field, treating an explicit null the same as absent.
pub fn string_field(value: &serde_json::Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(str::to_string)
}

/// Read a JSON integer field.
pub fn u32_field(value: &serde_json::Value, key: &str) -> Option<u32> {
    value.get(key)?.as_u64().and_then(|n| u32::try_from(n).ok())
}

/// Check a service response that reports failure in the body rather than the
/// status code, as AcoustID does.
pub fn check_status_field(response: &serde_json::Value, service: &str) -> Result<()> {
    match response.get("status").and_then(|s| s.as_str()) {
        Some("ok") => Ok(()),
        _ => {
            let message = response
                .get("error")
                .and_then(|e| e.get("message"))
                .and_then(|m| m.as_str())
                .unwrap_or("no error message");
            bail!("{service} rejected the request: {message}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn user_agent_names_the_app_and_a_contact() {
        let agent = user_agent();
        assert!(agent.starts_with("booth-cli/"), "{agent}");
        // MusicBrainz requires a contact URL or address in parentheses.
        assert!(agent.contains("( https://"), "{agent}");
    }

    #[test]
    fn throttle_spaces_requests_out() {
        let http = Http::new(Duration::from_millis(120));
        let url = "https://throttle-one.example/x";
        let start = Instant::now();
        http.throttle(url);
        http.throttle(url);
        http.throttle(url);
        // The first call is free; the next two each wait.
        assert!(
            start.elapsed() >= Duration::from_millis(240),
            "requests were not spaced out: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn throttle_is_shared_between_clients() {
        // The limit belongs to the service, so a second client must not get a
        // fresh allowance. This is the bug that made MusicBrainz return 503
        // when the live tests each built their own client.
        let url = "https://throttle-shared.example/x";
        Http::new(Duration::from_millis(150)).throttle(url);
        let start = Instant::now();
        Http::new(Duration::from_millis(150)).throttle(url);
        assert!(
            start.elapsed() >= Duration::from_millis(100),
            "a second client skipped the rate limit: {:?}",
            start.elapsed()
        );
    }

    #[test]
    fn a_host_that_asked_to_be_left_alone_is_left_alone_by_every_client() {
        let url = "https://throttle-held.example/x";
        Http::new(Duration::ZERO).hold(url, Duration::from_millis(150));
        let start = Instant::now();
        Http::new(Duration::ZERO).throttle(url);
        assert!(start.elapsed() >= Duration::from_millis(140), "{:?}", start.elapsed());
    }

    #[test]
    fn several_threads_sharing_a_client_still_ask_one_at_a_time_apart() {
        let http = Http::new(Duration::from_millis(50));
        let start = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..5 {
                scope.spawn(|| http.throttle("https://throttle-threads.example/x"));
            }
        });
        assert!(start.elapsed() >= Duration::from_millis(200), "{:?}", start.elapsed());
    }

    #[test]
    fn throttle_is_per_host() {
        // One slow service must not hold up requests to a different one.
        Http::new(Duration::from_secs(30)).throttle("https://throttle-a.example/x");
        let start = Instant::now();
        Http::new(Duration::from_secs(30)).throttle("https://throttle-b.example/y");
        assert!(start.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn extracts_the_host_from_a_url() {
        assert_eq!(host_of("https://musicbrainz.org/ws/2/recording/x?fmt=json"), "musicbrainz.org");
        assert_eq!(host_of("https://API.AcoustID.org/v2/lookup"), "api.acoustid.org");
        assert_eq!(host_of("https://coverartarchive.org"), "coverartarchive.org");
        // Anything unparseable still yields a usable key.
        assert_eq!(host_of("not a url"), "not a url");
    }

    #[test]
    fn recognises_backoff_statuses() {
        assert!(is_backoff(429));
        assert!(is_backoff(503));
        assert!(!is_backoff(404));
        assert!(!is_backoff(400));
    }

    #[test]
    fn recognises_a_not_found_error() {
        let err = anyhow::anyhow!("https://x.example/a returned HTTP 404");
        assert!(is_not_found(&err), "404 was not recognised: {err}");
        assert!(!is_not_found(&anyhow::anyhow!("https://x.example/a returned HTTP 500")));
    }

    #[test]
    fn a_404_in_the_address_is_not_a_service_saying_404() {
        // Seen in CI: a server on a port with 404 in it, answering 500.
        let port = anyhow::anyhow!("http://127.0.0.1:40412/api/get?x returned HTTP 500: boom");
        assert!(!is_not_found(&port), "{port}");
        let title =
            anyhow::anyhow!("https://lrclib.net/api/get?track_name=Error%20404 returned HTTP 503");
        assert!(!is_not_found(&title), "{title}");
        let refused = anyhow::anyhow!("could not reach https://x.example/a: host not found");
        assert!(!is_not_found(&refused), "a lookup that never got an answer is not a miss");
    }

    #[test]
    fn keeps_the_message_a_service_puts_in_its_error_body() {
        // AcoustID's shape. Losing this leaves you debugging a bare HTTP 400
        // when the real answer is that the key is wrong.
        let acoustid = r#"{"error": {"code": 4, "message": "invalid API key"}, "status": "error"}"#;
        assert_eq!(service_message(acoustid).as_deref(), Some("invalid API key"));

        // MusicBrainz's shape.
        let musicbrainz = r#"{"help": "...", "error": "Not Found"}"#;
        assert_eq!(service_message(musicbrainz).as_deref(), Some("Not Found"));

        // LRCLIB's.
        assert_eq!(
            service_message(LRCLIB_OVERLOADED).as_deref(),
            Some("The server is busy, please retry in a moment")
        );
    }

    /// LRCLIB's answer to a lookup while it is overloaded, as it gave it on 31
    /// October 2026.
    const LRCLIB_OVERLOADED: &str = r#"{"message":"The server is busy, please retry in a moment","name":"ServerOverloaded","statusCode":503}"#;

    #[test]
    fn an_overloaded_service_is_reported_in_its_own_words_rather_than_as_limiting_us() {
        let said = gave_up("https://lrclib.net/api/get?x", 503, LRCLIB_OVERLOADED).to_string();
        assert_eq!(
            said,
            "https://lrclib.net/api/get?x answered HTTP 503 4 times in a row: \
             The server is busy, please retry in a moment"
        );
        assert!(!said.contains("rate limiting") && !said.contains("interval"), "{said}");
    }

    #[test]
    fn a_service_asking_to_be_asked_less_often_says_so_in_its_own_words_too() {
        let musicbrainz = r#"{"error": "Your requests are exceeding the allowable rate limit."}"#;
        let said = gave_up("https://musicbrainz.org/ws/2/x", 503, musicbrainz).to_string();
        assert!(
            said.ends_with(": Your requests are exceeding the allowable rate limit."),
            "{said}"
        );
    }

    #[test]
    fn a_refusal_with_nothing_said_is_still_told_apart_by_its_status() {
        let busy = gave_up("https://x.example/a", 503, "<html>busy</html>").to_string();
        assert!(busy.contains("busy or turning requests away; try again later"), "{busy}");
        let limited = gave_up("https://x.example/a", 429, "").to_string();
        assert!(limited.contains("HTTP 429, too many requests"), "{limited}");
    }

    #[test]
    fn a_retry_after_in_seconds_is_read_and_a_date_or_nonsense_is_not() {
        assert_eq!(retry_after(Some("1")), Some(Duration::from_secs(1)));
        assert_eq!(retry_after(Some(" 30 ")), Some(Duration::from_secs(30)));
        assert_eq!(retry_after(Some("Fri, 06 Nov 2026 05:00:00 GMT")), None);
        assert_eq!(retry_after(Some("-4")), None);
        assert_eq!(retry_after(None), None);
    }

    #[test]
    fn a_retry_waits_at_least_what_the_service_asked_and_at_most_a_third_longer() {
        let half = Duration::from_millis(500);
        for _ in 0..50 {
            // LRCLIB's 503 says one second; the first backoff is half that.
            let wait = wait_before_retry(Some(Duration::from_secs(1)), half).unwrap();
            assert!(wait >= Duration::from_secs(1), "{wait:?}");
            assert!(wait <= Duration::from_millis(1_300), "{wait:?}");
            // Nothing asked, or less than the backoff: the backoff.
            let wait = wait_before_retry(None, Duration::from_secs(2)).unwrap();
            assert!(wait >= Duration::from_secs(2) && wait <= Duration::from_millis(2_600));
        }
    }

    #[test]
    fn a_service_asking_for_more_than_a_minute_is_not_retried_and_says_so() {
        assert_eq!(wait_before_retry(Some(Duration::from_secs(61)), Duration::ZERO), None);
        assert!(wait_before_retry(Some(LONGEST_WAIT), Duration::ZERO).is_some());
        let said = asked_to_wait(
            "https://lrclib.net/api/get?x",
            429,
            Duration::from_secs(600),
            r#"{"message":"Too many requests from this IP address.","name":"RateLimitExceeded","statusCode":429,"scope":"ip"}"#,
        )
        .to_string();
        assert_eq!(
            said,
            "https://lrclib.net/api/get?x answered HTTP 429 and asked not to be asked again for \
             600 s: Too many requests from this IP address."
        );
    }

    #[test]
    fn copes_with_error_bodies_it_cannot_read() {
        assert_eq!(service_message("<html>gateway timeout</html>"), None);
        assert_eq!(service_message(""), None);
        assert_eq!(service_message(r#"{"status": "ok"}"#), None);
        assert_eq!(service_message(r#"{"error": "   "}"#), None);
    }

    #[test]
    fn detects_a_failed_service_response() {
        let bad = serde_json::json!({
            "status": "error",
            "error": {"code": 4, "message": "invalid API key"}
        });
        let err = check_status_field(&bad, "AcoustID").unwrap_err();
        assert!(err.to_string().contains("invalid API key"), "{err}");

        let good = serde_json::json!({"status": "ok", "results": []});
        assert!(check_status_field(&good, "AcoustID").is_ok());
    }

    #[test]
    fn json_helpers_treat_null_as_absent() {
        let value = serde_json::json!({"a": "x", "b": null, "n": 7});
        assert_eq!(string_field(&value, "a"), Some("x".to_string()));
        assert_eq!(string_field(&value, "b"), None);
        assert_eq!(string_field(&value, "missing"), None);
        assert_eq!(u32_field(&value, "n"), Some(7));
        assert_eq!(u32_field(&value, "a"), None);
    }
}
