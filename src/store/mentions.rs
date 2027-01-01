//! Mentions: `#123` in a description or a comment is a link to card 123.

use super::{cards::*, *};

/// The IDs of the cards that a text mentions. The frontend and the app have the same rule.
pub(super) fn mentions(text: &str) -> impl Iterator<Item = i64> {
    text.match_indices('#').filter_map(|(at, _)| {
        let before = text[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || "_#&/".contains(c)) {
            return None;
        }
        let rest = &text[at + 1..];
        let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        let after = rest[end..].chars().next();
        if end > 15 || after.is_some_and(|c| c.is_alphanumeric() || c == '_') {
            return None;
        }
        rest[..end].parse().ok()
    })
}

/// The people that a text mentions with `@handle`, in small letters. The frontend and the app have the same rule.
pub(super) fn handles(text: &str) -> impl Iterator<Item = String> {
    text.match_indices('@').filter_map(|(at, _)| {
        let before = text[..at].chars().next_back();
        if before.is_some_and(|c| c.is_alphanumeric() || "_@/.-+".contains(c)) {
            return None;
        }
        let rest = &text[at + 1..];
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || "_.-".contains(c))).unwrap_or(rest.len());
        let handle = rest[..end].trim_end_matches(['_', '.', '-']);
        (!handle.is_empty()).then(|| handle.to_lowercase())
    })
}

/// The card that a search for `123` or `#123` means.
pub(super) fn card_number(query: &str) -> Option<i64> {
    let query = query.trim();
    let digits = query.strip_prefix('#').unwrap_or(query);
    (digits.len() <= 15 && digits.bytes().all(|byte| byte.is_ascii_digit())).then(|| digits.parse().ok())?
}

impl Store {
    /// Cards whose description or comments mention a card. The last changed ones come first.
    pub(super) async fn mentioned_in(&self, id: i64) -> Result<Vec<LocatedCard>> {
        #[derive(Deserialize)]
        struct Found {
            #[serde(flatten)]
            card: LocatedCard,
            texts: String,
        }
        // The index finds the number quickly, but also without the sign.
        let query = format!(
            "SELECT {}, card_fts.description || char(10) || coalesce(card_fts.comments, '') AS texts
             {TABLES} JOIN card_fts ON card_fts.rowid = c.id
             WHERE card_fts MATCH ? AND c.id <> ? AND {} ORDER BY c.updated_at DESC, c.id DESC",
            columns(self.viewer()),
            self.viewer().sees()
        );
        let found: Vec<Found> = self.db.all(sql!(query, format!("\"{id}\""), id)).await?;
        let cards = found.into_iter().filter(|found| mentions(&found.texts).any(|mention| mention == id));
        Ok(cards.map(|found| found.card).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::handles;

    #[test]
    fn handles_end_before_punctuation() {
        let of = |text: &str| handles(text).collect::<Vec<_>>();
        assert_eq!(of("@anna, ask @Boris.K. Or (@c-d)!"), ["anna", "boris.k", "c-d"]);
        assert!(of("a@example.com @ @@x https://x.y/@z").is_empty());
    }
}
