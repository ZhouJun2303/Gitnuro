mod common;

use awegit_git::statistics::{report, Activity, Query, Report};
use common::TempRepo;
use std::fs;

fn repo() -> TempRepo {
    let repo =
        TempRepo::new_in(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../.lab"));
    repo.git(&["init", "-b", "main"]);
    repo.git(&["config", "core.autocrlf", "false"]);
    repo
}

fn save(repo: &TempRepo, time: &str, author: &str, title: &str) {
    repo.git(&[
        "commit",
        "--allow-empty",
        "--author",
        author,
        "--date",
        time,
        "-m",
        title,
    ]);
}

fn activity(repo: &TempRepo, query: Query) -> Box<Activity> {
    let Report::Activity(value) = report(&repo.path, &query).unwrap() else {
        panic!()
    };
    value
}

#[test]
fn author_local_time_half_hours_filters_and_index() {
    let repo = repo();
    assert_eq!(activity(&repo, Query::default()).totals.total, 0);
    let author = "A <a@test.com>";
    for (date, msg) in [
        ("2025-03-07T09:35:00+08:00", "feat(ui): morning"),
        ("2025-03-07T18:29:00+08:00", "fix!: last minute"),
        ("2025-03-07T18:30:00+08:00", "fix: boundary"),
        ("2025-03-08T00:20:00+08:00", "outside"),
        ("2025-03-08T11:00:00+08:00", "lunch"),
        ("2025-03-08T12:05:00+08:00", "docs：说明"),
    ] {
        save(&repo, date, author, msg);
    }
    let a = activity(&repo, Query::default());
    assert_eq!(a.hours, [570, 1110]);
    assert_eq!(
        (
            a.days,
            a.streak,
            a.night_days,
            a.rest_days,
            a.sustained_days
        ),
        (2, 2, 1, 1, 1)
    );
    assert_eq!(a.half_hours[0], 1);
    assert_eq!(a.heat[6][0], 1);
    assert_eq!(a.heat.iter().flatten().sum::<u32>(), 6);
    assert_eq!(a.totals.index, 201); // (2 outside + 4 * 3/6) / 6
    assert_eq!(a.after_shift[5], 1);
    assert_eq!(a.night_slots, [0, 0, 1, 0]);
    assert_eq!(
        (a.totals.late, a.totals.early, a.totals.rest, a.totals.night),
        (1, 0, 3, 1)
    );
    assert_eq!(a.median_span, Some(535));
    assert_eq!(a.kinds[0], ("fix".into(), 2));
    assert_eq!(a.scopes[0].0, "ui");
    assert_eq!(a.scopes[0].1.feat, 1);
    assert_eq!(a.months[0].1.counts.index, a.totals.index);
    let month = &a.months[0].1;
    assert_eq!(
        (
            month.days,
            month.off_days,
            month.rest_days,
            month.night_days
        ),
        (2, 2, 1, 1)
    );
    assert_eq!(a.authors[0].counts.total, 6);
    save(
        &repo,
        "2025-04-01T23:59:00-07:00",
        "CI[bot] <ci@example.com>",
        "ci: bot",
    );
    let all = activity(&repo, Query::default());
    assert_ne!(all.head, a.head);
    assert!(report(
        &repo.path,
        &Query {
            expected_head: Some(a.head),
            files: true,
            ..Default::default()
        }
    )
    .is_err());
    assert_eq!(all.last.as_deref(), Some("2025-04-01"));
    assert_eq!(all.zones, vec![(480, 6), (-420, 1)]);
    assert_eq!(all.contributors, 2);
    assert_eq!(
        activity(
            &repo,
            Query {
                hide_bots: true,
                ..Default::default()
            }
        )
        .totals
        .total,
        6
    );
    let one = activity(
        &repo,
        Query {
            zone: Some(-420),
            author: "EXAMPLE".into(),
            ..Default::default()
        },
    );
    assert_eq!(one.totals.total, 1);
    assert_eq!(one.totals.index, 300);
    assert_eq!(one.hours, [540, 1080]);
    assert_eq!(one.confidence, 0);
    let friday = activity(
        &repo,
        Query {
            since: Some("2025-03-07".into()),
            until: Some("2025-03-07".into()),
            hours: Some([600, 1140]),
            ..Default::default()
        },
    );
    assert_eq!(
        (friday.totals.total, friday.totals.early, friday.totals.late),
        (3, 1, 0)
    );
    assert!(report(
        &repo.path,
        &Query {
            hours: Some([600, 540]),
            ..Default::default()
        }
    )
    .is_err());
}

fn import_history(repo: &TempRepo, write: impl FnOnce(&mut std::process::ChildStdin)) {
    use std::process::{Command, Stdio};
    let mut import = Command::new("git")
        .current_dir(&repo.path)
        .args(["fast-import", "--quiet"])
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = import.stdin.take().unwrap();
    write(&mut input);
    drop(input);
    assert!(import.wait().unwrap().success());
}

#[test]
fn all_months_and_file_totals_include_the_first_commit() {
    use std::io::Write;
    let repo = repo();
    import_history(&repo, |input| {
        // Forty-eight active months, including an early peak with two commits per night.
        for month in 0..48 {
            for n in 0..24 {
                let date = chrono::NaiveDate::from_ymd_opt(
                    2020 + month / 12,
                    (month % 12 + 1) as u32,
                    1 + n / 2,
                )
                .unwrap();
                let hour = if month == 0 { 23 } else { 11 };
                let stamp = date
                    .and_hms_opt(hour, n % 2, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp();
                let body = stamp.to_string();
                writeln!(input, "commit refs/heads/main\ncommitter Dev <dev@example.com> {stamp} +0000\ndata 4\ntest\nM 100644 inline data.txt\ndata {}\n{body}\n", body.len()).unwrap();
            }
        }
    });
    let a = activity(&repo, Query::default());
    assert!(!a.truncated);
    assert_eq!(a.months.len(), 48);
    let (key, first) = a.months.last().unwrap();
    assert_eq!(key, "2020-01");
    assert_eq!(
        (
            first.days,
            first.off_days,
            first.night_days,
            first.rest_days
        ),
        (12, 12, 12, 4)
    );
    assert_eq!((first.counts.index, first.counts.night), (300, 24));
    assert_eq!(a.months[0].1.night_days, 0);
    assert_eq!(a.totals.total, 1152);
    let Report::Files(files) = report(
        &repo.path,
        &Query {
            files: true,
            ..Default::default()
        },
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(
        (files.sampled, files.added, files.deleted),
        (1152, 1152, 1151)
    );
    assert_eq!(files.hot, vec![("data.txt".into(), 1152)]);
}

#[test]
fn chinese_holidays_and_make_up_weekends_are_optional() {
    let repo = repo();
    for day in ["2026-01-01", "2026-01-04", "2026-02-18"] {
        save(
            &repo,
            &format!("{day}T10:00:00+08:00"),
            "A <a@test.com>",
            "hello",
        );
    }
    let auto = activity(&repo, Query::default());
    assert!(auto.china);
    assert_eq!((auto.totals.rest, auto.samples), (2, 1));
    let plain = activity(
        &repo,
        Query {
            china: Some(false),
            ..Default::default()
        },
    );
    assert_eq!((plain.totals.rest, plain.samples), (1, 2));
}

#[test]
fn files_follow_filtered_commit_ids_and_preserve_names() {
    let repo = repo();
    let file = repo.path.join("文 件.txt");
    fs::write(&file, "one\n").unwrap();
    repo.git(&["add", "."]);
    save(
        &repo,
        "2025-01-02T08:01:00+00:00",
        "A <a@test.com>",
        "first",
    );
    fs::write(&file, "two\nthree\n").unwrap();
    fs::write(repo.path.join("photo.bin"), b"\0\x01").unwrap();
    repo.git(&["add", "."]);
    save(
        &repo,
        "2025-01-03T08:02:00+00:00",
        "B <b@test.com>",
        "second",
    );
    let changes = |author: &str| {
        let Report::Files(f) = report(
            &repo.path,
            &Query {
                files: true,
                author: author.into(),
                ..Default::default()
            },
        )
        .unwrap() else {
            panic!()
        };
        f
    };
    let both = changes("");
    assert_eq!(
        (
            both.sampled,
            both.files,
            both.added,
            both.deleted,
            both.binary
        ),
        (2, 2, 3, 1, 1)
    );
    assert_eq!(both.hot[0], ("文 件.txt".into(), 2));
    let first = changes("a@");
    assert_eq!(
        (
            first.sampled,
            first.files,
            first.added,
            first.deleted,
            first.binary
        ),
        (1, 1, 1, 0, 0)
    );
    assert_eq!(changes("unknown").files, 0);
}

#[test]
fn offset_filter_and_analysis_clock_are_independent_and_files_follow_projected_dates() {
    let repo = repo();
    save(&repo, "2026-01-01T10:00:00+08:00", "A <a@test>", "holiday");
    save(&repo, "2026-01-01T10:00:00+05:30", "B <b@test>", "weekday");
    save(&repo, "2026-01-01T00:15:00+05:45", "B <b@test>", "midnight");
    let a = activity(&repo, Query::default());
    assert!(a.mixed_calendar);
    assert_eq!(
        (a.days, a.rest_days, a.totals.rest, a.totals.early),
        (1, 1, 1, 1)
    );
    assert_eq!((a.authors[0].min_zone, a.authors[0].max_zone), (330, 345));
    let mut query = Query {
        since: Some("2025-12-31".into()),
        until: Some("2025-12-31".into()),
        zone: Some(345),
        ..Default::default()
    };
    let files = |q: &Query| {
        let Report::Files(f) = report(
            &repo.path,
            &Query {
                files: true,
                ..q.clone()
            },
        )
        .unwrap() else {
            panic!()
        };
        f.sampled
    };
    assert_eq!(files(&query), 0);
    query.clock = Some(0);
    let utc = activity(&repo, query.clone());
    assert_eq!(utc.months[0].0, "2025-12");
    assert_eq!(utc.half_hours[37], 1);
    assert_eq!(utc.totals.night, 0);
    assert_eq!(files(&query), 1);
    query.clock = Some(841);
    assert!(report(&repo.path, &query).is_err());
}

#[test]
fn person_days_are_deduplicated_scored_without_bots_and_paged() {
    use std::io::Write;
    let repo = repo();
    import_history(&repo, |input| {
        for i in 0..33 {
            let name = if i == 0 {
                "ci[bot]".to_string()
            } else {
                format!("dev{i}")
            };
            // Five weekdays, four commits per day. The last author has too little data.
            for n in 0..if i == 32 { 1 } else { 20 } {
                let hour = if i == 1 { 23 } else { 10 };
                let timestamp = chrono::NaiveDate::from_ymd_opt(2025, 3, 3 + n / 4)
                    .unwrap()
                    .and_hms_opt(hour, n % 4, 0)
                    .unwrap()
                    .and_utc()
                    .timestamp();
                writeln!(input, "commit refs/heads/main\ncommitter {name} <{name}@example.com> {timestamp} +0000\ndata 4\ntest\n").unwrap();
            }
        }
    });
    let a = activity(&repo, Query::default());
    assert_eq!((a.contributors, a.authors.len()), (33, 30));
    assert_eq!(
        (a.workload.days, a.workload.total, a.workload.night_days),
        (156, 621, 5)
    );
    assert_eq!(a.workload.fatigue, Some(8));
    let query = Query {
        author_page: Some(1),
        expected_head: Some(a.head.clone()),
        ..Default::default()
    };
    let Report::Authors(page) = report(&repo.path, &query).unwrap() else {
        panic!()
    };
    assert_eq!(page.len(), 3);
    assert!(page
        .iter()
        .all(|p| !a.authors.iter().any(|other| p.email == other.email)));
    assert_eq!(page[2].name, "dev32");
    assert_eq!(page[2].workload.fatigue, None);
    let by_name = |name: &str| {
        &a.authors
            .iter()
            .chain(&page)
            .find(|p| p.name == name)
            .unwrap()
            .workload
    };
    assert_eq!(by_name("ci[bot]").fatigue, None);
    assert_eq!(by_name("dev1").fatigue, Some(80));
    assert_eq!(by_name("dev2").fatigue, Some(0));
    let Report::Authors(filtered) = report(
        &repo.path,
        &Query {
            hide_bots: true,
            ..query
        },
    )
    .unwrap() else {
        panic!()
    };
    assert_eq!(filtered.len(), 2);
}

#[test]
fn repeated_late_finishes_survive_daytime_volume_and_match_the_90_day_filter() {
    use std::io::Write;
    let repo = repo();
    import_history(&repo, |input| {
        // Busy daytime history. In the recent window, one week of late finishes
        // with only two evening pushes among twenty commits per day.
        for (year, month, start) in [(2024, 6, 3), (2025, 3, 3)] {
            for day in start..start + 5 {
                for n in 0..20 {
                    let hour = if year == 2024 {
                        9
                    } else if n >= 18 {
                        22
                    } else {
                        10
                    };
                    let stamp = chrono::NaiveDate::from_ymd_opt(year, month, day)
                        .unwrap()
                        .and_hms_opt(hour, n, 0)
                        .unwrap()
                        .and_utc()
                        .timestamp();
                    writeln!(input, "commit refs/heads/main\ncommitter Dev <dev@example.com> {stamp} +0000\ndata 4\ntest\n").unwrap();
                }
            }
        }
    });
    let all = activity(
        &repo,
        Query {
            as_of: Some("2025-03-31".into()),
            ..Default::default()
        },
    );
    let recent = all.recent.unwrap();
    assert_eq!(all.hours, [540, 1080]);
    assert_eq!(recent.hours, [600, 1140]);
    assert_eq!(
        (
            recent.overtime.workdays,
            recent.overtime.late,
            recent.overtime.very_late
        ),
        (5, 5, 5)
    );
    assert_eq!(
        (
            recent.workload.total,
            recent.workload.off,
            recent.workload.night_days
        ),
        (100, 10, 0)
    );
    assert_eq!(recent.workload.fatigue, Some(47));
    let scoped = activity(
        &repo,
        Query {
            since: Some("2025-01-01".into()),
            until: Some("2025-03-31".into()),
            ..Default::default()
        },
    );
    assert_eq!(scoped.workload.fatigue, recent.workload.fatigue);
    assert_eq!(scoped.authors[0].workload.fatigue, scoped.workload.fatigue);
    let shifted = activity(
        &repo,
        Query {
            as_of: Some("2025-03-31".into()),
            hours: Some([540, 1200]),
            ..Default::default()
        },
    );
    let shifted = shifted.recent.unwrap();
    assert_eq!(
        (shifted.workload.late_days, shifted.workload.very_late_days),
        (5, 0)
    );
    assert!(shifted.workload.fatigue < recent.workload.fatigue);
    let stale = activity(
        &repo,
        Query {
            as_of: Some("2026-03-31".into()),
            ..Default::default()
        },
    );
    assert_eq!(stale.recent.unwrap().workload.fatigue, None);
}
