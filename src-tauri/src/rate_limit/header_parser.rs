//! Parse GGG rate-limit headers. Malformed entries are skipped, never panic.
//! `X-Rate-Limit-Ip: hits:period:penalty,...`; `X-Rate-Limit-Ip-State: used:period:restricted,...`.
use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub hits: u32,
    pub period_s: u64,
    pub penalty_s: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleState {
    pub used: u32,
    pub period_s: u64,
    pub restricted_s: u64,
}

fn triples(s: &str) -> impl Iterator<Item = (u64, u64, u64)> + '_ {
    s.split(',').filter_map(|part| {
        let mut it = part.trim().split(':').map(|n| n.trim().parse::<u64>());
        match (it.next(), it.next(), it.next(), it.next()) {
            (Some(Ok(a)), Some(Ok(b)), Some(Ok(c)), None) => Some((a, b, c)),
            _ => None,
        }
    })
}

/// Zero hits or zero period would make a useless/divide-ish rule -> skipped.
pub fn parse_rules(s: &str) -> Vec<Rule> {
    triples(s)
        .filter(|&(h, p, _)| h > 0 && p > 0 && h <= u32::MAX as u64)
        .map(|(h, p, pen)| Rule {
            hits: h as u32,
            period_s: p,
            penalty_s: pen,
        })
        .collect()
}

pub fn parse_states(s: &str) -> Vec<RuleState> {
    triples(s)
        .filter(|&(u, p, _)| p > 0 && u <= u32::MAX as u64)
        .map(|(u, p, r)| RuleState {
            used: u as u32,
            period_s: p,
            restricted_s: r,
        })
        .collect()
}

/// `Retry-After` in delta-seconds form only (HTTP-date ignored -> None).
pub fn parse_retry_after(s: &str) -> Option<u64> {
    s.trim().parse().ok()
}

/// All rate-limit info extracted from one response.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RateHeaders {
    pub policy: Option<String>,
    pub rules: Vec<Rule>,
    pub states: Vec<RuleState>,
    pub retry_after_s: Option<u64>,
}

impl RateHeaders {
    /// `get` must resolve header names case-insensitively (reqwest `HeaderMap` does).
    pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
        let mut out = RateHeaders {
            policy: get("x-rate-limit-policy"),
            retry_after_s: get("retry-after").and_then(|v| parse_retry_after(&v)),
            ..Default::default()
        };
        let names = get("x-rate-limit-rules").unwrap_or_default();
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            let key = name.to_ascii_lowercase();
            if let Some(v) = get(&format!("x-rate-limit-{key}")) {
                out.rules.extend(parse_rules(&v));
            }
            if let Some(v) = get(&format!("x-rate-limit-{key}-state")) {
                out.states.extend(parse_states(&v));
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_rules_and_states() {
        let r = parse_rules("10:5:60, 15:10:300");
        assert_eq!(r.len(), 2);
        assert_eq!(
            r[1],
            Rule {
                hits: 15,
                period_s: 10,
                penalty_s: 300
            }
        );
        let s = parse_states("3:5:0,15:10:120");
        assert_eq!(s[1].restricted_s, 120);
    }

    #[test]
    fn garbage_is_skipped() {
        assert!(parse_rules("").is_empty());
        assert!(parse_rules("abc,1:2,1:2:3:4,0:5:5,5:0:5,-1:2:3").is_empty());
        assert_eq!(parse_rules("x,5:10:60").len(), 1);
        assert_eq!(parse_retry_after("12"), Some(12));
        assert_eq!(parse_retry_after("Wed, 21 Oct"), None);
    }

    #[test]
    fn from_lookup_reads_all_rule_sets() {
        let h = RateHeaders::from_lookup(|n| {
            match n {
                "x-rate-limit-policy" => "trade-search-request-limit",
                "x-rate-limit-rules" => "Ip,Account",
                "x-rate-limit-ip" => "5:10:60",
                "x-rate-limit-ip-state" => "1:10:0",
                "x-rate-limit-account" => "3:5:30",
                "retry-after" => "7",
                _ => return None,
            }
            .to_string()
            .into()
        });
        assert_eq!(h.policy.as_deref(), Some("trade-search-request-limit"));
        assert_eq!(h.rules.len(), 2);
        assert_eq!(h.states.len(), 1);
        assert_eq!(h.retry_after_s, Some(7));
    }
}
