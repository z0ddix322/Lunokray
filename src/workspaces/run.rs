//! Wait for the existing taskbar scan rather than enumerating windows or
//! polling processes from the rendering loop. Launch at most one app per pass.
use super::{Bar, Target, catalog, layout};
use crate::{i18n::tr, system};
use std::time::{Duration, Instant};

const WAIT: Duration = Duration::from_secs(15);
const STEP: Duration = Duration::from_millis(180);
const SETTLE: Duration = Duration::from_millis(450);

struct Job {
    index: usize,
    started: Option<Instant>,
    visible: Option<Instant>,
}

pub(super) struct Pending {
    index: usize,
    jobs: Vec<Job>,
    next: Instant,
    skipped: usize,
}

fn recent(items: &[(Target, Instant)], target: &Target, now: Instant) -> Option<Instant> {
    items
        .iter()
        .find(|(t, at)| t.same(target) && now.saturating_duration_since(*at) < WAIT)
        .map(|p| p.1)
}

pub(crate) fn activate(bar: &mut Bar, number: usize) {
    if bar.safe || bar.pause_until.is_some() {
        if bar.safe {
            bar.toast("Запуск недоступен в режиме проверки");
        }
        return;
    }
    if !(1..=super::SLOT_COUNT).contains(&number) {
        return;
    }
    let index = number - 1;
    let slot = &bar.spaces.profile.spaces[index];
    if !slot.ready() {
        bar.toast("Сначала выберите приложения");
        return;
    }
    if bar
        .spaces
        .pending
        .as_ref()
        .is_some_and(|p| p.index == index)
    {
        bar.toast("Набор уже запускается");
        return;
    }
    let now = Instant::now();
    let jobs: Vec<_> = slot
        .members
        .iter()
        .enumerate()
        .map(|(i, m)| Job {
            index: i,
            started: recent(&bar.spaces.recent, &m.target, now),
            visible: None,
        })
        .collect();
    let label = slot.title(index);
    let quiet = slot.quiet;
    bar.close(false);
    bar.apps.window_fx.cancel();
    bar.spaces.active = Some(index);
    bar.spaces.selected = index;
    bar.planner.workspace_muted = quiet;
    bar.spaces.pending = (!jobs.is_empty()).then_some(Pending {
        index,
        jobs,
        next: now + STEP,
        skipped: 0,
    });
    catalog::scan(&bar.apps);
    let status = if quiet {
        tr("Уведомления Лунокрая выключены")
    } else {
        tr("Набор активирован")
    };
    bar.toast(&format!("{label}  ·  {status}"));
}

pub(crate) fn tick(bar: &mut Bar, now: Instant) {
    if bar.page == "spaces" && !bar.safe && bar.spaces.next_icons.is_none_or(|t| t <= now) {
        bar.spaces.next_icons = Some(now + Duration::from_secs(1));
        for member in bar
            .spaces
            .current()
            .members
            .iter()
            .skip(bar.spaces.page * super::PAGE)
            .take(super::PAGE)
        {
            catalog::request_icon(&mut bar.apps, &member.target);
        }
    }
    if bar.spaces.pending.as_ref().is_none_or(|p| p.next > now) {
        return;
    }
    let Some(mut pending) = bar.spaces.pending.take() else {
        return;
    };
    if bar.safe || bar.pause_until.is_some() || bar.spaces.active != Some(pending.index) {
        return;
    }
    let spaces = &mut bar.spaces;
    spaces
        .recent
        .retain(|(_, at)| now.saturating_duration_since(*at) < WAIT);
    let slot = &mut spaces.profile.spaces[pending.index];
    let mut launch_available = true;
    let mut rescan = false;
    let mut monitors = None;
    pending.jobs.retain_mut(|job| {
        let Some(member) = slot.members.get_mut(job.index) else {
            return false;
        };
        let (running, windows) = catalog::windows(&bar.apps, &member.target);
        let expired = job
            .started
            .is_some_and(|t| now.saturating_duration_since(t) >= WAIT);
        if windows.is_empty() {
            job.visible = None;
            if expired {
                pending.skipped += 1;
                return false;
            }
            if running {
                // A dialog or splash screen is not a request for a second copy.
                job.started.get_or_insert(now);
                return true;
            }
            if job.started.is_none() && launch_available {
                launch_available = false;
                if !member.target.valid() || !system::launch(&member.target.launch(), "") {
                    pending.skipped += 1;
                    return false;
                }
                spaces.recent.push((member.target.clone(), now));
                job.started = Some(now);
                rescan = true;
            }
            return true;
        }
        // Allow launch animations and a program's own placement pass to finish.
        let settling = now.saturating_duration_since(*job.visible.get_or_insert(now));
        if job.started.is_some()
            && !expired
            && (settling < SETTLE
                || windows.len() < member.windows.len() && settling < Duration::from_secs(2))
        {
            return true;
        }
        spaces
            .recent
            .retain(|(target, _)| !member.target.same(target));
        let displays = monitors.get_or_insert_with(|| layout::displays(&bar.displays));
        pending.skipped += layout::apply(
            &bar.apps,
            &member.target,
            &mut member.windows,
            &windows,
            displays,
        );
        false
    });
    if rescan {
        catalog::scan(&bar.apps)
    }
    if pending.jobs.is_empty() {
        if pending.skipped > 0 {
            bar.toast(&format!(
                "{} · {}",
                tr("Пропущено окон или приложений"),
                pending.skipped
            ));
        }
    } else {
        pending.next = now + STEP;
        bar.spaces.pending = Some(pending);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fast_switch_does_not_duplicate_a_pending_launch_but_retry_is_possible() {
        let now = Instant::now();
        let target = Target::Exe(r"C:\Program Files\App\App.exe".into());
        let recent_items = [(target.clone(), now)];
        assert_eq!(recent(&recent_items, &target, now + STEP), Some(now));
        assert_eq!(recent(&recent_items, &target, now + WAIT), None);
    }
}
