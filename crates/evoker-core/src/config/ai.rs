//! `[ai]` configuration section for the optional AI Assistant desktop widget (`evoker:widget-ai`).

use serde::{Deserialize, Serialize};

/// Minimum allowed `max_tokens` for AI assistant replies.
pub const AI_MAX_TOKENS_MIN: u16 = 32;
/// Default `max_tokens` for concise desktop widget replies.
pub const AI_MAX_TOKENS_DEFAULT: u16 = 384;
/// Maximum allowed `max_tokens` for AI assistant replies.
pub const AI_MAX_TOKENS_MAX: u16 = 2048;

/// Supported remote HTTPS AI API providers (zero extra crates).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiProvider {
    /// OpenAI-compatible `/v1/chat/completions` (OpenAI, OpenRouter, Groq, DeepSeek, etc.).
    #[default]
    #[serde(rename = "openai")]
    OpenAi,
    /// Google Gemini `generateContent` API.
    Gemini,
    /// Anthropic Claude `/v1/messages` API.
    Anthropic,
}

impl AiProvider {
    pub const ALL: [Self; 3] = [Self::OpenAi, Self::Gemini, Self::Anthropic];

    /// Cycles forward (`dir >= 0`) or backward (`dir < 0`) through all providers.
    #[must_use]
    pub const fn cycle(self, dir: i32) -> Self {
        match (self, dir >= 0) {
            (Self::OpenAi, true) | (Self::Anthropic, false) => Self::Gemini,
            (Self::Gemini, true) | (Self::OpenAi, false) => Self::Anthropic,
            (Self::Anthropic, true) | (Self::Gemini, false) => Self::OpenAi,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::OpenAi => "openai",
            Self::Gemini => "gemini",
            Self::Anthropic => "anthropic",
        }
    }

    /// Default lightweight model used when `[ai].model` is empty.
    #[must_use]
    pub const fn default_model(self) -> &'static str {
        match self {
            Self::OpenAi => "gpt-4o-mini",
            Self::Gemini => "gemini-2.5-flash",
            Self::Anthropic => "claude-3-5-haiku-latest",
        }
    }

    /// Default HTTPS API endpoint when `[ai].base_url` is empty.
    #[must_use]
    pub const fn default_base_url(self) -> &'static str {
        match self {
            Self::OpenAi => "https://api.openai.com/v1/chat/completions",
            Self::Gemini => "https://generativelanguage.googleapis.com/v1beta",
            Self::Anthropic => "https://api.anthropic.com/v1/messages",
        }
    }

    /// Provider-specific fallback environment variable name for the API key.
    #[must_use]
    pub const fn env_var(self) -> &'static str {
        match self {
            Self::OpenAi => "OPENAI_API_KEY",
            Self::Gemini => "GEMINI_API_KEY",
            Self::Anthropic => "ANTHROPIC_API_KEY",
        }
    }
}

/// `[ai]` configuration section (`evoker:widget-ai`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AiConfig {
    pub provider: AiProvider,
    /// Optional API key; if empty, falls back to `EVOKER_AI_API_KEY` or provider env var.
    pub api_key: String,
    /// Model identifier (empty uses [`AiProvider::default_model`]).
    pub model: String,
    /// Optional custom HTTPS endpoint (e.g. OpenRouter / Groq / DeepSeek).
    pub base_url: String,
    /// Short system instruction sent with each request.
    pub system_prompt: String,
    /// Maximum tokens per assistant reply (`32..=2048`).
    pub max_tokens: u16,
}

impl Default for AiConfig {
    fn default() -> Self {
        Self {
            provider: AiProvider::OpenAi,
            api_key: String::new(),
            model: String::new(),
            base_url: String::new(),
            system_prompt: "You are a concise, helpful Linux desktop assistant inside Evoker Shell. Keep answers brief and plain text.".to_owned(),
            max_tokens: AI_MAX_TOKENS_DEFAULT,
        }
    }
}

impl AiConfig {
    /// Effective model name (configured or provider default).
    #[must_use]
    pub fn effective_model(&self) -> &str {
        let trimmed = self.model.trim();
        if trimmed.is_empty() {
            self.provider.default_model()
        } else {
            trimmed
        }
    }

    /// Effective base URL (configured or provider default).
    #[must_use]
    pub fn effective_base_url(&self) -> &str {
        let trimmed = self.base_url.trim();
        if trimmed.is_empty() {
            self.provider.default_base_url()
        } else {
            trimmed
        }
    }

    /// Validates bounds and HTTPS-only custom endpoints.
    pub fn validate(&self) -> Result<(), super::ConfigError> {
        const SYSTEM_PROMPT_MAX_BYTES: usize = 4096;

        if !(AI_MAX_TOKENS_MIN..=AI_MAX_TOKENS_MAX).contains(&self.max_tokens) {
            return Err(super::ConfigError::OutOfRange {
                field: "ai.max_tokens",
                value: u64::from(self.max_tokens),
                min: u64::from(AI_MAX_TOKENS_MIN),
                max: u64::from(AI_MAX_TOKENS_MAX),
            });
        }
        let custom_url = self.base_url.trim();
        if !custom_url.is_empty() {
            let Some(after_scheme) = custom_url.strip_prefix("https://") else {
                return Err(super::ConfigError::InvalidField {
                    field: "ai.base_url",
                    reason: "must be a valid https:// URL without spaces or control chars",
                });
            };
            let host = after_scheme.split(['/', '?', '#']).next().unwrap_or("");
            if host.is_empty()
                || custom_url
                    .chars()
                    .any(|c| c.is_control() || c.is_whitespace())
            {
                return Err(super::ConfigError::InvalidField {
                    field: "ai.base_url",
                    reason: "must include a non-empty host without spaces or control chars",
                });
            }
        }
        if self.api_key.chars().any(char::is_control) {
            return Err(super::ConfigError::InvalidField {
                field: "ai.api_key",
                reason: "must not contain control characters",
            });
        }
        let model = self.model.trim();
        if model.chars().any(|c| c.is_control() || c.is_whitespace())
            || model.contains("..")
            || model.contains('?')
            || model.contains('#')
            || model.contains('\\')
        {
            return Err(super::ConfigError::InvalidField {
                field: "ai.model",
                reason: "must not contain control chars, whitespace, `..`, `?`, `#`, or `\\`",
            });
        }
        if self.system_prompt.len() > SYSTEM_PROMPT_MAX_BYTES {
            return Err(super::ConfigError::InvalidField {
                field: "ai.system_prompt",
                reason: "must be at most 4096 bytes",
            });
        }
        if self.system_prompt.chars().any(char::is_control) {
            return Err(super::ConfigError::InvalidField {
                field: "ai.system_prompt",
                reason: "must not contain control characters",
            });
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    #[test]
    fn ai_config_defaults_custom_and_validation() {
        let def = AiConfig::default();
        assert_eq!(def.provider, AiProvider::OpenAi);
        assert_eq!(def.effective_model(), "gpt-4o-mini");
        assert!(def.validate().is_ok());

        let mut custom = Config::from_toml_str(
            r#"
            [ai]
            provider = "gemini"
            model = "gemini-2.5-flash"
            max_tokens = 512
            "#,
        )
        .expect("valid ai config");
        assert_eq!(custom.ai.provider, AiProvider::Gemini);
        assert_eq!(custom.ai.effective_model(), "gemini-2.5-flash");
        assert_eq!(custom.ai.max_tokens, 512);

        custom.ai.base_url = "http://insecure.example/v1".to_owned();
        assert!(custom.validate().is_err());

        custom.ai.base_url = "https://".to_owned();
        assert!(custom.validate().is_err());

        custom.ai.base_url = "https://openrouter.ai/api/v1/chat/completions".to_owned();
        assert!(custom.validate().is_ok());

        custom.ai.api_key = "sk-test\r\nX-Injected: 1".to_owned();
        assert!(custom.validate().is_err());
        custom.ai.api_key.clear();

        custom.ai.model = "../evil?key=1".to_owned();
        assert!(custom.validate().is_err());
        custom.ai.model = "gemini-2.5-flash".to_owned();

        custom.ai.system_prompt = "a".repeat(4097);
        assert!(custom.validate().is_err());
        custom.ai.system_prompt = "line1\nline2".to_owned();
        assert!(custom.validate().is_err());
        custom.ai.system_prompt = "Concise assistant.".to_owned();
        assert!(custom.validate().is_ok());

        custom.ai.max_tokens = 10;
        assert!(custom.validate().is_err());
        custom.ai.max_tokens = 2049;
        assert!(custom.validate().is_err());
        custom.ai.max_tokens = 2048;
        assert!(custom.validate().is_ok());
    }
}
