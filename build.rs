fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=assets/icon.ico");
    println!("cargo:rerun-if-env-changed=FASTWU_NO_UAC");
    println!("cargo:rerun-if-env-changed=PROFILE");

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();

        if std::path::Path::new("assets/icon.ico").exists() {
            res.set_icon("assets/icon.ico");
        }

        let major: u16 = std::env::var("CARGO_PKG_VERSION_MAJOR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let minor: u16 = std::env::var("CARGO_PKG_VERSION_MINOR")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let patch: u16 = std::env::var("CARGO_PKG_VERSION_PATCH")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        let numeric_version: u64 =
            ((major as u64) << 48) | ((minor as u64) << 32) | ((patch as u64) << 16);
        let numeric_version_str = format!("{major}.{minor}.{patch}.0");
        let pkg_version =
            std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| numeric_version_str.clone());

        res.set_version_info(winresource::VersionInfo::FILEVERSION, numeric_version);
        res.set_version_info(winresource::VersionInfo::PRODUCTVERSION, numeric_version);
        if !std::env::var("CARGO_PKG_VERSION_PRE")
            .unwrap_or_default()
            .is_empty()
        {
            res.set_version_info(
                winresource::VersionInfo::FILEFLAGS,
                winresource::VersionInfo::VS_FF_PRERELEASE,
            );
        }

        res.set("FileVersion", &numeric_version_str);
        res.set("ProductVersion", &pkg_version);
        res.set("ProductName", "FastWU");
        res.set("InternalName", "FastWU");
        res.set("OriginalFilename", "FastWU.exe");
        res.set("CompanyName", "OutLaid");
        res.set(
            "FileDescription",
            "FastWU - Fast Windows Update Manager & Recovery Utility",
        );
        res.set("LegalCopyright", "GNU GPL-3.0");

        let is_debug = std::env::var("PROFILE").as_deref() == Ok("debug");
        let no_uac = std::env::var("FASTWU_NO_UAC").as_deref() == Ok("1");
        let exec_level = if is_debug && no_uac {
            "asInvoker"
        } else {
            "requireAdministrator"
        };

        let manifest = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity
    version="{numeric_version_str}"
    processorArchitecture="*"
    name="FastWU.App"
    type="win32"
  />
  <description>FastWU Windows Update Manager &amp; Recovery Utility</description>
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="{exec_level}" uiAccess="false" />
      </requestedPrivileges>
    </security>
  </trustInfo>
  <compatibility xmlns="urn:schemas-microsoft-com:compatibility.v1">
    <application>
      <supportedOS Id="{{8e0f7a12-bfb3-4fe8-b9a5-48fd50a15a9a}}" />
    </application>
  </compatibility>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#
        );

        res.set_manifest(&manifest);
        res.compile().expect("Failed to compile Windows resources");
    }
}
