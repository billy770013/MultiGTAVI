//! **Le moteur de création et de don d'objets de GTA VI.**
//!
//! Porté depuis `src/spawn.cpp` du mod menu **Kerosene** (ACDevkit),
//! sous licence **MIT**, qui cible exactement notre build (`kBuild =
//! 1794606036`, notre `pe_timestamp`). Leurs hachages 64 bits tombent sur
//! nos RVA au chiffre près, ce qui a été vérifié avant d'écrire une ligne.
//!
//! # Pourquoi ce fichier existe
//!
//! Trois choses échouaient chez nous *en silence*, et toutes pour la même
//! raison. GTA VI ne crée pas une entité, et ne donne pas un objet, par un
//! simple appel : il **monte une tâche asynchrone**. Cette tâche réclame un
//! **jeton de type** propre au programme de script qui appelle. Sans ce
//! jeton, la native rend une tâche vide — elle « répond oui » et ne fait
//! rien. C'est exactement ce qu'on voyait : `donne=true` et pas d'arme.
//!
//! Le commentaire de leur `weapons.cpp` dit le reste :
//! `_GIVE_WEAPON_COLLECTION_TO_PED` **ne touche pas l'inventaire d'un
//! personnage histoire**. Billy joue Lucia : on tapait à côté depuis le début.
//!
//! # La correction la plus importante de nos notes
//!
//! On avait écrit que le jeton de tâche valait `0x50C400F33D4A0D55`. **Non.**
//! Ça, c'est le *hachage du type*. Le vrai jeton est un **petit numéro**
//! (vu en jeu : véhicule 32118, ped 30611, objet 30751) qu'il faut aller
//! chercher à l'exécution dans la table de types du programme de script.
//! Un jeton écrit en dur ne peut donc pas marcher, et c'est très
//! probablement ce qui faisait planter le jeu deux secondes plus tard.
//!
//! # Le chemin complet
//!
//! 1. Trouver le bloc TLS du jeu : `gs:[0x58]`, puis le créneau. ViceHook
//!    suppose le créneau 16 ; sur les versions VIctory c'est un autre (33
//!    observé en jeu le 02/12). On les balaie donc jusqu'à en trouver un
//!    dont le contexte de script tient debout.
//! 2. De ce contexte, obtenir le programme de script, par sa table de
//!    fonctions virtuelles (`vt+0x20`).
//! 3. Parcourir sa table de types pour traduire le hachage de type en jeton.
//! 4. Appeler la native, qui rend une **tâche**.
//! 5. Épingler la tâche, attendre le statut 5, lire l'entité, désépingler.
//!
//! # Prudence
//!
//! - On lit toujours la mémoire à travers `lisible()`, qui demande à Windows
//!   si la page existe avant d'y toucher. Un pointeur mort rend `None` au
//!   lieu de faire tomber le jeu de Billy.
//! - **Une tâche encore en cours n'est JAMAIS désépinglée** : chez eux, ça
//!   a corrompu le tas. On la laisse épinglée et on abandonne.

use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

use windows_sys::Win32::System::Memory::{
    MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
};

/// Le build que Kerosene connaît, et le nôtre : `game_scarlett_master.exe`
/// 1.0.2.1. Le même numéro que le `pe_timestamp` de notre table de natives.
pub const BUILD: u32 = 1_794_606_036;

/// Épingler une tâche (lui tenir une poignée forte pendant qu'on l'attend).
const RVA_EPINGLER: usize = 0x0381_A110;
/// Relâcher cette poignée. **Seulement une fois la tâche finie.**
const RVA_DESEPINGLER: usize = 0x0205_D410;

/// Le hachage du type de tâche « véhicule ».
///
/// Sert AUSSI pour donner un objet : Kerosene réutilise ce jeton, un
/// don d'objet n'ayant pas de type à lui.
pub const TYPE_VEHICULE: u64 = 0xB160_382E_3F59_FF92;
/// Le hachage du type de tâche « ped ». Confirme la valeur de notre journal.
pub const TYPE_PED: u64 = 0x50C4_00F3_3D4A_0D55;

/// `VI_GIVE_ITEM_TO_PED_ASYNC` — 10 cellules. RVA relevée dans notre table
/// à partir du hachage `0xF6B90B9A3B4F8493` donné par Kerosene.
pub const GIVE_ITEM_TO_PED_ASYNC: usize = 0x04A8_7F20;
/// `VI_CREATE_PED_ASYNC` — 14 cellules. Hachage `0x84FAC91ED5FE7B56`.
pub const CREATE_PED_ASYNC: usize = 0x04BC_8CF0;
/// `VI_CREATE_VEHICLE_ASYNC` — 14 cellules. Hachage `0xE964952958DEF7B3`.
pub const CREATE_VEHICLE_ASYNC: usize = 0x04A8_0260;

/// Le créneau TLS retenu, ou `u64::MAX` tant qu'on ne l'a pas trouvé.
///
/// On le garde parce que le balayage des 128 créneaux coûte cher, et que le
/// bon ne change pas en cours de partie.
static CRENEAU: AtomicU64 = AtomicU64::new(u64::MAX);

/// Les bornes de l'image du jeu, pour vérifier qu'un pointeur de fonction
/// tombe bien dans du code du jeu avant de sauter dessus.
static IMG_BAS: AtomicU64 = AtomicU64::new(0);
static IMG_HAUT: AtomicU64 = AtomicU64::new(0);

/// Est-ce qu'on peut lire `n` octets à cette adresse sans faire tomber le jeu ?
///
/// On demande à Windows page par page. C'est lent, mais c'est ce qui permet
/// de suivre une chaîne de pointeurs inconnue sans risque : au pire on rend
/// `false`, jamais une faute de page dans le processus de Billy.
pub(crate) fn lisible(p: u64, n: usize) -> bool {
    if p < 0x1_0000 || p.checked_add(n as u64).is_none() {
        return false;
    }
    let mut q = p & !0xFFF;
    while q < p + n as u64 {
        let mut mi: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: VirtualQuery ne fait que CONSULTER la table des pages ; elle
        // ne déréférence pas `q`, donc une adresse morte est sans danger.
        let ok = unsafe {
            VirtualQuery(
                q as *const std::ffi::c_void,
                &mut mi,
                std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if ok == 0
            || mi.State != MEM_COMMIT
            || (mi.Protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0
            || (mi.Protect & 0xEE) == 0
        {
            return false;
        }
        q += 0x1000;
    }
    true
}

/// Lit huit octets, ou 0 si la page n'existe pas.
pub(crate) fn rd64(p: u64) -> u64 {
    if lisible(p, 8) {
        // SAFETY: `lisible` vient de confirmer que la page est présente et
        // accessible en lecture.
        unsafe { (p as *const u64).read_unaligned() }
    } else {
        0
    }
}

/// Lit quatre octets, ou 0 si la page n'existe pas.
pub(crate) fn rd32(p: u64) -> u32 {
    if lisible(p, 4) {
        // SAFETY: idem `rd64`.
        unsafe { (p as *const u32).read_unaligned() }
    } else {
        0
    }
}

/// Calcule les bornes de l'image du jeu depuis son en-tête PE.
fn bornes_image(base: usize) -> bool {
    if IMG_HAUT.load(Relaxed) != 0 {
        return true;
    }
    let b = base as u64;
    if !lisible(b, 0x400) {
        return false;
    }
    let pe = u64::from(rd32(b + 0x3C));
    // OptionalHeader.SizeOfImage
    let taille = rd32(b + pe + 0x18 + 0x38);
    if taille == 0 {
        return false;
    }
    IMG_BAS.store(b, Relaxed);
    IMG_HAUT.store(b + u64::from(taille), Relaxed);
    true
}

/// Ce pointeur tombe-t-il dans le code du jeu ?
fn dans_image(p: u64) -> bool {
    p >= IMG_BAS.load(Relaxed) && p < IMG_HAUT.load(Relaxed)
}

/// Le bloc TLS du jeu pour CE fil, au créneau donné.
///
/// À relire à chaque fois : les fibres du jeu changent de fil système au
/// moindre `WAIT`, donc une valeur gardée d'une image sur l'autre mentirait.
fn bloc_tls(creneau: u64) -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let tls: u64;
        // SAFETY: lecture du registre de segment GS à l'offset 0x58, qui est
        // l'emplacement standard du tableau TLS sous Windows x64. On ne fait
        // que lire.
        unsafe {
            std::arch::asm!("mov {}, gs:[0x58]", out(reg) tls, options(nostack, readonly));
        }
        rd64(tls + creneau * 8)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let _ = creneau;
        0
    }
}

/// Le programme de script atteint par ce créneau, ou 0 si ce n'est pas le bon.
///
/// La chaîne : bloc TLS → contexte de script en `+0x1478` → sa table de
/// fonctions virtuelles → la fonction en `vt+0x20`, qu'on appelle pour
/// obtenir le programme. On ne saute QUE si le pointeur tombe dans l'image
/// du jeu, et on ne garde le résultat que s'il a une table de types
/// plausible.
fn programme_par(creneau: u64) -> u64 {
    let blk = bloc_tls(creneau);
    let ctx = if blk != 0 { rd64(blk + 0x1478) } else { 0 };
    let vt = if ctx != 0 && lisible(ctx, 8) { rd64(ctx) } else { 0 };
    let f4 = if vt != 0 && dans_image(vt) { rd64(vt + 0x20) } else { 0 };
    if f4 == 0 || !dans_image(f4) {
        return 0;
    }
    // SAFETY: `f4` est un pointeur de fonction lu dans une vtable qui se
    // trouve dans l'image du jeu, et on a vérifié que lui aussi y tombe.
    // C'est exactement l'appel que fait le jeu pour obtenir son programme.
    let prog = unsafe {
        let f: extern "C" fn(u64) -> u64 = std::mem::transmute(f4 as usize);
        f(ctx)
    };
    let count = if prog != 0 { rd32(prog + 0x144) } else { 0 };
    if count > 0 && count <= 64 && lisible(rd64(prog + 0x148), 24) {
        prog
    } else {
        0
    }
}

/// Le programme de script du fil courant.
///
/// ViceHook suppose le créneau TLS 16. Sur les versions VIctory ce n'est pas
/// le bon (33 observé en jeu le 02/12), et c'est pour ça que chez eux tous
/// les `spawn*` échouaient. On balaie donc, puis on retient.
pub fn programme_courant(base: usize) -> u64 {
    if !bornes_image(base) {
        return 0;
    }
    let retenu = CRENEAU.load(Relaxed);
    if retenu != u64::MAX {
        let p = programme_par(retenu);
        if p != 0 {
            return p;
        }
    }
    for k in 0..128u64 {
        let p = programme_par(k);
        if p != 0 {
            if retenu != k {
                tracing::info!(creneau = k, "vspawn : creneau TLS du jeu trouve");
            }
            CRENEAU.store(k, Relaxed);
            return p;
        }
    }
    0
}

/// Traduit un hachage de type en **jeton** (le petit numéro que la native veut).
///
/// La table : `prog+0x144` = nombre de plages, `prog+0x148` = pointeur sur
/// des plages de 24 octets. Pour chaque plage, les enregistrements sont en
/// `*(*e)+0x30`, les numéros de début et de fin en `e+0x10` et `e+0x14`, et
/// chaque enregistrement fait 136 octets avec le hachage du type en `+0x10`.
/// Le jeton est simplement le numéro de l'enregistrement trouvé.
pub fn jeton_pour(prog: u64, hachage_type: u64) -> u32 {
    let tab = rd64(prog + 0x148);
    let count = rd32(prog + 0x144);
    for i in 0..count.min(64) {
        let e = tab + u64::from(i) * 24;
        if !lisible(e, 24) {
            break;
        }
        let recs = rd64(rd64(e) + 0x30);
        let debut = rd32(e + 0x10);
        let fin = rd32(e + 0x14);
        if recs == 0 || fin <= debut || fin - debut > 200_000 {
            continue;
        }
        let mut premier = debut;
        while premier < fin {
            let n = 1024.min(fin - premier);
            let blk = recs + u64::from(premier - debut) * 136;
            if !lisible(blk, n as usize * 136) {
                break;
            }
            for t in 0..n {
                if rd64(blk + u64::from(t) * 136 + 0x10) == hachage_type {
                    return premier + t;
                }
            }
            premier += 1024;
        }
    }
    0
}

/// Où se trouve MAINTENANT l'objet d'une poignée forte.
///
/// Le ramasse-miettes du jeu déplace les objets : il faut redemander
/// l'adresse à chaque image. Contexte de tas en `bloc+0x1470`, créneaux en
/// `+0x1610`, pas en `+0x161C`, et chaque créneau porte `objet | 1 << 56`,
/// d'où le masque.
pub fn resoudre(poignee: u32) -> u64 {
    let blk = bloc_tls(CRENEAU.load(Relaxed));
    let tas = if blk != 0 { rd64(blk + 0x1470) } else { 0 };
    if tas == 0 {
        return 0;
    }
    let creneaux = rd64(tas + 0x1610);
    let pas = rd32(tas + 0x161C);
    if creneaux == 0 || pas == 0 {
        return 0;
    }
    rd64(creneaux + u64::from((poignee >> 4) & 0xFF_FFFF) * u64::from(pas)) & 0x00FF_FFFF_FFFF_FFFF
}

/// Épingle une tâche et rend sa poignée, plus le porteur à garder.
///
/// Le porteur doit survivre jusqu'au désépinglage : c'est lui qu'on repasse
/// à la fonction de relâchement.
///
/// # Safety
/// `base + RVA_EPINGLER` est bien cette fonction du build 1.0.2.1, et
/// l'appelant est sur un fil de script du jeu.
pub unsafe fn epingler(base: usize, tache: u64) -> ([u64; 4], u32) {
    let mut porteur = [0u64; 4];
    if !lisible(tache, 0x40) {
        return (porteur, 0);
    }
    // SAFETY: promesse de l'appelant ; adresse relevée par Kerosene sur ce
    // même build et recoupée avec notre table.
    unsafe {
        let f: extern "C" fn(*mut u64, *mut std::ffi::c_void) =
            std::mem::transmute(base + RVA_EPINGLER);
        f(porteur.as_mut_ptr(), tache as *mut std::ffi::c_void);
    }
    let poignee = porteur[0] as u32;
    (porteur, poignee)
}

/// Relâche la poignée. **À n'appeler que sur une tâche TERMINÉE.**
///
/// Désépingler une tâche encore en cours a corrompu le tas dans les essais
/// de ViceHook. En cas d'abandon, on laisse la tâche épinglée : une fuite
/// d'une poignée vaut mieux qu'une partie perdue.
///
/// # Safety
/// Comme `epingler`, et la tâche est finie.
pub unsafe fn desepingler(base: usize, porteur: &mut [u64; 4]) {
    // SAFETY: promesse de l'appelant.
    unsafe {
        let f: extern "C" fn(*mut u64, *mut std::ffi::c_void) =
            std::mem::transmute(base + RVA_DESEPINGLER);
        f(porteur.as_mut_ptr(), std::ptr::null_mut());
    }
}

/// Ce qu'une tâche raconte d'elle-même, à une image donnée.
pub struct Etat {
    /// 5 = terminée. En dessous, elle travaille encore.
    pub statut: u32,
    /// Non nul si le jeu a refusé.
    pub erreur: u64,
    /// L'entité produite, quand il y en a une.
    pub entite: [u64; 2],
}

/// Lit l'état d'une tâche épinglée, ou `None` si elle a bougé hors de portée.
///
/// Disposition : statut en `(q[2] >> 16) & 0xFF`, erreur en `+0x20` (`q[4]`),
/// entité en `+0x28`/`+0x30` (`q[5]`/`q[6]`).
pub fn etat_tache(poignee: u32) -> Option<Etat> {
    let at = resoudre(poignee);
    if at == 0 || !lisible(at, 0x40) {
        return None;
    }
    // SAFETY: `lisible` a confirmé les 0x40 octets.
    let q = unsafe { std::slice::from_raw_parts(at as *const u64, 8) };
    Some(Etat {
        statut: ((q[2] >> 16) & 0xFF) as u32,
        erreur: q[4],
        entite: [q[5], q[6]],
    })
}

/// Le bloc de 48 octets qui décrit l'objet à donner.
///
/// Rempli comme les scripts du jeu le remplissent : hachage de l'objet en
/// `+0x10`, quantité en `+0x18` avec `-1` dans les 32 bits hauts, raison
/// « DEFAULT » (`0xE4DF46D5`) en `+0x24`, et 1 en `+0x28`.
pub fn bloc_objet(objet: u32, quantite: i32) -> [u64; 6] {
    [
        0,
        0,
        u64::from(objet),
        u64::from(quantite as u32) | (0xFFFF_FFFF << 32),
        0xE4DF_46D5u64 << 32,
        1,
    ]
}

/// Les 14 cellules de `VI_CREATE_VEHICLE_ASYNC`.
///
/// Disposition relevée par Kerosene dans `spawn.cpp` (elle-même tirée du
/// bloc de ViceHook) : la clé du modèle en `+0x00`, `-1` en `+0x1C`, la
/// position en `+0x20`, le cap en `+0x30`, les drapeaux `0x10100` en
/// `+0x38`, `-1.0` en `+0x54`, puis le jeton d'annulation (0) et le jeton
/// de type.
///
/// `jeton` est celui du type **véhicule**, trouvé à l'exécution par
/// [`jeton_pour`]. Un jeton écrit en dur fait planter le jeu deux secondes
/// plus tard : c'est la leçon la plus chère de ce fichier.
pub fn bloc_vehicule(cle: u64, x: f32, y: f32, z: f32, cap: f32, jeton: u32) -> [u64; 14] {
    let mut c = [0u64; 14];
    c[0] = cle;
    c[3] = 0xFFFF_FFFF_0000_0000;
    // La position occupe douze octets à partir de la cellule 4 : x et y
    // empaquetés, puis z dans les quatre octets bas de la suivante.
    c[4] = u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32);
    c[5] = u64::from(z.to_bits());
    c[6] = u64::from(cap.to_bits());
    c[7] = 0x1_0100;
    c[10] = 0xBF80_0000_0000_0000;
    c[13] = u64::from(jeton);
    c
}

/// Les 14 cellules de `VI_CREATE_PED_ASYNC`.
///
/// Disposition relevée par Kerosene dans `spawn.cpp`, d'après les appels du
/// jeu lui-même : la clé du modèle, la position, le cap, puis `true, false,
/// true`, une cellule par appel (0 marche), `-15793149`, `true`, deux
/// cellules d'objet géré (0, 0 marchent), et le jeton de type **ped**.
///
/// Attention : ici le jeton est celui du type [`TYPE_PED`], pas celui du
/// véhicule. Se tromper de jeton, c'est une tâche vide qui répond oui.
pub fn bloc_ped(cle: u64, x: f32, y: f32, z: f32, cap: f32, jeton: u32) -> [u64; 14] {
    let mut c = [0u64; 14];
    c[0] = cle;
    c[1] = u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32);
    c[2] = u64::from(z.to_bits());
    c[3] = u64::from(cap.to_bits());
    c[4] = 1;
    c[6] = 1;
    c[9] = u64::from((-15_793_149i32) as u32);
    c[10] = 1;
    c[13] = u64::from(jeton);
    c
}
