//! Les annonces qui s'affichent dans la fenetre, au moment ou ca arrive.
//!
//! Billy, le 07/12/2026 : « je veux une notif en direct dans le lanceur,
//! visible ». Avant, tout passait par une ligne de texte discrete en bas
//! qu'il ne voyait pas. Maintenant chaque evenement — quelqu'un arrive
//! dans le salon, une invitation est prete, une mise a jour existe, le
//! micro s'ouvre — se montre tout seul et s'efface apres quelques
//! secondes.
//!
//! Le compteur sert a la page : elle ne montre que ce qu'elle n'a pas
//! deja vu, meme si l'etat lui arrive dix fois par seconde.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;

#[derive(Clone)]
pub struct Annonce {
    pub numero: u64,
    /// `bonne`, `souci` ou `neutre` — la page s'en sert pour la couleur.
    pub ton: &'static str,
    pub texte: String,
}

static COMPTEUR: AtomicU64 = AtomicU64::new(0);
static FILE: Mutex<Vec<Annonce>> = Mutex::new(Vec::new());

fn poser(ton: &'static str, texte: String) {
    let Ok(mut f) = FILE.lock() else { return };
    // Ne pas repeter la meme chose deux fois de suite : un battement
    // rate toutes les 120 ms noierait la fenetre.
    if f.last().map(|a| a.texte == texte).unwrap_or(false) {
        return;
    }
    f.push(Annonce {
        numero: COMPTEUR.fetch_add(1, Relaxed) + 1,
        ton,
        texte,
    });
    // On ne garde que de quoi remplir l'ecran.
    let trop = f.len().saturating_sub(8);
    f.drain(..trop);
}

pub fn bonne(texte: impl Into<String>) {
    poser("bonne", texte.into());
}

pub fn souci(texte: impl Into<String>) {
    poser("souci", texte.into());
}

pub fn neutre(texte: impl Into<String>) {
    poser("neutre", texte.into());
}

/// Ce que la page doit afficher, en JSON.
pub fn pour_la_page() -> String {
    let Ok(f) = FILE.lock() else { return "[]".into() };
    let morceaux: Vec<String> = f
        .iter()
        .map(|a| {
            format!(
                r#"{{"n":{},"ton":"{}","texte":{}}}"#,
                a.numero,
                a.ton,
                crate::texte_json(&a.texte)
            )
        })
        .collect();
    format!("[{}]", morceaux.join(","))
}
