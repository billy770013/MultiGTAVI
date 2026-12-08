//! Les invitations : un seul texte a coller, qui porte tout.
//!
//! Billy voulait que ses amis « ne voient absolument rien » — ni l'adresse
//! du serveur, ni le code du salon. Une invitation contient donc les deux,
//! melanges en un bloc illisible a l'oeil.
//!
//! **Ce n'est pas un secret inviolable, et il ne faut pas le croire** :
//! qui sait lire du base64 retrouve l'adresse en une minute, et de toute
//! facon elle circule sur le reseau des la premiere connexion. Ce que
//! l'invitation apporte vraiment : plus aucun code permanent partage, une
//! duree de vie, un nombre d'entrees compte, et Billy peut la couper.

use base64::Engine;

const PREFIXE: &str = "BMJ1-";

pub fn fabriquer(adresse: &str, code: &str) -> String {
    let brut = format!("{adresse}\n{code}");
    format!(
        "{PREFIXE}{}",
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(brut)
    )
}

/// Rend (adresse, code d'invitation).
pub fn lire(texte: &str) -> Result<(String, String), String> {
    // On est indulgent sur ce qui est colle. Billy a essaye avec un bout
    // de texte autour, un retour a la ligne au milieu, une selection a la
    // souris qui depasse : tout ca doit marcher. On cherche donc le
    // marqueur ou qu'il soit, et on ne garde ensuite que les caracteres
    // qu'un base64 peut contenir.
    let depart = texte
        .find(PREFIXE)
        .ok_or("ce n'est pas une invitation (elle commence par BMJ1-)")?;
    let corps: String = texte[depart + PREFIXE.len()..]
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect();
    if corps.is_empty() {
        return Err("invitation vide : recopie-la en entier".into());
    }
    let octets = base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(corps.as_str())
        .map_err(|_| "invitation abimee : recopie-la en entier".to_string())?;
    let texte = String::from_utf8(octets).map_err(|_| "invitation abimee".to_string())?;
    let (adresse, code) = texte.split_once('\n').ok_or("invitation incomplete")?;
    if !adresse.starts_with("https://") {
        return Err("invitation invalide".into());
    }
    Ok((adresse.trim().to_string(), code.trim().to_string()))
}

/// Ce que l'ami a colle la derniere fois, pour ne pas le redemander.
pub fn gardee() -> String {
    std::fs::read_to_string(crate::mode::a_cote("invitation.txt"))
        .unwrap_or_default()
        .trim()
        .to_string()
}

pub fn garder(code: &str) -> std::io::Result<()> {
    std::fs::write(crate::mode::a_cote("invitation.txt"), code)
}

/// Tout oublier : l'invitation gardee ET l'adresse qu'elle portait.
///
/// Billy, le 07/12/2026 : « je veux que le client puisse se déco pour
/// que je lui donne une nouvelle clé ». Apres ca, la fenetre redemande
/// une invitation comme au premier jour, et plus rien du salon
/// precedent ne traine sur le disque.
pub fn oublier() -> Result<(), String> {
    for nom in ["invitation.txt", "salon.txt"] {
        let chemin = crate::mode::a_cote(nom);
        match std::fs::remove_file(&chemin) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("impossible d'effacer {nom} : {e}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn un_aller_retour_rend_la_meme_chose() {
        let t = fabriquer("https://exemple.test/billy-mp", "abc-123");
        assert!(!t.contains("exemple"), "l'adresse ne doit pas se lire a l'oeil");
        assert_eq!(
            lire(&t).unwrap(),
            ("https://exemple.test/billy-mp".into(), "abc-123".into())
        );
    }

    #[test]
    fn on_pardonne_ce_qui_entoure_le_code() {
        let t = fabriquer("https://exemple.test/billy-mp", "abc-123");
        let attendu = ("https://exemple.test/billy-mp".to_string(), "abc-123".to_string());
        // colle avec du texte autour, et avec un retour a la ligne au bout
        assert_eq!(lire(&format!("tiens : {t}\nvoila")).unwrap(), attendu);
        assert_eq!(lire(&format!("  {t}  ")).unwrap(), attendu);
    }

    #[test]
    fn un_texte_quelconque_est_refuse() {
        assert!(lire("bonjour").is_err());
        assert!(lire("BMJ1-!!!").is_err());
    }
}