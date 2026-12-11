//! Lancer les programmes, et savoir lesquels tournent.
//!
//! Billy, le 07/12/2026 : « j'ai beaucoup de trucs a lancer en meme temps,
//! fais-moi un vrai lanceur complet avec tout d'integre ». Il n'y a donc
//! plus qu'une icone a ouvrir : celle-ci.

use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Lance sans ouvrir de fenetre noire.
const SANS_FENETRE: u32 = 0x0800_0000; // CREATE_NO_WINDOW

/// Le dossier du jeu : celui du lanceur, ou celui de Billy par defaut.
pub fn dossier_jeu() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        // mods\BillyMultijoueur\BillyLanceur.exe -> deux crans plus haut
        if let Some(p) = exe.parent().and_then(|p| p.parent()).and_then(|p| p.parent()) {
            if est_portage(p) {
                return p.to_path_buf();
            }
        }
        if let Some(p) = exe.parent() {
            if est_portage(p) {
                return p.to_path_buf();
            }
        }
    }
    portage_le_plus_recent().unwrap_or_else(|| bureau().join("GTA 6").join("VODKA"))
}

/// Un dossier de portage : `bin\larp.exe` (CNF-Larp, LarpCity) ou, depuis
/// le 11/12/2026, `vodka.exe` a la racine (Vodka, de skuza).
fn exe_du_portage(p: &Path) -> Option<PathBuf> {
    [p.join("vodka.exe"), p.join("bin").join("larp.exe")].into_iter().find(|e| e.exists())
}

fn est_portage(p: &Path) -> bool {
    exe_du_portage(p).is_some()
}

/// A defaut, on CHERCHE le portage au lieu d'en nommer un.
///
/// Billy, le 09/12/2026, est passe de CNF-Larp a **LarpCity**, et le nom
/// ecrit en dur ici pointait encore sur l'ancien. On balaie donc
/// `Bureau\GTA 6\*` et on retient le dossier dont le `bin\larp.exe` est le
/// plus recent : c'est toujours le portage que Billy vient d'installer.
/// Comme ca le prochain changement de portage ne demandera rien.
fn portage_le_plus_recent() -> Option<PathBuf> {
    let mut trouve: Option<(std::time::SystemTime, PathBuf)> = None;
    for entree in std::fs::read_dir(bureau().join("GTA 6")).ok()? {
        let dossier = match entree {
            Ok(e) => e.path(),
            Err(_) => continue,
        };
        let exe = match exe_du_portage(&dossier) {
            Some(e) => e,
            None => continue,
        };
        let quand = match std::fs::metadata(&exe).and_then(|m| m.modified()) {
            Ok(q) => q,
            Err(_) => continue,
        };
        let meilleur = match &trouve {
            Some((connu, _)) => quand > *connu,
            None => true,
        };
        if meilleur {
            trouve = Some((quand, dossier));
        }
    }
    trouve.map(|(_, d)| d)
}

fn bureau() -> PathBuf {
    std::env::var("USERPROFILE")
        .map(|d| Path::new(&d).join("Desktop"))
        .unwrap_or_else(|_| PathBuf::from(r"C:\Users\FlowUp\Desktop"))
}

/// Lance le jeu, en lui donnant de quoi parler au pont local.
pub fn jeu(port: u16, jeton: &str, fichier: &str) -> Result<(), String> {
    // Billy, le 07/12 : « laisse-leur choisir, parce qu'autant ils ont un
    // .bat, autant un .exe ». On lance donc ce qu'ils ont designe, quel
    // qu'il soit, depuis son propre dossier.
    if fichier.trim().is_empty() {
        return Err("dis-moi d'abord quel fichier lance ton jeu".into());
    }
    let chemin = Path::new(fichier);
    if !chemin.exists() {
        return Err(format!("introuvable : {fichier}"));
    }
    let base = chemin.parent().map(Path::to_path_buf).unwrap_or_else(dossier_jeu);
    let nom = chemin.file_name().and_then(|n| n.to_str()).unwrap_or("");
    Command::new("cmd")
        .args(["/c", "start", "", "/d"])
        .arg(&base)
        .arg(nom)
        .env("BILLY_MP_BRIDGE_PORT", port.to_string())
        .env("BILLY_MP_BRIDGE_TOKEN", jeton)
        .current_dir(&base)
        .creation_flags(SANS_FENETRE)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

pub fn billycheat() -> Result<(), String> {
    // Depuis le 09/12/2026 BillyCheat voyage AVEC le portage, dans son
    // dossier `billycheat\` (comme `multijoueur\` pour le multijoueur).
    // On prend celui-la en premier : c'est le bon pour ce portage-ci.
    // Le Bureau reste le recours, pour les anciennes installations.
    let dans_portage = dossier_jeu().join("billycheat").join("BillyCheat.exe");
    let sur_bureau = bureau().join("BillyCheat.exe");
    let exe = if dans_portage.exists() { dans_portage } else { sur_bureau };
    if !exe.exists() {
        return Err(format!("introuvable : {}", exe.display()));
    }
    let dossier = exe.parent().map(Path::to_path_buf).unwrap_or_else(bureau);
    Command::new(&exe)
        .current_dir(&dossier)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// L'agent memoire : la fenetre que Claude lit pendant que Billy joue.
pub fn agent() -> Result<(), String> {
    let script = std::env::var("USERPROFILE")
        .map(|d| Path::new(&d).join("BillyLeonida").join("BillyCheat-agent.ps1"))
        .map_err(|e| e.to_string())?;
    if !script.exists() {
        return Err(format!("introuvable : {}", script.display()));
    }
    Command::new("powershell.exe")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&script)
        .current_dir(script.parent().unwrap_or(Path::new(".")))
        .creation_flags(SANS_FENETRE)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Est-ce qu'un programme de ce nom tourne ? (sans extension)
pub fn tourne(nom: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    // SAFETY: appels Win32 standards, chaque poignee est refermee.
    unsafe {
        let photo = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if photo == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut entree: PROCESSENTRY32W = std::mem::zeroed();
        entree.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut trouve = false;
        while Process32NextW(photo, &mut entree) != 0 {
            let fin = entree.szExeFile.iter().position(|&c| c == 0).unwrap_or(0);
            let exe = String::from_utf16_lossy(&entree.szExeFile[..fin]);
            if exe.to_ascii_lowercase() == format!("{}.exe", nom.to_ascii_lowercase()) {
                trouve = true;
                break;
            }
        }
        CloseHandle(photo);
        trouve
    }
}

/// Lance un programme et le laisse vivre sa vie : on va fermer juste
/// apres, et il doit survivre a notre disparition.
pub fn detache(chemin: &Path) -> Result<(), String> {
    let dossier = chemin.parent().map(Path::to_path_buf).unwrap_or_else(dossier_jeu);
    Command::new("cmd")
        .args(["/c", "start", "", "/min", "/d"])
        .arg(&dossier)
        .arg(chemin.file_name().and_then(|n| n.to_str()).unwrap_or(""))
        .creation_flags(SANS_FENETRE)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}
