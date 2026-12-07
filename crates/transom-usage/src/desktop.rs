//! Limity planu z desktopovej aplikacie Claude: `plan-usage-history.json`, kam si aplikacia, kym bezi, priebezne (zhruba
//! kazdych 15 min) uklada percenta planu. Limity planu su spolocne pre aplikaciu, claude.ai aj Claude Code, takze ich
//! aplikacia vidi aj vtedy, ked sa Claude Code (a jeho statusline) nepouziva.
//!
//! **Nezdokumentovany interny format** (verzia 2): `{"version": 2, "samples": [{"t": cas v ms, "org": UUID organizacie,
//! "u": {"fh": % 5-hodinoveho okna, "sd": % 7-dnoveho okna}}]}`. Cas resetu subor nema: preberie sa zo statusline len
//! vtedy, ked dokazatelne ide o to iste okno ([`borrow_resets`]); inak je odpocet "nedostupny" (nic sa neodhaduje).
//!
//! Umiestnenie: `%LOCALAPPDATA%\Claude-Data\<priecinok balika>\` (aplikacia z balika MSIX) alebo starsie
//! `%APPDATA%\Claude\`; pouzije sa najnovsi subor. Cita sa **len** `t`, `org` a `u.fh` / `u.sd`; pouziju sa len zaznamy
//! organizacie, ku ktorej je prihlaseny Claude Code (iny ucet = ine limity).
use crate::{
    LimitWindow, PlanSnapshot, Provider, SnapshotSource, SourceError, SourceKind, SourceStatus,
};
use serde_json::Value;
use std::path::{Path, PathBuf};

pub const FILE: &str = "plan-usage-history.json";
/// Subor ma par kB; vacsi sa necita.
const MAX_BYTES: u64 = 4 * 1024 * 1024;
/// Kluce okien v zazname a ich dlzka v minutach.
const WINDOWS: [(&str, u32); 2] = [
    ("fh", crate::limits::FIVE_HOURS),
    ("sd", crate::limits::WEEK),
];

/// Mozne umiestnenia suboru (existujuce aj nie).
fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(local) = std::env::var_os("LOCALAPPDATA").filter(|v| !v.is_empty()) {
        let data = PathBuf::from(local).join("Claude-Data");
        if let Ok(rd) = std::fs::read_dir(&data) {
            out.extend(
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.is_dir())
                    .map(|p| p.join(FILE)),
            );
        }
    }
    if let Some(roaming) = std::env::var_os("APPDATA").filter(|v| !v.is_empty()) {
        out.push(PathBuf::from(roaming).join("Claude").join(FILE));
    }
    out
}

/// Najnovsi existujuci subor; ak ziadny nie je, prve mozne umiestnenie (zdroj potom hlasi "chyba").
pub fn locate() -> Option<PathBuf> {
    let all = candidates();
    all.iter()
        .filter_map(|p| {
            let m = std::fs::metadata(p).and_then(|m| m.modified()).ok()?;
            Some((m, p.clone()))
        })
        .max_by_key(|(m, _)| *m)
        .map(|(_, p)| p)
        .or_else(|| all.into_iter().next())
}

/// Jeden zaznam: cas (Unix sekundy), organizacia a percenta okien, ktore obsahuje.
#[derive(Clone, Debug, PartialEq)]
struct Sample {
    ts: i64,
    org: String,
    windows: Vec<(u32, f64)>,
}

fn samples(text: &str, now: i64) -> Option<Vec<Sample>> {
    let v: Value = serde_json::from_str(text).ok()?;
    let list = v.get("samples")?.as_array()?;
    Some(
        list.iter()
            .filter_map(|s| {
                let ms = s.get("t")?.as_f64()?;
                if !ms.is_finite() || ms <= 0.0 {
                    return None;
                }
                let ts = (ms / 1000.0) as i64;
                // zaznam z buducnosti (zle hodiny) sa nepouzije
                if ts > now + 300 {
                    return None;
                }
                let u = s.get("u")?;
                let windows: Vec<(u32, f64)> = WINDOWS
                    .iter()
                    .filter_map(|(k, m)| {
                        let p = u.get(*k)?.as_f64()?;
                        (p.is_finite() && p >= 0.0).then_some((*m, p))
                    })
                    .collect();
                if windows.is_empty() {
                    return None;
                }
                let org = s
                    .get("org")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_ascii_lowercase();
                Some(Sample { ts, org, windows })
            })
            .collect(),
    )
}

/// Vysledok citania suboru.
#[derive(Debug, Default, PartialEq)]
pub struct Parsed {
    /// Pre kazde okno najnovsi zaznam, v ktorom sa okno vyskytlo.
    pub plans: Vec<PlanSnapshot>,
    /// Pocet zaznamov organizacie a ich cas.
    pub records: usize,
    pub oldest: Option<i64>,
    pub newest: Option<i64>,
    /// Zaznamy su, ale ziadny nepatri organizacii Claude Code (prihlaseny iny ucet).
    pub other_account: bool,
    /// Subor sa nedal precitat ako JSON so zoznamom `samples`.
    pub unreadable: bool,
}

/// Rozbor obsahu suboru. `org` = organizacia prihlasenia Claude Code (`None` = nezname: pouziju sa vsetky zaznamy).
pub fn parse(text: &str, org: Option<&str>, now: i64) -> Parsed {
    let Some(all) = samples(text, now) else {
        return Parsed {
            unreadable: true,
            ..Parsed::default()
        };
    };
    let want = org.map(|o| o.trim().to_ascii_lowercase());
    let mine: Vec<&Sample> = all
        .iter()
        .filter(|s| want.as_ref().is_none_or(|o| &s.org == o))
        .collect();
    if mine.is_empty() {
        return Parsed {
            other_account: !all.is_empty(),
            ..Parsed::default()
        };
    }
    let mut plans: Vec<PlanSnapshot> = Vec::new();
    for (_, minutes) in WINDOWS {
        let newest = mine
            .iter()
            .filter_map(|s| {
                s.windows
                    .iter()
                    .find(|(m, _)| *m == minutes)
                    .map(|(_, p)| (s.ts, *p))
            })
            .max_by_key(|(ts, _)| *ts);
        let Some((ts, used)) = newest else { continue };
        let w = LimitWindow {
            minutes,
            used_percent: used,
            resets_at: None,
        };
        // okna z toho isteho zaznamu = jeden snimok
        match plans.iter_mut().find(|p| p.recorded_at == ts) {
            Some(p) => p.windows.push(w),
            None => plans.push(PlanSnapshot {
                provider: Some(Provider::ClaudeCode),
                plan: String::new(),
                windows: vec![w],
                recorded_at: ts,
                source: SnapshotSource::ClaudeDesktop,
            }),
        }
    }
    Parsed {
        plans,
        records: mine.len(),
        oldest: mine.iter().map(|s| s.ts).min(),
        newest: mine.iter().map(|s| s.ts).max(),
        other_account: false,
        unreadable: false,
    }
}

/// Precita subor `path` (`None` = aplikacia Claude nie je nainstalovana).
pub fn read(path: Option<&Path>, org: Option<&str>, now: i64) -> (Vec<PlanSnapshot>, SourceStatus) {
    let mut st = SourceStatus {
        kind: SourceKind::ClaudeDesktop,
        provider: Some(Provider::ClaudeCode),
        ..SourceStatus::default()
    };
    let Some(path) = path.filter(|p| p.exists()) else {
        st.error = Some(SourceError::Missing);
        return (Vec::new(), st);
    };
    st.files = 1;
    let Some(bytes) = crate::read_capped(path, MAX_BYTES) else {
        st.error = Some(SourceError::ReadErrors(1));
        return (Vec::new(), st);
    };
    let p = parse(&String::from_utf8_lossy(&bytes), org, now);
    st.records = p.records;
    st.oldest = p.oldest;
    st.newest = p.newest;
    st.limits_seen = !p.plans.is_empty();
    st.error = if p.unreadable {
        Some(SourceError::ReadErrors(1))
    } else if p.other_account {
        Some(SourceError::OtherAccount)
    } else {
        None
    };
    (p.plans, st)
}

/// Doplni cas resetu oknam bez neho zo statusline Claude Code, **len ak ide dokazatelne o to iste okno**: rovnaka dlzka
/// okna a statusline ho videla pred zaznamom aplikacie (`statusline <= zaznam`), pricom zaznam aplikacie je este pred
/// resetom, ktory statusline hlasila (`zaznam < reset`). Okna sa neprekryvaju, takze zaznam lezi v tom istom okne.
/// Inak cas resetu ostava neznamy (nikdy sa nedopocitava z dlzky okna).
pub fn borrow_resets(desktop: &mut [PlanSnapshot], others: &[PlanSnapshot]) {
    for d in desktop.iter_mut() {
        let at = d.recorded_at;
        for w in d.windows.iter_mut().filter(|w| w.resets_at.is_none()) {
            w.resets_at = others
                .iter()
                .filter(|o| {
                    o.provider == Some(Provider::ClaudeCode)
                        && o.source == SnapshotSource::ClaudeStatusline
                        && o.recorded_at <= at
                })
                .filter_map(|o| {
                    let r = o
                        .windows
                        .iter()
                        .find(|x| x.minutes == w.minutes)?
                        .resets_at?;
                    (at < r).then_some((o.recorded_at, r))
                })
                .max_by_key(|(rec, _)| *rec)
                .map(|(_, r)| r);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ORG: &str = "6100c05c-0000-4000-8000-000000000001";
    const NOW: i64 = 1_796_582_400;

    fn file(samples: &[(i64, &str, &str)]) -> String {
        let s: Vec<String> = samples
            .iter()
            .map(|(t, org, u)| format!(r#"{{"t":{},"org":"{org}","u":{u}}}"#, t * 1000))
            .collect();
        format!(r#"{{"version":2,"samples":[{}]}}"#, s.join(","))
    }

    #[test]
    fn newest_sample_of_the_signed_in_organization_gives_both_windows() {
        let f = file(&[
            (NOW - 3600, ORG, r#"{"fh":33,"sd":67}"#),
            (NOW - 600, ORG, r#"{"fh":14,"sd":70}"#),
            // iny ucet (novsi zaznam) sa nepouzije
            (NOW - 60, "other-org", r#"{"fh":99,"sd":99}"#),
        ]);
        let p = parse(&f, Some(ORG), NOW);
        assert_eq!(p.records, 2);
        assert_eq!((p.oldest, p.newest), (Some(NOW - 3600), Some(NOW - 600)));
        assert_eq!(
            p.plans.len(),
            1,
            "obe okna z jedneho zaznamu = jeden snimok"
        );
        let s = &p.plans[0];
        assert_eq!(
            (s.provider, s.source, s.recorded_at),
            (
                Some(Provider::ClaudeCode),
                SnapshotSource::ClaudeDesktop,
                NOW - 600
            )
        );
        let w: Vec<(u32, f64, Option<i64>)> = s
            .windows
            .iter()
            .map(|w| (w.minutes, w.used_percent, w.resets_at))
            .collect();
        assert_eq!(w, vec![(300, 14.0, None), (10_080, 70.0, None)]);
    }

    #[test]
    fn another_account_unknown_organization_and_bad_files() {
        let f = file(&[(NOW - 600, "other-org", r#"{"fh":14,"sd":70}"#)]);
        let p = parse(&f, Some(ORG), NOW);
        assert!(p.other_account && p.plans.is_empty() && p.records == 0);
        // organizacia Claude Code nie je znama: pouzije sa najnovsi zaznam
        assert_eq!(parse(&f, None, NOW).plans.len(), 1);
        // velke pismena v UUID nevadia
        assert_eq!(parse(&f, Some("OTHER-ORG"), NOW).plans.len(), 1);
        for bad in ["", "not json", "{}", r#"{"samples":3}"#] {
            assert!(parse(bad, Some(ORG), NOW).unreadable, "{bad}");
        }
        // zaznamy bez okien, zaporne, z buducnosti alebo bez casu sa preskocia; chybajuce okno sa vezme zo starsieho
        let f = file(&[
            (NOW - 7200, ORG, r#"{"fh":5,"sd":40}"#),
            (NOW - 600, ORG, r#"{"sd":41}"#),
            (NOW - 300, ORG, r#"{"fh":-3}"#),
            (NOW + 86_400, ORG, r#"{"fh":1,"sd":1}"#),
            (NOW - 100, ORG, r#"{"x":1}"#),
        ]);
        let p = parse(&f, Some(ORG), NOW);
        assert_eq!(p.records, 2);
        let got: Vec<(i64, Vec<u32>)> = p
            .plans
            .iter()
            .map(|s| (s.recorded_at, s.windows.iter().map(|w| w.minutes).collect()))
            .collect();
        assert_eq!(
            got,
            vec![(NOW - 7200, vec![300]), (NOW - 600, vec![10_080])]
        );
    }

    #[test]
    fn reset_is_borrowed_only_inside_the_same_window() {
        let sl = |at: i64, minutes: u32, reset: i64| PlanSnapshot {
            provider: Some(Provider::ClaudeCode),
            plan: String::new(),
            windows: vec![LimitWindow {
                minutes,
                used_percent: 50.0,
                resets_at: Some(reset),
            }],
            recorded_at: at,
            source: SnapshotSource::ClaudeStatusline,
        };
        let others = vec![
            // tyzden: statusline rano, reset vecer - zaznam aplikacie je medzi nimi
            sl(NOW - 40_000, 10_080, NOW + 8_000),
            // 5 h okno sa skoncilo pred zaznamom aplikacie: novy cas resetu nepozname
            sl(NOW - 40_000, 300, NOW - 30_000),
        ];
        let mut d = parse(
            &file(&[(NOW - 600, ORG, r#"{"fh":14,"sd":70}"#)]),
            Some(ORG),
            NOW,
        )
        .plans;
        borrow_resets(&mut d, &others);
        let r: Vec<(u32, Option<i64>)> = d[0]
            .windows
            .iter()
            .map(|w| (w.minutes, w.resets_at))
            .collect();
        assert_eq!(r, vec![(300, None), (10_080, Some(NOW + 8_000))]);
        // statusline novsia nez zaznam aplikacie: nic sa nepreberie (vyhra aj tak statusline)
        let mut d2 = parse(&file(&[(NOW - 600, ORG, r#"{"sd":70}"#)]), Some(ORG), NOW).plans;
        borrow_resets(&mut d2, &[sl(NOW - 100, 10_080, NOW + 8_000)]);
        assert_eq!(d2[0].windows[0].resets_at, None);
    }

    #[test]
    fn missing_file_and_status() {
        let (plans, st) = read(None, Some(ORG), NOW);
        assert!(plans.is_empty());
        assert_eq!(
            (st.kind, st.error),
            (SourceKind::ClaudeDesktop, Some(SourceError::Missing))
        );
        let d = std::env::temp_dir().join(format!("transom-desktop-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let f = d.join(FILE);
        std::fs::write(&f, file(&[(NOW - 600, ORG, r#"{"fh":14,"sd":70}"#)])).unwrap();
        let (plans, st) = read(Some(&f), Some(ORG), NOW);
        assert_eq!((plans.len(), st.records, st.error), (1, 1, None));
        assert!(st.limits_seen && st.files == 1);
        let (plans, st) = read(Some(&f), Some("someone-else"), NOW);
        assert!(plans.is_empty());
        assert_eq!(st.error, Some(SourceError::OtherAccount));
        let _ = std::fs::remove_dir_all(&d);
    }
}
