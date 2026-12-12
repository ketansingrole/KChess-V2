#![allow(
    unsafe_code,
    reason = "COM's property store calls are unsafe; this module stamps KChess's shortcuts"
)]

use std::path::PathBuf;

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::UI::Shell::PropertiesSystem::{
    GPS_READWRITE, IPropertyStore, SHGetPropertyStoreFromParsingName,
};
use windows::core::{BSTR, GUID, HSTRING};

const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY {
    fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
    pid: 5,
};

fn shortcuts() -> Vec<PathBuf> {
    let mut found = Vec::new();
    if let Some(roaming) = kchess_host::env::var_os("APPDATA").map(PathBuf::from) {
        found.push(roaming.join(r"Microsoft\Windows\Start Menu\Programs\KChess.lnk"));
        found.push(
            roaming
                .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\KChess.lnk"),
        );
    }
    if let Some(desktop) = dirs::desktop_dir() {
        found.push(desktop.join("KChess.lnk"));
    }
    found.into_iter().filter(|path| path.exists()).collect()
}

pub(crate) fn stamp(id: &'static str) {
    std::thread::spawn(move || {
        // SAFETY: this thread's own apartment, left before it ends.
        let joined = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
        for path in shortcuts() {
            if let Err(cause) = stamp_one(&path, id) {
                crate::log::write(
                    kchess_contracts::Level::Warn,
                    "shortcuts",
                    &format!("Could not set {}'s app ID: {cause}", path.display()),
                );
            }
        }
        if joined {
            // SAFETY: balances the successful `CoInitializeEx` above, on the same thread.
            unsafe { CoUninitialize() };
        }
    });
}

fn stamp_one(path: &std::path::Path, id: &str) -> windows::core::Result<()> {
    // SAFETY: the path outlives the call; the store is released when dropped.
    let store: IPropertyStore = unsafe {
        SHGetPropertyStoreFromParsingName(&HSTRING::from(path.as_os_str()), None, GPS_READWRITE)
    }?;
    // SAFETY: `PKEY_APP_USER_MODEL_ID` is a static key.
    let current = unsafe { store.GetValue(&PKEY_APP_USER_MODEL_ID) }?;
    if BSTR::try_from(&current).is_ok_and(|value| value == id) {
        return Ok(());
    }
    let value = PROPVARIANT::from(id);
    // SAFETY: the key and value outlive the calls.
    unsafe {
        store.SetValue(&PKEY_APP_USER_MODEL_ID, &value)?;
        store.Commit()
    }
}
