//! Tajne udaje na disku (napr. prihlasenie do Spotify): sifrovanie DPAPI pre aktualneho pouzivatela Windows
//! (`CryptProtectData`, bez okna) a nahodne bajty zo systemoveho generatora (`BCryptGenRandom`). Zasifrovany obsah
//! otvori len ten isty pouzivatel na tom istom pocitaci.
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    BCryptGenRandom, CryptProtectData, CryptUnprotectData, BCRYPT_USE_SYSTEM_PREFERRED_RNG,
    CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    }
}

/// Skopiruje vystup DPAPI a uvolni ho.
///
/// # Safety
/// `out` vratila uspesna funkcia DPAPI (pamat z `LocalAlloc`).
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if out.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: DPAPI vratila `cbData` bajtov na `pbData`; po skopirovani sa pamat uvolni presne raz
    unsafe {
        let v = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        let _ = LocalFree(Some(HLOCAL(out.pbData.cast())));
        v
    }
}

/// Zasifruje `data` pre aktualneho pouzivatela; `purpose` (napr. `b"transom-spotify"`) sa primiesa ako entropia, takze
/// iny program pouzivatela obsah nerozsifruje len tak.
pub fn protect(data: &[u8], purpose: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(data);
    let entropy = blob(purpose);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: vstupy ziju pocas volania; vystup uvolni `take`
    unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
        .map_err(|e| format!("sifrovanie: {}", e.code().0))?;
        Ok(take(out))
    }
}

/// Rozsifruje obsah z [`protect`] (rovnaky `purpose`). Chyba = iny pouzivatel / pocitac alebo poskodeny subor.
pub fn unprotect(data: &[u8], purpose: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(data);
    let entropy = blob(purpose);
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: vstupy ziju pocas volania; vystup uvolni `take`
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            Some(&entropy),
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
        .map_err(|e| format!("rozsifrovanie: {}", e.code().0))?;
        Ok(take(out))
    }
}

/// `n` nahodnych bajtov zo systemoveho generatora (kryptograficky bezpecne).
pub fn random(n: usize) -> Result<Vec<u8>, String> {
    let mut v = vec![0u8; n];
    // SAFETY: buffer ma `n` bajtov a zije pocas volania
    let st = unsafe { BCryptGenRandom(None, &mut v, BCRYPT_USE_SYSTEM_PREFERRED_RNG) };
    if st.is_ok() {
        Ok(v)
    } else {
        Err(format!("nahodne cisla: {:#x}", st.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn protected_data_opens_only_with_the_same_purpose() {
        let secret = b"refresh-token-example";
        let enc = protect(secret, b"transom-test").unwrap();
        assert!(
            !enc.windows(secret.len()).any(|w| w == secret),
            "nie je v citatelnej podobe"
        );
        assert_eq!(unprotect(&enc, b"transom-test").unwrap(), secret);
        assert!(unprotect(&enc, b"ine").is_err());
        assert!(unprotect(b"nezmysel", b"transom-test").is_err());
        let (a, b) = (random(32).unwrap(), random(32).unwrap());
        assert_eq!(a.len(), 32);
        assert_ne!(a, b);
    }
}
