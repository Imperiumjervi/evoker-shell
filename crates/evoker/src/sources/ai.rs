//! Zero-dependency HTTPS AI assistant request builders and response parsers
//! supporting OpenAI-compatible, Google Gemini, and Anthropic Claude APIs.

use std::time::Duration;

use evoker_core::config::{AiConfig, AiProvider};
use serde_json::{Value, json};

use crate::sources::http::{HttpError, HttpRequest};

/// Global timeout for remote LLM API completions.
pub const AI_HTTP_TIMEOUT: Duration = Duration::from_secs(30);

/// Maximum recent turns sent as context in each completion request.
const MAX_CONTEXT_MESSAGES: usize = 8;

/// Role of a message inside the AI assistant widget history.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AiRole {
    User,
    Assistant,
}

/// Single conversation turn inside `evoker:widget-ai`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiMessage {
    pub role: AiRole,
    pub text: String,
}

/// Resolves the API key from `[ai].api_key`, then `EVOKER_AI_API_KEY`, then the provider env var.
#[must_use]
pub fn resolve_api_key(cfg: &AiConfig) -> Option<String> {
    resolve_api_key_with(cfg, |var| std::env::var(var).ok())
}

/// Pure testable API key resolver accepting an environment lookup function.
#[must_use]
pub fn resolve_api_key_with<F>(cfg: &AiConfig, mut get_env: F) -> Option<String>
where
    F: FnMut(&str) -> Option<String>,
{
    let direct = cfg.api_key.trim();
    if !direct.is_empty() {
        return Some(direct.to_owned());
    }
    for var in ["EVOKER_AI_API_KEY", cfg.provider.env_var()] {
        if let Some(val) = get_env(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_owned());
            }
        }
    }
    None
}

/// Returns a safe masked representation of an API key for UI display (never leaks the secret).
#[must_use]
pub fn mask_api_key(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "(env / sin clave)".to_owned();
    }
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_owned();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}••••{suffix}")
}

/// Builds an HTTPS JSON POST [`HttpRequest`] for `cfg.provider`.
pub fn build_ai_http_request(
    id: u64,
    cfg: &AiConfig,
    api_key: &str,
    history: &[AiMessage],
) -> Result<HttpRequest, String> {
    let key = api_key.trim();
    if key.is_empty() {
        return Err("Configura [ai].api_key o EVOKER_AI_API_KEY".to_owned());
    }
    let model = cfg.effective_model();
    let base_url = cfg.effective_base_url().trim_end_matches('/');
    let system = cfg.system_prompt.trim();
    let recent = if history.len() > MAX_CONTEXT_MESSAGES {
        &history[history.len() - MAX_CONTEXT_MESSAGES..]
    } else {
        history
    };

    let (url, headers, payload) = match cfg.provider {
        AiProvider::OpenAi => {
            let url = if base_url.ends_with("/chat/completions") {
                base_url.to_owned()
            } else {
                format!("{base_url}/chat/completions")
            };
            let mut msgs = Vec::with_capacity(recent.len() + 1);
            if !system.is_empty() {
                msgs.push(json!({ "role": "system", "content": system }));
            }
            for msg in recent {
                let role = match msg.role {
                    AiRole::User => "user",
                    AiRole::Assistant => "assistant",
                };
                msgs.push(json!({ "role": role, "content": msg.text }));
            }
            let payload = json!({
                "model": model,
                "max_tokens": cfg.max_tokens,
                "messages": msgs,
            });
            (
                url,
                vec![("Authorization".to_owned(), format!("Bearer {key}"))],
                payload,
            )
        }
        AiProvider::Gemini => {
            let url = if base_url.contains(":generateContent") {
                base_url.to_owned()
            } else {
                format!("{base_url}/models/{model}:generateContent")
            };
            let contents: Vec<Value> = recent
                .iter()
                .map(|msg| {
                    let role = match msg.role {
                        AiRole::User => "user",
                        AiRole::Assistant => "model",
                    };
                    json!({
                        "role": role,
                        "parts": [{ "text": msg.text }],
                    })
                })
                .collect();
            let mut gen_cfg = json!({
                "maxOutputTokens": cfg.max_tokens,
            });
            // Disable default thinking budget on Gemini 2.5 Flash variants so internal thought
            // tokens do not exhaust `maxOutputTokens` and produce empty visible replies.
            let lower_model = model.to_ascii_lowercase();
            if lower_model.contains("2.5")
                && lower_model.contains("flash")
                && let Some(map) = gen_cfg.as_object_mut()
            {
                map.insert("thinkingConfig".to_owned(), json!({ "thinkingBudget": 0 }));
            }
            let mut body_obj = json!({
                "contents": contents,
                "generationConfig": gen_cfg,
            });
            if !system.is_empty()
                && let Some(map) = body_obj.as_object_mut()
            {
                map.insert(
                    "system_instruction".to_owned(),
                    json!({ "parts": [{ "text": system }] }),
                );
            }
            (
                url,
                vec![("x-goog-api-key".to_owned(), key.to_owned())],
                body_obj,
            )
        }
        AiProvider::Anthropic => {
            let messages: Vec<Value> = recent
                .iter()
                .map(|msg| {
                    let role = match msg.role {
                        AiRole::User => "user",
                        AiRole::Assistant => "assistant",
                    };
                    json!({ "role": role, "content": msg.text })
                })
                .collect();
            let mut body_obj = json!({
                "model": model,
                "max_tokens": cfg.max_tokens,
                "messages": messages,
            });
            if !system.is_empty()
                && let Some(map) = body_obj.as_object_mut()
            {
                map.insert("system".to_owned(), Value::String(system.to_owned()));
            }
            (
                base_url.to_owned(),
                vec![
                    ("x-api-key".to_owned(), key.to_owned()),
                    ("anthropic-version".to_owned(), "2023-06-01".to_owned()),
                ],
                body_obj,
            )
        }
    };

    let body = serde_json::to_vec(&payload).map_err(|e| format!("JSON encode error: {e}"))?;
    Ok(HttpRequest::post_json(
        id,
        url,
        headers,
        body,
        AI_HTTP_TIMEOUT,
    ))
}

/// Parses assistant reply text from a JSON completion payload for `provider`.
pub fn parse_ai_response(provider: AiProvider, body: &[u8]) -> Result<String, String> {
    let val: Value =
        serde_json::from_slice(body).map_err(|e| format!("JSON inválido del proveedor: {e}"))?;
    let text = match provider {
        AiProvider::OpenAi => val
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned),
        AiProvider::Gemini => val
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
            .map(|parts| {
                parts
                    .iter()
                    .filter(|p| p.get("thought").and_then(Value::as_bool) != Some(true))
                    .filter_map(|p| p.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
        AiProvider::Anthropic => val
            .get("content")
            .and_then(Value::as_array)
            .map(|blocks| {
                blocks
                    .iter()
                    .filter_map(|b| b.get("text").and_then(Value::as_str))
                    .collect::<Vec<_>>()
                    .join("\n")
            })
            .map(|s| s.trim().to_owned())
            .filter(|s| !s.is_empty()),
    };
    if let Some(reply) = text {
        return Ok(reply);
    }
    if provider == AiProvider::Gemini
        && let Some(reason) = val
            .pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
    {
        return match reason {
            "MAX_TOKENS" => Err("Respuesta truncada (sube max_tokens en config.toml)".to_owned()),
            "SAFETY" | "RECITATION" | "PROHIBITED_CONTENT" => {
                Err(format!("Bloqueado por filtro ({reason})"))
            }
            _ => Err(format!("Respuesta vacía ({reason})")),
        };
    }
    Err("Respuesta vacía del modelo".to_owned())
}

fn extract_provider_error_detail(body: &[u8]) -> Option<String> {
    let val: Value = serde_json::from_slice(body).ok()?;
    let raw = val
        .pointer("/error/message")
        .or_else(|| val.pointer("/message"))
        .and_then(Value::as_str)?
        .trim();
    if raw.is_empty() {
        return None;
    }
    let clean: String = raw
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(110)
        .collect();
    Some(clean.trim().to_owned())
}

/// Maps transport/status errors into concise user-facing widget messages without leaking secrets.
#[must_use]
pub fn format_ai_http_error(err: &HttpError) -> String {
    match err {
        HttpError::HttpStatus(401 | 403) => "API key inválida o sin permisos (401/403)".to_owned(),
        HttpError::HttpStatus(404) => "Modelo o endpoint no encontrado (404)".to_owned(),
        HttpError::HttpStatus(429) => "Límite de cuota alcanzado (429)".to_owned(),
        HttpError::HttpStatus(code) => format!("Error HTTP {code}"),
        HttpError::HttpStatusBody { status, body } => {
            if let Some(detail) = extract_provider_error_detail(body) {
                format!("HTTP {status}: {detail}")
            } else {
                format_ai_http_error(&HttpError::HttpStatus(*status))
            }
        }
        HttpError::Timeout(_) => "Tiempo de espera agotado".to_owned(),
        HttpError::UnsupportedScheme(_) | HttpError::InvalidUrl => {
            "URL inválida (solo https://)".to_owned()
        }
        HttpError::BodyTooLarge { .. } => "Respuesta demasiado grande".to_owned(),
        HttpError::Transport(_) | HttpError::WorkerUnavailable(_) => {
            "Sin conexión con el proveedor IA".to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sources::http::HttpMethod;

    #[test]
    fn resolves_and_masks_api_keys_safely() {
        let mut cfg = AiConfig::default();
        assert_eq!(resolve_api_key_with(&cfg, |_| None), None);
        assert_eq!(
            resolve_api_key_with(&cfg, |k| (k == "OPENAI_API_KEY")
                .then(|| "sk-env".to_owned())),
            Some("sk-env".to_owned())
        );
        assert_eq!(
            resolve_api_key_with(&cfg, |k| {
                (k == "EVOKER_AI_API_KEY").then(|| "sk-evoker".to_owned())
            }),
            Some("sk-evoker".to_owned())
        );
        cfg.api_key = "sk-direct-123456".to_owned();
        assert_eq!(
            resolve_api_key_with(&cfg, |_| Some("sk-ignored".to_owned())),
            Some("sk-direct-123456".to_owned())
        );
        assert_eq!(mask_api_key(""), "(env / sin clave)");
        assert_eq!(mask_api_key("short"), "••••••••");
        assert_eq!(mask_api_key("sk-proj-12345678"), "sk-p••••5678");
    }

    #[test]
    fn builds_and_parses_openai_gemini_and_anthropic_payloads() {
        let history = [AiMessage {
            role: AiRole::User,
            text: "Hola".to_owned(),
        }];

        // OpenAI
        let cfg_oai = AiConfig::default();
        let req_oai = build_ai_http_request(1, &cfg_oai, "sk-test", &history).expect("oai req");
        assert_eq!(req_oai.url, "https://api.openai.com/v1/chat/completions");
        assert!(matches!(req_oai.method, HttpMethod::Post { .. }));
        let parsed_oai = parse_ai_response(
            AiProvider::OpenAi,
            br#"{"choices":[{"message":{"content":"Hola desde OpenAI"}}]}"#,
        );
        assert_eq!(parsed_oai.as_deref(), Ok("Hola desde OpenAI"));

        // Gemini (key strictly in header, never in URL; thinkingBudget=0 on 2.5 flash)
        let cfg_gem = AiConfig {
            provider: AiProvider::Gemini,
            ..AiConfig::default()
        };
        let req_gem = build_ai_http_request(2, &cfg_gem, "AIza-secret", &history).expect("gem req");
        assert!(req_gem.url.contains("gemini-2.5-flash:generateContent"));
        assert!(!req_gem.url.contains("AIza-secret"));
        if let HttpMethod::Post { ref body, .. } = req_gem.method {
            let payload: Value = serde_json::from_slice(body).expect("valid gemini json");
            assert_eq!(
                payload.pointer("/generationConfig/thinkingConfig/thinkingBudget"),
                Some(&json!(0))
            );
        }
        let parsed_gem = parse_ai_response(
            AiProvider::Gemini,
            br#"{"candidates":[{"content":{"parts":[{"thought":true,"text":"razonando"},{"text":"Hola Gemini"}]}}]}"#,
        );
        assert_eq!(parsed_gem.as_deref(), Ok("Hola Gemini"));

        let truncated_gem = parse_ai_response(
            AiProvider::Gemini,
            br#"{"candidates":[{"finishReason":"MAX_TOKENS","content":{}}]}"#,
        );
        assert!(truncated_gem.unwrap_err().contains("max_tokens"));

        // Custom OpenAI-compatible base_url without `/chat/completions` suffix is normalized.
        let cfg_or = AiConfig {
            provider: AiProvider::OpenAi,
            base_url: "https://openrouter.ai/api/v1".to_owned(),
            ..AiConfig::default()
        };
        let req_or = build_ai_http_request(4, &cfg_or, "sk-or", &history).expect("openrouter req");
        assert_eq!(req_or.url, "https://openrouter.ai/api/v1/chat/completions");

        // Provider HTTP error body extraction surfaces actionable detail.
        let err_msg = format_ai_http_error(&HttpError::HttpStatusBody {
            status: 400,
            body: br#"{"error":{"message":"API key not valid."}}"#.to_vec(),
        });
        assert_eq!(err_msg, "HTTP 400: API key not valid.");

        // Anthropic
        let cfg_ant = AiConfig {
            provider: AiProvider::Anthropic,
            ..AiConfig::default()
        };
        let req_ant = build_ai_http_request(3, &cfg_ant, "sk-ant-1", &history).expect("ant req");
        assert_eq!(req_ant.url, "https://api.anthropic.com/v1/messages");
        let parsed_ant = parse_ai_response(
            AiProvider::Anthropic,
            br#"{"content":[{"type":"text","text":"Hola Claude"}]}"#,
        );
        assert_eq!(parsed_ant.as_deref(), Ok("Hola Claude"));
    }
}
