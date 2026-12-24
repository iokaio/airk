// SPDX-License-Identifier: Apache-2.0
//! One writer of personal skills for each account, across all installations.
//! The lock belongs to the profile folder as an object, and creates no file.
use super::tree::Place;
use anyhow::Result;

#[cfg(windows)]
mod platform {
    use super::*;
    use airk_process::named_mutex::{self, Owned};

    pub struct AccountLock(#[expect(dead_code, reason = "held until drop")] Owned);

    /// `Global`, because the service and a terminal can be in two sessions.
    fn name(home: &Place) -> Result<String> {
        Ok(format!("Global\\airk-personal-skills-{}", home.id()?))
    }

    pub fn try_lock(home: &Place) -> Result<Option<AccountLock>> {
        let handle = crate::endpoint::with_current_user_job_security(|attributes, _| {
            Ok(named_mutex::create(attributes, &name(home)?)?)
        })?;
        Ok(Owned::try_take(handle)?.map(AccountLock))
    }

    pub fn is_held(home: &Place) -> Result<bool> {
        Ok(match named_mutex::open(&name(home)?)? {
            Some(handle) => Owned::try_take(handle)?.is_none(),
            None => false,
        })
    }
}

#[cfg(unix)]
mod platform {
    use super::*;
    use std::fs::TryLockError;

    pub struct AccountLock(#[expect(dead_code, reason = "held until drop")] Place);

    pub fn try_lock(home: &Place) -> Result<Option<AccountLock>> {
        // The lock belongs to an open file description, so this one is new.
        let own = Place::open(&home.path)?;
        anyhow::ensure!(own.id()? == home.id()?, "the profile folder changed");
        match own.dir.as_file().try_lock() {
            Ok(()) => Ok(Some(AccountLock(own))),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error.into()),
        }
    }

    pub fn is_held(home: &Place) -> Result<bool> {
        Ok(try_lock(home)?.is_none())
    }
}

pub(super) use platform::{AccountLock, is_held, try_lock};
