//! Single source mapping parsed-item category -> poe.ninja PoE2 exchange overview `type`.
//! Verified live 2026-11-26 (Runes of Aldur): Currency, Fragments, Essences, Breach, Delirium,
//! Abyss, Expedition, Ritual, Idols, UncutGems. Runes, SoulCores (all live-verified 200 on 2026-11-26).
//! Unique/gem overviews use a different poe.ninja API and are not mapped yet -> None.

pub fn overview_type(category: &str) -> Option<&'static str> {
    Some(match category.to_ascii_lowercase().as_str() {
        "currency" => "Currency",
        "fragment" | "fragments" => "Fragments",
        "essence" | "essences" => "Essences",
        "omen" | "omens" | "ritual" => "Ritual",
        "rune" | "runes" => "Runes",
        "soulcore" | "soul core" | "soul cores" => "SoulCores",
        "abyss" | "abyssal bone" => "Abyss",
        "idol" | "idols" => "Idols",
        "uncutgem" | "uncut gem" | "uncut gems" => "UncutGems",
        "expedition" => "Expedition",
        "delirium" => "Delirium",
        "breach" => "Breach",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_known_and_unknown() {
        assert_eq!(overview_type("Currency"), Some("Currency"));
        assert_eq!(overview_type("soul cores"), Some("SoulCores"));
        assert_eq!(overview_type("Belts"), None);
    }
}
