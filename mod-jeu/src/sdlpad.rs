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
/// Est-ce que le blocage est pose en ce moment ?
static POSE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Retrouve une fonction exportee par `SDL3.dll`.
fn trouver(nom: &[u8]) -> usize {
    let module: Vec<u16> = "SDL3.dll\0".encode_utf16().collect();
    // SAFETY: chaine large terminee par zero ; GetModuleHandleW ne fait que
    // consulter la liste des modules deja charges.
    let h = unsafe { GetModuleHandleW(module.as_ptr()) };
    if h.is_null() {
        return 0;
    }
    // SAFETY: `nom` est une chaine C terminee par zero (voir les appels).
    match unsafe { GetProcAddress(h, nom.as_ptr()) } {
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

/// Pose ou retire le blocage, selon ce que BillyCheat demande.
///
/// Appelee a chaque image : elle ne fait rien tant que l'etat voulu est
/// deja celui qui est pose.
pub fn suivre(veut: bool) {
    if POSE.load(Relaxed) == veut {
        return;
    }
    if !preparer(&BOUTON, b"SDL_GetGamepadButton\0") || !preparer(&AXE, b"SDL_GetGamepadAxis\0") {
        // Pas de SDL3 (ou pas ces fonctions) : on ne reessaie pas en boucle.
        POSE.store(veut, Relaxed);
        return;
    }
    let mut fait = 0;
    for slot in [&BOUTON, &AXE] {
        let at = slot[0].load(Relaxed) as usize;
        let origine = slot[1].load(Relaxed) as u32;
        if at != 0 && ecrire4(at, if veut { RENDS_ZERO } else { origine }) {
            fait += 1;
        }
    }
    POSE.store(veut, Relaxed);
    tracing::info!(bloque = veut, fonctions = fait, "manette : entree du jeu");
}
