//! The shared part of the filter bars (`FilterBar` in ui/parts.slint) above the lists of Library, Migrate Games,
//! Restore Saves and Activity: each page keeps its own kinds; what was typed in the search box is matched here,
//! and the orders that more than one page has (name, last played) are here too.

use std::cmp::Reverse;

/// Whether a game's name matches what was typed: every word of it, in any order, upper or lower case.
pub(crate) fn name_matches(name: &str, search: &str) -> bool {
    let name = name.to_lowercase();
    search
        .split_whitespace()
        .all(|word| name.contains(&word.to_lowercase()))
}

/// Name order, upper or lower case alike; backwards with `down`. Stable, so do it first and other orders after.
pub(crate) fn sort_by_name<T>(items: &mut [T], name: impl Fn(&T) -> String, down: bool) {
    items.sort_by_key(|i| name(i).to_lowercase());
    if down {
        items.reverse();
    }
}

/// Last played (seconds since 1970, 0 = never), newest or oldest first; never played last both ways. Stable:
/// equal ones keep their order (by name, see `sort_by_name`).
pub(crate) fn sort_by_played<T>(items: &mut [T], played: impl Fn(&T) -> u64, newest: bool) {
    if newest {
        items.sort_by_key(|i| (played(i) == 0, Reverse(played(i))));
    } else {
        items.sort_by_key(|i| (played(i) == 0, played(i)));
    }
}

/// When a game was last played, for the right of its row: "played today", "played 3 weeks ago", the date
/// when it was a year or more ago ("played 2024-03-18"), or "never played".
pub(crate) fn played(secs: u64) -> String {
    use crate::plural;
    let (Some(days), Some(day)) = (
        nisse_core::util::days_ago(secs),
        nisse_core::util::day(secs),
    ) else {
        return crate::t("never played");
    };
    match days {
        0 => crate::t("played today"),
        1 => crate::t("played yesterday"),
        2..14 => plural(days as u64, "played %0 day ago", "played %0 days ago"),
        14..60 => plural(
            (days / 7) as u64,
            "played %0 week ago",
            "played %0 weeks ago",
        ),
        60..365 => plural(
            (days / 30) as u64,
            "played %0 month ago",
            "played %0 months ago",
        ),
        // a year or more, or a clock that was ahead
        _ => crate::tf("played %0", &[&day]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_dates_in_words() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let ago = |days: u64| played(now - days * 86_400);
        assert_eq!(played(0), "never played");
        assert_eq!(played(now), "played today");
        assert_eq!(ago(3), "played 3 days ago");
        assert_eq!(ago(21), "played 3 weeks ago");
        assert_eq!(ago(95), "played 3 months ago");
        assert!(ago(400).starts_with("played 20"), "a date: {}", ago(400));
    }

    #[test]
    fn words_in_any_order_and_case() {
        let name = "The Witcher 3: Wild Hunt";
        assert!(name_matches(name, ""));
        assert!(name_matches(name, "   "));
        assert!(name_matches(name, " wITCHER "));
        assert!(name_matches(name, "hunt witcher 3"));
        assert!(!name_matches(name, "witcher 2"));
        assert!(name_matches("Ōkami HD", "ōkami"));
    }

    #[test]
    fn never_played_last_both_ways() {
        let mut games = vec![("b", 0), ("A", 5), ("c", 9), ("a2", 0)];
        sort_by_name(&mut games, |g| g.0.to_string(), false);
        assert_eq!(games.iter().map(|g| g.0).collect::<String>(), "Aa2bc");
        sort_by_played(&mut games, |g| g.1, true);
        assert_eq!(games.iter().map(|g| g.0).collect::<String>(), "cAa2b");
        sort_by_played(&mut games, |g| g.1, false);
        assert_eq!(games.iter().map(|g| g.0).collect::<String>(), "Aca2b");
        sort_by_name(&mut games, |g| g.0.to_string(), true);
        assert_eq!(games.iter().map(|g| g.0).collect::<String>(), "cba2A");
    }
}
