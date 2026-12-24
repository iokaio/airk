// SPDX-License-Identifier: Apache-2.0
//! What a repair asks the operating system: the publisher and release of a
//! file, one bounded system tool, and the start of the verified installer.
use super::custody::Custody;
use airk_core::install_record::Signing;
use airk_process::bounded_command::{Invocation, execute_with_timeout};
use anyhow::{Context, ensure};
use std::{
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

/// Longer than any system tool needs for a whole installer on a slow disk.
const TOOL_TIME: Duration = Duration::from_mins(10);
/// Variables that could add code or options to a shell or to `tar`.
const FOREIGN: [&str; 6] = [
    "BASH_ENV",
    "ENV",
    "BASH_XTRACEFD",
    "SHELLOPTS",
    "TAR_OPTIONS",
    "GZIP",
];

/// Tests replace this and record every call.
pub(super) trait Host {
    /// The platform's own check of the publisher of one file.
    fn signature(&self, signing: &Signing, file: &Path) -> anyhow::Result<()>;
    /// Product name and version in a Windows program's version resource.
    fn product(&self, file: &Path) -> anyhow::Result<(String, String)>;
    /// Await one system tool by absolute path. A failure is an error.
    fn tool(&self, program: &str, arguments: &[&str]) -> anyhow::Result<String>;
    /// Await the installer script in this terminal and return its exit code.
    fn run(&self, shell: &str, script: &Path, arguments: &[String]) -> anyhow::Result<i32>;
    /// Start the Windows installer, and release its custody only then.
    fn launch(&self, custody: Custody, arguments: &[String]) -> anyhow::Result<u32>;
}

pub(super) struct Native;

impl Host for Native {
    fn signature(&self, signing: &Signing, file: &Path) -> anyhow::Result<()> {
        crate::install::platform_signature(signing, &[file])
            .map_err(|(code, message)| anyhow::anyhow!("{code}: {message}"))
    }

    fn product(&self, file: &Path) -> anyhow::Result<(String, String)> {
        #[cfg(windows)]
        {
            product::read(file)
        }
        #[cfg(not(windows))]
        {
            anyhow::bail!("{} is not a Windows program", file.display())
        }
    }

    fn tool(&self, program: &str, arguments: &[&str]) -> anyhow::Result<String> {
        let mut invocation = Invocation::new(program, arguments);
        invocation.remove_env.extend(FOREIGN);
        // `tar` finds gzip through PATH.
        invocation
            .env
            .insert("PATH".into(), "/usr/bin:/bin:/usr/sbin:/sbin".into());
        invocation.env.insert("LC_ALL".into(), "C".into());
        let output = execute_with_timeout(&invocation, TOOL_TIME)?;
        ensure!(output.success, "{program} failed: {}", output.text.trim());
        Ok(output.text)
    }

    fn run(&self, shell: &str, script: &Path, arguments: &[String]) -> anyhow::Result<i32> {
        let mut command = Command::new(shell);
        for name in FOREIGN {
            command.env_remove(name);
        }
        // Its text goes to standard error, so `--json` output stays clean.
        let status = command
            .arg(script)
            .args(arguments)
            .stdout(Stdio::from(std::io::stderr()))
            .status()
            .context("the installer could not be started")?;
        Ok(status.code().unwrap_or(-1))
    }

    fn launch(&self, custody: Custody, arguments: &[String]) -> anyhow::Result<u32> {
        #[cfg(windows)]
        {
            let arguments: Vec<_> = arguments.iter().map(Into::into).collect();
            airk_process::detached::spawn_detached_releasing(
                &custody.path(),
                &arguments,
                move || drop(custody),
            )
            .map(|child| child.id())
            .context("the installer could not be started")
        }
        #[cfg(not(windows))]
        {
            let _ = (custody, arguments);
            anyhow::bail!("this installer runs on Windows")
        }
    }
}

#[cfg(windows)]
mod product {
    use anyhow::{Context, ensure};
    use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path};
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
    };

    /// A version resource is a few kilobytes; this only bounds the buffer.
    const MAX_RESOURCE: u32 = 1 << 20;

    fn wide(text: impl AsRef<std::ffi::OsStr>) -> Vec<u16> {
        text.as_ref().encode_wide().chain([0]).collect()
    }

    pub(super) fn read(file: &Path) -> anyhow::Result<(String, String)> {
        let name = wide(file);
        // SAFETY: the name is terminated and a null handle output is allowed.
        let size = unsafe { GetFileVersionInfoSizeW(name.as_ptr(), std::ptr::null_mut()) };
        ensure!(
            (1..=MAX_RESOURCE).contains(&size),
            "it does not say which product and version it is"
        );
        let mut block = vec![0_u8; size as usize];
        // SAFETY: the name is terminated and the buffer has exactly `size` bytes.
        let read =
            unsafe { GetFileVersionInfoW(name.as_ptr(), 0, size, block.as_mut_ptr().cast()) };
        ensure!(read != 0, "its version information cannot be read");
        let translation = query(&block, r"\VarFileInfo\Translation")?;
        ensure!(
            translation.len() >= 2,
            "its version information has no language"
        );
        let table = format!(
            r"\StringFileInfo\{:04x}{:04x}",
            translation[0], translation[1]
        );
        let text = |name: &str| -> anyhow::Result<String> {
            let value = query(&block, &format!(r"{table}\{name}"))?;
            let end = value
                .iter()
                .position(|unit| *unit == 0)
                .unwrap_or(value.len());
            Ok(String::from_utf16(&value[..end])?.trim().to_owned())
        };
        Ok((text("ProductName")?, text("ProductVersion")?))
    }

    /// The value as UTF-16 units. `VerQueryValueW` counts characters for a
    /// string and bytes for the translation, so the block's end also bounds it.
    fn query(block: &[u8], path: &str) -> anyhow::Result<Vec<u16>> {
        let name = wide(path);
        let (mut value, mut length) = (std::ptr::null_mut::<c_void>(), 0);
        // SAFETY: the block came from GetFileVersionInfoW, the name is
        // terminated and both outputs are writable.
        let found = unsafe {
            VerQueryValueW(
                block.as_ptr().cast(),
                name.as_ptr(),
                &mut value,
                &mut length,
            )
        };
        let start = (value as usize).checked_sub(block.as_ptr() as usize);
        let start = start
            .filter(|start| found != 0 && *start < block.len())
            .with_context(|| format!("its version information has no {path}"))?;
        Ok(block[start..]
            .as_chunks::<2>()
            .0
            .iter()
            .take(length as usize)
            .map(|unit| u16::from_le_bytes(*unit))
            .collect())
    }
}
