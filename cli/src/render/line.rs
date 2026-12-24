//! `--quiet`: what a run came to, in one line for a log.
//!
//! A scheduled run is read weeks later, among others like it. So the line says
//! when, what went, and everything that did not go as asked, and nothing that is
//! zero. What failed is named on stderr beside it.

use super::tree::format_size;
use crate::space::Volume;
use disk_tools_core::{CleanOutcome, CleanPlan, Ended};
use std::time::{SystemTime, UNIX_EPOCH};

/// What a preview would come to.
pub fn preview(plan: &CleanPlan, unreadable: usize, now: SystemTime) -> String {
    let going = plan.candidates.iter().filter(|it| it.removes()).count();
    let mut said = vec![format!(
        "would remove {going}, {}",
        format_size(plan.reclaimable)
    )];
    let commands = plan.candidates.iter().flat_map(|it| it.commands()).count();
    count(&mut said, commands, "to run");
    left(&mut said, plan, unreadable);
    line(now, "preview", &said)
}

/// A `clean` that wanted a yes and removed nothing.
pub fn refused(waiting: usize, now: SystemTime) -> String {
    let said = [format!("refused, {waiting} need --yes; removed 0")];
    line(now, "clean", &said)
}

pub fn outcome(
    plan: &CleanPlan,
    outcome: &CleanOutcome,
    volumes: &[Volume],
    unreadable: usize,
    now: SystemTime,
) -> String {
    let mut said = vec![format!(
        "removed {}, {}",
        outcome.count(),
        format_size(outcome.reclaimed())
    )];
    let ran = |wanted: fn(&Ended) -> bool| {
        let ended = outcome.ran.iter().map(|it| &it.ended);
        ended.filter(|it| wanted(it)).count()
    };
    count(&mut said, ran(|it| *it == Ended::Done), "run");
    let skipped = ran(|it| matches!(it, Ended::Skipped(_)));
    count(&mut said, skipped, "skipped");
    let failed = ran(|it| matches!(it, Ended::Failed(_))) + outcome.failed.len();
    count(&mut said, failed, "failed");
    left(&mut said, plan, unreadable);
    for volume in volumes {
        let (sign, change) = match volume.free_after.checked_sub(volume.free_before) {
            Some(more) => ('+', more),
            None => ('-', volume.free_before - volume.free_after),
        };
        said.push(format!(
            "free on {} {} ({sign}{})",
            volume.path.display(),
            format_size(volume.free_after),
            format_size(change)
        ));
    }
    line(now, "clean", &said)
}

fn left(said: &mut Vec<String>, plan: &CleanPlan, unreadable: usize) {
    count(said, plan.excluded.len(), "not touched");
    // Under launchd this is where a missing Full Disk Access shows.
    count(said, unreadable, "unreadable");
}

fn count(said: &mut Vec<String>, count: usize, what: &str) {
    if count > 0 {
        said.push(format!("{count} {what}"));
    }
}

fn line(now: SystemTime, verb: &str, said: &[String]) -> String {
    format!("{} {verb}: {}\n", utc(now), said.join(", "))
}

/// `2026-12-24T03:00:05Z`. In UTC, as the offset of a local time is not to be had
/// from the standard library.
fn utc(at: SystemTime) -> String {
    let secs = at.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
    let (days, rest) = (secs / 86400, secs % 86400);
    // Years counted from March, so that a leap day is the last of one.
    let days = days + 719_468;
    let era = days / 146_097;
    let of_era = days % 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        rest / 3600,
        rest % 3600 / 60,
        rest % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use disk_tools_core::{ExcludeReason, Excluded, Reclaimed, TrashFailure};
    use std::time::Duration;

    #[test]
    fn the_time_is_the_one_date_would_print() {
        // Against `date -u -r <secs> +%FT%TZ`.
        for (secs, said) in [
            (0, "1970-01-01T00:00:00Z"),
            (951_782_400, "2000-02-29T00:00:00Z"),
            (1_709_251_199, "2024-02-29T23:59:59Z"),
            (1_735_689_599, "2024-12-31T23:59:59Z"),
            (4_107_542_400, "2100-03-01T00:00:00Z"),
        ] {
            assert_eq!(utc(UNIX_EPOCH + Duration::from_secs(secs)), said);
        }
    }

    #[test]
    fn it_says_what_happened_and_no_zeroes() {
        let mut plan = CleanPlan::default();
        let mut done = CleanOutcome {
            purged: Reclaimed {
                paths: vec!["/a".into(), "/b".into()],
                bytes: 3 << 30,
            },
            ..CleanOutcome::default()
        };
        let volume = Volume {
            path: "/".into(),
            free_before: 5 << 30,
            free_after: 8 << 30,
        };
        assert_eq!(
            outcome(&plan, &done, &[volume], 0, UNIX_EPOCH),
            "1970-01-01T00:00:00Z clean: removed 2, 3.0G, free on / 8.0G (+3.0G)\n"
        );

        done.failed.push(TrashFailure {
            path: "/c".into(),
            reason: "no".into(),
        });
        plan.excluded.push(Excluded {
            path: "/d".into(),
            reason: ExcludeReason::DirtyRepo,
        });
        let said = outcome(&plan, &done, &[], 4, UNIX_EPOCH);
        assert!(
            said.ends_with("removed 2, 3.0G, 1 failed, 1 not touched, 4 unreadable\n"),
            "{said}"
        );
    }
}
