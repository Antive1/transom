//! Bluetooth: uroven, ktoru Windows hlasi pre sparovane zariadenia (ta ista ako v Nastaveniach > Bluetooth).
//!
//! Windows ju uklada ako vlastnost uzla zariadenia `{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2` (bajt 0..=100).
//! **Kluc nie je v hlavickach SDK** (pouziva ho Get-PnpDeviceProperty a komunita); preto sa vsetko cita len na citanie
//! a pri akejkolvek nezhode sa zariadenie radsej nezobrazi.
//!
//! Windows si poslednu uroven pamata aj pre vypnute zariadenie (overene 2026-11-23: Xbox ovladac vypnuty od septembra
//! stale hlasi 60 %). Zariadenie sa preto ukaze len ked je pripojene: vlastnost `{83DA6326-…} 15` (bool; tiez mimo
//! SDK) = `true`, alebo - ak ju uzol nema - ked je cas poslednej urovne (`{104EA319-…} 7`) mladsi nez 30 minut.
//!
//! Nabijanie: vedla urovne ma uzol logicku vlastnost `{104EA319-…} 3` (tiez mimo SDK; podla vsetkeho "nabija sa"). Ukaze
//! sa len pri `true`; ked chyba alebo ma iny typ, nabijanie sa neukazuje (nic sa neodhaduje z vyvoja urovne).
//!
//! Druh (ikona): kategoria kontajnera, inak trieda Bluetooth zariadenia (`DEVPKEY_Bluetooth_ClassOfDevice`, zdokumentovany
//! kluc; je na uzle klasickeho Bluetooth s tym istym kontajnerom, napr. telefon = hlavna trieda 2), inak podla nazvu.
use crate::model::{
    kind_from_category, kind_from_cod, kind_from_name, Kind, Presence, Reading, Source,
};

/// Cas FILETIME (100 ns od 1601) -> sekundy.
pub const FILETIME_PER_SEC: u64 = 10_000_000;
/// Bez priznaku pripojenia: uroven starsia nez toto sa neukaze.
pub const FRESH_SECS: u64 = 30 * 60;

/// Ukazat zariadenie? `connected` = priznak pripojenia, `updated`/`now` = FILETIME.
pub fn should_show(connected: Option<bool>, updated: Option<u64>, now: u64) -> bool {
    match connected {
        Some(c) => c,
        None => updated.is_some_and(|u| now.saturating_sub(u) / FILETIME_PER_SEC < FRESH_SECS),
    }
}

/// Hodnota pre Bluetooth zariadenie. Druh: kategoria Windows (ako ikona v Nastaveniach), inak trieda Bluetooth
/// zariadenia (`cod`), inak podla nazvu.
pub fn reading(
    container: &str,
    name: &str,
    percent: u8,
    category: Option<&str>,
    cod: Option<u32>,
    charging: bool,
) -> Reading {
    Reading {
        key: format!("bt:{}", container.to_ascii_lowercase()),
        name: name.to_string(),
        kind: category
            .and_then(kind_from_category)
            .or_else(|| cod.and_then(kind_from_cod))
            .unwrap_or_else(|| kind_from_name(name)),
        source: Source::Bluetooth,
        percent: Some(percent.min(100)),
        charging,
        presence: Presence::Live,
    }
}

/// Druh zariadenia, ktory by sa ukazal (pre testy a diagnostiku).
pub fn kind_of(name: &str, category: Option<&str>, cod: Option<u32>) -> Kind {
    reading("", name, 0, category, cod, false).kind
}

#[cfg(windows)]
mod live {
    use super::*;
    use windows::core::{GUID, PCWSTR};
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInfo, SetupDiGetClassDevsW,
        SetupDiGetDevicePropertyW, DIGCF_ALLCLASSES, DIGCF_PRESENT, HDEVINFO, SP_DEVINFO_DATA,
    };
    use windows::Win32::Devices::Properties::{
        DEVPKEY_Device_ContainerId, DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName,
        DEVPROPTYPE,
    };
    use windows::Win32::Foundation::{DEVPROPKEY, FILETIME};
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

    const BATTERY_FMT: GUID = GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5);
    const KEY_LEVEL: DEVPROPKEY = DEVPROPKEY {
        fmtid: BATTERY_FMT,
        pid: 2,
    };
    const KEY_UPDATED: DEVPROPKEY = DEVPROPKEY {
        fmtid: BATTERY_FMT,
        pid: 7,
    };
    /// Logicka vlastnost vedla urovne (podla vsetkeho "nabija sa"; mimo SDK).
    const KEY_CHARGING: DEVPROPKEY = DEVPROPKEY {
        fmtid: BATTERY_FMT,
        pid: 3,
    };
    /// `DEVPKEY_Bluetooth_ClassOfDevice` (bthdef.h / devpkey): trieda klasickeho Bluetooth zariadenia (UInt32).
    const KEY_COD: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x2bd67d8b_8beb_48d5_87e0_6cda3428040a),
        pid: 10,
    };
    const TYPE_UINT32: u32 = 0x07;
    const KEY_CONNECTED: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x83da6326_97a6_4088_9453_a1923f573b29),
        pid: 15,
    };
    const TYPE_BYTE: u32 = 0x03;
    const TYPE_BOOLEAN: u32 = 0x11;
    const TYPE_FILETIME: u32 = 0x10;
    const TYPE_GUID: u32 = 0x0D;
    const TYPE_STRING: u32 = 0x12;
    const TYPE_STRING_LIST: u32 = 0x2012;
    /// `DEVPKEY_DeviceContainer_Category` (zoznam retazcov, napr. `Input.Gaming.Gamepad`).
    const KEY_CATEGORY: DEVPROPKEY = DEVPROPKEY {
        fmtid: GUID::from_u128(0x78c34fc8_104a_4aca_9ea4_524d52996e57),
        pid: 90,
    };

    /// Kategorie kontajnera spojene medzerou.
    fn categories(set: HDEVINFO, dev: &SP_DEVINFO_DATA) -> Option<String> {
        let (ty, b) = prop(set, dev, &KEY_CATEGORY)?;
        if ty != TYPE_STRING_LIST && ty != TYPE_STRING {
            return None;
        }
        let w: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let s: Vec<String> = w
            .split(|&c| c == 0)
            .filter(|p| !p.is_empty())
            .map(String::from_utf16_lossy)
            .collect();
        (!s.is_empty()).then(|| s.join(" "))
    }

    fn prop(set: HDEVINFO, dev: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<(u32, Vec<u8>)> {
        let mut ty = DEVPROPTYPE(0);
        let mut buf = vec![0u8; 512];
        let mut need = 0u32;
        // SAFETY: platny zoznam a polozka, buffer s danou velkostou
        unsafe {
            SetupDiGetDevicePropertyW(set, dev, key, &mut ty, Some(&mut buf), Some(&mut need), 0)
        }
        .ok()?;
        buf.truncate(need as usize);
        Some((ty.0, buf))
    }

    fn string(set: HDEVINFO, dev: &SP_DEVINFO_DATA, key: &DEVPROPKEY) -> Option<String> {
        let (ty, b) = prop(set, dev, key)?;
        if ty != TYPE_STRING {
            return None;
        }
        let w: Vec<u16> = b
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .take_while(|&c| c != 0)
            .collect();
        let s = String::from_utf16_lossy(&w).trim().to_string();
        (!s.is_empty()).then_some(s)
    }

    /// Kontajner uzla (hex GUID).
    fn container_of(set: HDEVINFO, dev: &SP_DEVINFO_DATA) -> Option<String> {
        match prop(set, dev, &DEVPKEY_Device_ContainerId) {
            Some((TYPE_GUID, b)) if b.len() >= 16 => {
                Some(b[..16].iter().map(|x| format!("{x:02x}")).collect())
            }
            _ => None,
        }
    }

    #[derive(Default)]
    pub struct Provider;

    impl Provider {
        pub fn poll(&mut self) -> Vec<Reading> {
            let mut out: Vec<Reading> = Vec::new();
            // SAFETY: zoznam vsetkych pritomnych uzlov; uvolni sa na konci
            let Ok(set) = (unsafe {
                SetupDiGetClassDevsW(None, PCWSTR::null(), None, DIGCF_ALLCLASSES | DIGCF_PRESENT)
            }) else {
                return out;
            };
            // SAFETY: cas systemu
            let now = unsafe { GetSystemTimeAsFileTime() };
            let now = (u64::from(now.dwHighDateTime) << 32) | u64::from(now.dwLowDateTime);
            // trieda zariadenia podla kontajnera (uroven moze byt na inom uzle nez trieda: LE / profil HFP)
            let mut cods: Vec<(String, u32)> = Vec::new();
            for i in 0..8192u32 {
                let mut dev = SP_DEVINFO_DATA {
                    cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };
                // SAFETY: platny zoznam, struktura so spravnou velkostou
                if unsafe { SetupDiEnumDeviceInfo(set, i, &mut dev) }.is_err() {
                    break;
                }
                if let Some((TYPE_UINT32, b)) = prop(set, &dev, &KEY_COD) {
                    if let (Some(c), Ok(v)) = (
                        container_of(set, &dev),
                        <[u8; 4]>::try_from(&b[..b.len().min(4)]),
                    ) {
                        let cod = u32::from_le_bytes(v);
                        if cod != 0 && !cods.iter().any(|(k, _)| *k == c) {
                            cods.push((c, cod));
                        }
                    }
                }
            }
            for i in 0..8192u32 {
                let mut dev = SP_DEVINFO_DATA {
                    cbSize: std::mem::size_of::<SP_DEVINFO_DATA>() as u32,
                    ..Default::default()
                };
                // SAFETY: platny zoznam, struktura so spravnou velkostou
                if unsafe { SetupDiEnumDeviceInfo(set, i, &mut dev) }.is_err() {
                    break;
                }
                let Some((TYPE_BYTE, level)) = prop(set, &dev, &KEY_LEVEL) else {
                    continue;
                };
                let Some(&percent) = level.first() else {
                    continue;
                };
                if percent > 100 {
                    continue;
                }
                let connected = match prop(set, &dev, &KEY_CONNECTED) {
                    Some((TYPE_BOOLEAN, b)) => b.first().map(|&v| v != 0),
                    _ => None,
                };
                let updated = match prop(set, &dev, &KEY_UPDATED) {
                    Some((TYPE_FILETIME, b)) if b.len() >= 8 => {
                        let ft = FILETIME {
                            dwLowDateTime: u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
                            dwHighDateTime: u32::from_le_bytes([b[4], b[5], b[6], b[7]]),
                        };
                        Some((u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime))
                    }
                    _ => None,
                };
                if !should_show(connected, updated, now) {
                    continue;
                }
                let name = string(set, &dev, &DEVPKEY_Device_FriendlyName)
                    .or_else(|| string(set, &dev, &DEVPKEY_Device_DeviceDesc))
                    .unwrap_or_else(|| "Bluetooth".into());
                // viac uzlov toho isteho zariadenia ma spolocny kontajner
                let container = container_of(set, &dev).unwrap_or_else(|| format!("{name}#{i}"));
                let cat = categories(set, &dev);
                let cod = cods.iter().find(|(k, _)| *k == container).map(|(_, v)| *v);
                let charging = matches!(
                    prop(set, &dev, &KEY_CHARGING),
                    Some((TYPE_BOOLEAN, b)) if b.first().is_some_and(|&v| v != 0)
                );
                let r = reading(&container, &name, percent, cat.as_deref(), cod, charging);
                if !out.iter().any(|o| o.key == r.key) {
                    out.push(r);
                }
            }
            // SAFETY: zoznam z SetupDiGetClassDevsW
            unsafe {
                let _ = SetupDiDestroyDeviceInfoList(set);
            }
            out
        }
    }
}

#[cfg(windows)]
pub use live::Provider;

#[cfg(test)]
mod tests {
    use super::*;

    const SEC: u64 = FILETIME_PER_SEC;

    #[test]
    fn connected_flag_decides_and_stale_value_is_hidden() {
        let now = 1_000_000_000 * SEC;
        // Xbox ovladac z 2026-11-23: priznak false, uroven z pred 2,5 mesiaca -> skryt
        assert!(!should_show(
            Some(false),
            Some(now - 80 * 24 * 3600 * SEC),
            now
        ));
        // pripojene zariadenie sa ukaze aj so starou urovnou (uroven sa meni zriedka)
        assert!(should_show(Some(true), Some(now - 5 * 3600 * SEC), now));
        // bez priznaku rozhoduje vek urovne
        assert!(should_show(None, Some(now - 10 * 60 * SEC), now));
        assert!(!should_show(None, Some(now - 31 * 60 * SEC), now));
        assert!(!should_show(None, None, now));
    }

    #[test]
    fn readings_are_keyed_by_container() {
        let a = reading("ABCD", "Xbox Wireless Controller", 60, None, None, false);
        assert_eq!(a.key, "bt:abcd");
        assert_eq!(a.kind, crate::model::Kind::Controller);
        assert_eq!(a.percent, Some(60));
        assert!(!a.charging);
        assert!(reading("x", "y", 50, None, None, true).charging);
        assert_eq!(reading("x", "y", 250, None, None, false).percent, Some(100));
    }

    #[test]
    fn the_bluetooth_device_class_tells_a_phone_from_a_speaker() {
        use crate::model::Kind;
        // telefon s vlastnym menom (napr. "Martin"): hlavna trieda 2 (smartfon 0x5A020C)
        assert_eq!(kind_of("Martin", None, Some(0x5A_020C)), Kind::Phone);
        // JBL Charge 5 (overene na tomto PC: 0x240414 = zvuk, reproduktor)
        assert_eq!(
            kind_of("JBL Charge 5", None, Some(0x24_0414)),
            Kind::Headset
        );
        // klavesnica 0x000540, mys 0x000580, gamepad 0x000508
        assert_eq!(kind_of("BT", None, Some(0x00_0540)), Kind::Keyboard);
        assert_eq!(kind_of("BT", None, Some(0x00_0580)), Kind::Mouse);
        assert_eq!(kind_of("BT", None, Some(0x00_0508)), Kind::Controller);
        // kategoria ma prednost, bez triedy rozhoduje nazov
        assert_eq!(
            kind_of("Martin", Some("Input.Gaming.Gamepad"), Some(0x5A_020C)),
            Kind::Controller
        );
        assert_eq!(kind_of("Galaxy S26", None, None), Kind::Phone);
        assert_eq!(kind_of("Neznáme", None, Some(0x1F00)), Kind::Other);
    }

    #[test]
    fn the_windows_category_decides_the_kind_before_the_name() {
        use crate::model::Kind;
        // kategoria, akou Windows oznacuje ovladac Xbox (overene 2026-11-28)
        let pad = reading(
            "a",
            "Wireless device",
            60,
            Some("Input.Gaming.Gamepad"),
            None,
            false,
        );
        assert_eq!(pad.kind, Kind::Controller);
        let phone = reading(
            "b",
            "Martin",
            80,
            Some("Communication.Phone.Smartphone"),
            None,
            false,
        );
        assert_eq!(phone.kind, Kind::Phone);
        let buds = reading("c", "Studio", 40, Some("Audio.Headphone"), None, false);
        assert_eq!(buds.kind, Kind::Headset);
        // bez kategorie podla nazvu (aj telefony)
        assert_eq!(
            reading("d", "iPhone (Martin)", 50, None, None, false).kind,
            Kind::Phone
        );
        assert_eq!(
            reading("e", "Galaxy S26", 50, None, None, false).kind,
            Kind::Phone
        );
        assert_eq!(
            reading("f", "Galaxy Buds3", 50, None, None, false).kind,
            Kind::Headset
        );
        assert_eq!(
            reading("g", "Sony WH-1000XM6 headphones", 50, None, None, false).kind,
            Kind::Headset
        );
    }
}
