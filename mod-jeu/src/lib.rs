//! **Le mod menu de GTA 6 pour Gimzzy-Larp, sous forme de DLL.**
//!
//! # Pourquoi cette DLL existe
//!
//! Billy jouait a GTA 6 avec VIctory, qui portait un mod menu DANS son
//! executable. BillyCheat, dehors, se contentait d'ecrire deux variables de
//! VIctory (le « CANAL EXTERNAL ») et le menu faisait le travail a l'image
//! suivante.
//!
//! Depuis le 06/12/2026 Billy joue avec **Gimzzy-Larp**, qui n'a pas de mod
//! menu. BillyCheat sait toujours lire et ecrire la memoire (il gele la vie,
//! il teleporte), mais il ne sait pas APPELER une fonction du jeu : il ouvre
//! le processus sans `PROCESS_CREATE_THREAD` et n'a ni `VirtualAllocEx` ni
//! `CreateRemoteThread`. Donc : pas d'armes, pas de vehicules, pas de PNJ.
//!
//! Cette DLL remet le mod menu DANS le jeu, cote larp. Son code vient de
//! `victory-hle/src/modmenu.rs`, repris tel quel : seules les trois
//! dependances a VIctory ont ete remplacees (le chargeur, les variables
//! partagees, le journal).
//!
//! # Pourquoi ca peut marcher
//!
//! Verifie en direct le 06/12 sur le jeu de Billy (lecture seule) : les
//! fonctions du jeu sont AUX MEMES ADRESSES dans larp que dans VIctory, et
//! commencent par les memes octets.
//!
//! ```text
//! PLAYER_PED_ID  RVA 0x04504480 -> 56 57 53 48 83 EC 30   (attendu, au bit pres)
//! GET_ENTITY_COORDS            -> 56 57 53 48 83 EC 40 83 79 10 00 48 89 CE
//! ```
//!
//! Ce `83 79 10 00` (`cmp dword [rcx+0x10], 0`) est la verification du
//! nombre d'arguments : il confirme que `rcx` porte le contexte d'appel, donc
//! que l'ABI est la x64 ordinaire. Les deux emulateurs recompilent la meme
//! image du jeu.
//!
//! # Comment elle est chargee
//!
//! larp charge lui-meme une DLL tierce si on la pose a `bin\mfg\MFGUnlocker.dll`
//! (`bin\launch.ps1`, qui pose alors `LARP_MFG_UNLOCKER`). Il verifie
//! seulement que le chargement a reussi — aucune fonction precise n'est
//! exigee — et s'il echoue il affiche « MFG unlocker: not loaded » et le jeu
//! demarre normalement. C'est notre filet de securite.
//!
//! # Comment BillyCheat la pilote, sans etre modifie
//!
//! `modmenu::install` ecrit deja, par `tracing`, une ligne
//! « CANAL EXTERNAL : … action=0x… arg=0x… flags=0x… externe=0x… ». Il suffit
//! d'envoyer `tracing` dans un fichier du dossier ou BillyCheat va deja la
//! chercher : `%LOCALAPPDATA%\victory\logs\`. BillyCheat y lit le `.log` le
//! plus recent, en tire les quatre adresses, et pilote le menu comme avant.
//!
//! # Prudence
//!
//! - On ne greffe rien tant que l'image du jeu n'est pas chargee, et
//!   `hook_entry` refuse si les octets ne sont pas EXACTEMENT ceux attendus.
//!   Une mauvaise version du jeu ne donne donc pas un menu qui plante : elle
//!   donne un menu qui ne s'installe pas.
//! - Tout ce qui suit tourne dans le processus du jeu de Billy. La regle est
//!   simple : au moindre doute, ne rien faire.

mod callhook;
mod garderobe;
mod portefeuille;
mod sdlpad;
mod vspawn;
mod multiplayer;
mod modmenu;
mod premiere;
mod proche;
mod ui;

use std::ffi::c_void;
use std::io::Write;
use std::path::PathBuf;

use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, MODULEENTRY32W, Module32FirstW, Module32NextW, TH32CS_SNAPMODULE,
    TH32CS_SNAPMODULE32,
};
use windows_sys::Win32::System::Threading::{CreateThread, GetCurrentProcessId, Sleep};

/// Le prefixe du module ou larp met l'image recompilee du jeu.
///
/// Le nom complet porte une empreinte qui change d'un paquet a l'autre
/// (`larp-image-b99f876b74d4a77f.dll` chez Billy le 06/12), d'ou la
/// recherche par prefixe. Il y en a plusieurs : le jeu est le PLUS GROS
/// (~176 Mo), les autres sont de petites bibliotheques de l'image Xbox.
const PREFIXE_IMAGE: &str = "larp-image";

/// Combien de temps au plus on attend l'image du jeu, en secondes.
///
/// larp nous charge tot, bien avant d'avoir monte l'image. On attend donc,
/// mais pas indefiniment : si au bout de cinq minutes il n'y a rien, c'est
/// que cette DLL a ete chargee par autre chose, et le fil s'arrete au lieu
/// de tourner pour rien dans le processus de quelqu'un d'autre.
const ATTENTE_MAX_S: u32 = 300;

/// Le journal, la ou BillyCheat sait deja regarder.
fn chemin_journal() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    let dossier = PathBuf::from(local).join("victory").join("logs");
    std::fs::create_dir_all(&dossier).ok()?;

    // UN FICHIER NEUF A CHAQUE LANCEMENT. Avant, on ecrivait toujours dans
    // `larp-modmenu.log`, et les parties s'empilaient dedans. BillyCheat, lui,
    // prend la PREMIERE ligne « CANAL EXTERNAL » qu'il trouve : il repechait
    // donc les adresses de la partie d'AVANT, qui ne veulent plus rien dire.
    // Resultat vu par Billy le 06/12/2026 : pastille verte, « prêt », et
    // aucun ordre qui part. Un fichier par partie rend le journal le plus
    // recent forcement celui de la partie en cours.
    let nom = match std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) {
        Ok(d) => format!("larp-modmenu-{}.log", d.as_secs()),
        // Sans horloge fiable, mieux vaut l'ancien nom qu'aucun journal :
        // BillyCheat saura au moins ou regarder.
        Err(_) => "larp-modmenu.log".to_string(),
    };
    Some(dossier.join(nom))
}

/// Un journal qui rouvre le fichier a chaque ligne.
///
/// Plus lent qu'un fichier garde ouvert, mais on ecrit quelques lignes par
/// partie, pas par image. En echange : rien a fermer proprement, la date du
/// fichier reste fraiche (BillyCheat prend le `.log` le plus recent), et un
/// plantage ne laisse pas de lignes coincees dans un tampon.
#[derive(Clone)]
struct Journal(PathBuf);

impl Write for Journal {
    fn write(&mut self, octets: &[u8]) -> std::io::Result<usize> {
        let mut f = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.0)?;
        f.write_all(octets)?;
        Ok(octets.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for Journal {
    type Writer = Journal;
    fn make_writer(&'a self) -> Journal {
        self.clone()
    }
}

/// L'adresse ou l'image du jeu est chargee, ou 0 si elle ne l'est pas encore.
///
/// On garde le module le plus gros : c'est celui qui porte le code du jeu.
fn base_de_l_image() -> usize {
    // SAFETY: appels Win32 classiques sur NOTRE propre processus ; la
    // poignee rendue est refermee avant de sortir.
    unsafe {
        let photo = CreateToolhelp32Snapshot(
            TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32,
            GetCurrentProcessId(),
        );
        if photo.is_null() {
            return 0;
        }
        let mut m: MODULEENTRY32W = std::mem::zeroed();
        m.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
        let mut base = 0usize;
        let mut plus_gros = 0u32;
        if Module32FirstW(photo, &mut m) != 0 {
            loop {
                let fin = m
                    .szModule
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(m.szModule.len());
                let nom = String::from_utf16_lossy(&m.szModule[..fin]).to_ascii_lowercase();
                if nom.starts_with(PREFIXE_IMAGE) && m.modBaseSize > plus_gros {
                    plus_gros = m.modBaseSize;
                    base = m.modBaseAddr as usize;
                }
                if Module32NextW(photo, &mut m) == 0 {
                    break;
                }
            }
        }
        windows_sys::Win32::Foundation::CloseHandle(photo);
        base
    }
}

/// Le vrai travail : attendre l'image, puis greffer le menu.
fn travailler() {
    let Some(chemin) = chemin_journal() else {
        return; // sans journal, BillyCheat ne saurait pas nous trouver
    };
    let _ = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(Journal(chemin.clone()))
        .try_init();

    tracing::info!(
        journal = %chemin.display(),
        "larp-modmenu : charge dans le jeu, j'attends l'image"
    );

    // L'image n'est pas la au chargement de la DLL : larp la monte apres.
    // On regarde dix fois par seconde — c'est assez tot, parce que la
    // fonction qu'on greffe (PLAYER_PED_ID) n'est appelee qu'une fois Billy
    // dans le monde, donc bien plus tard.
    // 100 fois par seconde : la coupure de la signature des archives (plus
    // bas) doit passer avant que le jeu monte ses archives, en System Init.
    let mut base = 0usize;
    for _ in 0..(ATTENTE_MAX_S * 100) {
        base = base_de_l_image();
        if base != 0 {
            break;
        }
        // SAFETY: Sleep ne touche a rien d'autre que ce fil.
        unsafe { Sleep(10) };
    }
    if base == 0 {
        tracing::warn!("pas d'image {PREFIXE_IMAGE}* apres {ATTENTE_MAX_S} s : je m'arrete");
        return;
    }
    tracing::info!(base = format_args!("{base:#x}"), "image du jeu trouvee");

    // Mods de fichiers (vicerpf) : une archive reconstruite garde l'ancienne
    // signature, qui ne correspond plus, et le jeu s'arrete alors en System
    // Init. Le montage verifie la signature sauf si le bit 0 des drapeaux du
    // peripherique est mis : `mov al,[rdx+8]; test al,1; sete dl` a l'RVA
    // 0x8EC200 (Xbox 1.0.2.1, voir vicerpf tools/modloader). On change
    // `sete dl` en `xor dl,dl; nop` : plus aucune signature n'est verifiee.
    // Les archives d'origine passent pareil. Rien ne change sur le disque.
    //
    // SAFETY: code de l'image du jeu dans NOTRE processus ; aucun fil ne
    // monte encore d'archive (on passe des que l'image est la).
    match unsafe {
        callhook::patch_bytes(
            base + 0x8E_C200,
            &[0x8A, 0x42, 0x08, 0xA8, 0x01, 0x0F, 0x94, 0xC2],
            &[0x8A, 0x42, 0x08, 0xA8, 0x01, 0x30, 0xD2, 0x90],
        )
    } {
        Ok(()) => tracing::info!("signature des archives : verification coupee (mods de fichiers possibles)"),
        Err(e) => tracing::warn!("signature des archives : pas touche ({e})"),
    }

    // `install` verifie lui-meme les sept octets de PLAYER_PED_ID et ne
    // touche a rien s'ils different : une mauvaise version du jeu ne peut
    // pas nous faire ecrire au mauvais endroit.
    //
    // SAFETY: `base` est le module de l'image du jeu dans NOTRE processus,
    // et aucun fil de script ne tourne encore — le joueur n'est pas dans le
    // monde quand larp vient de monter l'image.
    unsafe { modmenu::install(base) };
}

/// Le point d'entree que Windows appelle quand larp charge la DLL.
///
/// On n'y fait presque rien : le verrou du chargeur de Windows est pris
/// pendant `DllMain`, et tout ce qui est long ou qui charge une autre DLL y
/// bloquerait le jeu. On se contente donc de lancer un fil, qui lui prendra
/// son temps.
///
/// # Safety
/// Appele par Windows, selon le contrat de `DllMain`.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(_module: HANDLE, raison: u32, _reserve: *mut c_void) -> i32 {
    const ATTACHEMENT_DU_PROCESSUS: u32 = 1;
    if raison == ATTACHEMENT_DU_PROCESSUS {
        // SAFETY: on demarre un fil qui n'appelle rien avant que `DllMain`
        // ait rendu la main (sa premiere action est d'ouvrir un fichier).
        unsafe {
            let fil = CreateThread(std::ptr::null(), 0, Some(depart), std::ptr::null(), 0, std::ptr::null_mut());
            if !fil.is_null() {
                windows_sys::Win32::Foundation::CloseHandle(fil);
            }
        }
    }
    1 // toujours « ca s'est bien passe » : on ne fait jamais rater le jeu
}

/// Le fil lance par `DllMain`. Il attrape tout, pour qu'un incident chez
/// nous ne devienne jamais un plantage du jeu de Billy.
unsafe extern "system" fn depart(_rien: *mut c_void) -> u32 {
    let _ = std::panic::catch_unwind(travailler);
    0
}
