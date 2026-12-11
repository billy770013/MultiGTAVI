//! **Vue à la première personne** : celle du jeu lui-même (11/12/2026).
//!
//! GTA 6 a une vraie vue 1re personne (tête cachée, visée, commandes), mais
//! aucun réglage pour l'activer. Méthode de Kerosene (firstperson.cpp, MIT,
//! testée en jeu en 1.0.2.1), elle-même reprise de first-person-native :
//!
//! - le mode de vue est dans un composant caméra (vtable RVA 0x65B7D70) ;
//!   +0x98 = mode actuel (0 = 3e, 2 = 1re), +0xA8 = mode demandé (-1 = rien) ;
//! - aucun pointeur global ne mène au composant. On l'attrape en détournant
//!   UN appel (RVA 0x4224457, `call` vers l'aiguillage 0xAA00F0, rcx = le
//!   composant) vers un petit relais qui note rcx puis saute à l'aiguillage.
//!   Dès qu'il est attrapé, l'appel d'origine est remis ;
//! - allumé : on écrit 2 dans +0xA8 à chaque tour ;
//! - éteint : on demande 0 (la 3e personne), on attend le changement, puis
//!   on remet la valeur du jeu (-1 seul ne fait jamais revenir en 3e).
//!
//! Sécurité, comme Kerosene : le build exact (horodatage + taille d'image) et
//! les octets aux trois endroits touchés sont vérifiés avant tout ; chaque
//! lecture passe par VirtualQuery ; à la moindre surprise, la fonction se
//! coupe pour la session. Rien ne bouge tant que Billy ne l'allume pas. En
//! voiture la vue repasse en 3e (la caméra 1re personne y est figée).

use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_EXECUTE_READWRITE, PAGE_GUARD,
    PAGE_NOACCESS, VirtualAlloc, VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

const HORODATAGE: u32 = 1_794_606_036; // GTA 6 1.0.2.1
const TAILLE_IMAGE: u32 = 0x0B06_D000;
const APPEL: usize = 0x0422_4457; // call rel32 -> aiguillage, rcx = composant
const AIGUILLAGE: usize = 0x00AA_00F0;
const VTABLE: usize = 0x065B_7D70;
const MAJ: usize = 0x0422_40E0; // case 5 de la vtable
const MODE: usize = 0x98;
const DEMANDE: usize = 0xA8;
const PREMIERE: i32 = 2;
const TROISIEME: i32 = 0;

/// (RVA, octets attendus).
const SIGNATURES: &[(usize, &[u8])] = &[
    // mov rcx,rsi ; call 0xAA00F0 ; mov rcx,rsi
    (APPEL - 3, &[0x48, 0x89, 0xF1, 0xE8, 0x94, 0xBC, 0x87, 0xFC, 0x48, 0x89, 0xF1]),
    // push rsi/rdi/rbx ; sub rsp,20h ; mov rsi,rcx ; mov ecx,[rcx+0A4h] ; mov ebx,[rsi+0A8h]
    (AIGUILLAGE, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x20, 0x48, 0x89, 0xCE, 0x8B, 0x89, 0xA4, 0x00, 0x00, 0x00, 0x8B, 0x9E, 0xA8, 0x00, 0x00, 0x00]),
    // cmp dword [rsi+98h], 2
    (AIGUILLAGE + 0x41, &[0x83, 0xBE, 0x98, 0x00, 0x00, 0x00, 0x02]),
];

/// Ce que Billy a demandé.
pub static VOULU: AtomicBool = AtomicBool::new(false);
/// 0 pas vérifié, 1 bon, 2 coupé pour la session.
static ETAT: AtomicU32 = AtomicU32::new(0);
static RELAIS: AtomicUsize = AtomicUsize::new(0); // page à nous, jamais libérée
static REL_ORIGINE: AtomicI32 = AtomicI32::new(0);
static DETOURNE: AtomicBool = AtomicBool::new(false);
static COMPOSANT: AtomicUsize = AtomicUsize::new(0);
static APPLIQUE: AtomicBool = AtomicBool::new(false); // +0xA8 est à nous
static SAUVE: AtomicI32 = AtomicI32::new(-1); // valeur du jeu avant nous
static RETOUR_JUSQUA: AtomicU64 = AtomicU64::new(0); // ms : on attend le retour en 3e
static PROCHAINE_VERIF: AtomicU64 = AtomicU64::new(0);

fn ms() -> u64 {
    static T0: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    T0.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64
}

fn lisible(at: usize, n: usize) -> bool {
    if at < 0x1_0000 || (at >> 47) != 0 {
        return false;
    }
    // SAFETY: VirtualQuery ne lit pas l'adresse.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let r = unsafe { VirtualQuery(at as *const _, &mut m, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
    r != 0 && m.State == MEM_COMMIT && (m.Protect & (PAGE_GUARD | PAGE_NOACCESS)) == 0 && m.Protect != 0
        && at + n <= m.BaseAddress as usize + m.RegionSize
}
fn lire_i32(at: usize) -> Option<i32> {
    // SAFETY: lisible d'après VirtualQuery.
    lisible(at, 4).then(|| unsafe { (at as *const i32).read_volatile() })
}
fn lire_u64(at: usize) -> Option<u64> {
    // SAFETY: lisible d'après VirtualQuery.
    lisible(at, 8).then(|| unsafe { (at as *const u64).read_unaligned() })
}
fn ecrire_i32(at: usize, v: i32) -> bool {
    if !lisible(at, 4) {
        return false;
    }
    // SAFETY: page commise et accessible ; le champ est un dword du composant.
    unsafe { (at as *mut i32).write_volatile(v) };
    true
}

fn couper(pourquoi: &str) {
    ETAT.store(2, Relaxed);
    VOULU.store(false, Relaxed);
    tracing::warn!(pourquoi, "PREMIERE PERSONNE : coupée pour la session");
}

/// Le build et les octets, une seule fois.
fn pret(base: usize) -> bool {
    match ETAT.load(Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    let pe = lire_i32(base + 0x3C).map(|o| base + o as usize);
    let bon_build = pe.is_some_and(|pe| {
        lire_i32(pe + 8) == Some(HORODATAGE as i32) && lire_i32(pe + 0x18 + 0x38) == Some(TAILLE_IMAGE as i32)
    });
    if !bon_build {
        couper("ce n'est pas le build 1.0.2.1");
        return false;
    }
    for (rva, sig) in SIGNATURES {
        let at = base + rva;
        // SAFETY: lisible d'après VirtualQuery, dans l'image du jeu.
        let ok = lisible(at, sig.len()) && unsafe { std::slice::from_raw_parts(at as *const u8, sig.len()) } == *sig;
        if !ok {
            couper(if *rva == APPEL - 3 { "l'appel caméra est déjà modifié (autre mod ?)" } else { "le code caméra n'est pas celui attendu" });
            return false;
        }
    }
    if lire_u64(base + VTABLE + 5 * 8) != Some((base + MAJ) as u64) {
        couper("la vtable caméra n'est pas où prévu");
        return false;
    }
    REL_ORIGINE.store(lire_i32(base + APPEL + 1).unwrap_or(0), Relaxed);
    ETAT.store(1, Relaxed);
    tracing::info!("PREMIERE PERSONNE : prête (build 1.0.2.1, octets vérifiés)");
    true
}

/// Une page exécutable à moins de 2 Go de `pres`.
fn page_proche(pres: usize) -> Option<usize> {
    const PAS: usize = 0x1_0000;
    for sens in [1i64, -1] {
        let mut ecart = PAS as i64;
        while ecart < 0x7000_0000 {
            let vise = pres as i64 + sens * ecart;
            ecart += PAS as i64;
            if vise <= 0 {
                break;
            }
            let vise = (vise as usize) & !(PAS - 1);
            // SAFETY: interrogation puis réservation d'une page libre.
            let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            if unsafe { VirtualQuery(vise as *const _, &mut m, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) } == 0
                || m.State != MEM_FREE
            {
                continue;
            }
            let p = unsafe { VirtualAlloc(vise as *const _, 0x1000, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) };
            if !p.is_null() {
                return Some(p as usize);
            }
        }
    }
    None
}

/// Relais : mov [rip+39h], rcx ; jmp [rip+0] ; dq aiguillage. rcx noté à +0x40.
fn relais(base: usize) -> Option<usize> {
    let r = RELAIS.load(Relaxed);
    if r != 0 {
        return Some(r);
    }
    let p = page_proche(base + APPEL)?;
    let code: [u8; 13] = [0x48, 0x89, 0x0D, 0x39, 0x00, 0x00, 0x00, 0xFF, 0x25, 0x00, 0x00, 0x00, 0x00];
    // SAFETY: page à nous, 4096 octets, lisible/écrivable/exécutable.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), p as *mut u8, code.len());
        ((p + code.len()) as *mut u64).write_unaligned((base + AIGUILLAGE) as u64);
        ((p + 0x40) as *mut u64).write_volatile(0);
        FlushInstructionCache(GetCurrentProcess(), p as *const _, 0x48);
    }
    RELAIS.store(p, Relaxed);
    Some(p)
}

/// Écrit la cible 32 bits de l'appel (une seule écriture de 4 octets).
fn ecrire_rel(base: usize, rel: i32) -> bool {
    let at = base + APPEL + 1;
    let mut vieux = 0u32;
    // SAFETY: 4 octets dans le code du jeu, vérifiés par signature.
    unsafe {
        if VirtualProtect(at as *const _, 4, PAGE_EXECUTE_READWRITE, &mut vieux) == 0 {
            return false;
        }
        (at as *mut i32).write_volatile(rel);
        let mut t = 0u32;
        VirtualProtect(at as *const _, 4, vieux, &mut t);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, 4);
    }
    true
}

fn armer(base: usize) -> bool {
    if DETOURNE.load(Relaxed) {
        return true;
    }
    let Some(r) = relais(base) else { couper("pas de mémoire près du jeu"); return false };
    let rel = r as i64 - (base + APPEL + 5) as i64;
    if rel < i32::MIN as i64 || rel > i32::MAX as i64 {
        couper("relais hors de portée");
        return false;
    }
    // SAFETY: notre page.
    unsafe { ((r + 0x40) as *mut u64).write_volatile(0) };
    if !ecrire_rel(base, rel as i32) {
        couper("code du jeu non modifiable");
        return false;
    }
    DETOURNE.store(true, Relaxed);
    true
}

fn desarmer(base: usize) {
    if DETOURNE.load(Relaxed) && ecrire_rel(base, REL_ORIGINE.load(Relaxed)) {
        DETOURNE.store(false, Relaxed);
    }
}

fn est_composant(base: usize, c: usize) -> bool {
    c > 0x1_0000 && lire_u64(c) == Some((base + VTABLE) as u64)
}

/// Le composant, attrapé et vérifié (0 pendant qu'on l'attrape). Allumé, on
/// revérifie toutes les 3 s (nouveau perso, mort, partie chargée).
fn composant(base: usize, t: u64) -> usize {
    let mut c = COMPOSANT.load(Relaxed);
    if c != 0 && !est_composant(base, c) {
        c = 0;
        COMPOSANT.store(0, Relaxed);
        APPLIQUE.store(false, Relaxed);
    }
    if DETOURNE.load(Relaxed) {
        let r = RELAIS.load(Relaxed);
        // SAFETY: notre page.
        let vu = unsafe { ((r + 0x40) as *const u64).read_volatile() } as usize;
        if vu != 0 && est_composant(base, vu) {
            desarmer(base);
            PROCHAINE_VERIF.store(t + 3000, Relaxed);
            if vu != c {
                let dem = lire_i32(vu + DEMANDE).unwrap_or(-1);
                SAUVE.store(if dem == PREMIERE { -1 } else { dem }, Relaxed);
                APPLIQUE.store(false, Relaxed);
                COMPOSANT.store(vu, Relaxed);
                tracing::info!(composant = format!("{vu:#x}"), mode = lire_i32(vu + MODE).unwrap_or(-9), "PREMIERE PERSONNE : caméra attrapée");
                c = vu;
            }
        }
    } else if c == 0 || t >= PROCHAINE_VERIF.load(Relaxed) {
        armer(base);
    }
    c
}

/// Revenir à la vue d'avant : demander la 3e, puis remettre la valeur du jeu.
fn rendre(t: u64) {
    let c = COMPOSANT.load(Relaxed);
    if !APPLIQUE.swap(false, Relaxed) || c == 0 {
        return;
    }
    if lire_i32(c + DEMANDE) != Some(PREMIERE) {
        return; // le jeu l'a changée lui-même
    }
    let s = SAUVE.load(Relaxed);
    let vers = if s >= 0 && s != PREMIERE { s } else { TROISIEME };
    if !ecrire_i32(c + DEMANDE, vers) {
        return couper("écriture refusée");
    }
    if vers != s {
        RETOUR_JUSQUA.store(t + 2000, Relaxed);
    }
}

fn finir_retour(base: usize, t: u64) {
    let jusqua = RETOUR_JUSQUA.load(Relaxed);
    if jusqua == 0 {
        return;
    }
    let c = COMPOSANT.load(Relaxed);
    if c == 0 || !est_composant(base, c) {
        RETOUR_JUSQUA.store(0, Relaxed);
        return;
    }
    if lire_i32(c + MODE) == Some(PREMIERE) && t < jusqua {
        return; // ça bascule encore
    }
    if lire_i32(c + DEMANDE) == Some(TROISIEME) {
        ecrire_i32(c + DEMANDE, SAUVE.load(Relaxed));
    }
    RETOUR_JUSQUA.store(0, Relaxed);
}

/// Allumer / éteindre (depuis BillyCheat). Rend false si indisponible.
pub fn basculer(base: usize, on: bool) -> bool {
    if on && !pret(base) {
        return false;
    }
    VOULU.store(on, Relaxed);
    if !on && ETAT.load(Relaxed) == 1 {
        rendre(ms());
        desarmer(base);
    }
    tracing::info!(on, "PREMIERE PERSONNE");
    true
}

/// Un tour (fil de script élu). `en_voiture` : la vue repasse en 3e.
pub fn tick(base: usize, en_voiture: bool) {
    if ETAT.load(Relaxed) != 1 {
        return;
    }
    let t = ms();
    finir_retour(base, t);
    if !VOULU.load(Relaxed) {
        return;
    }
    let c = composant(base, t);
    if c == 0 {
        return;
    }
    if en_voiture {
        return rendre(t);
    }
    RETOUR_JUSQUA.store(0, Relaxed);
    match lire_i32(c + DEMANDE) {
        None => couper("lecture refusée"),
        Some(dem) => {
            if dem != PREMIERE {
                if !APPLIQUE.load(Relaxed) {
                    SAUVE.store(dem, Relaxed);
                }
                if !ecrire_i32(c + DEMANDE, PREMIERE) {
                    return couper("écriture refusée");
                }
            }
            APPLIQUE.store(true, Relaxed);
        }
    }
}

/// Pour l'affichage : 0 éteint, 1 cherche la caméra, 2 en 1re personne,
/// 3 indisponible.
pub fn etat_affiche() -> u32 {
    if ETAT.load(Relaxed) == 2 {
        return 3;
    }
    if !VOULU.load(Relaxed) {
        return 0;
    }
    let c = COMPOSANT.load(Relaxed);
    if c != 0 && lire_i32(c + MODE) == Some(PREMIERE) { 2 } else { 1 }
}
