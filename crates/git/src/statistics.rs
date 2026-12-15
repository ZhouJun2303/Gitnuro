//! Bounded, local analysis of non-merge commits reachable from a pinned HEAD.
//! Only aggregates cross IPC. The commit sample is shared by filters and the lazy file view.
use crate::{cli, open_repo, Error};
use chrono::{DateTime, Datelike, NaiveDate, Timelike};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    path::Path,
    sync::{Arc, Mutex},
};

const LIMIT: usize = 50_000;
const FILE_LIMIT: usize = 400;

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Query {
    pub expected_head: Option<String>,
    pub since: Option<String>,
    pub until: Option<String>,
    pub hours: Option<[u16; 2]>,
    pub zone: Option<i16>,
    pub china: Option<bool>,
    pub author: String,
    pub hide_bots: bool,
    pub files: bool,
}

#[derive(Serialize)]
#[serde(untagged)]
pub enum Report {
    Activity(Box<Activity>),
    Files(Changes),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    pub head: String,
    pub sampled: usize,
    pub truncated: bool,
    pub shallow: bool,
    pub first: Option<String>,
    pub last: Option<String>,
    pub days: usize,
    pub streak: usize,
    pub contributors: usize,
    pub totals: Counts,
    pub half_hours: Vec<u32>,
    pub heat: [[u32; 24]; 7],
    pub zones: Vec<(i16, u32)>,
    pub kinds: Vec<(String, u32)>,
    pub scopes: Vec<(String, Scope)>,
    pub months: Vec<(String, Counts)>,
    pub authors: Vec<(String, String, Counts)>,
    pub china: bool,
    pub hours: [u16; 2],
    pub first_window: [u16; 2],
    pub samples: usize,
    pub confidence: u32,
    pub alternative: [u32; 2],
    pub median_last: Option<u16>,
    pub median_span: Option<u16>,
    pub night_days: usize,
    pub rest_days: usize,
    pub sustained_days: usize,
    pub after_shift: [u32; 7],
    pub night_slots: [u32; 4],
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Counts {
    pub total: u32,
    pub early: u32,
    pub late: u32,
    pub rest: u32,
    pub night: u32,
    pub index: u32,
    #[serde(skip)]
    outside: u32,
}

#[derive(Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub sampled: usize,
    pub truncated: bool,
    pub files: usize,
    pub added: u64,
    pub deleted: u64,
    pub binary: u32,
    pub hot: Vec<(String, u32)>,
    pub folders: Vec<(String, u32)>,
}

struct Commit {
    id: Box<str>,
    date: NaiveDate,
    minute: u16,
    zone: i16,
    author: usize,
    kind: &'static str,
    scope: Option<Box<str>>,
}

#[derive(Default, Serialize)]
pub struct Scope {
    pub total: u32,
    pub feat: u32,
    pub fix: u32,
}

struct Author {
    name: String,
    email: String,
    searchable: String,
    bot: bool,
}

#[derive(Default)]
struct History {
    commits: Vec<Commit>,
    authors: Vec<Author>,
    truncated: bool,
}

// Hold the cache lock only while selecting a slot. Concurrent requests for one
// snapshot share the Git invocation, while other repositories load independently.
type Slot = Arc<Mutex<Option<Arc<History>>>>;
static HISTORY: Mutex<VecDeque<((String, String), Slot)>> = Mutex::new(VecDeque::new());

fn history(path: &Path, head: &str, shallow: bool) -> Result<Arc<History>, Error> {
    if head.is_empty() {
        return Ok(Arc::default());
    }
    // Deepening a shallow clone can change reachability without moving HEAD.
    if shallow {
        return read_log(path, head).map(Arc::new);
    }
    let key = (cli::repo_key(path), head.to_owned());
    let slot = {
        let mut cache = HISTORY.lock().unwrap_or_else(|e| e.into_inner());
        let slot = cache
            .iter()
            .position(|(k, _)| *k == key)
            .and_then(|i| cache.remove(i))
            .map(|(_, s)| s)
            .unwrap_or_default();
        cache.push_front((key, Arc::clone(&slot)));
        cache.truncate(3);
        slot
    };
    let mut value = slot.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(history) = &*value {
        return Ok(Arc::clone(history));
    }
    let history = Arc::new(read_log(path, head)?);
    *value = Some(Arc::clone(&history));
    Ok(history)
}

fn read_log(path: &Path, head: &str) -> Result<History, Error> {
    let (output, clipped) = cli::run_capped(
        path,
        &[
            "log",
            "--no-merges",
            "--no-patch",
            "--no-notes",
            "--no-show-signature",
            "-z",
            &format!("--max-count={}", LIMIT + 1),
            "--format=%aI%x00%an%x00%ae%x00%s%x00%H",
            head,
            "--",
        ],
        12 * 1024 * 1024,
    )?;
    let mut history = History {
        truncated: clipped,
        ..Default::default()
    };
    let mut authors = HashMap::new();
    let mut fields = output.stdout.split(|&b| b == 0);
    while let (Some(time), Some(name), Some(email), Some(title), Some(hash)) = (
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
        fields.next(),
    ) {
        if history.commits.len() == LIMIT {
            history.truncated = true;
            break;
        }
        if hash.len() != head.len() || !hash.iter().all(u8::is_ascii_hexdigit) {
            history.truncated = true;
            continue;
        }
        let Ok(time) = DateTime::parse_from_rfc3339(&String::from_utf8_lossy(time)) else {
            history.truncated = true;
            continue;
        };
        let identity = if email.is_empty() { name } else { email };
        let author = *authors
            .entry(identity.to_ascii_lowercase())
            .or_insert_with(|| {
                let name = String::from_utf8_lossy(name)
                    .chars()
                    .take(128)
                    .collect::<String>();
                let email = String::from_utf8_lossy(email)
                    .chars()
                    .take(254)
                    .collect::<String>();
                let searchable = format!("{name} {email}").to_lowercase();
                let bot = [
                    "[bot]",
                    "dependabot",
                    "renovate-bot",
                    "github-actions",
                    "-bot@",
                    "jenkins@",
                ]
                .iter()
                .any(|s| searchable.contains(s));
                history.authors.push(Author {
                    name,
                    email,
                    searchable,
                    bot,
                });
                history.authors.len() - 1
            });
        let title = String::from_utf8_lossy(&title[..title.len().min(96)]);
        let prefix = title
            .split_once([':', '：'])
            .map_or("", |(p, _)| p.trim().trim_end_matches('!'));
        let (verb, scope) = prefix
            .split_once('(')
            .map_or((prefix, None), |(verb, rest)| {
                (
                    verb,
                    rest.strip_suffix(')')
                        .map(str::trim)
                        .filter(|s| !s.is_empty()),
                )
            });
        let kind = [
            "feat", "fix", "perf", "refactor", "docs", "test", "style", "chore", "build", "ci",
            "revert", "art",
        ]
        .into_iter()
        .find(|s| s.eq_ignore_ascii_case(verb))
        .unwrap_or("other");
        history.commits.push(Commit {
            id: String::from_utf8_lossy(hash).into(),
            date: time.date_naive(),
            minute: (time.hour() * 60 + time.minute()) as u16,
            zone: (time.offset().local_minus_utc() / 60) as i16,
            author,
            kind,
            scope: scope.filter(|_| kind != "other").map(Into::into),
        });
    }
    Ok(history)
}

pub fn report(path: &Path, query: &Query) -> Result<Report, Error> {
    let date = |s: &str| {
        s.parse::<NaiveDate>()
            .map_err(|e| Error::Git(e.to_string()))
    };
    let since = query
        .since
        .as_deref()
        .map(date)
        .transpose()?
        .unwrap_or(NaiveDate::MIN);
    let until = query
        .until
        .as_deref()
        .map(date)
        .transpose()?
        .unwrap_or(NaiveDate::MAX);
    if since > until
        || query
            .hours
            .is_some_and(|[a, b]| a >= b || b > 1440 || a % 30 != 0 || b % 30 != 0)
    {
        return Err(Error::Git("Invalid statistics range".into()));
    }
    let repo = open_repo(path)?;
    let head = repo
        .head()?
        .id()
        .map(|id| id.to_string())
        .unwrap_or_default();
    if query
        .expected_head
        .as_ref()
        .is_some_and(|expected| expected != &head)
    {
        return Err(Error::Git("statistics-head-changed".into()));
    }
    let shallow = repo.is_shallow();
    let history = cli::with_shared_read(|| history(path, &head, shallow))?;
    let needle = query.author.trim().to_lowercase();
    let include: Vec<_> = history
        .authors
        .iter()
        .map(|a| !(query.hide_bots && a.bot) && a.searchable.contains(&needle))
        .collect();
    let mut zones = BTreeMap::new();
    let commits: Vec<_> = history
        .commits
        .iter()
        .filter(|c| {
            if !include[c.author] || !(since..=until).contains(&c.date) {
                return false;
            }
            *zones.entry(c.zone).or_default() += 1;
            query.zone.is_none_or(|z| z == c.zone)
        })
        .collect();
    if query.files {
        return cli::with_shared_read(|| files(path, &commits)).map(Report::Files);
    }
    let china = query
        .china
        .unwrap_or_else(|| commits.iter().filter(|c| c.zone == 480).count() * 2 > commits.len());
    let mut result = analyze(&commits, &history, query.hours, china);
    result.head = head;
    result.shallow = shallow;
    result.zones = ranked(zones, 64);
    Ok(Report::Activity(Box::new(result)))
}

fn ranked<K: Ord>(items: BTreeMap<K, u32>, limit: usize) -> Vec<(K, u32)> {
    let mut list: Vec<_> = items.into_iter().collect();
    list.sort_unstable_by(|(a, x), (b, y)| y.cmp(x).then(a.cmp(b)));
    list.truncate(limit);
    list
}

// State Council holiday schedules. Only overrides to the Sat/Sun rule are needed.
fn rest_day(date: NaiveDate, china: bool) -> bool {
    if china {
        let key = date.year() * 10000 + date.month() as i32 * 100 + date.day() as i32;
        match key {
            20240204 | 20240218 | 20240407 | 20240428 | 20240511 | 20240914 | 20240929
            | 20241012 | 20250126 | 20250208 | 20250427 | 20250928 | 20251011 | 20260104
            | 20260214 | 20260228 | 20260509 | 20260920 | 20261010 => return false,
            20240101
            | 20240210..=20240217
            | 20240404..=20240406
            | 20240501..=20240505
            | 20240610
            | 20240915..=20240917
            | 20241001..=20241007
            | 20250101
            | 20250128..=20250204
            | 20250404..=20250406
            | 20250501..=20250505
            | 20250531..=20250602
            | 20251001..=20251008
            | 20260101..=20260103
            | 20260215..=20260223
            | 20260404..=20260406
            | 20260501..=20260505
            | 20260619..=20260621
            | 20260925..=20260927
            | 20261001..=20261007 => return true,
            _ => {}
        }
    }
    date.weekday().number_from_monday() > 5
}

impl Counts {
    fn record(&mut self, minute: u16, rest: bool, [start, end]: [u16; 2]) {
        self.total += 1;
        self.outside += u32::from(!(start..end).contains(&minute));
        self.night += u32::from(!(360..1380).contains(&minute));
        if rest {
            self.rest += 1;
        } else if minute < start {
            self.early += 1;
        } else if minute >= end {
            self.late += 1;
        }
    }

    // code996's adjusted share weights in-window commits by the rest-day ratio.
    // Actual off-hours counts above are disjoint and independent of this estimate.
    fn finish(&mut self) {
        let n = u64::from(self.total);
        if n > 0 {
            let outside = u64::from(self.outside);
            let adjusted = outside + ((n - outside) * u64::from(self.rest) + n / 2) / n;
            self.index = (adjusted * 100).div_ceil(n) as u32 * 3;
        }
    }
}

struct Day {
    first: u16,
    last: u16,
    hours: u32,
    rest: bool,
}

fn median(values: &mut [u16]) -> Option<u16> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let mid = values.len() / 2;
    Some((values[mid] + values[(values.len() - 1) / 2]).div_ceil(2))
}

fn analyze(
    commits: &[&Commit],
    history: &History,
    manual: Option<[u16; 2]>,
    china: bool,
) -> Activity {
    let mut days = BTreeMap::new();
    let mut half_hours = vec![0; 48];
    let mut heat = [[0; 24]; 7];
    let mut kinds = BTreeMap::new();
    let mut scopes = HashMap::<&str, Scope>::new();
    for c in commits {
        let day = days.entry(c.date).or_insert_with(|| Day {
            first: c.minute,
            last: c.minute,
            hours: 0,
            rest: rest_day(c.date, china),
        });
        day.first = day.first.min(c.minute);
        day.last = day.last.max(c.minute);
        day.hours |= 1 << (c.minute / 60);
        half_hours[c.minute as usize / 30] += 1;
        heat[c.date.weekday().num_days_from_sunday() as usize][c.minute as usize / 60] += 1;
        *kinds.entry(c.kind.to_owned()).or_default() += 1;
        if let Some(scope) = c.scope.as_deref() {
            let counts = scopes.entry(scope).or_default();
            counts.total += 1;
            counts.feat += u32::from(c.kind == "feat");
            counts.fix += u32::from(c.kind == "fix");
        }
    }
    let mut scopes: Vec<_> = scopes.into_iter().collect();
    scopes.sort_unstable_by(|(a, x), (b, y)| y.total.cmp(&x.total).then(a.cmp(b)));
    let scopes = scopes
        .into_iter()
        .take(12)
        .map(|(s, c)| (s.to_owned(), c))
        .collect();

    let mut firsts = Vec::new();
    let mut lasts = Vec::new();
    let mut spans = Vec::new();
    let (mut rest_days, mut sustained_days, mut night_days) = (0, 0, 0);
    let (mut previous, mut run, mut streak) = (None, 0, 0);
    for (&date, day) in &days {
        run = if previous == date.pred_opt() {
            run + 1
        } else {
            1
        };
        previous = Some(date);
        streak = streak.max(run);
        night_days += usize::from(day.first < 360 || day.last >= 1380);
        if day.rest {
            rest_days += 1;
            sustained_days += usize::from(day.hours.count_ones() >= 3);
        } else {
            if (300..=720).contains(&day.first) {
                firsts.push(day.first);
            }
            lasts.push(day.last);
            if day.first != day.last {
                spans.push(day.last - day.first);
            }
        }
    }
    let samples = firsts.len();
    firsts.sort_unstable();
    let quantile = |p| firsts.get(samples.saturating_sub(1) * p / 100).copied();
    let start = quantile(10).unwrap_or(540) / 30 * 30;
    let upper = quantile(20).unwrap_or(570) / 30 * 30;
    let hours = manual.unwrap_or([start, start + 540]);
    let mut after_shift = [0; 7];
    let mut night_slots = [0; 4];
    // Count a calendar day at most once in each time band, even across authors.
    for day in days.values() {
        for (slot, mask) in night_slots
            .iter_mut()
            .zip([0b11 << 21, 1 << 23, 0b11, 0b1111 << 2])
        {
            *slot += u32::from(day.hours & mask != 0);
        }
    }
    let mut authors = HashMap::<usize, Counts>::new();
    let mut months = BTreeMap::<(i32, u32), Counts>::new();
    let mut totals = Counts::default();
    let mut scenarios: [Counts; 3] = Default::default();
    for c in commits {
        let rest = days[&c.date].rest;
        if !rest && c.minute >= hours[1] {
            after_shift[c.date.weekday().num_days_from_sunday() as usize] += 1;
        }
        totals.record(c.minute, rest, hours);
        months
            .entry((c.date.year(), c.date.month()))
            .or_default()
            .record(c.minute, rest, hours);
        authors
            .entry(c.author)
            .or_default()
            .record(c.minute, rest, hours);
        for (i, alt) in scenarios.iter_mut().enumerate() {
            let shift = 540 + i as u16 * 30;
            alt.record(c.minute, rest, [shift, shift + 540]);
        }
    }
    totals.finish();
    let mut alternative = scenarios.map(|mut s| {
        s.finish();
        s.index
    });
    alternative.sort_unstable();
    let contributors = authors.len();
    let mut authors: Vec<_> = authors.into_iter().collect();
    authors.sort_unstable_by(|(a, x), (b, y)| y.total.cmp(&x.total).then(a.cmp(b)));
    let authors = authors
        .into_iter()
        .take(30)
        .map(|(id, mut counts)| {
            let author = &history.authors[id];
            counts.finish();
            (author.name.clone(), author.email.clone(), counts)
        })
        .collect();
    let months = months
        .into_iter()
        .rev()
        .take(36)
        .map(|((y, m), mut counts)| {
            counts.finish();
            (format!("{y:04}-{m:02}"), counts)
        })
        .collect();
    Activity {
        head: String::new(),
        shallow: false,
        sampled: history.commits.len(),
        truncated: history.truncated,
        first: days.keys().next().map(ToString::to_string),
        last: days.keys().next_back().map(ToString::to_string),
        days: days.len(),
        streak,
        contributors,
        totals,
        half_hours,
        heat,
        zones: Vec::new(),
        kinds: ranked(kinds, 16),
        scopes,
        months,
        authors,
        china,
        hours,
        first_window: [start, upper.clamp(start + 30, start + 60).min(720)],
        samples,
        confidence: (90.0 * samples as f64 / (samples + 50) as f64).round() as u32,
        alternative: [alternative[0], alternative[2]],
        median_last: median(&mut lasts),
        median_span: median(&mut spans),
        night_days,
        rest_days,
        sustained_days,
        after_shift,
        night_slots,
    }
}

fn files(path: &Path, commits: &[&Commit]) -> Result<Changes, Error> {
    let mut result = Changes {
        sampled: commits.len().min(FILE_LIMIT),
        ..Default::default()
    };
    if commits.is_empty() {
        return Ok(result);
    }
    // Send only IDs parsed from our own log. Avoid path quoting, external diffs,
    // rename matching and one process per commit.
    let mut ids = String::new();
    for commit in commits.iter().take(FILE_LIMIT) {
        ids.push_str(&commit.id);
        ids.push('\n');
    }
    let (out, clipped) = cli::run_stdin_capped(
        path,
        &[
            "diff-tree",
            "--stdin",
            "--root",
            "-r",
            "-z",
            "--numstat",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--no-commit-id",
        ],
        ids.as_bytes(),
        4 * 1024 * 1024,
    )?;
    result.truncated = clipped;
    let mut paths = BTreeMap::new();
    let mut folders = BTreeMap::new();
    // Ignore a partial trailing path if capped.
    for row in out.stdout.split_inclusive(|&b| b == 0) {
        let Some(row) = row.strip_suffix(&[0]) else {
            break;
        };
        let mut fields = row.splitn(3, |&b| b == b'\t');
        let (Some(added), Some(deleted), Some(file)) =
            (fields.next(), fields.next(), fields.next())
        else {
            continue;
        };
        if added == b"-" {
            result.binary += 1;
        } else {
            result.added += String::from_utf8_lossy(added)
                .parse::<u64>()
                .unwrap_or_default();
            result.deleted += String::from_utf8_lossy(deleted)
                .parse::<u64>()
                .unwrap_or_default();
        }
        let file = String::from_utf8_lossy(file);
        let folder = file.split_once('/').map_or("./", |(dir, _)| dir);
        *folders.entry(folder.to_string()).or_default() += 1;
        *paths.entry(file.into_owned()).or_default() += 1;
    }
    result.files = paths.len();
    result.hot = ranked(paths, 24);
    result.folders = ranked(folders, 12);
    Ok(result)
}
