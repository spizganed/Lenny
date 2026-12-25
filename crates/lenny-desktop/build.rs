fn main() {
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("../../assets/icons/lenny.ico");
        res.set("ProductName", "Lenny");
        res.set("FileDescription", "Lenny: your phone as a webcam");
        // The manifest needs four numbers; a pre-release tag (`-rc.1`) is not one.
        let app_ver = format!(
            "{}.{}.{}.0",
            env!("CARGO_PKG_VERSION_MAJOR"),
            env!("CARGO_PKG_VERSION_MINOR"),
            env!("CARGO_PKG_VERSION_PATCH")
        );
        let comctl_ver = concat!("6.0", ".0.0");
        // Embed Common Controls v6 (required by gpui-fast's TaskDialogIndirect)
        // and PerMonitorV2 DPI awareness.
        let manifest = format!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{app_ver}" processorArchitecture="*" name="io.github.spizganed.Lenny" type="win32"/>
  <description>Lenny</description>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity
        type="win32"
        name="Microsoft.Windows.Common-Controls"
        version="{comctl_ver}"
        processorArchitecture="*"
        publicKeyToken="6595b64144ccf1df"
        language="*"
      />
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAware xmlns="http://schemas.microsoft.com/SMI/2005/WindowsSettings">true/pm</dpiAware>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>"#
        );
        res.set_manifest(&manifest);
        if let Err(e) = res.compile() {
            // Without the manifest the program does not start.
            panic!("winresource: {e}");
        }
    }
}
