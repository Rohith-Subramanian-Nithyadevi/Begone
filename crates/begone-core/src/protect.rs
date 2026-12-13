//! Folders Begone never offers to move: Windows itself, shared runtimes,
//! driver stacks, installer caches and Begone's own data.

use crate::normalize::compact;

/// Compared against `compact(folder_name)`.
const PROTECTED: &[&str] = &[
    // Windows and Microsoft platform folders
    "microsoft",
    "windows",
    "packages",
    "temp",
    "programs",
    "publishers",
    "comms",
    "connecteddevicesplatform",
    "placeholdertilelogofolder",
    "peerdistrepub",
    "virtualstore",
    "history",
    "applicationdata",
    "microsoftcorporation",
    "packagecache",
    "softwaredistribution",
    "usoshared",
    "usoprivate",
    "windowsholographicdevices",
    "desktop",
    "documents",
    "startmenu",
    "templates",
    "ssh",
    "regid19910876com",
    "regid199109commicrosoft",
    "commonfiles",
    "windowsapps",
    "modifiablewindowsapps",
    "internetexplorer",
    "windowsdefender",
    "windowsdefenderadvancedthreatprotection",
    "windowsmail",
    "windowsmediaplayer",
    "windowsnt",
    "windowsphotoviewer",
    "windowsportabledevices",
    "windowspowershell",
    "windowssidebar",
    "windowssecurity",
    "microsoftnet",
    "dotnet",
    "msbuild",
    "referenceassemblies",
    "iisexpress",
    "microsoftoffice",
    "microsoftupdatehealthtools",
    "crashdumps",
    "d3dscache",
    "fontcache",
    "iconcache",
    "thumbcache",
    "lowregistry",
    "microsoftedge",
    "onedrive",
    "uninstallinformation",
    "installer",
    "systemcertificates",
    "credentials",
    "crypto",
    "protect",
    "vault",
    "ntuser",
    "cachedfiles",
    "identities",
    // Drivers and hardware vendors: their data is managed by driver installers
    "nvidia",
    "nvidiacorporation",
    "intel",
    "amd",
    "ati",
    "realtek",
    "synaptics",
    "elantech",
    "dell",
    "hp",
    "lenovo",
    "asus",
    "msi",
    "acer",
    // Begone itself
    "begone",
];

pub fn is_protected(folder_name: &str) -> bool {
    let c = compact(folder_name);
    if c.is_empty() || folder_name.starts_with('.') && folder_name.len() <= 2 {
        return true;
    }
    if c.starts_with("regid") || c.starts_with("windows") || c.starts_with("microsoft") {
        return true;
    }
    PROTECTED.contains(&c.as_str())
}

#[cfg(test)]
mod tests {
    use super::is_protected;

    #[test]
    fn protects_platform_folders() {
        for n in [
            "Microsoft",
            "Packages",
            "Package Cache",
            "NVIDIA Corporation",
            "Windows Defender",
            "Begone",
        ] {
            assert!(is_protected(n), "{n}");
        }
        for n in ["Discord", "obs-studio", "Battle.net"] {
            assert!(!is_protected(n), "{n}");
        }
    }
}
