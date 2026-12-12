pub const PREFIX: &str = "KChess";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Asset {
    MacZip,
    MacDmg,
    MasPkg,
    WindowsInstaller,
    WindowsUpdateInstaller,
    AppImage,
    Deb,
    Snap,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Arch {
    Arm64,
    X64,
}

impl Arch {
    pub fn current() -> Option<Arch> {
        match std::env::consts::ARCH {
            "aarch64" => Some(Arch::Arm64),
            "x86_64" => Some(Arch::X64),
            _ => None,
        }
    }
}

impl Asset {
    pub(crate) const ALL: [Asset; 8] = [
        Asset::MacZip,
        Asset::MacDmg,
        Asset::MasPkg,
        Asset::WindowsInstaller,
        Asset::WindowsUpdateInstaller,
        Asset::AppImage,
        Asset::Deb,
        Asset::Snap,
    ];

    fn parts(self, arch: Arch) -> (&'static str, &'static str, &'static str) {
        let arm = arch == Arch::Arm64;
        match self {
            Asset::MacZip => ("mac", if arm { "arm64" } else { "x64" }, ".zip"),
            Asset::MacDmg => ("mac", if arm { "arm64" } else { "x64" }, ".dmg"),
            Asset::MasPkg => ("mac", if arm { "arm64" } else { "x64" }, ".pkg"),
            Asset::WindowsInstaller => ("win", if arm { "arm64" } else { "x64" }, ".exe"),
            Asset::WindowsUpdateInstaller => {
                ("win", if arm { "arm64" } else { "x64" }, "-update.exe")
            }
            Asset::AppImage => ("linux", if arm { "arm64" } else { "x86_64" }, ".AppImage"),
            Asset::Deb => ("linux", if arm { "arm64" } else { "amd64" }, ".deb"),
            Asset::Snap => ("linux", if arm { "arm64" } else { "amd64" }, ".snap"),
        }
    }

    pub fn name(self, version: &str, arch: Arch) -> String {
        let (platform, arch, suffix) = self.parts(arch);
        format!("{PREFIX}-{version}-{platform}-{arch}{suffix}")
    }

    pub(crate) fn released_arch(self) -> Arch {
        match self {
            Asset::MacZip | Asset::MacDmg | Asset::MasPkg => Arch::Arm64,
            _ => Arch::X64,
        }
    }

    pub fn released(self, version: &str) -> String {
        self.name(version, self.released_arch())
    }

    pub fn parse(name: &str) -> Option<(Asset, &str, Arch)> {
        let rest = name.strip_prefix(PREFIX)?.strip_prefix('-')?;
        Asset::ALL.into_iter().find_map(|asset| {
            [Arch::Arm64, Arch::X64].into_iter().find_map(|arch| {
                let (platform, arch_name, suffix) = asset.parts(arch);
                let version = rest
                    .strip_suffix(suffix)?
                    .strip_suffix(arch_name)?
                    .strip_suffix('-')?
                    .strip_suffix(platform)?
                    .strip_suffix('-')?;
                let plain = !version.is_empty() && !version.contains('-');
                plain.then_some((asset, version, arch))
            })
        })
    }

    pub fn patched(self) -> bool {
        matches!(
            self,
            Asset::MacZip | Asset::WindowsInstaller | Asset::AppImage | Asset::Deb
        )
    }

    pub fn patch(self, version: &str, arch: Arch, from: &str) -> Option<String> {
        let (platform, arch, _) = self.parts(arch);
        self.patched()
            .then(|| format!("{PREFIX}-{version}-{platform}-{arch}.from-{from}.delta"))
    }
}
