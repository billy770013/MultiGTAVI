//! **BillyLanceur sur la tablette** (11/12/2026) — copie du `tele.rs` de
//! BillyCheat, sur le canal `/billycheat/lanceur/` du même serveur.
//! Billy : « le lanceur je veux pouvoir ouvrir la page sur ma tablette aussi ».
//!
//! Texte d'origine (BillyCheat, 10/12/2026) :
//!
//! Billy : « je veux une tuile dans BillyOS qui m'ouvre le menu sur ma
//! tablette, et je gère depuis ma tablette ».
//!
//! La tablette affiche LA MÊME page que la fenêtre (servie par le VPS,
//! service `billycheat`, route `/tele/`). Pour qu'elle reste à jour :
//!
//! - **vers la tablette** : chaque `window.xxx(...)` que BillyCheat envoie à
//!   sa fenêtre est aussi gardé ici ; un fil le pousse au VPS (`POST
//!   /tele/etat`), une fois par demi-seconde au plus, seulement ce qui a
//!   changé ;
//! - **depuis la tablette** : un autre fil attend les ordres au VPS (`GET
//!   /tele/ordres`, attente longue) et les passe à `traiter`, exactement
//!   comme un clic dans la fenêtre.
//!
//! Aucun port ouvert sur le PC : on ne fait que sortir vers le VPS, avec
//! `curl.exe` (fourni par Windows), sans fenêtre. Le jeton est dans
//! `%LOCALAPPDATA%\BillyCheat\tele-jeton.txt` ; sans lui, rien ne part.

use std::collections::HashMap;
use std::os::windows::process::CommandExt;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

const BASE: &str = "https://srv1682564.hstgr.cloud/billycheat/lanceur/";
/// `CREATE_NO_WINDOW` : pas de console qui clignote à chaque envoi.
const SANS_FENETRE: u32 = 0x0800_0000;

/// Le dernier appel envoyé à la fenêtre, par fonction (`majEtat`, `dire`…),
/// et ce qui n'est pas encore parti.
static ATTENTE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn attente() -> &'static Mutex<HashMap<String, String>> {
    ATTENTE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn jeton() -> Option<String> {
    let d = std::env::var_os("LOCALAPPDATA")?;
    let f = std::path::Path::new(&d).join("BillyCheat").join("tele-jeton.txt");
    let j = std::fs::read_to_string(f).ok()?.trim().to_string();
    (!j.is_empty()).then_some(j)
}

/// À appeler pour CHAQUE script envoyé à la fenêtre : la tablette le recevra.
pub fn publier(js: &str) {
    let cle = js
        .trim_start_matches("window.")
        .split(['(', ' ', '=', '&'])
        .next()
        .unwrap_or("")
        .to_string();
    if cle.is_empty() {
        return;
    }
    if let Ok(mut a) = attente().lock() {
        a.insert(cle, js.to_string());
    }
}

fn texte_json(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn curl(jeton: &str, args: &[&str]) -> Option<String> {
    let sortie = Command::new("curl.exe")
        .args(["-s", "-H", &format!("X-Jeton: {jeton}")])
        .args(args)
        .creation_flags(SANS_FENETRE)
        .output()
        .ok()?;
    sortie.status.success().then(|| String::from_utf8_lossy(&sortie.stdout).into_owned())
}

/// Démarre les deux fils. `traiter` reçoit chaque message de la tablette.
pub fn demarrer<F>(traiter: F)
where
    F: Fn(&str) + Send + Sync + 'static,
{
    let Some(j) = jeton() else { return };
    let traiter = Arc::new(traiter);

    // Vers le VPS : ce qui a changé, au plus deux fois par seconde.
    let j1 = j.clone();
    std::thread::spawn(move || {
        let fichier = std::env::temp_dir().join("billylanceur-tele.json");
        loop {
            std::thread::sleep(Duration::from_millis(500));
            let lot: Vec<(String, String)> = match attente().lock() {
                Ok(mut a) if !a.is_empty() => a.drain().collect(),
                _ => continue,
            };
            let corps = format!(
                "{{{}}}",
                lot.iter()
                    .map(|(k, v)| format!("{}:{}", texte_json(k), texte_json(v)))
                    .collect::<Vec<_>>()
                    .join(",")
            );
            if std::fs::write(&fichier, corps).is_err() {
                continue;
            }
            let arg = format!("@{}", fichier.display());
            let url = format!("{BASE}etat");
            if curl(&j1, &["-m", "10", "-H", "Content-Type: application/json", "--data-binary", &arg, &url])
                .is_none()
            {
                // Pas de réseau : on remet le lot, il repartira au tour suivant
                // (sans écraser ce qui est arrivé entre-temps).
                if let Ok(mut a) = attente().lock() {
                    for (k, v) in lot {
                        a.entry(k).or_insert(v);
                    }
                }
                std::thread::sleep(Duration::from_secs(3));
            }
        }
    });

    // Depuis le VPS : les clics de la tablette.
    std::thread::spawn(move || {
        let url = format!("{BASE}ordres?attente=25");
        loop {
            let Some(r) = curl(&j, &["-m", "35", &url]) else {
                std::thread::sleep(Duration::from_secs(3));
                continue;
            };
            // Réponse : {"ordres":["<message json>", ...]} — chaque ordre est
            // une CHAÎNE JSON qui contient le message tel que la page l'envoie.
            for o in chaines(&r) {
                traiter(&o);
            }
        }
    });
}

/// Les chaînes JSON d'un tableau `"ordres":[...]`, décodées.
fn chaines(json: &str) -> Vec<String> {
    let Some(i) = json.find("\"ordres\"") else { return Vec::new() };
    let mut out = Vec::new();
    let mut it = json[i + 8..].chars().peekable();
    // jusqu'au crochet ouvrant
    for c in it.by_ref() {
        if c == '[' {
            break;
        }
    }
    let mut cur: Option<String> = None;
    while let Some(c) = it.next() {
        match (&mut cur, c) {
            (None, ']') => break,
            (None, '"') => cur = Some(String::new()),
            (None, _) => {}
            (Some(s), '"') => {
                out.push(std::mem::take(s));
                cur = None;
            }
            (Some(s), '\\') => match it.next() {
                Some('n') => s.push('\n'),
                Some('t') => s.push('\t'),
                Some('r') => s.push('\r'),
                Some('u') => {
                    let h: String = it.by_ref().take(4).collect();
                    if let Some(ch) = u32::from_str_radix(&h, 16).ok().and_then(char::from_u32) {
                        s.push(ch);
                    }
                }
                Some(x) => s.push(x),
                None => break,
            },
            (Some(s), x) => s.push(x),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_les_ordres() {
        let r = r#"{"ordres":["{\"quoi\":\"ordre\",\"ordre\":53,\"arg\":\"12\"}","{\"quoi\":\"drapeau\",\"bit\":16}"]}"#;
        let v = chaines(r);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0], r#"{"quoi":"ordre","ordre":53,"arg":"12"}"#);
    }

    #[test]
    fn la_cle_est_le_nom_de_la_fonction() {
        publier("window.majEtat({\"a\":1})");
        assert!(attente().lock().unwrap().contains_key("majEtat"));
    }
}
