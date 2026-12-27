//! Data and logic of the issue tracker. Nothing here knows about the UI.
//!
//! `bench/apps/tracker-model.js` is the same thing in JavaScript, for the React
//! and Solid versions: every version works on the same issues, with the same
//! algorithms, and renders the same page.

use std::rc::Rc;

pub const STATUSES: [&str; 5] = ["Backlog", "Todo", "In progress", "In review", "Done"];
pub const PRIORITIES: [&str; 4] = ["Urgent", "High", "Medium", "Low"];
pub const LABELS: [&str; 10] = ["bug", "feature", "ui", "api", "docs", "perf", "infra", "security", "mobile", "billing"];
pub const POINTS: [u8; 6] = [1, 2, 3, 5, 8, 13];
/// In alphabetical order, so that sorting by assignee is sorting by index.
pub const PEOPLE: [&str; 24] = [
    "Aino Korhonen", "Alex Chen", "Amara Okafor", "Ben Carter", "Chloe Martin", "Daniel Kim", "Elena Petrova",
    "Farid Rahimi", "Grace Liu", "Hugo Lindqvist", "Ines Costa", "Jonas Weber", "Kaisa Virtanen", "Liam Murphy",
    "Maya Patel", "Noah Silva", "Olga Novak", "Pedro Alves", "Quinn Taylor", "Rosa Jimenez", "Sami Laine", "Tara Singh",
    "Uma Reddy", "Viktor Hansen",
];
pub const INITIALS: [&str; 24] = [
    "AK", "AC", "AO", "BC", "CM", "DK", "EP", "FR", "GL", "HL", "IC", "JW", "KV", "LM", "MP", "NS", "ON", "PA", "QT", "RJ",
    "SL", "TS", "UR", "VH",
];
/// Rows on a page of the list.
pub const PAGE: usize = 100;
/// Cards shown per column of the board.
pub const CARDS: usize = 25;
/// Changes per tick of simulated updates from a server.
pub const TICK: usize = 200;
/// Time is counted in minutes.
pub const NOW: u32 = 30_000_000;
pub const DONE: u8 = 4;

const VERBS: [&str; 12] = [
    "Fix", "Add", "Remove", "Refactor", "Investigate", "Improve", "Update", "Document", "Redesign", "Speed up", "Migrate",
    "Test",
];
const THINGS: [&str; 20] = [
    "login redirect", "password reset", "search results", "invoice export", "dark mode", "push notifications", "file upload",
    "rate limiter", "audit log", "onboarding flow", "billing page", "user avatar", "session timeout", "webhook retries",
    "date picker", "access tokens", "error messages", "cache invalidation", "email templates", "payment form",
];
const CONTEXTS: [&str; 12] = [
    "on mobile", "in Safari", "for admins", "after signup", "in the API", "on slow networks", "for large teams",
    "in the dashboard", "during checkout", "for guests", "in settings", "on the homepage",
];
const STATUS_WEIGHTS: [u8; 20] = [0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 2, 2, 2, 3, 3, 4, 4, 4, 4];
const PRIORITY_WEIGHTS: [u8; 20] = [0, 1, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 3, 3, 3, 3, 3];
const LABEL_COUNTS: [u8; 8] = [0, 0, 1, 1, 1, 2, 2, 3];
const OPENERS: [&str; 6] = [
    "Reported by a customer", "Found during testing", "Came up in the retro", "Flagged by monitoring", "Requested by sales",
    "Spotted in code review",
];
const DETAILS: [&str; 8] = [
    "it happens about once a day", "it blocks the next release", "there is a workaround for now",
    "the logs show nothing unusual", "it only affects new accounts", "the fix looks small",
    "it needs a design decision first", "support has three tickets about it",
];
const COMMENTS: [&str; 10] = [
    "I can reproduce this.", "Looking into it now.", "This is related to the last deploy.", "Can we get a second opinion?",
    "A fix is on the way.", "Moved to the next sprint.", "Works for me on the latest build.", "Added more details above.",
    "Needs a test before merging.", "Thanks, that helps.",
];

#[derive(Clone, PartialEq, Default)]
pub struct Issue {
    pub id: u32,
    pub title: Rc<str>,
    /// Lowercase, for searching.
    pub title_lc: Rc<str>,
    pub status: u8,
    pub priority: u8,
    pub assignee: u8,
    pub points: u8,
    /// One bit per label.
    pub labels: u16,
    pub comments: u8,
    pub updated: u32,
}

impl Issue {
    pub fn set_title(&mut self, title: &str) {
        self.title = title.into();
        self.title_lc = title.to_lowercase().into();
    }
}

/// The generator of the other benchmarks: `next()` gives 24 random bits.
#[derive(Clone, Copy, PartialEq)]
pub struct Random(pub u32);

impl Random {
    pub fn next(&mut self) -> usize {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as usize
    }

    fn pick<T: Copy>(&mut self, from: &[T]) -> T {
        from[self.next() % from.len()]
    }
}

/// Issue `id` is at index `id - 1`, always.
pub fn generate(count: usize) -> Vec<Issue> {
    let mut random = Random(1);
    (0..count)
        .map(|i| {
            let (verb, thing, context) = (random.pick(&VERBS), random.pick(&THINGS), random.pick(&CONTEXTS));
            let title = format!("{verb} {thing} {context}");
            let status = random.pick(&STATUS_WEIGHTS);
            let priority = random.pick(&PRIORITY_WEIGHTS);
            let assignee = (random.next() % PEOPLE.len()) as u8;
            let mut labels = 0;
            for _ in 0..random.pick(&LABEL_COUNTS) {
                labels |= 1 << (random.next() % LABELS.len());
            }
            let points = random.pick(&POINTS);
            let updated = NOW - 1 - (random.next() % 129_600) as u32;
            let comments = (random.next() % 7) as u8;
            Issue {
                id: i as u32 + 1,
                title_lc: title.to_lowercase().into(),
                title: title.into(),
                status,
                priority,
                assignee,
                points,
                labels,
                comments,
                updated,
            }
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Column {
    Id,
    Title,
    Status,
    Priority,
    Assignee,
    Points,
    Updated,
}

pub const COLUMNS: [(Column, &str, &str); 7] = [
    (Column::Id, "id", "ID"),
    (Column::Title, "title", "Title"),
    (Column::Status, "status", "Status"),
    (Column::Priority, "priority", "Priority"),
    (Column::Assignee, "assignee", "Assignee"),
    (Column::Points, "points", "Points"),
    (Column::Updated, "updated", "Updated"),
];

#[derive(Clone, Copy, PartialEq)]
pub struct Sort {
    pub column: Column,
    pub desc: bool,
}

pub const DEFAULT_SORT: Sort = Sort { column: Column::Updated, desc: true };

/// The indices of all issues in display order. Equal ones are ordered by id.
pub fn sort_issues(issues: &[Issue], sort: Sort) -> Vec<u32> {
    let mut order: Vec<u32> = (0..issues.len() as u32).collect();
    // One comparator that looks at the column, as in the JS versions. A sort of
    // its own for every column would be a fifth faster and 100 kB more code.
    order.sort_unstable_by(|&a, &b| {
        let (a, b) = (&issues[a as usize], &issues[b as usize]);
        let primary = match sort.column {
            Column::Id => a.id.cmp(&b.id),
            // By bytes, which for these titles is the order JS strings compare in.
            Column::Title => a.title.cmp(&b.title),
            Column::Status => a.status.cmp(&b.status),
            Column::Priority => a.priority.cmp(&b.priority),
            Column::Assignee => a.assignee.cmp(&b.assignee),
            Column::Points => a.points.cmp(&b.points),
            Column::Updated => a.updated.cmp(&b.updated),
        };
        (if sort.desc { primary.reverse() } else { primary }).then(a.id.cmp(&b.id))
    });
    order
}

pub fn search_terms(query: &str) -> Vec<String> {
    query.to_lowercase().split_whitespace().map(str::to_string).collect()
}

pub struct Filters<'a> {
    pub terms: &'a [String],
    /// One bit per status; none set means all.
    pub statuses: u8,
    pub priority: Option<u8>,
    pub assignee: Option<u8>,
}

/// Whether `text` contains `term`. `str::contains` prepares its search in a way
/// that pays off on long texts. These are short, and there are thousands.
fn contains(text: &str, term: &str) -> bool {
    let (text, term) = (text.as_bytes(), term.as_bytes());
    let Some((first, rest)) = term.split_first() else { return true };
    let Some(last_start) = text.len().checked_sub(term.len()) else { return false };
    let mut at = 0;
    while let Some(offset) = text[at..=last_start].iter().position(|b| b == first) {
        at += offset + 1;
        if text[at..].starts_with(rest) {
            return true;
        }
        if at > last_start {
            break;
        }
    }
    false
}

#[derive(Clone, PartialEq, Default)]
pub struct Matched {
    /// Indices of the issues that pass the filters, in display order.
    pub order: Vec<u32>,
    /// Per status, what the other filters let through, so that the sidebar can
    /// show what each status would add.
    pub facets: [u32; 5],
    pub points: u32,
}

pub fn matching(issues: &[Issue], sorted: &[u32], filters: &Filters) -> Matched {
    let mut out = Matched::default();
    for &index in sorted {
        let issue = &issues[index as usize];
        if filters.priority.is_some_and(|p| p != issue.priority) || filters.assignee.is_some_and(|a| a != issue.assignee) {
            continue;
        }
        if !filters.terms.iter().all(|term| contains(&issue.title_lc, term)) {
            continue;
        }
        out.facets[issue.status as usize] += 1;
        if filters.statuses == 0 || filters.statuses & (1 << issue.status) != 0 {
            out.order.push(index);
            out.points += issue.points as u32;
        }
    }
    out
}

#[derive(Clone, PartialEq, Default)]
pub struct BoardColumn {
    /// The first cards of the column.
    pub cards: Vec<Issue>,
    /// How many it has in all.
    pub count: u32,
}

pub fn board_columns(issues: &[Issue], matched: &[u32]) -> [BoardColumn; 5] {
    let mut columns: [BoardColumn; 5] = Default::default();
    for &index in matched {
        let issue = &issues[index as usize];
        let column = &mut columns[issue.status as usize];
        if (column.count as usize) < CARDS {
            column.cards.push(issue.clone());
        }
        column.count += 1;
    }
    columns
}

/// A batch of changes as a server would push them.
pub fn tick(issues: &mut [Issue], random: &mut Random, now: u32) {
    for _ in 0..TICK {
        let issue = &mut issues[random.next() % issues.len()];
        issue.updated = now;
        match random.next() % 4 {
            0 => issue.status = (issue.status + 1) % STATUSES.len() as u8,
            1 => issue.priority = (random.next() % PRIORITIES.len()) as u8,
            2 => issue.assignee = (random.next() % PEOPLE.len()) as u8,
            _ => issue.comments = (issue.comments + 1).min(8),
        }
    }
}

/// 1234567 as "1,234,567".
pub fn fmt(n: usize) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

pub fn ago(now: u32, then: u32) -> String {
    match now.saturating_sub(then) {
        0 => "just now".into(),
        m @ 1..60 => format!("{m}m ago"),
        m @ 60..1440 => format!("{}h ago", m / 60),
        m => format!("{}d ago", m / 1440),
    }
}

/// The indices of the labels in `mask`.
pub fn labels_of(mask: u16) -> impl Iterator<Item = usize> {
    (0..LABELS.len()).filter(move |k| mask & (1 << k) != 0)
}

pub fn description(issue: &Issue) -> String {
    let id = issue.id as usize;
    format!(
        "{}: {}, and {}.",
        OPENERS[id % OPENERS.len()],
        DETAILS[(id * 7) % DETAILS.len()],
        DETAILS[(id * 3 + 1) % DETAILS.len()]
    )
}

#[derive(Clone, PartialEq)]
pub struct Comment {
    pub key: u32,
    pub author: usize,
    pub at: u32,
    pub text: &'static str,
}

pub fn activity(issue: &Issue) -> Vec<Comment> {
    let id = issue.id as usize;
    (0..issue.comments as usize)
        .map(|k| Comment {
            key: k as u32,
            author: (id * 7 + k * 13) % PEOPLE.len(),
            at: NOW - 1 - ((id * 97 + k * 389) % 129_600) as u32,
            text: COMMENTS[(id + k * 3) % COMMENTS.len()],
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn contains_agrees_with_the_standard_library() {
        let texts = ["", "a", "ab", "aab", "abab", "login redirect on mobile", "fix login", "nigol", "aaa", "aaab"];
        let terms = ["", "a", "b", "ab", "ba", "aab", "login", "mobile", "le", "x", "aaaa", "login redirect on mobile!"];
        for text in texts {
            for term in terms {
                assert_eq!(contains(text, term), text.contains(term), "{text:?} contains {term:?}");
            }
        }
    }

    #[test]
    fn issues_are_the_same_every_time() {
        let issues = generate(500);
        assert!(issues == generate(500));
        assert!(issues.iter().enumerate().all(|(i, issue)| issue.id as usize == i + 1));
        assert_eq!(&*issues[0].title_lc, issues[0].title.to_lowercase());
    }

    #[test]
    fn sorting_is_total_and_reversible() {
        let issues = generate(500);
        for (column, ..) in COLUMNS {
            let up = sort_issues(&issues, Sort { column, desc: false });
            assert_eq!(up.len(), 500);
            assert_eq!(sort_issues(&issues, Sort { column, desc: true }).len(), 500);
            let mut seen = up.clone();
            seen.sort_unstable();
            assert!(seen.iter().enumerate().all(|(i, &index)| i as u32 == index));
        }
        let by_title = sort_issues(&issues, Sort { column: Column::Title, desc: false });
        assert!(by_title.windows(2).all(|w| issues[w[0] as usize].title <= issues[w[1] as usize].title));
        // Equal issues are in the order of their ids, in both directions.
        let key = |index: &u32| (issues[*index as usize].status, issues[*index as usize].id);
        let up = sort_issues(&issues, Sort { column: Column::Status, desc: false });
        assert!(up.windows(2).all(|w| key(&w[0]) < key(&w[1])));
        let down = sort_issues(&issues, Sort { column: Column::Status, desc: true });
        assert!(down.windows(2).all(|w| {
            let ((a, a_id), (b, b_id)) = (key(&w[0]), key(&w[1]));
            a > b || (a == b && a_id < b_id)
        }));
    }

    #[test]
    fn matching_filters_and_counts() {
        let issues = generate(2000);
        let sorted = sort_issues(&issues, DEFAULT_SORT);
        let all = matching(&issues, &sorted, &Filters { terms: &[], statuses: 0, priority: None, assignee: None });
        assert_eq!(all.order, sorted);
        assert_eq!(all.facets.iter().sum::<u32>(), 2000);

        let terms = search_terms("  Login MOBILE ");
        assert_eq!(terms, ["login", "mobile"]);
        let found = matching(&issues, &sorted, &Filters { terms: &terms, statuses: 0b100, priority: None, assignee: None });
        assert!(!found.order.is_empty());
        for &index in &found.order {
            let issue = &issues[index as usize];
            assert!(issue.title_lc.contains("login") && issue.title_lc.contains("mobile") && issue.status == 2);
        }
        // The facets ignore the status filter itself.
        assert_eq!(found.facets[2] as usize, found.order.len());
        assert!(found.facets.iter().sum::<u32>() as usize > found.order.len());
        assert_eq!(found.points, found.order.iter().map(|&i| issues[i as usize].points as u32).sum::<u32>());
    }

    #[test]
    fn board_shows_the_first_cards_of_each_status() {
        let issues = generate(2000);
        let sorted = sort_issues(&issues, DEFAULT_SORT);
        let columns = board_columns(&issues, &sorted);
        assert_eq!(columns.iter().map(|c| c.count).sum::<u32>(), 2000);
        for (status, column) in columns.iter().enumerate() {
            assert_eq!(column.cards.len(), CARDS.min(column.count as usize));
            assert!(column.cards.iter().all(|card| card.status as usize == status));
        }
    }

    #[test]
    fn ticks_change_issues_and_stamp_them() {
        let mut issues = generate(2000);
        let before = issues.clone();
        tick(&mut issues, &mut Random(7), NOW + 1);
        let changed = issues.iter().zip(&before).filter(|(a, b)| a != b).count();
        assert!(changed > 150 && changed <= TICK);
        assert!(issues.iter().zip(&before).all(|(a, b)| a == b || a.updated == NOW + 1));
    }

    #[test]
    fn numbers_and_times_read_well() {
        assert_eq!([fmt(0), fmt(999), fmt(1000), fmt(1234567)], ["0", "999", "1,000", "1,234,567"]);
        assert_eq!([ago(10, 10), ago(10, 9), ago(100, 40), ago(5000, 0), ago(0, 5)], ["just now", "1m ago", "1h ago", "3d ago", "just now"]);
        assert_eq!(labels_of(0b1000000101).collect::<Vec<_>>(), [0, 2, 9]);
    }
}
