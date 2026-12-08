//! **L'argent du joueur : le portefeuille, la banque BuckMe et la planque.**
//!
//! Porté depuis `src/wallet.cpp` du mod menu **Kerosene** (ACDevkit),
//! licence **MIT**, qui cible exactement notre build (`pe_timestamp =
//! 1 794 606 036`, GTA VI Xbox Series 1.0.2.1). Leurs notes
//! (`research/cash/NOTES.md`) racontent trois soirées de recherche et
//! deux séances de test en jeu **sur larp** — le même programme que Billy.
//!
//! # Pourquoi cette voie, et pas celle qu'on a essayée le 06/12
//!
//! Notre `SET_PED_MONEY` écrivait bien, et le HUD ne bougeait pas. Kerosene
//! a la réponse : c'est un **champ 16 bits séparé**, « l'argent que ce ped
//! porte sur lui », celui qu'un passant lâche quand on le braque. Il ne
//! touche jamais le portefeuille de l'histoire. Question close.
//!
//! GTA VI n'a **aucune** native d'argent. Le vrai portefeuille est un
//! **objet d'inventaire** de type `0x7C407083` (`currency_cash`). Sa
//! quantité est un entier 64 bits à `objet + 0x18`. On l'atteint en
//! demandant au jeu lui-même de parcourir l'inventaire du joueur — pas en
//! fouillant la mémoire, ce qui chez eux **a figé le jeu deux fois**.
//!
//! # Les deux limites du jeu, découvertes en jeu par eux
//!
//! - **Le liquide est plafonné à 20 000 $ par personnage.** Au-dessus, le
//!   code des magasins casse : les achats ne font plus rien. Testé : à
//!   500 000 $ plus rien ne s'achète, à 20 000 $ tout remarche.
//! - **BuckMe (le compte en banque) monte à 999 999 999 $** sans problème,
//!   et les gros achats y sont débités. C'est là qu'il faut mettre le gros.
//!
//! Le compteur à l'écran ne se redessine qu'au prochain vrai achat. Le
//! chiffre, lui, est juste tout de suite (menu pause, magasins).
//!
//! # Ce qui empêche ça de casser la partie de Billy
//!
//! 1. Rien n'est appelé si l'image n'a pas le bon horodatage PE **et** la
//!    bonne taille.
//! 2. Les **douze premiers octets de chacune des douze fonctions** du jeu
//!    qu'on appelle sont comparés à ce que Kerosene a relevé. Un seul
//!    octet qui diffère et tout le module se verrouille.
//! 3. Toute lecture passe par `lisible()`, toute écriture par `ecrivable()`.
//! 4. Le type de l'objet est revérifié **juste avant** l'écriture, et la
//!    valeur est relue après.
//! 5. On ne descend jamais une pile à zéro : le jeu supprime l'objet quand
//!    il atteint 0, et il n'y a alors plus rien à modifier (c'est ce qui
//!    leur est arrivé à 0 $).
//!
//! Une différence honnête avec Kerosene : leur C++ enveloppe chaque appel
//! dans un `__try/__except` du compilateur Microsoft. Rust sur la cible
//! `windows-gnu` n'a pas ça. Notre filet, c'est la vérification de
//! signature ci-dessus, qui est la protection principale chez eux aussi.

use std::ffi::c_void;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::Relaxed;

use windows_sys::Win32::System::Memory::{
    MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY,
    PAGE_GUARD, PAGE_NOACCESS, PAGE_READWRITE, PAGE_WRITECOPY, VirtualQuery,
};

use crate::vspawn::{lisible, rd32, rd64};

/// La taille d'image attendue (`OptionalHeader.SizeOfImage`) du build 1.0.2.1.
const TAILLE_IMAGE: u32 = 0x0B06_D000;
/// `joaat("currency_cash")` : le type de l'objet d'inventaire « argent ».
const TYPE_ARGENT: u32 = 0x7C40_7083;

/// Les trois bourses. L'ordre suit `Poche`.
const HACHAGE_POCHE: [u32; 3] = [0x96F2_DE61, 0x545A_A73A, 0xA176_8710];

/// Dans un objet d'inventaire : la quantité (entier 64 bits signé).
const OFF_QTE: u64 = 0x18;
/// Dans un objet d'inventaire : le pointeur vers sa définition.
const OFF_DEF: u64 = 0x38;
/// Dans une définition : le hachage de type.
const OFF_DEF_TYPE: u64 = 0x08;

/// Le joueur local (entité physique) ; `+0x9C` est la poignée de son ped.
const RVA_INFO: u64 = 0x0AB5_6E38;
const OFF_POIGNEE_PED: u64 = 0x9C;
/// `entite* (poignee: u32)`.
const RVA_ENTITE: u64 = 0x050A_B0D0;
/// Les quatre compteurs du jeu : banque, planque, liquide, total.
const RVA_BANQUE: u64 = 0x00B7_C910;
const RVA_PLANQUE: u64 = 0x00B7_C990;
const RVA_LIQUIDE: u64 = 0x00B7_C9E0;
const RVA_TOTAL: u64 = 0x00B7_CA30;
/// « L'inventaire est utilisable » : `u32 (id: u32, stockage: u64)`.
const RVA_PRET: u64 = 0x0012_9270;
/// La définition d'une bourse à partir de son hachage.
const RVA_DEF_BOURSE: u64 = 0x0333_8D40;
/// Le « pour chaque » du jeu sur l'inventaire d'un ped.
const RVA_POUR_CHAQUE: u64 = 0x02EB_7360;
/// La recherche d'un objet dans une liste, par type.
const RVA_CHERCHER: u64 = 0x02EB_6CA0;
/// La copie (16 octets) et le destructeur vide des objets de rappel du jeu.
const RVA_COPIE16: u64 = 0x008D_04C0;
const RVA_RIEN: u64 = 0x0000_4380;
/// Le message « le portefeuille a changé » du HUD.
const RVA_HUD: u64 = 0x00B7_CA60;

/// Le plafond du liquide. Au-dessus, les magasins du jeu cassent.
pub const PLAFOND_LIQUIDE: i64 = 20_000;
/// Le plafond de BuckMe, le chiffre de VISE, confirmé en jeu par Kerosene.
pub const PLAFOND_BANQUE: i64 = 999_999_999;

/// Les douze premiers octets de chaque fonction du jeu qu'on appelle,
/// relevés par Kerosene sur ce build. C'est notre garde-fou principal.
const SIGNATURES: [(u64, [u8; 12]); 12] = [
    (RVA_HUD, [0x48, 0x83, 0xEC, 0x48, 0x48, 0x8D, 0x44, 0x24, 0x40, 0x4C, 0x8D, 0x5C]),
    (RVA_BANQUE, [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x1D, 0xA5, 0xFD, 0x09, 0x48]),
    (RVA_PLANQUE, [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x9D, 0xA4, 0xFD, 0x09, 0x48]),
    (RVA_LIQUIDE, [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0x4D, 0xA4, 0xFD, 0x09, 0x48]),
    (RVA_TOTAL, [0x48, 0x83, 0xEC, 0x28, 0x48, 0x8B, 0x05, 0xFD, 0xA3, 0xFD, 0x09, 0x48]),
    (RVA_PRET, [0x48, 0x89, 0xD0, 0x48, 0x85, 0xD2, 0x74, 0x0A, 0x89, 0xCA, 0x48, 0x89]),
    (RVA_DEF_BOURSE, [0x56, 0x48, 0x8B, 0x05, 0x58, 0xE8, 0x87, 0x07, 0x48, 0x85, 0xC0, 0x74]),
    (RVA_POUR_CHAQUE, [0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xEC, 0xF8, 0x00, 0x00, 0x00]),
    (RVA_CHERCHER, [0x56, 0x57, 0x66, 0x85, 0xD2, 0x74, 0x6D, 0x0F, 0xB7, 0xD2, 0xC1, 0xE2]),
    (RVA_COPIE16, [0x48, 0x85, 0xC9, 0x74, 0x08, 0xC5, 0xF8, 0x10, 0x02, 0xC5, 0xF8, 0x11]),
    (RVA_RIEN, [0xC3, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC, 0xCC]),
    (RVA_ENTITE, [0x48, 0x83, 0xEC, 0x28, 0xE8, 0x17, 0x00, 0x00, 0x00, 0x48, 0x85, 0xC0]),
];

/// Quelle bourse. Les valeurs servent d'indice dans `HACHAGE_POCHE`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Poche {
    /// Le liquide en poche, celui du HUD. Plafonné à 20 000 $ par le jeu.
    Liquide = 0,
    /// BuckMe, le compte en banque. C'est lui qui paie les gros achats.
    Banque = 1,
    /// La planque. Vide dans la partie de Billy, gardée pour la lecture.
    Planque = 2,
}

/// Ce qu'un réglage d'argent a donné, en clair pour Billy.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Reponse {
    Ok,
    MauvaisBuild,
    PasDeJoueur,
    PasPret,
    PasDObjetArgent,
    Refuse,
    DejaAuPlafond,
    Casse,
}

impl Reponse {
    /// La phrase à montrer à Billy, dans ses mots.
    pub fn phrase(self) -> &'static str {
        match self {
            Reponse::Ok => "c'est fait",
            Reponse::MauvaisBuild => "pas le bon build du jeu : je ne touche a rien",
            Reponse::PasDeJoueur => "pas de personnage en ce moment",
            Reponse::PasPret => "l'inventaire n'est pas encore pret, reessaie dans deux secondes",
            Reponse::PasDObjetArgent => {
                "ton portefeuille est vide : gagne un peu d'argent normalement d'abord"
            },
            Reponse::Refuse => "ce montant ne passe pas (il faut laisser au moins 1 $)",
            Reponse::DejaAuPlafond => "deja au maximum",
            Reponse::Casse => "le jeu a bronche : l'argent est coupe jusqu'au prochain lancement",
        }
    }
}

/// 0 = pas encore regardé, 1 = utilisable, 2 = refusé, 3 = cassé.
static ETAT: AtomicU32 = AtomicU32::new(0);

type FnSolde = unsafe extern "C" fn() -> i64;
type FnPret = unsafe extern "C" fn(u32, u64) -> u32;
type FnDefBourse = unsafe extern "C" fn(u32) -> *mut c_void;
type FnPourChaque = unsafe extern "C" fn(u64, *mut c_void, *mut c_void);
type FnChercher = unsafe extern "C" fn(u64, u16, u32, u32) -> u64;
type FnEntite = unsafe extern "C" fn(u32) -> u64;

/// Peut-on écrire `n` octets ici ? Même principe que `lisible`.
fn ecrivable(p: u64, n: usize) -> bool {
    if p < 0x1_0000 || p.checked_add(n as u64).is_none() {
        return false;
    }
    let mut q = p & !0xFFF;
    while q < p + n as u64 {
        let mut mi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: VirtualQuery ne fait que consulter la table des pages.
        let ok = unsafe {
            VirtualQuery(q as *const c_void, &mut mi, std::mem::size_of::<MEMORY_BASIC_INFORMATION>())
        };
        let droits = PAGE_READWRITE | PAGE_WRITECOPY | PAGE_EXECUTE_READWRITE | PAGE_EXECUTE_WRITECOPY;
        if ok == 0
            || mi.State != MEM_COMMIT
            || (mi.Protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0
            || (mi.Protect & droits) == 0
        {
            return false;
        }
        q += 0x1000;
    }
    true
}

/// Est-ce bien le build attendu, et le code du jeu est-il celui que
/// Kerosene a relevé ? Vérifié une fois, puis gardé.
fn verifie(base: usize) -> bool {
    match ETAT.load(Relaxed) {
        1 => return true,
        0 => {},
        _ => return false,
    }
    let b = base as u64;
    let pe = u64::from(rd32(b + 0x3C));
    if pe < 0x40 || pe > 0x1000 {
        ETAT.store(2, Relaxed);
        tracing::warn!("portefeuille : en-tete PE illisible");
        return false;
    }
    let horodatage = rd32(b + pe + 8);
    let taille = rd32(b + pe + 0x18 + 0x38);
    if horodatage != crate::vspawn::BUILD || taille != TAILLE_IMAGE {
        ETAT.store(2, Relaxed);
        tracing::warn!(
            horodatage = format!("{horodatage:08X}"),
            taille = format!("{taille:08X}"),
            "portefeuille : ce n'est pas le build 1.0.2.1, je ne touche a rien"
        );
        return false;
    }
    for (rva, attendus) in SIGNATURES {
        if !lisible(b + rva, 12) {
            ETAT.store(2, Relaxed);
            tracing::warn!(rva = format!("{rva:08X}"), "portefeuille : code du jeu illisible");
            return false;
        }
        // SAFETY: `lisible` vient de confirmer les douze octets.
        let vus = unsafe { std::slice::from_raw_parts((b + rva) as *const u8, 12) };
        if vus != attendus {
            ETAT.store(2, Relaxed);
            tracing::warn!(
                rva = format!("{rva:08X}"),
                "portefeuille : le code du jeu n'est pas celui attendu, module verrouille"
            );
            return false;
        }
    }
    ETAT.store(1, Relaxed);
    tracing::info!(base = format!("{b:X}"), "portefeuille : reconnu, pret");
    true
}

/// Le ped du joueur, par le chemin de Kerosene (pas celui du mod menu :
/// ici il faut l'objet, pas la poignée de script).
fn ped_joueur(base: u64) -> Option<u64> {
    let info = rd64(base + RVA_INFO);
    if info == 0 {
        return None;
    }
    let poignee = rd32(info + OFF_POIGNEE_PED);
    if poignee == 0 {
        return None;
    }
    // SAFETY: la signature de la fonction a été vérifiée par `verifie`.
    let e = unsafe { std::mem::transmute::<u64, FnEntite>(base + RVA_ENTITE)(poignee) };
    (e != 0).then_some(e)
}

/// Ce que le rappel du jeu remplit : jusqu'à huit piles d'argent.
#[repr(C)]
struct Recolte {
    chercher: u64,
    nb: u32,
    objets: [u64; 8],
}

/// L'objet de rappel du jeu : 0x50 octets de charge, puis appeler / copier
/// / détruire. La charge commence sur une frontière de 16 octets.
#[repr(C, align(16))]
struct Rappel {
    charge: [*mut c_void; 10],
    appeler: *mut c_void,
    copier: *mut c_void,
    detruire: *mut c_void,
}

/// Appelé PAR LE JEU pour chaque conteneur de la bourse. Rendre autre chose
/// que zéro veut dire « continue ».
unsafe extern "C" fn ramasser(charge: *mut c_void, element: u64, variante: u32) -> u32 {
    // SAFETY: le jeu nous redonne la charge qu'on lui a posée ; sa première
    // cellule est le pointeur vers notre `Recolte`.
    let recolte = unsafe { *(charge as *mut *mut Recolte) };
    if recolte.is_null() || !lisible(element + 0x10, 2) {
        return 1;
    }
    let liste = rd64(element + 0x08);
    // SAFETY: `lisible` ci-dessus couvre les deux octets du compteur.
    let nb = unsafe { ((element + 0x10) as *const u16).read_unaligned() };
    // SAFETY: `verifie` a confirmé les douze octets de cette fonction.
    let objet = unsafe {
        std::mem::transmute::<u64, FnChercher>((*recolte).chercher)(liste, nb, TYPE_ARGENT, variante)
    };
    // SAFETY: `recolte` vient de notre propre pile, vivante pendant l'appel.
    unsafe {
        if objet != 0 && (*recolte).nb < 8 {
            let i = (*recolte).nb as usize;
            (*recolte).objets[i] = objet;
            (*recolte).nb += 1;
        }
    }
    1
}

/// Demande au jeu de parcourir la bourse et de nous rendre ses piles.
/// 0 = ok, 1 = inventaire pas prêt, 2 = bourse inconnue.
fn recolter(base: u64, ped: u64, hachage: u32, recolte: &mut Recolte) -> u8 {
    if !lisible(ped + 0x0C, 16) {
        return 1;
    }
    let id = rd32(ped + 0x0C);
    let stockage = rd64(ped + 0x10);
    // SAFETY: les trois fonctions ont passé la vérification de signature.
    unsafe {
        if std::mem::transmute::<u64, FnPret>(base + RVA_PRET)(id, stockage) == 0 {
            return 1;
        }
        let def = std::mem::transmute::<u64, FnDefBourse>(base + RVA_DEF_BOURSE)(hachage);
        if def.is_null() {
            return 2;
        }
        let mut rappel = Rappel {
            charge: [std::ptr::null_mut(); 10],
            appeler: ramasser as *mut c_void,
            copier: (base + RVA_COPIE16) as *mut c_void,
            detruire: (base + RVA_RIEN) as *mut c_void,
        };
        rappel.charge[0] = recolte as *mut Recolte as *mut c_void;
        std::mem::transmute::<u64, FnPourChaque>(base + RVA_POUR_CHAQUE)(
            ped,
            def,
            &mut rappel as *mut Rappel as *mut c_void,
        );
    }
    0
}

/// Les quatre compteurs du jeu : liquide, banque, planque, total.
fn soldes(base: u64) -> [i64; 4] {
    let rvas = [RVA_LIQUIDE, RVA_BANQUE, RVA_PLANQUE, RVA_TOTAL];
    let mut out = [0i64; 4];
    for (i, rva) in rvas.iter().enumerate() {
        // SAFETY: signature vérifiée ; ces fonctions ne prennent rien et ne
        // font que lire un compteur du jeu.
        out[i] = unsafe { std::mem::transmute::<u64, FnSolde>(base + rva)() };
    }
    out
}

/// Lire ce que Billy a, sans rien changer.
pub fn lire(base: usize) -> Option<[i64; 4]> {
    if !verifie(base) {
        return None;
    }
    ped_joueur(base as u64)?;
    Some(soldes(base as u64))
}

/// Poser un montant (`absolu = true`) ou en ajouter un (`absolu = false`).
///
/// Rend aussi l'avant et l'après tels que **le jeu** les compte, parce que
/// c'est le seul chiffre qui vaille : une pile modifiée ne veut rien dire
/// si le compteur du jeu ne suit pas.
pub fn regler(base: usize, poche: Poche, absolu: bool, montant: i64) -> (Reponse, i64, i64) {
    if ETAT.load(Relaxed) == 3 {
        return (Reponse::Casse, 0, 0);
    }
    if !verifie(base) {
        return (Reponse::MauvaisBuild, 0, 0);
    }
    if montant < 1 {
        // Jamais zéro : le jeu supprime l'objet vidé, et il ne reste plus
        // rien à modifier ensuite (c'est arrivé à Kerosene à 0 $).
        return (Reponse::Refuse, 0, 0);
    }
    let b = base as u64;
    let Some(ped) = ped_joueur(b) else {
        return (Reponse::PasDeJoueur, 0, 0);
    };

    let plafond = match poche {
        Poche::Liquide => PLAFOND_LIQUIDE,
        _ => PLAFOND_BANQUE,
    };
    let demande = if absolu { montant.min(plafond) } else { montant };

    let mut recolte = Recolte { chercher: b + RVA_CHERCHER, nb: 0, objets: [0; 8] };
    match recolter(b, ped, HACHAGE_POCHE[poche as usize], &mut recolte) {
        0 => {},
        1 => return (Reponse::PasPret, 0, 0),
        _ => return (Reponse::MauvaisBuild, 0, 0),
    }
    if recolte.nb == 0 {
        return (Reponse::PasDObjetArgent, 0, 0);
    }

    // Chaque pile est revérifiée AVANT qu'un seul octet soit écrit.
    let mut q = [0i64; 8];
    for k in 0..recolte.nb as usize {
        let def = rd64(recolte.objets[k] + OFF_DEF);
        let type_vu = if def == 0 { 0 } else { rd32(def + OFF_DEF_TYPE) };
        if def == 0 || type_vu != TYPE_ARGENT || !lisible(recolte.objets[k] + OFF_QTE, 8) {
            tracing::warn!(
                type_vu = format!("{type_vu:08X}"),
                "portefeuille : une pile n'a pas passe les controles, j'arrete"
            );
            return (Reponse::Refuse, 0, 0);
        }
        // SAFETY: `lisible` vient de confirmer les huit octets.
        q[k] = unsafe { ((recolte.objets[k] + OFF_QTE) as *const i64).read_unaligned() };
        if q[k] < 0 || q[k] > 1_000_000_000_000 {
            return (Reponse::Refuse, 0, 0);
        }
    }

    let avant_jeu = soldes(b);
    // Ce que la bourse vaut, comme LE JEU la compte : son propre compteur.
    let maintenant = match poche {
        Poche::Liquide => avant_jeu[0],
        Poche::Banque => avant_jeu[1],
        Poche::Planque => avant_jeu[2],
    };

    if !absolu && maintenant >= plafond {
        return (Reponse::DejaAuPlafond, maintenant, maintenant);
    }
    let mut cible = if absolu { demande } else { maintenant + demande };
    if cible > plafond {
        cible = plafond;
    }

    // On change la première pile de la différence. Pour la banque, qui a
    // souvent une deuxième pile (l'épargne), une baisse mord aussi sur les
    // autres — chacune gardant au moins 1 $.
    let mut nq = q;
    let ecart = cible - maintenant;
    if ecart >= 0 || poche == Poche::Liquide {
        nq[0] = q[0] + ecart;
        if nq[0] < 1 {
            return (Reponse::Refuse, maintenant, maintenant);
        }
    } else {
        let mut reste = -ecart;
        for k in (0..recolte.nb as usize).rev() {
            if reste <= 0 {
                break;
            }
            let pris = (nq[k] - 1).min(reste);
            if pris > 0 {
                nq[k] -= pris;
                reste -= pris;
            }
        }
        if reste > 0 {
            return (Reponse::Refuse, maintenant, maintenant);
        }
    }

    for k in 0..recolte.nb as usize {
        if nq[k] == q[k] {
            continue;
        }
        let adresse = recolte.objets[k] + OFF_QTE;
        if !ecrivable(adresse, 8) {
            ETAT.store(3, Relaxed);
            tracing::error!("portefeuille : la pile n'est pas accessible en ecriture, je coupe");
            return (Reponse::Casse, maintenant, maintenant);
        }
        // SAFETY: `ecrivable` vient de confirmer la page, et le type de
        // l'objet a été revérifié juste au-dessus.
        unsafe { (adresse as *mut i64).write_unaligned(nq[k]) };
    }

    let apres_jeu = soldes(b);
    let apres = match poche {
        Poche::Liquide => apres_jeu[0],
        Poche::Banque => apres_jeu[1],
        Poche::Planque => apres_jeu[2],
    };

    // **On ne poste PLUS le message « portefeuille mis a jour » du HUD.**
    //
    // 06/12/2026, en jeu chez Billy : apres avoir regle la poche a 20 000 $,
    // l'ecran affichait BuckMe a **1 997 410 317 $**, soit le double des
    // 999 999 999 $ reellement en banque. Les compteurs du jeu, eux, etaient
    // justes. Le message porte les quatre soldes, et le HUD **ajoute** la
    // banque au lieu de la remplacer.
    //
    // Kerosene avait vu la meme chose et avait arrete de le poster pour la
    // banque ; chez nous il doublait meme pose pour la poche. On l'enleve
    // donc completement. On y perd seulement le rafraichissement immediat
    // de l'affichage — qui ne marchait de toute facon pas (leurs notes :
    // « the HUD counter itself still only redraws on a real transaction »).
    // Le chiffre juste revient au premier vrai achat.
    let _ = RVA_HUD;

    tracing::info!(
        poche = match poche {
            Poche::Liquide => "liquide",
            Poche::Banque => "banque",
            Poche::Planque => "planque",
        },
        absolu,
        demande,
        piles = recolte.nb,
        avant = maintenant,
        apres,
        cible,
        liquide = apres_jeu[0],
        banque = apres_jeu[1],
        total = apres_jeu[3],
        "portefeuille : argent regle"
    );
    if apres != cible && poche != Poche::Planque {
        tracing::warn!(apres, cible, "portefeuille : le jeu n'annonce pas le montant ecrit");
    }
    (Reponse::Ok, maintenant, apres)
}
