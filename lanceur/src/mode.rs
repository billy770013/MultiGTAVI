//! Deux usages du meme programme : celui de Billy, et celui de ses amis.
//!
//! Billy, le 07/12/2026 : « il faut 2 lanceurs differents, 1 admin pour
//! moi et un client pour eux ». Ce sont les memes octets : ce qui change,
//! c'est ce qu'on trouve a cote de l'exe.
//!
//! - `admin.txt` existe → mode ADMIN. Il contient le code du salon, et
//!   c'est lui qui donne le droit de fabriquer des invitations.
//! - sinon → mode CLIENT. Pas de bouton BillyCheat, pas d'agent memoire,
//!   pas d'adresse a taper : une invitation, et c'est tout.
//!
//! Un ami qui creerait un `admin.txt` chez lui n'y gagnerait rien : le
//! serveur reclame le code du salon pour chaque invitation, et ce code
//! n'a jamais quitte la machine de Billy.

use std::path::PathBuf;

pub fn a_cote(nom: &str) -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join(nom)))
        .unwrap_or_else(|| PathBuf::from(nom))
}

fn lire(nom: &str) -> String {
    std::fs::read_to_string(a_cote(nom)).unwrap_or_default().trim().to_string()
}

/// Le code du salon, cote Billy. Vide chez les amis.
pub fn code_salon() -> String {
    lire("admin.txt")
}

pub fn est_admin() -> bool {
    !code_salon().is_empty()
}

/// Le fichier que l'ami lance pour demarrer SON jeu.
///
/// Billy : « laisse-leur choisir, parce qu'autant ils ont un .bat, autant
/// un .exe ». On retient leur choix ; a defaut on propose le `play.cmd`
/// du dossier.
pub fn fichier_jeu() -> String {
    let choisi = lire("jeu.txt");
    if !choisi.is_empty() && std::path::Path::new(&choisi).exists() {
        return choisi;
    }
    // Chaque portage nomme son lanceur autrement : CNF-Larp a `play.cmd`,
    // LarpCity n'a que `series-x.cmd` et `series-s.cmd` (09/12/2026).
    // On essaie dans cet ordre, le premier present gagne.
    let dossier = crate::lancer::dossier_jeu();
    // Vodka (11/12/2026) : son lanceur garde les reglages de Billy (Series S,
    // DLSS, generation d'images) et transmet nos variables au jeu.
    for nom in ["vodka-launcher.exe", "play.cmd", "series-x.cmd", "series-s.cmd"] {
        let c = dossier.join(nom);
        if c.exists() {
            return c.display().to_string();
        }
    }
    String::new()
}

pub fn poser_fichier_jeu(chemin: &str) -> Result<(), String> {
    let c = chemin.trim();
    if !std::path::Path::new(c).exists() {
        return Err(format!("ce fichier n'existe pas : {c}"));
    }
    std::fs::write(a_cote("jeu.txt"), c).map_err(|e| e.to_string())
}

/// Le pseudo, retenu d'une fois sur l'autre.
///
/// Billy, le 07/12/2026 : « laisse bien le choix au client de choisir son
/// pseudo ». Avant, la fenetre partait toujours de « billy » : son ami
/// aurait porte son prenom sans le vouloir. Maintenant elle part vide,
/// et garde ce qu'on a tape.
pub fn pseudo() -> String {
    lire("pseudo.txt")
}

pub fn poser_pseudo(nom: &str) {
    let n: String = nom.trim().chars().take(24).collect();
    if !n.is_empty() {
        let _ = std::fs::write(a_cote("pseudo.txt"), n);
    }
}
