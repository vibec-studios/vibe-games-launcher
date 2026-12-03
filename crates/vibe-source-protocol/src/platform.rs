//! Plattform-Kennungen `<os>-<arch>`: `windows-x86_64`, `windows-aarch64`, `linux-x86_64`,
//! `linux-aarch64`, `macos-x86_64`, `macos-aarch64` sowie `any` (plattformunabhängig, z. B. Web/Java).
//! Für macOS ist zusätzlich `macos-universal` erlaubt.

/// Bekannte Plattformen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Platform {
    WindowsX86_64,
    WindowsAarch64,
    LinuxX86_64,
    LinuxAarch64,
    MacosX86_64,
    MacosAarch64,
}

impl Platform {
    pub const ALL: [Platform; 6] = [
        Platform::WindowsX86_64,
        Platform::WindowsAarch64,
        Platform::LinuxX86_64,
        Platform::LinuxAarch64,
        Platform::MacosX86_64,
        Platform::MacosAarch64,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Platform::WindowsX86_64 => "windows-x86_64",
            Platform::WindowsAarch64 => "windows-aarch64",
            Platform::LinuxX86_64 => "linux-x86_64",
            Platform::LinuxAarch64 => "linux-aarch64",
            Platform::MacosX86_64 => "macos-x86_64",
            Platform::MacosAarch64 => "macos-aarch64",
        }
    }

    pub fn from_id(id: &str) -> Option<Platform> {
        Platform::ALL.into_iter().find(|p| p.id() == id)
    }

    /// Anzeigename, z. B. „Windows (x64)“.
    pub fn label(self) -> &'static str {
        match self {
            Platform::WindowsX86_64 => "Windows (x64)",
            Platform::WindowsAarch64 => "Windows (ARM64)",
            Platform::LinuxX86_64 => "Linux (x64)",
            Platform::LinuxAarch64 => "Linux (ARM64)",
            Platform::MacosX86_64 => "macOS (Intel)",
            Platform::MacosAarch64 => "macOS (Apple Silicon)",
        }
    }
}

/// Alle gültigen Kennungen in Builds (inkl. `any` und `macos-universal`).
pub fn is_known_platform(id: &str) -> bool {
    id == "any" || id == "macos-universal" || Platform::from_id(id).is_some()
}

/// Plattform des laufenden Programms (zur Compile-Zeit bestimmt).
pub fn current_platform() -> &'static str {
    if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        "windows-x86_64"
    } else if cfg!(all(target_os = "windows", target_arch = "aarch64")) {
        "windows-aarch64"
    } else if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        "linux-x86_64"
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        "linux-aarch64"
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        "macos-aarch64"
    } else if cfg!(all(target_os = "macos", target_arch = "x86_64")) {
        "macos-x86_64"
    } else {
        "unknown"
    }
}

/// Passt ein Build mit Plattform `build` auf das System `host`?
/// `any` passt immer, `macos-universal` auf jeden Mac, `windows-x86_64` auch auf `windows-aarch64` (Emulation).
pub fn platform_matches(build: &str, host: &str) -> bool {
    build == host
        || build == "any"
        || (build == "macos-universal" && host.starts_with("macos-"))
        || (build == "windows-x86_64" && host == "windows-aarch64")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matching() {
        assert!(platform_matches("any", "linux-x86_64"));
        assert!(platform_matches("macos-universal", "macos-aarch64"));
        assert!(platform_matches("windows-x86_64", "windows-aarch64"));
        assert!(!platform_matches("windows-x86_64", "linux-x86_64"));
        assert!(is_known_platform(current_platform()) || current_platform() == "unknown");
        for p in Platform::ALL {
            assert_eq!(Platform::from_id(p.id()), Some(p));
        }
    }
}
