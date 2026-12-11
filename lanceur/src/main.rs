//! BillyLanceur — une seule icone pour tout.
//!
//! Billy, le 07/12/2026 : « maintenant j'ai beaucoup de trucs a lancer en
//! meme temps, fais-moi un vrai lanceur complet avec tout d'integre ».
//! Avant lui il fallait ouvrir `start-multijoueur.cmd`, puis `play.cmd`,
//! puis `BillyCheat.exe`, puis `BillyCheat-AGENT.bat`, dans le bon ordre.
//!
//! Ce que le lanceur fait lui-meme, au lieu d'ouvrir un autre programme :
//!
//! - **le salon** : il entre, envoie la position, recoit celle des autres
//!   (`salon.rs`) ;
//! - **le pont** vers le mod dans le jeu (`pont.rs`) — c'est pour ca que
//!   le jeu doit etre lance d'ici : lui seul peut lui passer le port et le
//!   jeton ;
//! - **la voix** : micro et casque, interrupteur sur N (`voix.rs`) ;
//! - **`hud.txt`**, deux fois par seconde, pour l'affichage en jeu.
//!
//! L'habillage est du HTML affiche par WebView2, comme BillyCheat.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod hud;
mod invitation;
mod mode;
mod maj;
mod notif;
mod lancer;
mod pont;
mod salon;
mod tele;
mod voix;

use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use tao::{
    dpi::LogicalSize,
    event::{Event, StartCause, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder},
    window::WindowBuilder,
};
use wry::WebViewBuilder;

#[derive(Debug)]
enum Reveil {
    Battement,
}

/// Tout ce que la fenetre montre.
#[derive(Default)]
struct Monde {
    session: Option<salon::Session>,
    pseudo: String,
    voisins: Vec<String>,
    souci: String,
    pont: Option<(u16, String)>,
    /// La derniere invitation fabriquee, a montrer a Billy.
    invitation: String,
    /// Ce que le serveur annonce de plus recent, s'il y a mieux.
    maj: String,
    /// Chaque joueur du salon : son nom, ou il est s'il est en jeu, et
    /// s'il est en voiture.
    fiches: Vec<(String, Option<[f32; 3]>, bool)>,
}

pub fn texte_json(v: &str) -> String {
    let mut s = String::with_capacity(v.len() + 2);
    s.push('"');
    for c in v.chars() {
        match c {
            '"' => s.push_str("\\\""),
            '\\' => s.push_str("\\\\"),
            '\n' => s.push_str("\\n"),
            c if (c as u32) < 0x20 => s.push(' '),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

/// La valeur d'un champ dans le petit JSON que la page nous envoie.
/// Va chercher un champ dans le petit JSON que la page nous envoie.
///
/// **On cherche la cle, pas le mot.** Billy collait une invitation
/// parfaitement valable et s'entendait repondre « ce n'est pas une
/// invitation » : le message etait `{"quoi":"invitation","invitation":…}`
/// et on tombait d'abord sur le mot `"invitation"` *valeur* de `quoi`,
/// qui n'est suivi d'aucun `:`. On passe donc chaque occurrence qui n'est
/// pas une cle, au lieu d'abandonner a la premiere.
fn champ<'a>(json: &'a str, nom: &str) -> Option<&'a str> {
    let cle = format!("\"{nom}\"");
    let mut depuis = 0;
    while let Some(i) = json[depuis..].find(&cle) {
        let fin_cle = depuis + i + cle.len();
        depuis = fin_cle;
        let apres = json[fin_cle..].trim_start();
        let Some(valeur) = apres.strip_prefix(':') else { continue };
        let valeur = valeur.trim_start();
        return if let Some(reste) = valeur.strip_prefix('"') {
            Some(&reste[..reste.find('"')?])
        } else {
            let fin = valeur.find([',', '}']).unwrap_or(valeur.len());
            Some(valeur[..fin].trim())
        };
    }
    None
}

#[cfg(test)]
mod tests {
    use super::champ;

    #[test]
    fn une_valeur_qui_ressemble_a_une_cle_ne_trompe_pas() {
        let m = r#"{"quoi":"invitation","invitation":"BMJ1-abc"}"#;
        assert_eq!(champ(m, "invitation"), Some("BMJ1-abc"));
        assert_eq!(champ(m, "quoi"), Some("invitation"));
        assert_eq!(champ(m, "absent"), None);
    }
}

fn main() {
    let monde = Arc::new(Mutex::new(Monde {
        // Celui qu'on avait la derniere fois ; vide au premier lancement,
        // pour que chacun mette le sien.
        pseudo: mode::pseudo(),
        ..Default::default()
    }));
    let vivant = Arc::new(AtomicBool::new(true));

    // Le pont s'ouvre tout de suite : le jeu peut etre lance a tout moment.
    match pont::ouvrir() {
        Ok((port, jeton)) => {
            if let Ok(mut m) = monde.lock() {
                m.pont = Some((port, jeton));
            }
        }
        Err(e) => {
            if let Ok(mut m) = monde.lock() {
                m.souci = format!("pont local indisponible : {e}");
            }
        }
    }

    // Un coup d'oeil discret au demarrage : s'il y a mieux, on le dit,
    // sans rien installer sans qu'on le demande.
    {
        let monde = Arc::clone(&monde);
        std::thread::spawn(move || {
            if let Ok(Some((version, notes))) = maj::regarder() {
                notif::bonne(format!("version {version} disponible — {notes}"));
                if let Ok(mut m) = monde.lock() {
                    m.maj = format!("version {version} disponible — {notes}");
                }
            }
        });
    }

    voix::surveiller_touche(Arc::clone(&vivant));
    // Les flux audio vivent aussi longtemps que la fenetre.
    let _audio = match voix::ouvrir() {
        Ok(f) => Some(f),
        Err(e) => {
            if let Ok(mut m) = monde.lock() {
                m.souci = e;
            }
            None
        }
    };

    let evenements = EventLoopBuilder::<Reveil>::with_user_event().build();
    let sonnette = evenements.create_proxy();

    // Le battement : il fait vivre le salon, la voix et `hud.txt`.
    {
        let monde = Arc::clone(&monde);
        let vivant = Arc::clone(&vivant);
        let sonnette = sonnette.clone();
        std::thread::spawn(move || {
            let mut depuis_hud = std::time::Instant::now();
            while vivant.load(Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(120));

                let (jeton, pseudo) = {
                    let Ok(m) = monde.lock() else { continue };
                    match &m.session {
                        Some(s) => (s.jeton.clone(), s.pseudo.clone()),
                        None => {
                            if depuis_hud.elapsed().as_millis() > 450 {
                                depuis_hud = std::time::Instant::now();
                                hud::ecrire(&m.pseudo, false, &[], "N  -  REJOINDRE LE SALON", &[]);
                            }
                            // Billy, le 07/12 : « je clique sur Créer, il
                            // se passe rien ». L'invitation etait bien
                            // fabriquee — c'est la page qui ne se
                            // redessinait pas tant qu'on n'avait pas
                            // rejoint. On la reveille aussi hors salon.
                            let _ = sonnette.send_event(Reveil::Battement);
                            continue;
                        }
                    }
                };
                let session = salon::Session { jeton, pseudo: pseudo.clone() };

                // Ce que le jeu nous a donne en dernier.
                let moi = pont::ECHANGE
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|e| e.moi));

                match salon::battement(&session, moi) {
                    Ok(voisins) => {
                        let noms: Vec<String> = voisins.iter().map(|(n, _)| n.clone()).collect();
                        // La liste montree a l'ecran : qui est la, qui est
                        // en jeu, et a quelle distance.
                        let fiches: Vec<(String, Option<[f32; 3]>, bool)> = voisins
                            .iter()
                            .map(|(n, p)| match p {
                                Some((xyz, _, vehicule, _, _)) => (n.clone(), Some(*xyz), *vehicule),
                                None => (n.clone(), None, false),
                            })
                            .collect();
                        let positions: Vec<_> =
                            voisins.iter().filter_map(|(_, p)| *p).collect();
                        if let Ok(mut g) = pont::ECHANGE.lock() {
                            let e = g.get_or_insert(pont::Echange {
                                moi: None,
                                voisins: Vec::new(),
                                jeu_parle: false,
                            });
                            e.voisins = positions;
                        }
                        if let Ok(mut m) = monde.lock() {
                            // Qui vient d'arriver, qui vient de partir.
                            for n in &noms {
                                if !m.voisins.contains(n) {
                                    notif::bonne(format!("{n} a rejoint le salon"));
                                }
                            }
                            for n in &m.voisins {
                                if !noms.contains(n) {
                                    notif::neutre(format!("{n} a quitté le salon"));
                                }
                            }
                            m.voisins = noms;
                            m.fiches = fiches;
                            m.souci.clear();
                        }
                    }
                    Err(e) => {
                        if let Ok(mut m) = monde.lock() {
                            m.souci = e;
                        }
                    }
                }

                // La voix : ce qui sort, puis ce qui entre.
                while let Some(bloc) = voix::a_envoyer() {
                    if let Err(e) = salon::voix_envoyer(&session, &bloc) {
                        if let Ok(mut m) = monde.lock() {
                            m.souci = e;
                        }
                        break;
                    }
                }
                if let Ok(recus) = salon::voix_recevoir(&session) {
                    for (_, pcm) in recus {
                        voix::recu(&pcm);
                    }
                }

                if depuis_hud.elapsed().as_millis() > 450 {
                    depuis_hud = std::time::Instant::now();
                    let (voisins, pseudo, ou_sont) = {
                        let Ok(m) = monde.lock() else { continue };
                        // Qui est en jeu, et ou : le module dessinera son
                        // nom au-dessus de SA tete.
                        //
                        // **Sauf moi.** Billy, le 07/12 : son nom flottait
                        // a cote de MA voiture. Il etait ecrit deux fois :
                        // une fois sur sa vraie tete par le module, une
                        // fois ici a la position que le salon connait de
                        // lui, vieille de presque une seconde. On ne garde
                        // que la vraie.
                        let moi = m.pseudo.clone();
                        let ou: Vec<(String, [f32; 3])> = m
                            .fiches
                            .iter()
                            .filter(|(n, _, _)| n != &moi)
                            .filter_map(|(n, p, _)| p.map(|xyz| (n.clone(), xyz)))
                            .collect();
                        (m.voisins.clone(), m.pseudo.clone(), ou)
                    };
                    let micro = if voix::MICRO_OUVERT.load(Relaxed) {
                        "N  -  MICRO OUVERT"
                    } else {
                        "N  -  MICRO FERME"
                    };
                    hud::ecrire(&pseudo, true, &voisins, micro, &ou_sont);
                }
                let _ = sonnette.send_event(Reveil::Battement);
            }
        });
    }

    let fenetre = WindowBuilder::new()
        .with_title("BillyLanceur")
        .with_window_icon(
            tao::window::Icon::from_rgba(include_bytes!("../icone/fenetre.rgba").to_vec(), 64, 64).ok(),
        )
        .with_inner_size(LogicalSize::new(940.0, 700.0))
        .with_min_inner_size(LogicalSize::new(760.0, 560.0))
        .build(&evenements)
        .unwrap();

    // Un seul aiguillage pour les clics, qu'ils viennent de la fenetre ou
    // de la TABLETTE (BillyOS, 11/12/2026, voir `tele.rs`).
    let gerer: Arc<dyn Fn(&str) + Send + Sync> = {
        let monde = Arc::clone(&monde);
        Arc::new(move |corps: &str| {
                let corps = corps.to_string();
                let quoi = champ(&corps, "quoi").unwrap_or("");
                match quoi {
                    "entrer" => {
                        let pseudo: String = champ(&corps, "pseudo")
                            .unwrap_or("")
                            .trim()
                            .chars()
                            .take(24)
                            .collect();
                        if pseudo.is_empty() {
                            notif::souci("choisis d'abord un pseudo");
                            return;
                        }
                        mode::poser_pseudo(&pseudo);
                        // Billy entre avec le code du salon ; ses amis avec
                        // l'invitation qu'ils ont collee.
                        let (mot, invit) = if mode::est_admin() {
                            (mode::code_salon(), String::new())
                        } else {
                            (String::new(), invitation::gardee())
                        };
                        let invit = match invitation::lire(&invit) {
                            Ok((_, code)) => code,
                            Err(_) => invit,
                        };
                        let monde = Arc::clone(&monde);
                        std::thread::spawn(move || {
                            let r = salon::entrer(&pseudo, &mot, &invit);
                            if let Ok(mut m) = monde.lock() {
                                match r {
                                    Ok(s) => {
                                        notif::bonne(format!("te voilà dans le salon, {pseudo}"));
                                        m.pseudo = pseudo;
                                        m.session = Some(s);
                                        m.souci.clear();
                                    }
                                    Err(e) => { notif::souci(e.clone()); m.souci = e; }
                                }
                            }
                        });
                    }
                    "sortir" => {
                        let monde = Arc::clone(&monde);
                        std::thread::spawn(move || {
                            let s = monde.lock().ok().and_then(|mut m| m.session.take());
                            if let Some(s) = s {
                                salon::sortir(&s);
                            }
                            if let Ok(mut m) = monde.lock() {
                                m.voisins.clear();
                            }
                        });
                    }
                    "jeu" => {
                        let pont = monde.lock().ok().and_then(|m| m.pont.clone());
                        let r = match pont {
                            Some((port, jeton)) => lancer::jeu(port, &jeton, &mode::fichier_jeu()),
                            None => Err("le pont local n'est pas ouvert".into()),
                        };
                        if let (Err(e), Ok(mut m)) = (r, monde.lock()) {
                            m.souci = e;
                        }
                    }
                    "billycheat" => {
                        if let (Err(e), Ok(mut m)) = (lancer::billycheat(), monde.lock()) {
                            m.souci = e;
                        }
                    }
                    "agent" => {
                        if let (Err(e), Ok(mut m)) = (lancer::agent(), monde.lock()) {
                            m.souci = e;
                        }
                    }
                    "adresse" => {
                        let a = champ(&corps, "adresse").unwrap_or("").to_string();
                        let r = salon::poser_adresse(&a);
                        if let Ok(mut m) = monde.lock() {
                            m.souci = r.err().unwrap_or_default();
                        }
                    }
                    // Un ami colle son invitation : elle porte l'adresse et
                    // le code, il n'a rien d'autre a savoir.
                    "invitation" => {
                        let t = champ(&corps, "invitation").unwrap_or("").to_string();
                        let r = invitation::lire(&t).and_then(|(adresse, _)| {
                            salon::poser_adresse(&adresse)?;
                            invitation::garder(&t).map_err(|e| e.to_string())
                        });
                        match &r {
                            Ok(()) => notif::bonne("invitation acceptée — mets ton pseudo et rejoins"),
                            Err(e) => notif::souci(e.clone()),
                        }
                        if let Ok(mut m) = monde.lock() {
                            m.souci = r.err().unwrap_or_default();
                        }
                    }
                    // L'ami change de cle : on quitte, on oublie tout, et
                    // la fenetre redemande une invitation.
                    "oublier" => {
                        if let Ok(mut m) = monde.lock() {
                            m.fiches.clear();
                            if let Some(s) = m.session.take() {
                                salon::sortir(&s);
                            }
                        }
                        match invitation::oublier() {
                            Ok(()) => notif::bonne("invitation oubliée — colle la nouvelle"),
                            Err(e) => notif::souci(e),
                        }
                    }
                    // Billy fabrique une invitation pour quelqu'un.
                    "inviter" => {
                        let pour = champ(&corps, "pour").unwrap_or("un ami").to_string();
                        let heures = champ(&corps, "heures").and_then(|v| v.parse().ok()).unwrap_or(48.0);
                        let usages = champ(&corps, "usages").and_then(|v| v.parse().ok()).unwrap_or(1);
                        let monde = Arc::clone(&monde);
                        std::thread::spawn(move || {
                            let r = salon::creer_invitation(&mode::code_salon(), &pour, heures, usages);
                            if let Ok(mut m) = monde.lock() {
                                match r {
                                    Ok(code) => {
                                        m.invitation = code;
                                        m.souci.clear();
                                        notif::bonne("invitation prête — clique sur Copier");
                                    }
                                    Err(e) => { notif::souci(e.clone()); m.souci = e; }
                                }
                            }
                        });
                    }
                    // Billy, le 07/12 : « rajoute un bouton mise à
                    // jour ». Le meme pour lui et pour ses amis : chacun
                    // remplace son propre exe.
                    "maj" => {
                        notif::neutre("mise à jour : téléchargement…");
                        let monde = Arc::clone(&monde);
                        std::thread::spawn(move || {
                            let r = maj::installer();
                            let partir = r.as_deref().map(|m| m.contains("installée")).unwrap_or(false);
                            match &r {
                                Ok(mot) => notif::bonne(mot.clone()),
                                Err(e) => notif::souci(e.clone()),
                            }
                            if let Ok(mut m) = monde.lock() {
                                m.souci = match &r {
                                    Ok(mot) => mot.clone(),
                                    Err(e) => e.clone(),
                                };
                            }
                            if partir {
                                // Le script attend notre sortie pour
                                // echanger les fichiers, puis rouvre.
                                std::thread::sleep(std::time::Duration::from_millis(900));
                                std::process::exit(0);
                            }
                        });
                    }
                    "jeu-fichier" => {
                        let c = champ(&corps, "chemin").unwrap_or("").to_string();
                        let r = mode::poser_fichier_jeu(&c);
                        match &r {
                            Ok(()) => notif::bonne("c'est noté, le jeu partira de là"),
                            Err(e) => notif::souci(e.clone()),
                        }
                        if let Ok(mut m) = monde.lock() {
                            m.souci = r.err().unwrap_or_default();
                        }
                    }
                    "micro" => {
                        let ouvert = voix::MICRO_OUVERT.load(Relaxed);
                        voix::MICRO_OUVERT.store(!ouvert, Relaxed);
                    }
                    _ => {}
                }
        })
    };

    {
        let gerer = Arc::clone(&gerer);
        tele::demarrer(move |corps: &str| gerer(corps));
    }

    let vue = {
        let gerer = Arc::clone(&gerer);
        WebViewBuilder::new()
            .with_html(include_str!("../ui/index.html"))
            .with_background_color((0, 0, 0, 255))
            .with_ipc_handler(move |message| gerer(message.body()))
            .build(&fenetre)
            .unwrap()
    };

    evenements.run(move |evenement, _, flux| {
        *flux = ControlFlow::Wait;
        match evenement {
            Event::NewEvents(StartCause::Init) | Event::UserEvent(Reveil::Battement) => {
                let (connecte, pseudo, voisins, souci, jeu_la, invitation_en_cours, maj_dispo, fiches) = {
                    let Ok(m) = monde.lock() else { return };
                    (
                        m.session.is_some(),
                        m.pseudo.clone(),
                        m.voisins.clone(),
                        m.souci.clone(),
                        pont::ECHANGE
                            .lock()
                            .ok()
                            .and_then(|g| g.as_ref().map(|e| e.jeu_parle))
                            .unwrap_or(false),
                        m.invitation.clone(),
                        m.maj.clone(),
                        m.fiches.clone(),
                    )
                };

                // Ou je suis, pour pouvoir dire « a 300 m ».
                let ma_position = pont::ECHANGE
                    .lock()
                    .ok()
                    .and_then(|g| g.as_ref().and_then(|e| e.moi).map(|(p, _, _, _)| p));
                let qui_parle = salon::QUI_PARLE
                    .lock()
                    .ok()
                    .and_then(|q| q.clone())
                    .filter(|(_, quand)| quand.elapsed().as_millis() < 700)
                    .map(|(n, _)| n)
                    .unwrap_or_default();

                let joueurs = {
                    let mut lignes: Vec<String> = Vec::new();
                    // Moi d'abord.
                    lignes.push(format!(
                        r#"{{"nom":{},"moi":true,"enjeu":{},"voiture":false,"loin":-1,"parle":{}}}"#,
                        texte_json(&pseudo),
                        ma_position.is_some(),
                        voix::MICRO_OUVERT.load(Relaxed)
                    ));
                    for (nom, pos, voiture) in &fiches {
                        let loin = match (ma_position, pos) {
                            (Some(a), Some(b)) => {
                                let d = ((a[0] - b[0]).powi(2)
                                    + (a[1] - b[1]).powi(2)
                                    + (a[2] - b[2]).powi(2))
                                .sqrt();
                                d.round() as i64
                            }
                            _ => -1,
                        };
                        lignes.push(format!(
                            r#"{{"nom":{},"moi":false,"enjeu":{},"voiture":{},"loin":{},"parle":{}}}"#,
                            texte_json(nom),
                            pos.is_some(),
                            voiture,
                            loin,
                            qui_parle == *nom
                        ));
                    }
                    format!("[{}]", lignes.join(","))
                };
                let voisins_json: Vec<String> = voisins.iter().map(|v| texte_json(v)).collect();
                let micro_souci = voix::SOUCI.lock().map(|s| s.clone()).unwrap_or_default();
                let script = format!(
                    "window.majEtat({{connecte:{},pseudo:{},voisins:[{}],souci:{},jeu:{},cheat:{},agent:{},micro:{},entendu:{},adresse:{},admin:{},invitation:{},fichier:{},invite:{},maj:{},version:{},annonces:{},joueurs:{}}})",
                    connecte,
                    texte_json(&pseudo),
                    voisins_json.join(","),
                    texte_json(if souci.is_empty() { &micro_souci } else { &souci }),
                    lancer::tourne("larp") || lancer::tourne("vodka"),
                    lancer::tourne("BillyCheat"),
                    jeu_la,
                    voix::MICRO_OUVERT.load(Relaxed),
                    voix::QUELQU_UN_PARLE.load(Relaxed),
                    texte_json(&salon::adresse()),
                    mode::est_admin(),
                    texte_json(&invitation_en_cours),
                    texte_json(&mode::fichier_jeu()),
                    texte_json(&invitation::gardee()),
                    texte_json(&maj_dispo),
                    texte_json(maj::VERSION),
                    notif::pour_la_page(),
                    joueurs,
                );
                tele::publier(&script);
                let _ = vue.evaluate_script(&script);
            }
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => {
                vivant.store(false, Relaxed);
                if let Some(s) = monde.lock().ok().and_then(|mut m| m.session.take()) {
                    salon::sortir(&s);
                }
                *flux = ControlFlow::Exit
            }
            _ => {}
        }
    });
}
