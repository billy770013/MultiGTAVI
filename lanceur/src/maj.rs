//! La mise a jour du lanceur, depuis le lanceur.
//!
//! Billy, le 07/12/2026 : « rajoute un bouton mise à jour ». Le meme
//! bouton sert a lui et a ses amis : chacun remplace SON exe, quel que
//! soit son nom (`BillyLanceur.exe` chez Billy,
//! `BillyMultijoueur.exe` dans le zip).
//!
//! Le remplacement se fait en deux temps, parce que Windows refuse
//! d'ecraser un programme en train de tourner : on telecharge a cote,
//! puis un petit script attend la fermeture, echange les fichiers et
//! rouvre la fenetre.

use sha2::{Digest, Sha256};
use std::io::Read;

/// Ce que le serveur annonce. Meme forme que les autres outils PC de
/// Billy (BillyCut, BillyPKG…), pour qu'il n'y ait qu'une habitude.
pub const MANIFESTE: &str =
    "https://srv1682564.hstgr.cloud/billybuild/i-3ca553629d7f2fd0/pc/billylanceur/maj.json";

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(std::time::Duration::from_secs(8))
        .timeout(std::time::Duration::from_secs(180))
        .build()
}

/// Compare deux numeros de version du genre « 1.10.2 ».
fn plus_recente(la_bas: &str, ici: &str) -> bool {
    let decoupe = |v: &str| -> Vec<u32> {
        v.split('.').map(|n| n.trim().parse().unwrap_or(0)).collect()
    };
    let (a, b) = (decoupe(la_bas), decoupe(ici));
    for i in 0..a.len().max(b.len()) {
        let (x, y) = (a.get(i).copied().unwrap_or(0), b.get(i).copied().unwrap_or(0));
        if x != y {
            return x > y;
        }
    }
    false
}

/// Regarde s'il y a mieux, et rend (version, notes) le cas echeant.
pub fn regarder() -> Result<Option<(String, String)>, String> {
    let r: serde_json::Value = agent()
        .get(MANIFESTE)
        .call()
        .map_err(|e| format!("le serveur de mise à jour ne répond pas : {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;
    let version = r["version"].as_str().unwrap_or_default().to_string();
    if version.is_empty() {
        return Err("le serveur n'annonce aucune version".into());
    }
    if !plus_recente(&version, VERSION) {
        return Ok(None);
    }
    Ok(Some((version, r["notes"].as_str().unwrap_or_default().to_string())))
}

/// Telecharge la nouvelle version et prepare l'echange.
///
/// Rend le texte a montrer. La fenetre se ferme toute seule juste apres.
pub fn installer() -> Result<String, String> {
    let r: serde_json::Value = agent()
        .get(MANIFESTE)
        .call()
        .map_err(|e| format!("le serveur de mise à jour ne répond pas : {e}"))?
        .into_json()
        .map_err(|e| e.to_string())?;

    let version = r["version"].as_str().unwrap_or_default().to_string();
    let fichier = r["fichier"].as_str().unwrap_or_default();
    let empreinte = r["sha256"].as_str().unwrap_or_default().to_lowercase();
    if version.is_empty() || fichier.is_empty() || empreinte.len() != 64 {
        return Err("le serveur annonce une mise à jour incomplète".into());
    }
    if !plus_recente(&version, VERSION) {
        return Ok(format!("tu as déjà la dernière version ({VERSION})"));
    }

    let base = MANIFESTE.trim_end_matches("maj.json");
    let mut octets = Vec::new();
    agent()
        .get(&format!("{base}{fichier}"))
        .call()
        .map_err(|e| format!("téléchargement impossible : {e}"))?
        .into_reader()
        .take(80 * 1024 * 1024)
        .read_to_end(&mut octets)
        .map_err(|e| e.to_string())?;

    // **On ne remplace rien qu'on n'a pas verifie.** Si l'empreinte ne
    // correspond pas, le fichier a ete abime en route — ou pire.
    let vu = format!("{:x}", Sha256::digest(&octets));
    if vu != empreinte {
        return Err("le fichier téléchargé est abîmé : rien n'a été remplacé".into());
    }

    let moi = std::env::current_exe().map_err(|e| e.to_string())?;
    let dossier = moi.parent().ok_or("exe sans dossier")?.to_path_buf();
    let neuf = dossier.join("maj-en-cours.exe");
    std::fs::write(&neuf, &octets).map_err(|e| format!("écriture impossible : {e}"))?;

    // Windows garde la main sur un programme ouvert : on passe le relais
    // a un script, qui attend notre sortie avant d'echanger.
    let script = dossier.join("maj-en-cours.cmd");
    let contenu = format!(
        "@echo off\r\n\
         ping -n 3 127.0.0.1 >nul\r\n\
         :attendre\r\n\
         move /y \"{neuf}\" \"{moi}\" >nul 2>&1\r\n\
         if errorlevel 1 (\r\n\
         ping -n 2 127.0.0.1 >nul\r\n\
         goto attendre\r\n\
         )\r\n\
         start \"\" \"{moi}\"\r\n\
         del \"%~f0\"\r\n",
        neuf = neuf.display(),
        moi = moi.display()
    );
    std::fs::write(&script, contenu).map_err(|e| e.to_string())?;

    crate::lancer::detache(&script)?;
    Ok(format!("version {version} installée — la fenêtre se rouvre toute seule"))
}
