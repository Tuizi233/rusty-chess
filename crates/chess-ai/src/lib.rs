//! Chess opponent and move suggestion logic (Owner C).
//!
//! Provides a unified [`choose_move`] entry point supporting both offline random
//! legal move selection ([`AiMode::Local`]) and DeepSeek Chat Completions
//! ([`AiMode::DeepSeek`]) with strict UCI validation and automatic local fallback.

use std::collections::hash_map::RandomState;
use std::env;
use std::fmt;
use std::hash::BuildHasher;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

const DEFAULT_DEEPSEEK_ENDPOINT: &str = "https://api.deepseek.com/chat/completions";
const DEFAULT_DEEPSEEK_MODEL: &str = "deepseek-flash";
const DEFAULT_DEEPSEEK_TIMEOUT_MS: u64 = 8_000;

/// Snapshot input passed to the AI for a single move decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiRequest {
    /// Complete six-field FEN describing the current position.
    pub fen: String,
    /// Legal UCI moves from the same snapshot.
    pub legal_moves: Vec<String>,
}

/// Opponent selection mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiMode {
    /// Select a legal move locally with no network calls.
    Local,
    /// Request a move from DeepSeek, falling back locally on failure.
    DeepSeek,
}

impl fmt::Display for AiMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Local => f.write_str("Local"),
            Self::DeepSeek => f.write_str("DeepSeek"),
        }
    }
}

/// Origin of an [`AiDecision`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiSource {
    /// Chosen directly by the local opponent.
    Local,
    /// Chosen by the remote DeepSeek model.
    DeepSeek,
    /// Chosen locally after an online attempt failed or was unavailable.
    LocalFallback,
}

impl fmt::Display for AiSource {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Local => f.write_str("Local"),
            Self::DeepSeek => f.write_str("DeepSeek"),
            Self::LocalFallback => f.write_str("Local Fallback"),
        }
    }
}

/// Reason why the AI fell back to local move selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum FallbackReason {
    /// `DEEPSEEK_API_KEY` was not set.
    MissingApiKey,
    /// Online request timed out.
    Timeout,
    /// HTTP or service error returned by the remote endpoint.
    ServiceError(String),
    /// Model response could not be parsed as a single UCI move.
    InvalidFormat(String),
    /// Model response was syntactically valid UCI but not in `legal_moves`.
    IllegalCandidate(String),
}

impl fmt::Display for FallbackReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingApiKey => f.write_str("missing API key"),
            Self::Timeout => f.write_str("request timed out"),
            Self::ServiceError(msg) => write!(f, "service error: {msg}"),
            Self::InvalidFormat(msg) => write!(f, "invalid format: {msg}"),
            Self::IllegalCandidate(uci) => write!(f, "illegal candidate: {uci}"),
        }
    }
}

/// Move decision returned by [`choose_move`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiDecision {
    /// Chosen move in lowercase UCI notation.
    pub uci: String,
    /// Whether the move came from local selection, DeepSeek, or local fallback.
    pub source: AiSource,
    /// Present only when [`AiSource::LocalFallback`] was used.
    pub fallback_reason: Option<FallbackReason>,
    /// Raw model response text when an online call returned content.
    pub raw_response: Option<String>,
    /// Elapsed decision time in milliseconds.
    pub latency_ms: u64,
}

/// Errors returned when no AI decision can be produced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiError {
    /// The supplied `legal_moves` list was empty.
    NoLegalMoves,
}

impl fmt::Display for AiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoLegalMoves => f.write_str("no legal moves available"),
        }
    }
}

impl std::error::Error for AiError {}

/// Prompt variant used when querying an LLM opponent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PromptStyle {
    /// Provide both the six-field FEN and the complete legal UCI move list.
    FenAndLegalMoves,
    /// Provide only the six-field FEN (used in prompt comparison experiments).
    FenOnly,
}

/// Configuration for [`AiMode::DeepSeek`] requests.
#[derive(Clone, PartialEq, Eq)]
pub struct DeepSeekConfig {
    /// Optional API key read from `DEEPSEEK_API_KEY`.
    pub api_key: Option<String>,
    /// Chat completions endpoint URL.
    pub endpoint: String,
    /// Model identifier.
    pub model: String,
    /// End-to-end HTTP request timeout.
    pub timeout: Duration,
    /// Prompt layout sent to the model.
    pub prompt_style: PromptStyle,
}

impl fmt::Debug for DeepSeekConfig {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DeepSeekConfig")
            .field("api_key", &self.api_key.as_ref().map(|_| "[redacted]"))
            .field("model", &self.model)
            .field("timeout", &self.timeout)
            .field("prompt_style", &self.prompt_style)
            .finish_non_exhaustive()
    }
}

impl Default for DeepSeekConfig {
    fn default() -> Self {
        Self {
            api_key: None,
            endpoint: DEFAULT_DEEPSEEK_ENDPOINT.to_string(),
            model: DEFAULT_DEEPSEEK_MODEL.to_string(),
            timeout: Duration::from_millis(DEFAULT_DEEPSEEK_TIMEOUT_MS),
            prompt_style: PromptStyle::FenAndLegalMoves,
        }
    }
}

impl DeepSeekConfig {
    /// Load DeepSeek settings from environment variables.
    ///
    /// Reads `DEEPSEEK_API_KEY` (empty/whitespace treated as unset), plus optional
    /// `DEEPSEEK_API_URL`, `DEEPSEEK_MODEL`, and `DEEPSEEK_TIMEOUT_MS`.
    pub fn from_env() -> Self {
        let api_key = non_empty_env("DEEPSEEK_API_KEY");
        let endpoint =
            non_empty_env("DEEPSEEK_API_URL").unwrap_or_else(|| DEFAULT_DEEPSEEK_ENDPOINT.into());
        let model =
            non_empty_env("DEEPSEEK_MODEL").unwrap_or_else(|| DEFAULT_DEEPSEEK_MODEL.into());
        let timeout_ms = non_empty_env("DEEPSEEK_TIMEOUT_MS")
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&ms| ms > 0)
            .unwrap_or(DEFAULT_DEEPSEEK_TIMEOUT_MS);

        Self {
            api_key,
            endpoint,
            model,
            timeout: Duration::from_millis(timeout_ms),
            prompt_style: PromptStyle::FenAndLegalMoves,
        }
    }
}

fn non_empty_env(name: &str) -> Option<String> {
    env::var(name)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

/// Returns `true` when `DEEPSEEK_API_KEY` is present and non-empty.
pub fn has_deepseek_api_key() -> bool {
    DeepSeekConfig::from_env().api_key.is_some()
}

/// Build the `(system_prompt, user_prompt)` pair for a chess move request.
pub fn build_prompts(style: PromptStyle, request: &AiRequest) -> (String, String) {
    let system_prompt = "You are a chess opponent. Reply with exactly one legal move in \
lowercase UCI notation (for example: e7e5, e8g8, or a2a1q). Output only the move with no \
explanation, punctuation, or extra text."
        .to_string();

    let user_prompt = match style {
        PromptStyle::FenAndLegalMoves => format!(
            "Current FEN: {}\nLegal UCI moves: {}\nRespond with exactly one move from the legal list.",
            request.fen,
            request.legal_moves.join(" ")
        ),
        PromptStyle::FenOnly => format!(
            "Current FEN: {}\nRespond with exactly one legal move in lowercase UCI notation.",
            request.fen
        ),
    };

    (system_prompt, user_prompt)
}

/// Choose one legal UCI move using environment configuration.
///
/// Returns [`AiError::NoLegalMoves`] immediately if `request.legal_moves` is empty.
pub fn choose_move(mode: AiMode, request: &AiRequest) -> Result<AiDecision, AiError> {
    let config = DeepSeekConfig::from_env();
    choose_move_with_config(mode, request, &config)
}

/// Choose one legal UCI move using an explicit [`DeepSeekConfig`].
pub fn choose_move_with_config(
    mode: AiMode,
    request: &AiRequest,
    config: &DeepSeekConfig,
) -> Result<AiDecision, AiError> {
    choose_move_with_transport(mode, request, config, send_deepseek_request)
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum TransportError {
    Timeout,
    ServiceError(String),
}

fn choose_move_with_transport<F>(
    mode: AiMode,
    request: &AiRequest,
    config: &DeepSeekConfig,
    transport: F,
) -> Result<AiDecision, AiError>
where
    F: FnOnce(&DeepSeekConfig, &str, &str, &str) -> Result<String, TransportError>,
{
    if request.legal_moves.is_empty() {
        return Err(AiError::NoLegalMoves);
    }

    let start = Instant::now();

    match mode {
        AiMode::Local => {
            let uci = pick_local_move(&request.legal_moves);
            Ok(AiDecision {
                uci,
                source: AiSource::Local,
                fallback_reason: None,
                raw_response: None,
                latency_ms: start.elapsed().as_millis() as u64,
            })
        }
        AiMode::DeepSeek => {
            let Some(api_key) = config
                .api_key
                .as_deref()
                .map(str::trim)
                .filter(|k| !k.is_empty())
            else {
                return Ok(local_fallback(
                    &request.legal_moves,
                    FallbackReason::MissingApiKey,
                    None,
                    start,
                ));
            };

            let (system_prompt, user_prompt) = build_prompts(config.prompt_style, request);
            match transport(config, api_key, &system_prompt, &user_prompt) {
                Ok(raw) => {
                    let candidate = raw.trim();
                    if !is_valid_uci_format(candidate) {
                        return Ok(local_fallback(
                            &request.legal_moves,
                            FallbackReason::InvalidFormat(summarize_raw(&raw)),
                            Some(raw),
                            start,
                        ));
                    }

                    if !request.legal_moves.iter().any(|m| m == candidate) {
                        return Ok(local_fallback(
                            &request.legal_moves,
                            FallbackReason::IllegalCandidate(candidate.to_string()),
                            Some(raw),
                            start,
                        ));
                    }

                    Ok(AiDecision {
                        uci: candidate.to_string(),
                        source: AiSource::DeepSeek,
                        fallback_reason: None,
                        raw_response: Some(raw),
                        latency_ms: start.elapsed().as_millis() as u64,
                    })
                }
                Err(TransportError::Timeout) => Ok(local_fallback(
                    &request.legal_moves,
                    FallbackReason::Timeout,
                    None,
                    start,
                )),
                Err(TransportError::ServiceError(msg)) => Ok(local_fallback(
                    &request.legal_moves,
                    FallbackReason::ServiceError(msg),
                    None,
                    start,
                )),
            }
        }
    }
}

fn local_fallback(
    legal_moves: &[String],
    reason: FallbackReason,
    raw_response: Option<String>,
    start: Instant,
) -> AiDecision {
    AiDecision {
        uci: pick_local_move(legal_moves),
        source: AiSource::LocalFallback,
        fallback_reason: Some(reason),
        raw_response,
        latency_ms: start.elapsed().as_millis() as u64,
    }
}

fn pick_local_move(legal_moves: &[String]) -> String {
    let index = pick_local_index(legal_moves.len());
    legal_moves[index].clone()
}

fn is_valid_uci_format(candidate: &str) -> bool {
    let bytes = candidate.as_bytes();
    if bytes.len() != 4 && bytes.len() != 5 {
        return false;
    }
    let valid_files = (b'a'..=b'h').contains(&bytes[0]) && (b'a'..=b'h').contains(&bytes[2]);
    let valid_ranks = (b'1'..=b'8').contains(&bytes[1]) && (b'1'..=b'8').contains(&bytes[3]);
    let valid_promo = bytes.len() == 4 || matches!(bytes[4], b'q' | b'r' | b'b' | b'n');
    valid_files && valid_ranks && valid_promo
}

fn summarize_raw(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "empty response".to_string();
    }
    let mut summary: String = trimmed.chars().take(32).collect();
    if trimmed.chars().count() > 32 {
        summary.push_str("...");
    }
    summary
}

#[derive(Serialize)]
struct ThinkingConfig<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
}

#[derive(Serialize)]
struct ChatCompletionRequest<'a> {
    model: &'a str,
    messages: [ChatMessage<'a>; 2],
    temperature: f32,
    max_tokens: u32,
    thinking: ThinkingConfig<'a>,
}

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Deserialize)]
struct ChatCompletionResponse {
    #[serde(default)]
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatChoiceMessage,
}

#[derive(Deserialize)]
struct ChatChoiceMessage {
    content: Option<String>,
}

/// Exercise a real HTTP timeout on loopback only. Never use the player's credentials or endpoint.
pub fn simulate_timeout(request: &AiRequest) -> Result<AiDecision, AiError> {
    let config = DeepSeekConfig {
        api_key: Some("demo-timeout".into()),
        timeout: Duration::from_millis(40),
        ..Default::default()
    };
    choose_move_with_transport(AiMode::DeepSeek, request, &config, |cfg, key, sys, user| {
        // Keeping the listening socket open without accepting is enough to stall the response.
        let listener = std::net::TcpListener::bind("127.0.0.1:0")
            .map_err(|e| TransportError::ServiceError(format!("demo listener: {e}")))?;
        let addr = listener
            .local_addr()
            .map_err(|e| TransportError::ServiceError(e.to_string()))?;
        let local = DeepSeekConfig {
            endpoint: format!("http://{addr}/chat/completions"),
            ..cfg.clone()
        };
        send_deepseek_request(&local, key, sys, user)
    })
}

fn http_error(err: reqwest::Error) -> TransportError {
    if err.is_timeout() {
        TransportError::Timeout
    } else {
        TransportError::ServiceError(err.without_url().to_string())
    }
}

fn send_deepseek_request(
    config: &DeepSeekConfig,
    api_key: &str,
    system_prompt: &str,
    user_prompt: &str,
) -> Result<String, TransportError> {
    let mut builder = reqwest::blocking::Client::builder().timeout(config.timeout);
    if config.endpoint.starts_with("http://127.0.0.1:") {
        builder = builder.no_proxy();
    }
    let client = builder.build().map_err(http_error)?;

    let payload = ChatCompletionRequest {
        model: &config.model,
        messages: [
            ChatMessage {
                role: "system",
                content: system_prompt,
            },
            ChatMessage {
                role: "user",
                content: user_prompt,
            },
        ],
        temperature: 0.0,
        max_tokens: 16,
        thinking: ThinkingConfig { kind: "disabled" },
    };

    let response = client
        .post(&config.endpoint)
        .bearer_auth(api_key)
        .json(&payload)
        .send()
        .map_err(http_error)?;

    if !response.status().is_success() {
        return Err(TransportError::ServiceError(format!(
            "HTTP {}",
            response.status().as_u16()
        )));
    }

    let bytes = response.bytes().map_err(http_error)?;
    let parsed: ChatCompletionResponse = serde_json::from_slice(&bytes)
        .map_err(|err| TransportError::ServiceError(format!("invalid JSON body: {err}")))?;

    let content = parsed
        .choices
        .into_iter()
        .next()
        .and_then(|choice| choice.message.content)
        .unwrap_or_default();

    Ok(content)
}

/// Zero-dependency pseudo-random index picker over `0..len`.
///
/// Uses [`RandomState`] hashing of wall-clock nanos plus a monotonic atomic counter,
/// followed by SplitMix64 mixing so rapid consecutive calls distribute evenly.
fn pick_local_index(len: usize) -> usize {
    debug_assert!(len > 0);
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0_u64, |d| d.as_nanos() as u64);
    let seq = COUNTER.fetch_add(1, Ordering::Relaxed);
    let seed = RandomState::new().hash_one((nanos, seq));

    // SplitMix64 finalizer for uniform bit dispersion.
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;

    (z as usize) % len
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_request_after_e2e4() -> AiRequest {
        AiRequest {
            fen: "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1".to_string(),
            legal_moves: vec![
                "a7a6".to_string(),
                "c7c5".to_string(),
                "e7e5".to_string(),
                "g8f6".to_string(),
                "b8c6".to_string(),
            ],
        }
    }

    fn single_move_request() -> AiRequest {
        AiRequest {
            fen: "rnbqkbnr/pppppppp/8/8/4P3/8/PPPP1PPP/RNBQKBNR b KQkq e3 0 1".to_string(),
            legal_moves: vec!["e7e5".to_string()],
        }
    }

    fn test_config_with_key() -> DeepSeekConfig {
        DeepSeekConfig {
            api_key: Some("test-key".to_string()),
            ..DeepSeekConfig::default()
        }
    }

    #[test]
    fn empty_legal_moves_returns_error() {
        let request = AiRequest {
            fen: "7k/5Q2/6K1/8/8/8/8/8 b - - 0 1".to_string(),
            legal_moves: Vec::new(),
        };

        assert_eq!(
            choose_move(AiMode::Local, &request),
            Err(AiError::NoLegalMoves)
        );
        assert_eq!(
            choose_move_with_transport(
                AiMode::DeepSeek,
                &request,
                &test_config_with_key(),
                |_, _, _, _| panic!("transport must not run when legal_moves is empty"),
            ),
            Err(AiError::NoLegalMoves)
        );
    }

    #[test]
    fn single_legal_move_is_selected_deterministically() {
        let request = single_move_request();
        let decision = choose_move(AiMode::Local, &request).unwrap();
        assert_eq!(decision.uci, "e7e5");
        assert_eq!(decision.source, AiSource::Local);
        assert_eq!(decision.fallback_reason, None);
    }

    #[test]
    fn local_mode_selects_from_legal_moves() {
        let request = sample_request_after_e2e4();
        for _ in 0..20 {
            let decision = choose_move(AiMode::Local, &request).unwrap();
            assert_eq!(decision.source, AiSource::Local);
            assert_eq!(decision.fallback_reason, None);
            assert!(request.legal_moves.contains(&decision.uci));
        }
    }

    #[test]
    fn deepseek_valid_response_is_accepted_and_trimmed() {
        let request = sample_request_after_e2e4();
        let decision = choose_move_with_transport(
            AiMode::DeepSeek,
            &request,
            &test_config_with_key(),
            |_, _, _, _| Ok("  e7e5 \n".to_string()),
        )
        .unwrap();

        assert_eq!(decision.uci, "e7e5");
        assert_eq!(decision.source, AiSource::DeepSeek);
        assert_eq!(decision.fallback_reason, None);
        assert_eq!(decision.raw_response.as_deref(), Some("  e7e5 \n"));
    }

    #[test]
    fn deepseek_missing_key_falls_back_locally() {
        let request = single_move_request();
        let config = DeepSeekConfig {
            api_key: None,
            ..DeepSeekConfig::default()
        };
        let decision =
            choose_move_with_transport(AiMode::DeepSeek, &request, &config, |_, _, _, _| {
                panic!("transport must not run without key")
            })
            .unwrap();

        assert_eq!(decision.uci, "e7e5");
        assert_eq!(decision.source, AiSource::LocalFallback);
        assert_eq!(
            decision.fallback_reason,
            Some(FallbackReason::MissingApiKey)
        );
    }

    #[test]
    fn deepseek_timeout_falls_back_locally() {
        let request = single_move_request();
        let decision = choose_move_with_transport(
            AiMode::DeepSeek,
            &request,
            &test_config_with_key(),
            |_, _, _, _| Err(TransportError::Timeout),
        )
        .unwrap();

        assert_eq!(decision.uci, "e7e5");
        assert_eq!(decision.source, AiSource::LocalFallback);
        assert_eq!(decision.fallback_reason, Some(FallbackReason::Timeout));
    }

    #[test]
    fn deepseek_http_error_falls_back_locally() {
        let request = sample_request_after_e2e4();
        let decision = choose_move_with_transport(
            AiMode::DeepSeek,
            &request,
            &test_config_with_key(),
            |_, _, _, _| Err(TransportError::ServiceError("HTTP 500".to_string())),
        )
        .unwrap();

        assert!(request.legal_moves.contains(&decision.uci));
        assert_eq!(decision.source, AiSource::LocalFallback);
        assert_eq!(
            decision.fallback_reason,
            Some(FallbackReason::ServiceError("HTTP 500".to_string()))
        );
    }

    #[test]
    fn deepseek_invalid_format_falls_back_locally() {
        let request = single_move_request();
        for raw in ["", "e7e5 c7c5", "Play e7e5", "E7E5"] {
            let decision = choose_move_with_transport(
                AiMode::DeepSeek,
                &request,
                &test_config_with_key(),
                |_, _, _, _| Ok(raw.to_string()),
            )
            .unwrap();

            assert_eq!(decision.uci, "e7e5");
            assert_eq!(decision.source, AiSource::LocalFallback);
            assert!(matches!(
                decision.fallback_reason,
                Some(FallbackReason::InvalidFormat(_))
            ));
            assert_eq!(decision.raw_response.as_deref(), Some(raw));
        }
    }

    #[test]
    fn deepseek_illegal_candidate_falls_back_locally() {
        let request = single_move_request();
        let decision = choose_move_with_transport(
            AiMode::DeepSeek,
            &request,
            &test_config_with_key(),
            |_, _, _, _| Ok("e7e6".to_string()),
        )
        .unwrap();

        assert_eq!(decision.uci, "e7e5");
        assert_eq!(decision.source, AiSource::LocalFallback);
        assert_eq!(
            decision.fallback_reason,
            Some(FallbackReason::IllegalCandidate("e7e6".to_string()))
        );
        assert_eq!(decision.raw_response.as_deref(), Some("e7e6"));
    }

    #[test]
    fn deepseek_default_model_and_payload_disable_thinking() {
        let config = DeepSeekConfig::default();
        assert_eq!(config.model, "deepseek-flash");

        let payload = ChatCompletionRequest {
            model: &config.model,
            messages: [
                ChatMessage {
                    role: "system",
                    content: "sys",
                },
                ChatMessage {
                    role: "user",
                    content: "usr",
                },
            ],
            temperature: 0.0,
            max_tokens: 16,
            thinking: ThinkingConfig { kind: "disabled" },
        };
        let json = serde_json::to_string(&payload).unwrap();
        assert!(json.contains("\"model\":\"deepseek-flash\""));
        assert!(json.contains("\"thinking\":{\"type\":\"disabled\"}"));
    }

    #[test]
    #[ignore = "requires live DEEPSEEK_API_KEY and network access"]
    fn live_deepseek_e2e() {
        let request = sample_request_after_e2e4();
        let decision = choose_move(AiMode::DeepSeek, &request).unwrap();
        assert_eq!(decision.source, AiSource::DeepSeek);
        assert_eq!(decision.fallback_reason, None);
        assert!(request.legal_moves.contains(&decision.uci));
    }

    #[test]
    fn debug_does_not_print_credentials_or_endpoint() {
        let cfg = DeepSeekConfig {
            api_key: Some("private-token".into()),
            endpoint: "https://example.invalid/?key=secret".into(),
            ..Default::default()
        };
        let message = format!("{cfg:?}");
        assert!(!message.contains("private-token") && !message.contains("secret"));
    }

    #[test]
    #[ignore = "requires loopback networking, no API key"]
    fn timeout_before_headers_and_during_body() {
        use std::io::{Read, Write};
        let request = single_move_request();
        let demo = simulate_timeout(&request).unwrap();
        assert_eq!(demo.fallback_reason, Some(FallbackReason::Timeout));
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let cfg = DeepSeekConfig {
            endpoint: format!("http://{}/test", listener.local_addr().unwrap()),
            timeout: Duration::from_millis(500),
            ..test_config_with_key()
        };
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut buf = [0; 4096];
            assert!(socket.read(&mut buf).unwrap() > 0);
            socket
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{")
                .unwrap();
            std::thread::sleep(Duration::from_millis(850));
        });
        let result = choose_move_with_config(AiMode::DeepSeek, &request, &cfg).unwrap();
        assert_eq!(result.fallback_reason, Some(FallbackReason::Timeout));
        server.join().unwrap();
    }
}
