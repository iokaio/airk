// SPDX-License-Identifier: Apache-2.0

//! Scratch paths and wait budgets for native component tests.

use std::{io, path::PathBuf, time::Duration};

/// Scale a fixture wait while keeping its product requests unchanged.
pub fn scaled_wait(duration: Duration) -> Duration {
    let value = std::env::var_os("AIRK_TEST_TIME_SCALE");
    scale(
        duration,
        value.as_deref().map(|value| {
            value
                .to_str()
                .expect("AIRK_TEST_TIME_SCALE must be a positive integer")
        }),
    )
}

fn scale(duration: Duration, value: Option<&str>) -> Duration {
    let value = value.unwrap_or("1");
    let factor = value
        .parse::<u32>()
        .ok()
        .filter(|&factor| {
            factor != 0
                && !value.starts_with('0')
                && value.bytes().all(|byte| byte.is_ascii_digit())
        })
        .expect("AIRK_TEST_TIME_SCALE must be a positive integer");
    duration
        .checked_mul(factor)
        .expect("scaled fixture wait exceeds Duration")
}

/// Resolve the Unix temporary parent before the test creates any children.
/// Darwin always returns a `/var` alias, and a Linux `TMPDIR` or home can sit
/// behind a link. Native readers can then refuse links inside the fixture as
/// usual. Windows keeps its spelling: canonical Windows paths are verbatim.
pub fn temp_base() -> io::Result<PathBuf> {
    let base = tempfile::env::temp_dir();
    #[cfg(unix)]
    {
        base.canonicalize()
    }
    #[cfg(not(unix))]
    {
        Ok(base)
    }
}

/// A unique scratch directory that is removed when the fixture drops.
pub fn tempdir() -> io::Result<tempfile::TempDir> {
    tempfile::tempdir_in(temp_base()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fixture_wait_time_scale_defaults_to_one_and_multiplies_the_budget() {
        let wait = Duration::from_millis(175);
        assert_eq!(scale(wait, None), wait);
        assert_eq!(scale(wait, Some("4")), Duration::from_millis(700));
    }

    #[test]
    fn fixture_wait_time_scale_rejects_invalid_values() {
        for invalid in ["", "0", "-1", "+1", " 4", "1.5", "04", "4294967296"] {
            assert!(
                std::panic::catch_unwind(|| scale(Duration::from_secs(1), Some(invalid))).is_err()
            );
        }
    }
}
