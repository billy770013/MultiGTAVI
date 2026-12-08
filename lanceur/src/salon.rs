//! Le salon prive, vu du lanceur : on parle au meme serveur que le
//! launcher Python d'avant (`https://.../billy-mp`), avec les memes
//! routes. Rien d'autre ne change cote serveur.

use base64::Engine;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::Mutex;
use std::time::Duration;

/// **L'adresse du salon ne voyage pas dans le zip.**
///
/// Billy, le 07/12/2026 : il veut faire essayer le multijoueur a un ami,
/// « mais mets pas l'adresse sinon ils vont essayer de me hack ». Elle
/// n'est donc nulle part dans le programme : chacun colle la sienne au
/// premier lancement, et elle est gardee dans `salon.txt`, a cote de
/// l'exe. Le zip qui circule ne dit pas ou est le serveur.
pub fn fichier_adresse() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("salon.txt")))
        .unwrap_or_else(|| std::path::PathBuf::from("salon.txt"))
}

pub fn adresse() -> String {
    std::fs::read_to_string(fichier_adresse())
        .unwrap_or_default()
        .trim()
        .trim_end_matches('/')
        .to_string()
}

/// Retient l'adresse donnee, apres l'avoir regardee de pres.
pub fn poser_adresse(brute: &str) -> Result<(), String> {
    let a = brute.trim().trim_end_matches('/');
    if !a.starts_with("https://") {
        return Err("l'adresse doit commencer par https:// — sans ca, la voix et le code passeraient en clair".into());
    }
    if a.len() > 200 || a.contains(|c: char| c.is_whitespace()) {
        return Err("adresse invalide".into());
    }
    std::fs::write(fichier_adresse(), a).map_err(|e| e.to_string())
}

/// Ce que le salon nous a dit en dernier, pour la fenetre et pour
/// `hud.txt`.
#[derive(Default, Clone)]
pub struct Etat {
    pub connecte: bool,
    pub pseudo: String,
    pub voisins: Vec<String>,
    /// La position du premier voisin, telle quelle, pour le jeu.
    pub position: Option<([f32; 3], f32, bool, u32)>,
    pub souci: String,
}

pub static ETAT: Mutex<Option<Etat>> = Mutex::new(None);
static CURSEUR: AtomicU64 = AtomicU64::new(0);

pub struct Session {
    pub jeton: String,
    pub pseudo: String,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(8))
        .build()
}

fn erreur(e: ureq::Error) -> String {
    match e {
        ureq::Error::Status(_, r) => r
            .into_json::<serde_json::Value>()
            .ok()
            .and_then(|v| v.get("error").and_then(|m| m.as_str().map(String::from)))
            .unwrap_or_else(|| "le salon a refuse".into()),
        ureq::Error::Transport(t) => format!("serveur injoignable : {t}"),
    }
}

/// Entre dans le salon. Le pseudo est celui que Billy a tape.
pub fn entrer(pseudo: &str, mot: &str, invitation: &str) -> Result<Session, String> {
    if adresse().is_empty() {
        return Err("colle d'abord ton invitation".into());
    }
    let r: serde_json::Value = agent()
        .post(&format!("{}/join", adresse()))
        .send_json(serde_json::json!({
            "name": pseudo, "password": mot, "invitation": invitation
        }))
        .map_err(erreur)?
        .into_json()
        .map_err(|e| e.to_string())?;
    let jeton = r["token"].as_str().unwrap_or_default().to_string();
    if jeton.is_empty() {
        return Err("le salon n'a pas donne de session".into());
    }
    CURSEUR.store(0, Relaxed);
    Ok(Session { jeton, pseudo: pseudo.to_string() })
}

pub fn sortir(s: &Session) {
    let _ = agent()
        .post(&format!("{}/leave", adresse()))
        .set("Authorization", &format!("Bearer {}", s.jeton))
        .send_json(serde_json::json!({}));
}

/// Envoie notre position et rend celle des autres.
pub fn battement(
    s: &Session,
    moi: Option<([f32; 3], f32, bool, u64)>,
) -> Result<Vec<(String, Option<([f32; 3], f32, bool, u32, u64)>)>, String> {
    let requete = agent()
        .post(&format!("{}/state", adresse()))
        .set("Authorization", &format!("Bearer {}", s.jeton));
    let corps = match moi {
        // `vehicle_model` : la cle du modele de sa voiture, 0 a pied.
        // Ajoutee le 07/12/2026 pour que l'autre voie la bonne caisse.
        Some((p, cap, vehicule, modele)) => serde_json::json!({
            "position": [p[0], p[1], p[2]], "heading": cap, "in_vehicle": vehicule,
            "vehicle_model": modele
        }),
        None => serde_json::json!({
            "position": [0.0, 0.0, 0.0], "heading": 0.0, "in_vehicle": false,
            "vehicle_model": 0
        }),
    };
    let r: serde_json::Value = requete.send_json(corps).map_err(erreur)?.into_json().map_err(|e| e.to_string())?;
    let mut sortie = Vec::new();
    for v in r["peers"].as_array().cloned().unwrap_or_default() {
        let nom = v["name"].as_str().unwrap_or("?").to_string();
        let pos = v["snapshot"].as_object().map(|s| {
            let p = s.get("position").and_then(|x| x.as_array()).cloned().unwrap_or_default();
            let lire = |i: usize| p.get(i).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
            (
                [lire(0), lire(1), lire(2)],
                s.get("heading").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32,
                s.get("in_vehicle").and_then(|x| x.as_bool()).unwrap_or(false),
                v["age_ms"].as_u64().unwrap_or(9999) as u32,
                s.get("vehicle_model").and_then(|x| x.as_u64()).unwrap_or(0),
            )
        });
        sortie.push((nom, pos));
    }
    Ok(sortie)
}

/// Depose un bout de voix (PCM 16 kHz mono 16 bits).
pub fn voix_envoyer(s: &Session, pcm: &[u8]) -> Result<(), String> {
    agent()
        .post(&format!("{}/voice/push", adresse()))
        .set("Authorization", &format!("Bearer {}", s.jeton))
        .send_json(serde_json::json!({
            "audio": base64::engine::general_purpose::STANDARD.encode(pcm)
        }))
        .map_err(erreur)?;
    Ok(())
}

/// Ramasse la voix des AUTRES depuis la derniere fois.
/// Qui a parle en dernier, et quand. Sert a allumer un petit micro en
/// face du bon nom dans la liste des joueurs.
pub static QUI_PARLE: Mutex<Option<(String, std::time::Instant)>> = Mutex::new(None);

pub fn voix_recevoir(s: &Session) -> Result<Vec<(String, Vec<u8>)>, String> {
    let apres = CURSEUR.load(Relaxed);
    let r: serde_json::Value = agent()
        .get(&format!("{}/voice/pull?after={}", adresse(), apres))
        .set("Authorization", &format!("Bearer {}", s.jeton))
        .call()
        .map_err(erreur)?
        .into_json()
        .map_err(|e| e.to_string())?;
    CURSEUR.store(r["next"].as_u64().unwrap_or(apres), Relaxed);
    let mut sortie = Vec::new();
    for f in r["frames"].as_array().cloned().unwrap_or_default() {
        let nom = f["name"].as_str().unwrap_or("?").to_string();
        if let Some(b) = f["audio"].as_str() {
            if let Ok(pcm) = base64::engine::general_purpose::STANDARD.decode(b) {
                if let Ok(mut q) = QUI_PARLE.lock() {
                    *q = Some((nom.clone(), std::time::Instant::now()));
                }
                sortie.push((nom, pcm));
            }
        }
    }
    Ok(sortie)
}

/// Fabrique une invitation. Seul Billy le peut : le serveur reclame le
/// code du salon, qui n'a jamais quitte sa machine.
pub fn creer_invitation(code_salon: &str, pour: &str, heures: f64, usages: u32)
    -> Result<String, String>
{
    let r: serde_json::Value = agent()
        .post(&format!("{}/invitation", adresse()))
        .send_json(serde_json::json!({
            "password": code_salon, "pour": pour, "heures": heures, "usages": usages
        }))
        .map_err(erreur)?
        .into_json()
        .map_err(|e| e.to_string())?;
    let code = r["invitation"].as_str().unwrap_or_default();
    if code.is_empty() {
        return Err("le serveur n'a pas rendu d'invitation".into());
    }
    Ok(crate::invitation::fabriquer(&adresse(), code))
}
