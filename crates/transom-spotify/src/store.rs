//! Ulozene prihlasenie: JSON s tokenmi zasifrovany DPAPI (len tento pouzivatel Windows na tomto pocitaci), subor
//! `spotify-auth.bin` v lokalnych datach transom - **mimo** `config.json`, takze ho export nastaveni nikdy neprenesie.
use crate::api::Tokens;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// Entropia DPAPI: subor rozsifruje len transom (nie iny program toho isteho pouzivatela len tak).
const PURPOSE: &[u8] = b"transom-spotify-auth-v1";
const MAX_FILE: u64 = 64 * 1024;

/// `TRANSOM_DATA` alebo `%LOCALAPPDATA%\transom`, `spotify-auth.bin`.
pub fn default_path() -> PathBuf {
    std::env::var_os("TRANSOM_DATA")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(|b| PathBuf::from(b).join("transom")))
        .unwrap_or_else(|| std::env::temp_dir().join("transom"))
        .join("spotify-auth.bin")
}

/// Zasifruje a atomicky zapise tokeny.
pub fn save(path: &Path, t: &Tokens) -> Result<(), String> {
    let plain = json!({
        "v": 1,
        "client_id": t.client_id,
        "access": t.access,
        "refresh": t.refresh,
        "expires_at": t.expires_at,
    })
    .to_string();
    let enc = transom_platform::secret::protect(plain.as_bytes(), PURPOSE)?;
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.kind().to_string())?;
    }
    transom_config::write_atomic(path, &enc).map_err(|e| e.kind().to_string())
}

/// Nacita tokeny. `Ok(None)` = nie je pripojene; `Err` = subor sa neda pouzit (iny pouzivatel, poskodeny).
pub fn load(path: &Path) -> Result<Option<Tokens>, String> {
    use std::io::Read;
    let f = match std::fs::File::open(path) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.kind().to_string()),
    };
    let mut data = Vec::new();
    f.take(MAX_FILE + 1)
        .read_to_end(&mut data)
        .map_err(|e| e.kind().to_string())?;
    if data.len() as u64 > MAX_FILE {
        return Err("prilis velky subor".into());
    }
    let plain = transom_platform::secret::unprotect(&data, PURPOSE)?;
    let v: Value = serde_json::from_slice(&plain).map_err(|_| "poskodeny subor".to_string())?;
    let s = |k: &str| {
        v.get(k)
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .ok_or_else(|| "poskodeny subor".to_string())
    };
    Ok(Some(Tokens {
        client_id: s("client_id")?,
        access: s("access")?,
        refresh: s("refresh")?,
        expires_at: v.get("expires_at").and_then(Value::as_i64).unwrap_or(0),
    }))
}

/// Odpoji: zmaze subor (ak nie je, nic sa nedeje).
pub fn forget(path: &Path) -> Result<(), String> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.kind().to_string()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_survive_a_round_trip_and_are_not_readable_on_disk() {
        let dir =
            std::env::temp_dir().join(format!("transom-spotify-store-{}", std::process::id()));
        let p = dir.join("sub").join("spotify-auth.bin");
        assert_eq!(load(&p), Ok(None));
        let t = Tokens {
            client_id: "0123456789abcdef0123456789abcdef".into(),
            access: "ACCESS-SECRET".into(),
            refresh: "REFRESH-SECRET".into(),
            expires_at: 1_700_000_000,
        };
        save(&p, &t).unwrap();
        let raw = std::fs::read(&p).unwrap();
        for s in [&b"ACCESS-SECRET"[..], b"REFRESH-SECRET", b"client_id"] {
            assert!(!raw.windows(s.len()).any(|w| w == s));
        }
        assert_eq!(load(&p), Ok(Some(t.clone())));
        // poskodeny subor nie je "nepripojene", ale chyba
        std::fs::write(&p, b"garbage").unwrap();
        assert!(load(&p).is_err());
        forget(&p).unwrap();
        forget(&p).unwrap();
        assert_eq!(load(&p), Ok(None));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(default_path().ends_with("spotify-auth.bin"));
    }
}
