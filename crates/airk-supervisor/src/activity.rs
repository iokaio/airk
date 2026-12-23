// SPDX-License-Identifier: Apache-2.0
//! What an owner of background work says about itself. The service must not end
//! while one works, and a moment without an answer is not work.
use anyhow::Result;
use std::time::Duration;

/// A report older than this no longer proves that its owner is idle.
const REPORT_LIFETIME: Duration = Duration::from_secs(2);

/// In the order of their weight: of several owners the highest counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Activity {
    Idle,
    /// Not known at this moment, for example because the registry is busy.
    Unknown,
    Working,
}

impl Activity {
    /// Any part that has work is work, also when another one cannot be read.
    pub(crate) fn of(parts: impl IntoIterator<Item = Result<bool>>) -> Self {
        let mut found = Self::Idle;
        for part in parts {
            match part {
                Ok(true) => return Self::Working,
                Ok(false) => {}
                Err(_) => found = Self::Unknown,
            }
        }
        found
    }

    /// The same report after `age`. Known work stays work until a newer report.
    pub(crate) fn aged(self, age: Duration) -> Self {
        if age < REPORT_LIFETIME {
            self
        } else {
            self.max(Self::Unknown)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_that_cannot_be_read_hides_no_work_and_is_none() {
        let unread = || Err(anyhow::anyhow!("registry_busy"));
        assert_eq!(Activity::of([Ok(false), Ok(false)]), Activity::Idle);
        assert_eq!(Activity::of([unread(), Ok(false)]), Activity::Unknown);
        assert_eq!(Activity::of([unread(), Ok(true)]), Activity::Working);
        assert_eq!(Activity::of([Ok(true), unread()]), Activity::Working);
    }

    #[test]
    fn a_late_report_proves_neither_that_work_began_nor_that_it_ended() {
        let on_time = Duration::from_millis(1_999);
        let late = Duration::from_secs(2);
        assert_eq!(Activity::Idle.aged(on_time), Activity::Idle);
        assert_eq!(Activity::Idle.aged(late), Activity::Unknown);
        assert_eq!(Activity::Unknown.aged(on_time), Activity::Unknown);
        assert_eq!(Activity::Working.aged(late), Activity::Working);
    }
}
