// SPDX-License-Identifier: Apache-2.0
//! Shared build script for the service and command-line client.
//! Windows VERSIONINFO comes from the Cargo package version and is linked into
//! the respective executable. The service also declares Linux CUDA exports.

use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=../airk-cli/build.rs");
    let is_service = env::var("CARGO_PKG_NAME").as_deref() == Ok("airk-cli");
    let target = env::var("TARGET").expect("TARGET");
    if is_service
        && target == "x86_64-unknown-linux-gnu"
        && env::var_os("CARGO_FEATURE_GPU_CUDA").is_some()
    {
        println!("cargo:rerun-if-env-changed=AIRK_APPROVED_LINUX_CUDA_MANIFEST_SHA256");
        println!("cargo:rerun-if-env-changed=AIRK_STATIC_LINUX_CUDA_BUILD_SHA256");
        if env::var_os("AIRK_APPROVED_LINUX_CUDA_MANIFEST_SHA256").is_some()
            && env::var_os("AIRK_STATIC_LINUX_CUDA_BUILD_SHA256").is_some()
        {
            for name in [
                "OrtGetApiBase",
                "airk_ort_bootstrap_linux_cuda_v1",
                "airk_ort_collect_final_placement_v1",
                "airk_ort_collect_final_graph_metadata_v1",
            ] {
                println!(
                    "cargo:rustc-link-arg-bin=airksvc=-Wl,--undefined={name},--export-dynamic-symbol={name}"
                );
            }
        }
    }
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }

    let (bin, description) = if is_service {
        ("airksvc", "AIRK Service")
    } else {
        ("airk", "AIRK command-line client")
    };
    let compiler = resource_compiler(&target).expect(
        "Windows SDK resource compiler rc.exe not found. Install the Windows SDK and use a Visual Studio Developer Command Prompt, or set RC to its full path.",
    );
    let output = PathBuf::from(env::var_os("OUT_DIR").expect("OUT_DIR"));
    let script = output.join(format!("{bin}-version.rc"));
    let resource = output.join(format!("{bin}-version.res"));
    fs::write(
        &script,
        version_resource(&format!("{bin}.exe"), description),
    )
    .expect("write the Windows version resource script");

    let result = Command::new(&compiler)
        .arg("/nologo")
        .arg("/fo")
        .arg(&resource)
        .arg(&script)
        .output()
        .unwrap_or_else(|error| {
            panic!("could not run Windows resource compiler {compiler:?}: {error}")
        });
    assert!(
        result.status.success() && resource.is_file(),
        "Windows resource compiler {compiler:?} did not produce {} ({}):\n{}{}",
        resource.display(),
        result.status,
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    println!("cargo:rustc-link-arg-bin={bin}={}", resource.display());
}

fn resource_compiler(target: &str) -> Option<PathBuf> {
    let settings = [
        format!("RC_{target}"),
        format!("RC_{}", target.replace('-', "_")),
        "RC".into(),
    ];
    for name in
        settings
            .iter()
            .map(String::as_str)
            .chain(["PATH", "WindowsSdkDir", "WindowsSDKVersion"])
    {
        println!("cargo:rerun-if-env-changed={name}");
    }
    if let Some(compiler) = settings.iter().find_map(env::var_os) {
        return Some(compiler.into());
    }

    let path = env::var_os("PATH").unwrap_or_default();
    let compiler_in_path = env::split_paths(&path)
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join("rc.exe"))
        .find(|file| file.is_file());
    compiler_in_path.or_else(sdk_resource_compiler)
}

#[cfg(windows)]
fn sdk_resource_compiler() -> Option<PathBuf> {
    let host = env::var("HOST").expect("HOST");
    let arch = host.split('-').next().expect("host architecture");
    let sdk = find_msvc_tools::find_windows_sdk(arch)?;
    sdk.path()
        .map(|dir| dir.join("rc.exe"))
        .find(|file| file.is_file())
}

#[cfg(not(windows))]
fn sdk_resource_compiler() -> Option<PathBuf> {
    None
}

/// A VERSIONINFO script for one executable of the workspace version.
fn version_resource(file_name: &str, description: &str) -> String {
    let number = |name: &str| -> u16 {
        std::env::var(name)
            .expect("Cargo package version component")
            .parse()
            .expect("numeric Cargo package version component")
    };
    let (major, minor, patch) = (
        number("CARGO_PKG_VERSION_MAJOR"),
        number("CARGO_PKG_VERSION_MINOR"),
        number("CARGO_PKG_VERSION_PATCH"),
    );
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    format!(
        r#"#pragma code_page(65001)
1 VERSIONINFO
FILEVERSION {major},{minor},{patch},0
PRODUCTVERSION {major},{minor},{patch},0
FILEFLAGSMASK 0x3fL
FILEFLAGS 0x0L
FILEOS 0x40004L
FILETYPE 0x1L
FILESUBTYPE 0x0L
BEGIN
    BLOCK "StringFileInfo"
    BEGIN
        BLOCK "040904b0"
        BEGIN
            VALUE "CompanyName", "Ioka LLC"
            VALUE "FileDescription", "{description}"
            VALUE "FileVersion", "{version}"
            VALUE "InternalName", "{file_name}"
            VALUE "LegalCopyright", "Copyright Ioka LLC. Licensed under Apache-2.0."
            VALUE "OriginalFilename", "{file_name}"
            VALUE "ProductName", "AIRK"
            VALUE "ProductVersion", "{version}"
        END
    END
    BLOCK "VarFileInfo"
    BEGIN
        VALUE "Translation", 0x409, 1200
    END
END
"#
    )
}
