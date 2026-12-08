//! Le pont local entre le MOD dans le jeu et le lanceur.
//!
//! Le mod (`multiplayer.rs`) ouvre une connexion sur `127.0.0.1`, poste sa
//! position en binaire sur `/tick-bin` et attend celle des autres. Il
//! trouve le port et le jeton dans son environnement, c'est pourquoi
//! **c'est le lanceur qui doit demarrer le jeu** : lui seul peut les lui
//! donner.
//!
//! Le format, decide par le mod, est fixe :
//!
//! - ce qu'il envoie : `x y z cap` en flottants, puis un octet « en
//!   vehicule », et eventuellement six flottants de camera (17 ou 41
//!   octets) ;
//! - ce qu'on repond : un octet « combien de voisins », puis par voisin
//!   `x y z cap` (16 octets), son age en millisecondes (4), son octet
//!   vehicule et la cle du modele de sa voiture (8) : 29 octets chacun.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, SocketAddrV4, TcpListener};
use std::sync::Mutex;

/// Ce que le jeu nous a dit en dernier, et ce qu'on lui repondra.
pub struct Echange {
    pub moi: Option<([f32; 3], f32, bool, u64)>,
    pub voisins: Vec<([f32; 3], f32, bool, u32, u64)>,
    pub jeu_parle: bool,
}

pub static ECHANGE: Mutex<Option<Echange>> = Mutex::new(None);

/// Ouvre le pont et rend (port, jeton).
pub fn ouvrir() -> std::io::Result<(u16, String)> {
    let ecoute = TcpListener::bind(SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0))?;
    let port = ecoute.local_addr()?.port();
    let jeton = jeton_neuf();
    let copie = jeton.clone();
    std::thread::Builder::new()
        .name("pont-jeu".into())
        .spawn(move || servir(ecoute, copie))?;
    Ok((port, jeton))
}

/// Un jeton de 43 caracteres, comme ceux que le mod accepte.
fn jeton_neuf() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut graine = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678)
        ^ (&ALPHABET as *const _ as u64);
    (0..43)
        .map(|_| {
            // Un generateur suffisant ici : le pont n'ecoute que la machine
            // elle-meme, et le jeton ne vit que le temps d'une partie.
            graine ^= graine << 13;
            graine ^= graine >> 7;
            graine ^= graine << 17;
            ALPHABET[(graine % ALPHABET.len() as u64) as usize] as char
        })
        .collect()
}

fn servir(ecoute: TcpListener, jeton: String) {
    let attendu = format!("Bearer {jeton}");
    for flux in ecoute.incoming() {
        let Ok(mut flux) = flux else { continue };
        let _ = flux.set_read_timeout(Some(std::time::Duration::from_secs(2)));
        let mut brut = Vec::new();
        if (&mut flux).take(4096).read_to_end(&mut brut).is_err() {
            continue;
        }
        let Some(coupe) = brut.windows(4).position(|w| w == b"\r\n\r\n") else { continue };
        let entete = String::from_utf8_lossy(&brut[..coupe]).to_string();
        let corps = &brut[coupe + 4..];

        let autorise = entete
            .lines()
            .any(|l| l.to_ascii_lowercase().starts_with("authorization:")
                && l[14..].trim() == attendu);
        if !entete.starts_with("POST /tick-bin") || !autorise {
            let _ = flux.write_all(b"HTTP/1.0 401 Non\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }
        // 17 et 41 : l'ancien format. 25 et 49 depuis le 07/12, avec la
        // cle du modele de voiture en plus, juste apres l'octet vehicule.
        if ![17, 25, 41, 49].contains(&corps.len()) {
            let _ = flux.write_all(b"HTTP/1.0 400 Non\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            continue;
        }

        // `f` prend un rang en OCTETS, pas en flottants : les trois
        // coordonnees sont a 0, 4 et 8. Ecrites 0, 1, 2, on relisait trois
        // fois les memes octets decales d'un cran — X sortait juste, Y et Z
        // etaient du bruit. C'est ce qui posait les autres joueurs a cote
        // du monde.
        let f = |i: usize| f32::from_le_bytes(corps[i..i + 4].try_into().unwrap_or([0; 4]));
        let modele = if corps.len() == 25 || corps.len() == 49 {
            u64::from_le_bytes(corps[17..25].try_into().unwrap_or([0; 8]))
        } else {
            0
        };
        let moi = ([f(0), f(4), f(8)], f(12), corps[16] != 0, modele);

        let voisins = {
            let mut garde = ECHANGE.lock().unwrap_or_else(|e| e.into_inner());
            let e = garde.get_or_insert(Echange { moi: None, voisins: Vec::new(), jeu_parle: false });
            e.moi = Some(moi);
            e.jeu_parle = true;
            e.voisins.clone()
        };

        let mut reponse = vec![voisins.len().min(255) as u8];
        for (p, cap, vehicule, age, modele) in voisins.iter().take(255) {
            for v in p.iter().chain(std::iter::once(cap)) {
                reponse.extend_from_slice(&v.to_le_bytes());
            }
            reponse.extend_from_slice(&age.to_le_bytes());
            reponse.push(u8::from(*vehicule));
            // 29 octets par voisin depuis le 07/12 : la cle du modele.
            reponse.extend_from_slice(&modele.to_le_bytes());
        }
        let tete = format!(
            "HTTP/1.0 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            reponse.len()
        );
        let _ = flux.write_all(tete.as_bytes());
        let _ = flux.write_all(&reponse);
    }
}
