//! The periods of cards, and the lists that take cards by their dates.

use std::collections::hash_map::Entry;

use jiff::{
    Timestamp, ToSpan,
    civil::{Date, DateTime},
    tz::TimeZone,
};

use super::{
    cards::{TABLES, VISIBLE},
    *,
};

/// When a card starts and when it is due. Both have a time, or none has one.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Period {
    pub start: Option<String>,
    pub due: Option<String>,
}

fn has_time(value: &str) -> bool {
    value.contains('T')
}

fn text(time: DateTime) -> String {
    time.strftime("%Y-%m-%dT%H:%M").to_string()
}

/// Accepts a date or a date with minutes, and returns None for an empty string.
fn parse(value: &str) -> Result<Option<String>> {
    let value = value.trim();
    if value.is_empty() {
        return Ok(None);
    }
    if value.len() == 10
        && let Ok(date) = value.parse::<Date>()
    {
        return Ok(Some(date.to_string()));
    }
    if has_time(value)
        && let Ok(time) = value.parse::<DateTime>()
    {
        return Ok(Some(text(time)));
    }
    bad("A date must be YYYY-MM-DD or YYYY-MM-DDTHH:MM")
}

impl Period {
    pub fn of(card: &Card) -> Self {
        Self { start: card.start.clone(), due: card.due.clone() }
    }

    /// The first day.
    fn day(&self) -> Option<&str> {
        self.start.as_ref().or(self.due.as_ref())?.get(..10)
    }

    /// Without a new start, the old one moves with the due date.
    pub fn change(&self, start: Option<&str>, due: Option<&str>) -> Result<Self> {
        let due = due.map_or(Ok(self.due.clone()), parse)?;
        let Some(start) = start else {
            let start = if due == self.due { self.start.clone() } else { self.moved_start(due.as_deref())? };
            return Ok(Self { start, due });
        };
        let mut start = parse(start)?;
        if let Some(first) = &start {
            match &due {
                None => return bad("A card with a start needs a due date"),
                Some(due) if has_time(due) != has_time(first) => {
                    return bad("The start and the due date must both have a time, or none of them");
                }
                Some(due) if first > due => return bad("The start is after the due date"),
                // One day needs no period.
                Some(due) if first == due && !has_time(due) => start = None,
                Some(_) => {}
            }
        }
        Ok(Self { start, due })
    }

    fn moved_start(&self, due: Option<&str>) -> Result<Option<String>> {
        let (Some(start), Some(old), Some(due)) = (&self.start, &self.due, due) else { return Ok(None) };
        if has_time(due) {
            if !has_time(old) {
                return Ok(None);
            }
            let length = start.parse::<DateTime>()?.duration_until(old.parse()?);
            return Ok(Some(text(due.parse::<DateTime>()?.checked_sub(length)?)));
        }
        let day = |value: &str| value.get(..10).unwrap_or_default().parse::<Date>();
        let start = day(due)?.checked_sub(day(start)?.duration_until(day(old)?))?.to_string();
        Ok(Some(start).filter(|start| start != due))
    }
}

/// The local time of a person or a team.
#[derive(Clone, Debug)]
pub struct Clock {
    pub now: Timestamp,
    /// In the format of due dates with a time.
    pub time: String,
    /// The last day of this week.
    week_end: String,
}

impl Clock {
    pub(super) fn new(now: Timestamp, zone: Option<&str>, week_start: i64) -> Result<Self> {
        let zone = zone.and_then(|zone| TimeZone::get(zone).ok()).unwrap_or(TimeZone::UTC);
        let local = zone.to_datetime(now);
        let weekday = i64::from(local.date().weekday().to_sunday_zero_offset());
        let week_end = local.date().checked_add((week_start + 6 - weekday).rem_euclid(7).days())?;
        Ok(Self { now, time: text(local), week_end: week_end.to_string() })
    }

    fn today(&self) -> &str {
        &self.time[..10]
    }

    fn list_of(&self, day: &str) -> Takes {
        if day <= self.today() {
            Takes::Today
        } else if day <= self.week_end.as_str() {
            Takes::Week
        } else {
            Takes::Later
        }
    }

    /// Whether a due date is over.
    pub fn is_over(&self, due: &str) -> bool {
        if has_time(due) { due <= self.time.as_str() } else { due < self.today() }
    }
}

fn urgency(takes: Takes) -> u8 {
    match takes {
        Takes::None => 0,
        Takes::Later => 1,
        Takes::Week => 2,
        Takes::Today => 3,
    }
}

/// The list for a day. If the board has no list for it, a less urgent one takes the card.
fn choose(lists: Vec<List>, wanted: Takes) -> Option<List> {
    let fitting = lists.into_iter().filter(|list| urgency(list.takes_due) <= urgency(wanted));
    fitting.max_by_key(|list| urgency(list.takes_due))
}

/// A card in a list for later days.
#[derive(Deserialize)]
struct Early {
    id: i64,
    day: String,
    board_id: i64,
    list: String,
    takes_due: Takes,
}

impl Store {
    pub async fn clock(&self, scope: Scope) -> Result<Clock> {
        #[derive(Deserialize)]
        struct Row {
            now: i64,
            zone: Option<String>,
            week_start: Option<i64>,
        }
        let query = match scope {
            // Google knows where the person is now.
            Scope::User(_) => {
                "SELECT unixepoch() AS now, coalesce((SELECT time_zone FROM google_user WHERE user_id = u.id), u.time_zone) AS zone,
                 (SELECT data ->> 'week_start' FROM user_preferences WHERE user_id = u.id) AS week_start
                 FROM user u WHERE u.id = ?"
            }
            Scope::Team(_) => "SELECT unixepoch() AS now, time_zone AS zone, week_start FROM team WHERE id = ?",
        };
        let (Scope::User(id) | Scope::Team(id)) = scope;
        let row: Row = self.db.one(sql!(query, id)).await?;
        Clock::new(Timestamp::from_second(row.now)?, row.zone.as_deref(), row.week_start.unwrap_or(1))
    }

    async fn dated_lists(&self, board: Option<i64>) -> Result<Vec<List>> {
        let query = format!(
            "{} FROM list WHERE board_id = ? AND takes_due <> 'none' AND archived_at IS NULL",
            boards::list_columns()
        );
        self.db.all(sql!(query, board)).await
    }

    /// The other list that a card with this period belongs to. Only lists with the rule give cards away.
    pub(super) async fn list_for(&self, list: &List, period: &Period) -> Result<Option<List>> {
        if list.takes_due == Takes::None {
            return Ok(None);
        }
        let found = self.dated_list(list.board_id, period).await?;
        Ok(found.filter(|found| found.id != list.id))
    }

    /// The list of a board that takes a card with this period.
    pub(super) async fn dated_list(&self, board: Option<i64>, period: &Period) -> Result<Option<List>> {
        let Some(day) = period.day() else { return Ok(None) };
        let wanted = self.clock(self.scope(board).await?).await?.list_of(day);
        Ok(choose(self.dated_lists(board).await?, wanted))
    }

    /// Cards whose day came closer, and their new lists. A card never goes to a less urgent list, because the owner
    /// can start with it earlier.
    async fn closer_cards(&self) -> Result<Vec<(Early, List)>> {
        #[derive(Deserialize)]
        struct Owner {
            owner_id: Option<i64>,
            team_id: Option<i64>,
        }
        let owners = "SELECT DISTINCT owner_id, team_id FROM board WHERE archived_at IS NULL AND id IN
            (SELECT board_id FROM list WHERE takes_due IN ('week', 'later') AND archived_at IS NULL)";
        let mut found = Vec::new();
        for Owner { owner_id, team_id } in self.db.all(sql!(owners)).await? {
            self.add_closer_cards(Scope::of(owner_id, team_id)?, &mut found).await?;
        }
        Ok(found)
    }

    async fn add_closer_cards(&self, scope: Scope, found: &mut Vec<(Early, List)>) -> Result<()> {
        let clock = self.clock(scope).await?;
        // A long transaction could fail on Cloudflare. The next run takes the others.
        let query = format!(
            "SELECT c.id, substr(coalesce(c.start, c.due), 1, 10) AS day, list.board_id, list.name AS list,
             list.takes_due {TABLES} WHERE {VISIBLE} AND {} AND c.done_at IS NULL AND c.due IS NOT NULL
             AND (list.takes_due = 'later' AND substr(coalesce(c.start, c.due), 1, 10) <= ?1
               OR list.takes_due = 'week' AND substr(coalesce(c.start, c.due), 1, 10) <= ?2)
             AND EXISTS (SELECT 1 FROM list other WHERE other.board_id = list.board_id AND other.archived_at IS NULL
               AND (other.takes_due = 'today' AND substr(coalesce(c.start, c.due), 1, 10) <= ?2
                 OR other.takes_due = 'week' AND list.takes_due = 'later'))
             ORDER BY coalesce(c.start, c.due), c.id LIMIT 100",
            scope.is("board")
        );
        let mut lists = HashMap::new();
        for card in self.db.all::<Early>(sql!(query, clock.week_end, clock.today())).await? {
            if let Entry::Vacant(place) = lists.entry(card.board_id) {
                place.insert(self.dated_lists(Some(card.board_id)).await?);
            }
            let list = choose(lists[&card.board_id].clone(), clock.list_of(&card.day));
            if let Some(list) = list.filter(|list| urgency(list.takes_due) > urgency(card.takes_due)) {
                found.push((card, list));
            }
        }
        Ok(())
    }

    pub async fn has_closer_cards(&self) -> Result<bool> {
        Ok(!self.closer_cards().await?.is_empty())
    }

    pub async fn sort_by_date(&self) -> Result<()> {
        for (card, list) in self.closer_cards().await? {
            self.move_by_rule(card.id, &card.list, false, &list).await?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_start_moves_with_the_due_date() {
        let period = |start: &str, due: &str| Period::default().change(Some(start), Some(due)).unwrap();
        let moved = |old: &Period, due: &str| old.change(None, Some(due)).unwrap();
        let timed = period("2027-03-01T10:00", "2027-03-01T12:00");
        assert_eq!(moved(&timed, "2027-03-04T09:00"), period("2027-03-04T07:00", "2027-03-04T09:00"));
        assert_eq!(moved(&timed, "2027-03-04"), period("", "2027-03-04"));
        assert_eq!(moved(&timed, ""), Period::default());
        let night = period("2027-03-01T22:00", "2027-03-02T02:00");
        assert_eq!(moved(&night, "2027-03-05"), period("2027-03-04", "2027-03-05"));
        let days = period("2027-03-01", "2027-03-03");
        assert_eq!(moved(&days, "2027-03-31"), period("2027-03-29", "2027-03-31"));
        assert_eq!(moved(&days, "2027-03-31T10:00"), period("", "2027-03-31T10:00"));
        assert_eq!(period("2027-03-01", "2027-03-01").start, None);
        assert_eq!(timed.change(Some("2027-03-01T11:00"), None).unwrap().due, timed.due);
        for (start, due) in [
            ("2027-03-01", ""),
            ("2027-03-02", "2027-03-01"),
            ("2027-03-01", "2027-03-01T10:00"),
            ("2027-03-01T10:00", "2027-03-01"),
        ] {
            assert!(Period::default().change(Some(start), Some(due)).is_err(), "{start} {due}");
        }
    }

    #[test]
    fn days_belong_to_lists() {
        // Wednesday, and already Thursday in Warsaw.
        let now: Timestamp = "2026-12-30T23:30:00Z".parse().unwrap();
        let clock = Clock::new(now, Some("Europe/Warsaw"), 1).unwrap();
        assert_eq!((clock.time.as_str(), clock.week_end.as_str()), ("2026-12-31T00:30", "2027-01-03"));
        for (day, list) in [
            ("2026-12-01", Takes::Today),
            ("2026-12-31", Takes::Today),
            ("2027-01-01", Takes::Week),
            ("2027-01-03", Takes::Week),
            ("2027-01-04", Takes::Later),
        ] {
            assert_eq!(clock.list_of(day), list, "{day}");
        }
        assert_eq!(Clock::new(now, None, 1).unwrap().today(), "2026-12-30");
        assert_eq!(Clock::new(now, Some("Europe/Warsaw"), 0).unwrap().week_end, "2027-01-02");
        assert_eq!(Clock::new(now, Some("Europe/Warsaw"), 4).unwrap().week_end, "2027-01-06");
        assert_eq!(Clock::new(now, Some("Europe/Warsaw"), 5).unwrap().week_end, "2026-12-31");
        assert!(clock.is_over("2026-12-30") && !clock.is_over("2026-12-31"));
        assert!(clock.is_over("2026-12-31T00:30") && !clock.is_over("2026-12-31T00:31"));
    }
}
