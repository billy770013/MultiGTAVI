//! `hud.txt` : ce que le mod lit en jeu pour afficher le pseudo et le
//! panneau — pseudo, 0/1 connecte, les autres joueurs, l'etat du micro.
//!
//! Et depuis le 07/12/2026 une **cinquieme ligne** : ou se trouve chacun
//! dans le monde, pour que son nom s'affiche au-dessus de SA tete et plus
//! seulement au-dessus de la notre. Forme : `nom;x;y;z` separes par `|`.
//! Les anciennes versions du module ignorent cette ligne sans broncher.
//!
//! Le mod considere le salon hors ligne si ce fichier n'a pas bouge depuis
//! quatre secondes : on l'ecrit donc deux fois par seconde, meme quand
//! rien n'a change.

use std::io::Write;
use std::path::PathBuf;

pub fn chemin() -> PathBuf {
    crate::lancer::dossier_jeu()
        .join("mods")
        .join("BillyMultijoueur")
        .join("hud.txt")
}

pub fn ecrire(
    pseudo: &str,
    connecte: bool,
    voisins: &[String],
    micro: &str,
    ou_sont: &[(String, [f32; 3])],
) {
    let qui = if voisins.is_empty() {
        "Aucun autre joueur".to_string()
    } else {
        voisins.join(", ")
    };
    // Un `;` ou un `|` dans un pseudo casserait la ligne : on les retire.
    let places: Vec<String> = ou_sont
        .iter()
        .map(|(nom, p)| {
            let propre: String = nom.chars().filter(|c| *c != ';' && *c != '|').collect();
            format!("{};{:.2};{:.2};{:.2}", propre, p[0], p[1], p[2])
        })
        .collect();
    let texte = format!(
        "{}\n{}\n{}\n{}\n{}\n",
        pseudo,
        u8::from(connecte),
        qui,
        micro,
        places.join("|")
    );
    let p = chemin();
    if let Some(dossier) = p.parent() {
        let _ = std::fs::create_dir_all(dossier);
    }
    if let Ok(mut f) = std::fs::File::create(&p) {
        let _ = f.write_all(texte.as_bytes());
    }
}
