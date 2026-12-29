//! TUI token usage models and display formatting.

use std::fmt;

use codex_protocol::num_format::format_with_separators;
use serde::Deserialize;
use serde::Serialize;

const BASELINE_TOKENS: i64 = 12000;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TokenUsage {
    pub input_tokens: i64,
    pub cached_input_tokens: i64,
    #[serde(default)]
    pub cache_write_input_tokens: i64,
    pub output_tokens: i64,
    pub reasoning_output_tokens: i64,
    pub total_tokens: i64,
}

impl From<codex_app_server_protocol::TokenUsageBreakdown> for TokenUsage {
    fn from(usage: codex_app_server_protocol::TokenUsageBreakdown) -> Self {
        Self {
            input_tokens: usage.input_tokens,
            cached_input_tokens: usage.cached_input_tokens,
            cache_write_input_tokens: usage.cache_write_input_tokens,
            output_tokens: usage.output_tokens,
            reasoning_output_tokens: usage.reasoning_output_tokens,
            total_tokens: usage.total_tokens,
        }
    }
}

impl TokenUsage {
    pub fn is_zero(&self) -> bool {
        self.total_tokens == 0
    }

    pub(crate) fn cached_input(&self) -> i64 {
        self.cached_input_tokens.max(0)
    }

    pub(crate) fn non_cached_input(&self) -> i64 {
        (self.input_tokens - self.cached_input()).max(0)
    }

    pub(crate) fn blended_total(&self) -> i64 {
        (self.non_cached_input() + self.output_tokens.max(0)).max(0)
    }

    /// Returns the raw `total_tokens` value. For `last_token_usage`, this is the latest active
    /// context size; for `total_token_usage`, this is the accumulated session total.
    pub(crate) fn tokens_in_context_window(&self) -> i64 {
        self.total_tokens
    }

    pub(crate) fn percent_of_context_window_remaining(&self, context_window: i64) -> i64 {
        if context_window <= BASELINE_TOKENS {
            return 0;
        }
        let effective_window = context_window - BASELINE_TOKENS;
        let used = (self.tokens_in_context_window() - BASELINE_TOKENS).max(0);
        let remaining = (effective_window - used).max(0);
        ((remaining as f64 / effective_window as f64) * 100.0)
            .clamp(0.0, 100.0)
            .round() as i64
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct TokenUsageInfo {
    pub(crate) total_token_usage: TokenUsage,
    pub(crate) last_token_usage: TokenUsage,
    pub(crate) model_context_window: Option<i64>,
}

impl fmt::Display for TokenUsage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Token usage: total={} input={}{} output={}{}",
            format_with_separators(self.blended_total()),
            format_with_separators(self.non_cached_input()),
            if self.cached_input() > 0 {
                format!(
                    " (+ {} cached)",
                    format_with_separators(self.cached_input())
                )
            } else {
                String::new()
            },
            format_with_separators(self.output_tokens),
            if self.reasoning_output_tokens > 0 {
                format!(
                    " (reasoning {})",
                    format_with_separators(self.reasoning_output_tokens)
                )
            } else {
                String::new()
            }
        )
    }
}

/// Only distinct live increases within one turn count toward a warning.
#[derive(Default)]
pub(crate) struct TokenMonitor {
    turn_id: String,
    last_total: i64,
    consecutive: u8,
    uncached: i64,
    warned: bool,
}

impl TokenMonitor {
    pub(crate) fn observe(&mut self, turn_id: &str, info: &TokenUsageInfo) -> Option<String> {
        if self.turn_id != turn_id {
            *self = Self {
                turn_id: turn_id.to_owned(),
                ..Self::default()
            };
        }
        let total = info.total_token_usage.total_tokens;
        if self.warned || total <= self.last_total {
            return None;
        }
        self.last_total = total;
        let usage = &info.last_token_usage;
        if usage.input_tokens < 16_000
            || usage.cached_input().saturating_mul(10) >= usage.input_tokens
        {
            self.consecutive = 0;
            self.uncached = 0;
            return None;
        }
        self.consecutive += 1;
        self.uncached = self.uncached.saturating_add(usage.non_cached_input());
        if self.consecutive < 3 {
            return None;
        }
        self.warned = true;
        Some(format!(
            "Possible token waste: {} uncached input tokens across 3 consecutive requests with under 10% cache reuse. Check /context for large tool outputs or repeated reads. Consider /compact after this turn.",
            format_with_separators(self.uncached)
        ))
    }
}

#[cfg(test)]
mod monitor_tests {
    use super::*;

    fn usage(total: i64, cached: i64) -> TokenUsageInfo {
        TokenUsageInfo {
            total_token_usage: TokenUsage {
                total_tokens: total,
                ..Default::default()
            },
            last_token_usage: TokenUsage {
                input_tokens: 16_000,
                cached_input_tokens: cached,
                ..Default::default()
            },
            model_context_window: None,
        }
    }

    #[test]
    fn token_monitor_warns_once_per_turn_and_ignores_duplicates() {
        let mut monitor = TokenMonitor::default();
        for total in [16_000, 16_000, 32_000] {
            assert!(monitor.observe("a", &usage(total, 0)).is_none());
        }
        assert!(monitor.observe("a", &usage(48_000, 0)).is_some());
        assert!(monitor.observe("a", &usage(64_000, 0)).is_none());
        assert!(monitor.observe("b", &usage(80_000, 0)).is_none());
    }

    #[test]
    fn token_monitor_resets_for_cache_hits_small_inputs_and_turn_changes() {
        let mut monitor = TokenMonitor::default();
        for (i, cached) in [0, 0, 1_600, 0, 0, 0, 0, 0].into_iter().enumerate() {
            let mut info = usage((i as i64 + 1) * 16_000, cached);
            if i == 5 {
                info.last_token_usage.input_tokens = 15_999;
            }
            assert!(monitor.observe("a", &info).is_none());
        }
        assert!(monitor.observe("b", &usage(144_000, 0)).is_none());
    }
}
