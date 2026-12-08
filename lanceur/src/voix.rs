//! La voix du salon : le micro part au serveur, ce qui en revient sort
//! dans le casque.
//!
//! Billy, le 07/12/2026 : « vu que je joue a la manette je veux pas d'un
//! push to talk ; si j'appuie ca active et ca reste active, si je
//! reappuie ca desactive ». C'est donc un INTERRUPTEUR, et il bascule sur
//! l'instant ou la touche passe de relachee a enfoncee — pas tant qu'elle
//! est tenue, sinon une pression d'une seconde l'allumerait et
//! l'eteindrait vingt fois.
//!
//! Le salon parle en 16 000 echantillons par seconde, mono, 16 bits. La
//! carte son, elle, fait ce qu'elle veut (souvent 48 000, souvent en
//! stereo, souvent en flottants). On convertit des deux cotes, par
//! interpolation lineaire : c'est de la parole, pas de la musique.

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};

pub const TAUX: u32 = 16_000;
const BLOC: usize = 3_200; // 200 ms, comme le reste de la chaine

pub static MICRO_OUVERT: AtomicBool = AtomicBool::new(false);
pub static QUELQU_UN_PARLE: AtomicI64 = AtomicI64::new(0);
pub static SOUCI: Mutex<String> = Mutex::new(String::new());

/// Est-ce qu'on est en train de jouer ? (voir la reserve, plus bas)
static EN_TRAIN: AtomicBool = AtomicBool::new(false);
/// L'avance qu'on se donne avant de commencer : 350 ms.
const RESERVE: usize = (TAUX as usize * 35) / 100;

/// Ce qui attend d'etre envoye, et ce qui attend d'etre entendu.
#[derive(Default)]
pub struct Files {
    pub a_envoyer: Vec<i16>,
    pub a_entendre: Vec<i16>,
    /// Ou en est la lecture, entre deux echantillons, d'un appel a
    /// l'autre. **C'est elle qui supprime les craquements** : sans elle on
    /// recoupe le son a chaque appel de la carte son, et le morceau de
    /// reste part a la poubelle — cent fois par seconde.
    pub reste: f64,
    /// Meme chose pour le micro, dans l'autre sens.
    pub reste_micro: f64,
    /// Ce que le micro a donne et qu'on n'a pas encore converti.
    pub tampon_micro: Vec<i16>,
}

pub fn files() -> &'static Mutex<Files> {
    static F: Mutex<Files> = Mutex::new(Files {
        a_envoyer: Vec::new(),
        a_entendre: Vec::new(),
        reste: 0.0,
        reste_micro: 0.0,
        tampon_micro: Vec::new(),
    });
    &F
}

fn souci(texte: String) {
    if let Ok(mut s) = SOUCI.lock() {
        *s = texte;
    }
}

/// Reechantillonne par interpolation lineaire, de `de` vers `vers`.
fn reechantillonner(entree: &[i16], de: u32, vers: u32) -> Vec<i16> {
    if de == vers || entree.is_empty() {
        return entree.to_vec();
    }
    let combien = (entree.len() as u64 * vers as u64 / de as u64) as usize;
    (0..combien)
        .map(|i| {
            let p = i as f32 * de as f32 / vers as f32;
            let g = p.floor() as usize;
            let t = p - g as f32;
            let a = entree[g.min(entree.len() - 1)] as f32;
            let b = entree[(g + 1).min(entree.len() - 1)] as f32;
            (a + (b - a) * t) as i16
        })
        .collect()
}

/// Ouvre le micro et le haut-parleur. Les flux vivent tant que la valeur
/// rendue vit.
pub fn ouvrir() -> Result<(cpal::Stream, cpal::Stream), String> {
    let hote = cpal::default_host();
    let entree = hote.default_input_device().ok_or("aucun micro trouve")?;
    let sortie = hote.default_output_device().ok_or("aucun haut-parleur trouve")?;
    let config_e = entree.default_input_config().map_err(|e| e.to_string())?;
    let config_s = sortie.default_output_config().map_err(|e| e.to_string())?;

    let taux_e = config_e.sample_rate().0;
    let voies_e = config_e.channels() as usize;
    let taux_s = config_s.sample_rate().0;
    let voies_s = config_s.channels() as usize;

    let flux_micro = entree
        .build_input_stream(
            &config_e.config(),
            move |donnees: &[f32], _: &cpal::InputCallbackInfo| {
                if !MICRO_OUVERT.load(Relaxed) {
                    return;
                }
                // On ne garde qu'une voie : la parole ne gagne rien en stereo.
                let mono: Vec<i16> = donnees
                    .chunks(voies_e)
                    .map(|c| (c[0].clamp(-1.0, 1.0) * 32767.0) as i16)
                    .collect();
                if let Ok(mut f) = files().lock() {
                    // Meme principe qu'a la sortie : la carte nous donne le
                    // son par blocs, et convertir chaque bloc a part
                    // laisserait une cassure a chaque jointure. On accumule,
                    // et on lit a une position continue.
                    f.tampon_micro.extend_from_slice(&mono);
                    let pas = taux_e as f64 / TAUX as f64;
                    let mut position = f.reste_micro;
                    let mut reduit = Vec::new();
                    while (position as usize) + 1 < f.tampon_micro.len() {
                        let g = position as usize;
                        let t = (position - g as f64) as f32;
                        let a = f.tampon_micro[g] as f32;
                        let b = f.tampon_micro[g + 1] as f32;
                        reduit.push((a + (b - a) * t) as i16);
                        position += pas;
                    }
                    let garde = f.tampon_micro.len();
                    let consomme = (position as usize).min(garde);
                    f.tampon_micro.drain(..consomme);
                    f.reste_micro = position - consomme as f64;
                    f.a_envoyer.extend_from_slice(&reduit);
                    // Si le reseau bloque, on jette le plus vieux plutot
                    // que de remplir la memoire et de parler en differe.
                    let trop = TAUX as usize * 3;
                    if f.a_envoyer.len() > trop {
                        let depuis = f.a_envoyer.len() - trop;
                        f.a_envoyer.drain(..depuis);
                    }
                }
            },
            move |e| souci(format!("micro : {e}")),
            None,
        )
        .map_err(|e| format!("micro inutilisable : {e}"))?;

    let flux_casque = sortie
        .build_output_stream(
            &config_s.config(),
            move |donnees: &mut [f32], _: &cpal::OutputCallbackInfo| {
                let besoin = donnees.len() / voies_s;
                // Combien d'echantillons du salon pour un echantillon de
                // la carte son.
                let pas = TAUX as f64 / taux_s as f64;

                let Ok(mut f) = files().lock() else {
                    donnees.fill(0.0);
                    return;
                };

                // **La reserve.** Billy, le 07/12 : « ca fonctionne, ca
                // gresille un peu ». Le son arrive par bouts de 200 ms que
                // le reseau ne livre pas a intervalles reguliers : parfois
                // la carte reclame des echantillons qu'on n'a pas encore.
                // On attend donc un peu d'avance avant de commencer, et
                // une fois lance on joue jusqu'a la panne seche.
                if !EN_TRAIN.load(Relaxed) {
                    if f.a_entendre.len() < RESERVE {
                        donnees.fill(0.0);
                        return;
                    }
                    EN_TRAIN.store(true, Relaxed);
                    f.reste = 0.0;
                }

                // **Et surtout : on ne jette plus rien.** On lit a une
                // position qui tombe entre deux echantillons, et on garde
                // cette position d'un appel a l'autre. Avant, on recoupait
                // le son a chaque appel et le bout de reste partait a la
                // poubelle : cent micro-trous par seconde, soit
                // exactement ce qu'on entendait craquer.
                let mut position = f.reste;
                let mut manque = None;
                for (i, trame) in donnees.chunks_mut(voies_s).enumerate() {
                    let g = position as usize;
                    if g + 1 >= f.a_entendre.len() {
                        manque = Some(i);
                        break;
                    }
                    let t = (position - g as f64) as f32;
                    let a = f.a_entendre[g] as f32;
                    let b = f.a_entendre[g + 1] as f32;
                    trame.fill((a + (b - a) * t) / 32767.0);
                    position += pas;
                }

                if let Some(i) = manque {
                    // Panne seche : on descend a zero sur une centaine
                    // d'echantillons au lieu de couper net — une coupure
                    // nette, c'est precisement un clac.
                    let debut = i.saturating_sub(100);
                    for (j, trame) in donnees.chunks_mut(voies_s).enumerate().skip(debut) {
                        if j >= i {
                            trame.fill(0.0);
                        } else {
                            let v = trame[0] * (i - j) as f32 / 100.0;
                            trame.fill(v);
                        }
                    }
                    f.a_entendre.clear();
                    f.reste = 0.0;
                    EN_TRAIN.store(false, Relaxed);
                    return;
                }

                let dispo = f.a_entendre.len();
                let consomme = (position as usize).min(dispo);
                f.a_entendre.drain(..consomme);
                f.reste = position - consomme as f64;
            },
            move |e| souci(format!("haut-parleur : {e}")),
            None,
        )
        .map_err(|e| format!("haut-parleur inutilisable : {e}"))?;

    flux_micro.play().map_err(|e| e.to_string())?;
    flux_casque.play().map_err(|e| e.to_string())?;
    Ok((flux_micro, flux_casque))
}

/// Surveille la touche N et bascule le micro sur le FRONT d'appui.
pub fn surveiller_touche(actif: Arc<AtomicBool>) {
    std::thread::spawn(move || {
        let mut avant = false;
        while actif.load(Relaxed) {
            // SAFETY: lecture d'etat clavier, sans effet de bord.
            let enfoncee = unsafe {
                windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(0x4E) as u16
                    & 0x8000
                    != 0
            };
            if enfoncee && !avant {
                let nouveau = !MICRO_OUVERT.load(Relaxed);
                MICRO_OUVERT.store(nouveau, Relaxed);
                if !nouveau {
                    if let Ok(mut f) = files().lock() {
                        f.a_envoyer.clear();
                    }
                }
            }
            avant = enfoncee;
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    });
}

/// Un bloc pret a partir, s'il y en a assez.
pub fn a_envoyer() -> Option<Vec<u8>> {
    let mut f = files().lock().ok()?;
    if f.a_envoyer.len() < BLOC {
        return None;
    }
    let bloc: Vec<i16> = f.a_envoyer.drain(..BLOC).collect();
    Some(bloc.iter().flat_map(|v| v.to_le_bytes()).collect())
}

/// Range ce qui arrive du salon pour que le haut-parleur le joue.
pub fn recu(pcm: &[u8]) {
    let sons: Vec<i16> = pcm
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]))
        .collect();
    if sons.is_empty() {
        return;
    }
    QUELQU_UN_PARLE.store(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as i64)
            .unwrap_or(0),
        Relaxed,
    );
    if let Ok(mut f) = files().lock() {
        f.a_entendre.extend_from_slice(&sons);
        let trop = TAUX as usize * 4;
        if f.a_entendre.len() > trop {
            let depuis = f.a_entendre.len() - trop;
            f.a_entendre.drain(..depuis);
        }
    }
}
