//! **Couper la manette au jeu, sans la couper a BillyCheat.**
//!
//! # Le probleme de Billy, 06/12/2026
//!
//! Il navigue dans le menu de BillyCheat avec la croix de sa DualSense, et
//! le jeu recoit les memes appuis : son telephone s'ouvre, il change
//! d'arme, son personnage bouge. C'est tres penible, et c'est normal :
//! BillyCheat ouvre la manette **en partage** (il n'a pas le choix, sinon
//! le jeu ne la verrait plus du tout), donc les deux la lisent en meme
//! temps.
//!
//! # Pourquoi on peut le regler d'ici
//!
//! larp ne lit pas la manette par XInput mais par **SDL3**
//! (`bin\SDL3.dll`), et par SCRUTATION : ses chaines ne contiennent que
//! `SDL_GetGamepadButton`, `SDL_GetGamepadAxis` et `SDL_UpdateGamepads`,
//! pas de file d'evenements. Deux fonctions, donc, et elles sont dans une
//! DLL a nous accessible.
//!
//! Quand le blocage est demande, on ecrit « rends zero » au debut de ces
//! deux fonctions. Le jeu croit que personne ne touche a rien. BillyCheat,
//! lui, lit le HID brut et continue de tout voir.
//!
//! # Pourquoi c'est sur
//!
//! - On ne pose rien si on ne retrouve pas les deux fonctions.
//! - On ecrit **quatre octets alignes**, donc en une seule ecriture que le
//!   processeur ne peut pas couper en deux. Un autre fil qui appelle la
//!   fonction pile a cet instant voit soit l'ancien debut, soit le nouveau,
//!   jamais un melange.
//! - Les quatre octets d'origine sont gardes et remis a l'identique.
//! - `31 C0` (`xor eax, eax`) puis `C3` (`ret`) : c'est la facon la plus
//!   courte de rendre zero, et le quatrieme octet est un `CC` de
//!   remplissage qui n'est jamais atteint.
//! - L'adresse d'entree d'une fonction est toujours un debut
//!   d'instruction : on ne coupe donc jamais une instruction en deux.

//! # 10/12/2026 : LarpCity lit la manette par XInput
//!
//! LarpCity n'a PAS de `SDL3.dll` : `GetModuleHandleW("SDL3.dll")` rendait
//! nul et le blocage ne se posait jamais, sans un mot dans le journal (Billy :
//! « le menu ouvert, je bouge encore en jeu »). Son `bin\xinput1_4.dll` est
//! charge a la place. On coupe donc AUSSI `XInputGetState` (et l'ordinal 100,
//! `XInputGetStateEx`) : pendant le blocage elles rendent 1167
//! (`ERROR_DEVICE_NOT_CONNECTED`), le jeu croit la manette debranchee.
//! `mov eax, 1167` + `ret` font 6 octets : on ecrit HUIT octets alignes sur
//! huit, une seule ecriture que le processeur ne coupe pas.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

/// `xor eax, eax` + `ret` + un octet de remplissage, lus comme un entier
/// 32 bits en petit-boutiste.
const RENDS_ZERO: u32 = 0xCC_C3_C0_31;

/// Les deux fonctions de SDL3, et leurs quatre octets d'origine.
///
/// `u64::MAX` dans l'adresse veut dire « pas encore cherche ».
static BOUTON: [AtomicU64; 2] = [AtomicU64::new(u64::MAX), AtomicU64::new(0)];
static AXE: [AtomicU64; 2] = [AtomicU64::new(u64::MAX), AtomicU64::new(0)];
/// XInput (LarpCity) : `XInputGetState` et `XInputGetStateEx` (ordinal 100).
///
/// 10/12/2026 : LarpCity charge DEUX `xinput1_4.dll` (celle de Windows et sa
/// copie dans `LarpCity\bin`). `GetModuleHandleW` n'en rend qu'une : on
/// bloquait la mauvaise. On coupe donc les fonctions de TOUS les modules
/// xinput charges (jusqu'a `XI_MAX` adresses differentes).
const XI_MAX: usize = 8;
static XI: [[AtomicU64; 2]; XI_MAX] = [const { [AtomicU64::new(0), AtomicU64::new(0)] }; XI_MAX];
static XI_PRET: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// `mov eax, 1167` ; `ret` ; `int3` ; `int3` (petit-boutiste).
const PAS_DE_MANETTE: u64 = 0xCC_CC_C3_00_00_04_8F_B8;

/// Est-ce que le blocage est pose en ce moment ?
static POSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Retrouve une fonction exportee par `SDL3.dll`.
fn trouver(nom: &[u8]) -> usize {
    trouver_dans("SDL3.dll", nom.as_ptr())
}

/// Retrouve une fonction exportee par un module deja charge. `nom` est une
/// chaine C, ou un ordinal (valeur < 0x10000 passee comme pointeur).
fn trouver_dans(dll: &str, nom: *const u8) -> usize {
    let module: Vec<u16> = format!("{dll}\0").encode_utf16().collect();
    // SAFETY: chaine large terminee par zero ; GetModuleHandleW ne fait que
    // consulter la liste des modules deja charges.
    let h = unsafe { GetModuleHandleW(module.as_ptr()) };
    if h.is_null() {
        return 0;
    }
    // SAFETY: `nom` est une chaine C terminee par zero (voir les appels).
    match unsafe { GetProcAddress(h, nom) } {
        Some(p) => p as usize,
        None => 0,
    }
}

/// Prepare une entree : adresse + quatre octets d'origine. Rend `false` si
/// la fonction n'existe pas ou si son debut n'est pas aligne.
fn preparer(slot: &[AtomicU64; 2], nom: &[u8]) -> bool {
    let deja = slot[0].load(Relaxed);
    if deja != u64::MAX {
        return deja != 0;
    }
    let at = trouver(nom);
    // Un debut non aligne sur quatre octets interdirait l'ecriture en une
    // fois : dans ce cas on renonce plutot que de risquer un melange.
    if at == 0 || at % 4 != 0 {
        slot[0].store(0, Relaxed);
        if at != 0 {
            tracing::warn!(nom = %String::from_utf8_lossy(nom), "manette : debut non aligne, blocage impossible");
        }
        return false;
    }
    // SAFETY: adresse d'une fonction exportee, donc lisible.
    let origine = unsafe { (at as *const u32).read_volatile() };
    slot[1].store(u64::from(origine), Relaxed);
    slot[0].store(at as u64, Relaxed);
    true
}

/// Ecrit quatre octets a cette adresse, en rendant la page modifiable le
/// temps de l'ecriture.
fn ecrire4(at: usize, valeur: u32) -> bool {
    let mut avant = 0u32;
    // SAFETY: page de code valide ; on remet sa protection juste apres.
    let ok = unsafe { VirtualProtect(at as *mut _, 4, PAGE_EXECUTE_READWRITE, &mut avant) };
    if ok == 0 {
        return false;
    }
    // SAFETY: quatre octets alignes : une seule ecriture, que le processeur
    // ne coupe pas en deux.
    unsafe { (at as *mut u32).write_volatile(valeur) };
    // SAFETY: on rend la protection d'origine et on vide le cache
    // d'instructions, sinon un cœur pourrait executer l'ancien code.
    unsafe {
        VirtualProtect(at as *mut _, 4, avant, &mut avant);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 4);
    }
    true
}

/// Comme `ecrire4`, en huit octets alignes sur huit.
fn ecrire8(at: usize, valeur: u64) -> bool {
    let mut avant = 0u32;
    // SAFETY: page de code valide ; on remet sa protection juste apres.
    let ok = unsafe { VirtualProtect(at as *mut _, 8, PAGE_EXECUTE_READWRITE, &mut avant) };
    if ok == 0 {
        return false;
    }
    // SAFETY: huit octets alignes sur huit : une seule ecriture.
    unsafe { (at as *mut u64).write_volatile(valeur) };
    // SAFETY: idem `ecrire4`.
    unsafe {
        VirtualProtect(at as *mut _, 8, avant, &mut avant);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 8);
    }
    true
}

/// Trouve XInputGetState et l'ordinal 100 dans CHAQUE module xinput charge,
/// et garde leurs huit octets d'origine. Fait une seule fois.
fn preparer_xi_tous() {
    if XI_PRET.swap(true, Relaxed) {
        return;
    }
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Module32FirstW, Module32NextW, MODULEENTRY32W, TH32CS_SNAPMODULE, TH32CS_SNAPMODULE32};
    let mut n = 0usize;
    // SAFETY: instantane des modules de notre propre processus.
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPMODULE | TH32CS_SNAPMODULE32, 0) };
    if snap == INVALID_HANDLE_VALUE {
        tracing::warn!("manette : liste des modules impossible");
        return;
    }
    // SAFETY: structure remplie de zeros, taille renseignee comme l'exige l'API.
    let mut me: MODULEENTRY32W = unsafe { std::mem::zeroed() };
    me.dwSize = std::mem::size_of::<MODULEENTRY32W>() as u32;
    // SAFETY: `snap` valide, `me` initialisee.
    let mut ok = unsafe { Module32FirstW(snap, &mut me) } != 0;
    while ok {
        let fin = me.szModule.iter().position(|&c| c == 0).unwrap_or(me.szModule.len());
        let nom = String::from_utf16_lossy(&me.szModule[..fin]).to_lowercase();
        if nom.starts_with("xinput") {
            let chemin_fin = me.szExePath.iter().position(|&c| c == 0).unwrap_or(me.szExePath.len());
            let chemin = String::from_utf16_lossy(&me.szExePath[..chemin_fin]);
            for f in [b"XInputGetState\0".as_ptr(), 100usize as *const u8] {
                // SAFETY: module charge (il est dans l'instantane) ; nom C ou ordinal.
                let at = match unsafe { GetProcAddress(me.hModule as _, f) } {
                    Some(p) => p as usize,
                    None => 0,
                };
                if at == 0 || n >= XI_MAX || XI.iter().take(n).any(|x| x[0].load(Relaxed) as usize == at) {
                    continue;
                }
                if at % 8 != 0 {
                    tracing::warn!(module = %chemin, "manette : XInput non aligne sur 8, ignore");
                    continue;
                }
                // SAFETY: adresse d'une fonction exportee, donc lisible.
                let origine = unsafe { (at as *const u64).read_volatile() };
                XI[n][1].store(origine, Relaxed);
                XI[n][0].store(at as u64, Relaxed);
                n += 1;
                tracing::info!(module = %chemin, adresse = format_args!("{at:#x}"), "manette : fonction XInput trouvee");
            }
        }
        // SAFETY: idem.
        ok = unsafe { Module32NextW(snap, &mut me) } != 0;
    }
    // SAFETY: on ferme notre propre instantane.
    unsafe { CloseHandle(snap) };
}

/// Pose ou retire le blocage, selon ce que BillyCheat demande.
///
/// Appelee a chaque image : elle ne fait rien tant que l'etat voulu est
/// deja celui qui est pose.
pub fn suivre(veut: bool) {
    if POSE.load(Relaxed) == veut {
        return;
    }
    let mut fait = 0;
    // SDL3 (anciens portages) : les deux fonctions, ou rien.
    if preparer(&BOUTON, b"SDL_GetGamepadButton\0") && preparer(&AXE, b"SDL_GetGamepadAxis\0") {
        for slot in [&BOUTON, &AXE] {
            let at = slot[0].load(Relaxed) as usize;
            let origine = slot[1].load(Relaxed) as u32;
            if at != 0 && ecrire4(at, if veut { RENDS_ZERO } else { origine }) {
                fait += 1;
            }
        }
    }
    // XInput (LarpCity). Chacune pour elle : l'ordinal 100 peut manquer.
    preparer_xi_tous();
    for slot in &XI {
        let at = slot[0].load(Relaxed) as usize;
        if at != 0 && ecrire8(at, if veut { PAS_DE_MANETTE } else { slot[1].load(Relaxed) }) {
            fait += 1;
        }
    }
    POSE.store(veut, Relaxed);
    // Toujours un mot dans le journal, meme si rien n'a ete trouve : le
    // silence du 09/12 a cache la panne pendant un jour.
    tracing::info!(bloque = veut, fonctions = fait, "manette : entree du jeu");
}

/// 10/12 (Billy : « boost en appuyant sur L3 quand je suis en voiture ») : lit la manette comme le jeu,
/// par XInputGetState, et dit si un bouton (masque XINPUT, L3 = 0x0040) est enfoncé sur l'une des 4
/// manettes. Pendant le blocage du menu, XInputGetState rend « débranchée » : rien n'est vu, c'est voulu.
static XI_LIRE: AtomicU64 = AtomicU64::new(0);
pub fn bouton_appuye(masque: u16) -> bool {
    let mut f = XI_LIRE.load(Relaxed) as usize;
    if f == 0 {
        for nom in ["xinput1_4.dll", "xinput1_3.dll", "xinput9_1_0.dll"] {
            let large: Vec<u16> = nom.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: chaîne UTF-16 terminée par zéro ; on ne charge rien, on cherche un module déjà là.
            let m = unsafe { GetModuleHandleW(large.as_ptr()) };
            if m.is_null() { continue; }
            // SAFETY: module chargé, nom C terminé par zéro.
            if let Some(p) = unsafe { GetProcAddress(m, b"XInputGetState\0".as_ptr()) } {
                f = p as usize;
                break;
            }
        }
        if f == 0 { return false; }
        XI_LIRE.store(f as u64, Relaxed);
    }
    type Lire = unsafe extern "system" fn(u32, *mut [u8; 16]) -> u32;
    // SAFETY: adresse rendue par GetProcAddress pour XInputGetState, signature documentée.
    let lire: Lire = unsafe { std::mem::transmute::<usize, Lire>(f) };
    for i in 0..4 {
        let mut etat = [0u8; 16];
        // SAFETY: tampon de 16 octets = taille de XINPUT_STATE.
        if unsafe { lire(i, &mut etat) } == 0 {
            let boutons = u16::from_le_bytes([etat[4], etat[5]]);
            if boutons & masque != 0 { return true; }
        }
    }
    false
}
