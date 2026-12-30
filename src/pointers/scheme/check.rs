//! Guardian diagnostics contain only the operation and standard cursor role.
//! An unavailable frame may be transient. A different frame belongs to the
//! user or a different theme, and is never a reason to reinstall.
use super::{Kind, ROLES, Status};
use std::time::Duration;

pub(super) const STARTUP_GRACE: Duration = Duration::from_millis(900);
pub(super) const CHECK_INTERVAL: Duration = Duration::from_secs(1);
pub(super) const READ_AGAIN: Duration = Duration::from_millis(220);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Cause {
    AccessBlocked,
    RequestExpired,
    PreviousOwner,
    MissingSetting,
    Snapshot,
    ReadUnavailable,
    SourceChanged,
    UnsupportedShape,
    DesignCopy,
    Apply,
    Verify,
    ShapeChanged,
    Restore,
}

const CAUSES: [Cause; 13] = [
    Cause::AccessBlocked,
    Cause::RequestExpired,
    Cause::PreviousOwner,
    Cause::MissingSetting,
    Cause::Snapshot,
    Cause::ReadUnavailable,
    Cause::SourceChanged,
    Cause::UnsupportedShape,
    Cause::DesignCopy,
    Cause::Apply,
    Cause::Verify,
    Cause::ShapeChanged,
    Cause::Restore,
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Issue {
    pub cause: Cause,
    pub role: Option<Kind>,
    width: u16,
    height: u16,
}

impl Issue {
    pub fn new(cause: Cause) -> Self {
        Self {
            cause,
            role: None,
            width: 0,
            height: 0,
        }
    }
    pub fn at(cause: Cause, role: Kind) -> Self {
        Self {
            role: Some(role),
            ..Self::new(cause)
        }
    }
    pub fn dimensions(mut self, w: i32, h: i32) -> Self {
        self.width = w.clamp(0, 256) as u16;
        self.height = h.clamp(0, 512) as u16;
        self
    }
    pub fn status(self) -> Status {
        match self.cause {
            Cause::MissingSetting
            | Cause::Snapshot
            | Cause::DesignCopy
            | Cause::Apply
            | Cause::Verify
            | Cause::Restore => Status::Failed,
            _ => Status::Suspended,
        }
    }
    pub fn pack(self) -> usize {
        let role = self
            .role
            .and_then(|r| ROLES.iter().position(|v| *v == r))
            .map_or(0, |i| i + 1);
        (self.cause as usize + 1)
            | (role << 4)
            | ((self.width as usize) << 8)
            | ((self.height as usize) << 17)
    }
    pub fn unpack(bits: usize) -> Option<Self> {
        if bits >> 27 != 0 {
            return None;
        }
        let cause = *CAUSES.get((bits & 15).checked_sub(1)?)?;
        let index = (bits >> 4) & 15;
        let role = if index == 0 {
            None
        } else {
            Some(*ROLES.get(index - 1)?)
        };
        let width = ((bits >> 8) & 511) as u16;
        let height = ((bits >> 17) & 1023) as u16;
        (width <= 256 && height <= 512).then_some(Self {
            cause,
            role,
            width,
            height,
        })
    }
    pub fn report(self) -> serde_json::Value {
        serde_json::json!({"Reason":format!("{:?}",self.cause),
            "Role":self.role.map(|k|format!("{k:?}")),
            "Mask":(self.width>0).then_some([self.width,self.height])})
    }
}

#[derive(Default)]
pub(super) struct Retries(u8);
impl Retries {
    pub fn allow(&mut self, issue: Issue) -> bool {
        if self.0 >= 2 || !matches!(issue.cause, Cause::ReadUnavailable | Cause::Snapshot) {
            return false;
        }
        self.0 += 1;
        true
    }
    pub fn clear(&mut self) {
        self.0 = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_round_trips_operation_role_and_real_mask_sizes() {
        for cause in CAUSES {
            let plain = Issue::new(cause);
            assert_eq!(Issue::unpack(plain.pack()), Some(plain));
            for role in ROLES {
                for (width, height) in [(32, 32), (32, 64), (96, 96), (256, 512)] {
                    let issue = Issue::at(cause, role).dimensions(width, height);
                    assert_eq!(Issue::unpack(issue.pack()), Some(issue));
                }
            }
        }
        for bits in [0, 15, 0xf1, usize::MAX] {
            assert!(Issue::unpack(bits).is_none());
        }
    }

    #[test]
    fn bounded_retries_only_cover_missing_reads() {
        let mut budget = Retries::default();
        for cause in CAUSES {
            if !matches!(cause, Cause::ReadUnavailable | Cause::Snapshot) {
                assert!(!budget.allow(Issue::new(cause)));
            }
        }
        let missing = Issue::at(Cause::ReadUnavailable, Kind::Working);
        assert!(budget.allow(missing));
        assert!(budget.allow(missing));
        assert!(!budget.allow(missing));
        budget.clear();
        assert!(budget.allow(missing));
    }
}
