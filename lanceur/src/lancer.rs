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
            if p.join("bin").join("larp.exe").exists() {
                return p.to_path_buf();
            }
        }
        if let Some(p) = exe.parent() {
            if p.join("bin").join("larp.exe").exists() {
                return p.to_path_buf();
            }
        }
    }
    PathBuf::from(r"C:\Users\FlowUp\Desktop\GTA 6\CNF-Larp")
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
    let exe = bureau().join("BillyCheat.exe");
    if !exe.exists() {
        return Err(format!("introuvable : {}", exe.display()));
    }
    Command::new(&exe)
        .current_dir(bureau())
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
