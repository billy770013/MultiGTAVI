//! **La garde-robe de Jason et de Lucia.**
//!
//! Porté de `wardrobe.cpp` de Kerosene (MIT), relevé sur ce build.
//!
//! GTA 6 range les vêtements des héros dans **l'inventaire du jeu** — la
//! même base d'objets que celle des boutiques :
//!
//! ```text
//! racine ─ personnage (0x4F31C2D3) ─ garde-robe (0x350BCC77, case 0x3DABBFA7)
//!        ─ chaque vêtement possédé, dans la case de sa famille
//! ```
//!
//! Chaque entrée porte un drapeau « porté » à l'octet +0x28. Lire l'arbre
//! dit donc exactement ce que le personnage a sur le dos et ce qu'il
//! possède ; `_INVENTORY_EQUIP_ITEM_WITH_GUID` enfile une pièce possédée.
//!
//! # La limite connue
//!
//! Kerosene le note dans ses limitations : **l'apparence à l'écran ne se
//! met pas toujours à jour** après un changement. L'objet devient bien
//! « porté » dans l'inventaire, mais le modèle affiché peut garder
//! l'ancien jusqu'à un passage par une boutique ou un changement de
//! tenue du jeu. On ne sait pas mieux faire aujourd'hui : les natives de
//! rafraîchissement (`_SET_PERSCHAR_OUTFIT`) ne sont pas confirmées.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Combien de pièces au maximum on publie pour BillyCheat.
///
/// Une garde-robe pleine en compte quelques centaines ; 512 couvre très
/// large sans peser (16 Ko).
pub const MAX: usize = 512;

/// Le tableau que BillyCheat lit avec `ReadProcessMemory`.
///
/// - `[0]` : le nombre de pièces publiées ;
/// - `[1]` : le numéro d'inventaire (pour que l'habillage vise le bon) ;
/// - ensuite **quatre cellules par pièce** : l'empreinte de l'objet et sa
///   case, le drapeau « porté », puis les deux moitiés de son GUID.
pub static TABLE: [AtomicU64; 2 + MAX * 4] = {
    const Z: AtomicU64 = AtomicU64::new(0);
    [Z; 2 + MAX * 4]
};

/// `_INVENTORY_GET_INVENTORY_ID_FROM_PED` : le numéro d'inventaire d'un ped.
pub const GET_INVENTORY_ID: usize = 0x03E8_A2D0;
/// `INVENTORY_GET_GUID_FROM_ITEMID` : retrouver une entrée par son objet.
pub const GUID_FROM_ITEM: usize = 0x03E8_A200;
/// `INVENTORY_GET_INVENTORY_ITEM` : lire une entrée.
pub const GET_ITEM: usize = 0x03E8_A4B0;
/// `_INVENTORY_GET_INVENTORY_ITEM_CHILD` : la n-ième entrée fille.
pub const GET_CHILD: usize = 0x03E8_A3F0;
/// `_INVENTORY_EQUIP_ITEM_WITH_GUID` : enfiler (ou retirer) une pièce.
pub const EQUIP: usize = 0x03E8_9DC0;

/// L'objet « personnage », et l'objet « garde-robe » avec sa case.
pub const ITEM_PERSONNAGE: u32 = 0x4F31_C2D3;
pub const ITEM_GARDEROBE: u32 = 0x350B_CC77;
pub const CASE_GARDEROBE: u32 = 0x3DAB_BFA7;
/// Le corps que toute garde-robe contient : il dit de qui elle est.
pub const CORPS_HOMME: u32 = 0x28B9_713F;
pub const CORPS_FEMME: u32 = 0xF318_83A7;

/// Une entrée d'inventaire, telle que le jeu la remplit.
///
/// 128 octets alignés sur 16, comme Kerosene : le jeu écrit dedans et on
/// relit les champs à la main.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Entree {
    pub o: [u8; 128],
}

impl Entree {
    pub const fn vide() -> Self {
        Self { o: [0; 128] }
    }

    fn u32_a(&self, d: usize) -> u32 {
        u32::from_le_bytes([self.o[d], self.o[d + 1], self.o[d + 2], self.o[d + 3]])
    }

    /// Le GUID de l'entrée : les 16 premiers octets.
    pub fn guid(&self) -> [u64; 2] {
        let mut a = [0u8; 8];
        let mut b = [0u8; 8];
        a.copy_from_slice(&self.o[0..8]);
        b.copy_from_slice(&self.o[8..16]);
        [u64::from_le_bytes(a), u64::from_le_bytes(b)]
    }

    /// L'empreinte de l'objet (le vêtement lui-même).
    pub fn objet(&self) -> u32 {
        self.u32_a(0x10)
    }

    /// La case : elle dit la famille (haut, pantalon, chaussures…).
    pub fn case_(&self) -> u32 {
        self.u32_a(0x24)
    }

    /// Porté en ce moment ?
    pub fn porte(&self) -> bool {
        self.o[0x28] != 0
    }

    /// Combien d'entrées filles.
    pub fn enfants(&self) -> u32 {
        self.u32_a(0x38)
    }

    /// A-t-elle un parent ? (sinon c'est la racine)
    pub fn a_un_parent(&self) -> bool {
        (self.u32_a(0x14) | self.u32_a(0x18) | self.u32_a(0x1C) | self.u32_a(0x20)) != 0
    }

    /// Le GUID du parent, pour remonter l'arbre.
    pub fn guid_parent(&self) -> [u64; 2] {
        let mut a = [0u8; 8];
        let mut b = [0u8; 8];
        a.copy_from_slice(&self.o[0x14..0x1C]);
        b.copy_from_slice(&self.o[0x1C..0x24]);
        [u64::from_le_bytes(a), u64::from_le_bytes(b)]
    }
}

/// Vide la table publiée.
pub fn oublier() {
    TABLE[0].store(0, Relaxed);
    TABLE[1].store(0, Relaxed);
}

/// Publie une pièce. Rend `false` si la table est pleine.
pub fn publier(i: usize, objet: u32, case_: u32, porte: bool, guid: [u64; 2]) -> bool {
    if i >= MAX {
        return false;
    }
    let d = 2 + i * 4;
    TABLE[d].store(u64::from(objet) | (u64::from(case_) << 32), Relaxed);
    TABLE[d + 1].store(u64::from(porte), Relaxed);
    TABLE[d + 2].store(guid[0], Relaxed);
    TABLE[d + 3].store(guid[1], Relaxed);
    true
}

/// Le GUID d'une pièce déjà publiée, pour l'habillage.
pub fn guid_publie(i: usize) -> Option<[u64; 2]> {
    if i >= TABLE[0].load(Relaxed) as usize {
        return None;
    }
    let d = 2 + i * 4;
    Some([TABLE[d + 2].load(Relaxed), TABLE[d + 3].load(Relaxed)])
}
