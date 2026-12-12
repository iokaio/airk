// SPDX-License-Identifier: Apache-2.0
//! Content-free cause codes for durable job receipts. Never format raw exceptions.
/// Stable public outcome for a sweep that failed after publication.
pub const INDEX_MAINTENANCE_ERROR_CODE: &str = "current_object_cleanup_failed";

type PrivateMaintenanceLog = std::rc::Rc<dyn Fn(&anyhow::Error)>;
thread_local! {
    static PRIVATE_MAINTENANCE_LOG: std::cell::RefCell<Option<PrivateMaintenanceLog>> =
        const { std::cell::RefCell::new(None) };
}

struct MaintenanceLogScope(Option<PrivateMaintenanceLog>);

impl Drop for MaintenanceLogScope {
    fn drop(&mut self) {
        let previous = self.0.take();
        let _ = PRIVATE_MAINTENANCE_LOG.try_with(|slot| slot.replace(previous));
    }
}

/// Bind the owner-private diagnostic sink for a synchronous index operation.
/// The sink observes raw causes only. It does not affect the operation result.
pub fn with_private_index_maintenance_log<T>(
    log: impl Fn(&anyhow::Error) + 'static,
    work: impl FnOnce() -> T,
) -> T {
    let _scope = MaintenanceLogScope(
        PRIVATE_MAINTENANCE_LOG.with(|slot| slot.replace(Some(std::rc::Rc::new(log)))),
    );
    work()
}

pub fn record_private_index_error(error: &anyhow::Error) {
    if let Some(log) = PRIVATE_MAINTENANCE_LOG.with(|slot| slot.borrow().clone()) {
        log(error);
    }
}

pub fn index_maintenance_error(error: anyhow::Error) -> String {
    record_private_index_error(&error);
    INDEX_MAINTENANCE_ERROR_CODE.to_owned()
}

/// Project a retained receipt without changing the durable evidence.
pub fn project_policy_application(report: &mut airk_core::catalog_policy::SourcePolicyApplyReport) {
    if let Some(error) = &mut report.cleanup_error {
        *error = observed_cleanup_code(error).to_owned();
    }
}

pub(crate) fn project_policy_result(result: &mut serde_json::Value) {
    if let Some(error) = result.get_mut("cleanup_error")
        && let Some(raw) = error.as_str()
    {
        *error = observed_cleanup_code(raw).into();
    }
}

fn observed_cleanup_code(raw: &str) -> &'static str {
    if raw != INDEX_MAINTENANCE_ERROR_CODE {
        record_private_index_error(&anyhow::Error::msg(raw.to_owned()));
    }
    INDEX_MAINTENANCE_ERROR_CODE
}

pub fn failure_code(error: &anyhow::Error) -> Option<String> {
    if error.is::<crate::current::semantic_work::StaleVectorRegeneration>() {
        return Some(crate::current::semantic_work::STALE_VECTOR_REGENERATION_CODE.into());
    }
    if error.is::<crate::index::IncompatibleIndex>() {
        return Some("index_old_format".into());
    }
    if error.is::<crate::current::PrivateIntegrityFailure>() {
        return Some("index_retained_evidence_damaged".into());
    }
    if error.is::<crate::quota::QuotaInventoryLimit>() {
        return Some("quota_inventory_limit_exceeded".into());
    }
    if error.is::<crate::quota::QuotaContention>() {
        return Some("quota_ledger_busy".into());
    }
    if let Some(rusqlite::Error::SqliteFailure(code, _)) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<rusqlite::Error>())
    {
        return Some(format!(
            "sqlite_error_{}",
            code.extended_code.unsigned_abs()
        ));
    }
    let io = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<std::io::Error>())
        .or_else(|| {
            match error
                .chain()
                .find_map(|cause| cause.downcast_ref::<std::fs::TryLockError>())
            {
                Some(std::fs::TryLockError::Error(io)) => Some(io),
                _ => None,
            }
        });
    if let Some(io) = io {
        return Some(if let Some(code) = io.raw_os_error() {
            format!("filesystem_error_{}", code.unsigned_abs())
        } else {
            match io.kind() {
                std::io::ErrorKind::NotFound => "filesystem_not_found",
                std::io::ErrorKind::PermissionDenied => "filesystem_permission_denied",
                std::io::ErrorKind::WouldBlock => "filesystem_busy",
                std::io::ErrorKind::InvalidData => "filesystem_invalid_data",
                _ => "filesystem_error",
            }
            .into()
        });
    }
    if matches!(
        error
            .chain()
            .find_map(|cause| cause.downcast_ref::<std::fs::TryLockError>()),
        Some(std::fs::TryLockError::WouldBlock)
    ) {
        return Some("native_lock_busy".into());
    }
    if let Some(error) = error
        .chain()
        .find_map(|cause| cause.downcast_ref::<serde_json::Error>())
    {
        return Some(
            match error.classify() {
                serde_json::error::Category::Io => "metadata_read_failed",
                serde_json::error::Category::Syntax => "metadata_json_invalid",
                serde_json::error::Category::Data => "metadata_schema_invalid",
                serde_json::error::Category::Eof => "metadata_incomplete",
            }
            .into(),
        );
    }
    None
}

#[cfg(test)]
mod tests {
    #[derive(Debug)]
    struct Wrapped(std::io::Error);
    impl std::fmt::Display for Wrapped {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("private source path")
        }
    }
    impl std::error::Error for Wrapped {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }
    #[test]
    fn nested_native_cause_survives_a_typed_outer_error() {
        let error = anyhow::Error::new(Wrapped(std::io::Error::from_raw_os_error(32)))
            .context("private operation context");
        assert_eq!(
            super::failure_code(&error),
            Some("filesystem_error_32".into())
        );
    }
    #[test]
    fn cause_codes_preserve_native_codes_without_paths_sql_or_exception_text() {
        let sql: anyhow::Error = rusqlite::Error::SqliteFailure(
            rusqlite::ffi::Error::new(rusqlite::ffi::SQLITE_BUSY),
            Some("private SQL".into()),
        )
        .into();
        assert_eq!(
            super::failure_code(&sql.context("private path")),
            Some("sqlite_error_5".into())
        );
        let io: anyhow::Error = std::io::Error::from_raw_os_error(32).into();
        assert_eq!(super::failure_code(&io), Some("filesystem_error_32".into()));
        assert_eq!(
            super::failure_code(&anyhow::anyhow!("private source text")),
            None
        );
    }
}
