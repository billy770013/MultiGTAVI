//! Les armes de GTA 6, et comment on les nomme en français.
//!
//! Les noms ont change depuis GTA 5 : plus de `WEAPON_PISTOL`, mais
//! `weapon_pistol_military`. Les empreintes `joaat` viennent du relevé
//! public DurtyFree/gta-vi-data-dumps, et chacune est verifiee par un test :
//! `joaat(nom) == hash`.

/// Une arme : son nom à l'écran, son nom interne, son empreinte.
pub struct Arme {
    /// Ce qu'on lit dans le menu, en majuscules sans accents.
    pub nom: &'static str,
    /// Le nom que le jeu lui donne.
    pub interne: &'static str,
    /// L'empreinte `joaat` 32 bits de `interne`. GARDEE POUR MEMOIRE
    /// SEULEMENT : le jeu ne la reconnait pas.
    pub hash: u32,
    /// La VRAIE cle que GTA 6 attend : MurmurHash3 x64-128, graine 0, les
    /// 64 bits bas du nom en minuscules.
    ///
    /// Le 06/12/2026 Billy a demande un fusil : le journal disait
    /// « donne=true en_main=true ok=true » et il n'avait rien en main. On
    /// poussait le `joaat` 32 bits, que ce moteur n'utilise plus nulle part
    /// — les modeles de peds avaient deja echoue exactement pareil. Meme
    /// cause, meme correction. La fonction qui calcule ces cles est
    /// verifiee : elle retrouve `0x6B13B6B43F959856` pour
    /// `player_story000_00`, valeur lue en jeu.
    pub cle: u64,
}

const fn a(nom: &'static str, interne: &'static str, hash: u32, cle: u64) -> Arme {
    Arme { nom, interne, hash, cle }
}

pub const ARMES: [Arme; 76] = [
    a("A LANCER A GRENADES", "weapon_thrown_grenade", 0xE973717C, 0x51CAAE32EB24950B),
    a("A LANCER BOMBE", "weapon_thrown_bomb", 0xCF9294B8, 0x5F0CC7029BF2D1CA),
    a("A LANCER GRENADE AVEUGLANTE", "weapon_thrown_flashbang", 0x19CCE48B, 0x96528BA6D602AC02),
    a("A LANCER MOLOTOV", "weapon_thrown_molotov", 0x7067E7A7, 0x2EEDF26DD2C0BDEF),
    a("A LANCER OBJET", "weapon_thrown_item", 0xA7AC1261, 0x4457803B85069955),
    a("ARME LOURDE MG DE COMBAT", "weapon_heavy_combatmg", 0x65DCF7A5, 0x5ED3C7BE879FB2CB),
    a("ARME LOURDE MITRAILLEUSE", "weapon_heavy_gpmg", 0x13B12163, 0x0F19D8D6E0DEEDD0),
    a("CORPS A CORPS BATTE", "weapon_melee_bat", 0x9F870712, 0x29D1281C37302C3F),
    a("CORPS A CORPS COUTEAU", "weapon_melee_knife", 0xDB21AC8C, 0x200D8478C2379BEE),
    a("CORPS A CORPS COUTEAU PLIANT", "weapon_melee_knife_folding", 0xDCB2C88F, 0xBC7E2C3133FDDEA2),
    a("CORPS A CORPS CRAN D ARRET", "weapon_melee_knife_spring", 0x69F8257C, 0x50F1A2C62A0133DA),
    a("CORPS A CORPS MACHETTE", "weapon_melee_machete", 0x28950C71, 0xB76267A29C7470B2),
    a("CORPS A CORPS MARTEAU", "weapon_melee_hammer", 0xEE655336, 0xAE33741AABB463A4),
    a("CORPS A CORPS MASSE", "weapon_melee_sledgehammer", 0xE5A93A13, 0xEA4588DC02972D44),
    a("CORPS A CORPS MATRAQUE", "weapon_melee_baton", 0x42E64E68, 0x6E1273B1CCE06B19),
    a("CORPS A CORPS PIED DE BICHE", "weapon_melee_crowbar", 0x0365E128, 0xAB768A991F872DF0),
    a("CORPS A CORPS POING AMERICAIN", "weapon_melee_knuckle", 0xA219CC0B, 0x0E03E6B9A8DB4737),
    a("CORPS A CORPS QUEUE DE BILLARD", "weapon_melee_poolcue", 0x252AA32C, 0xEE9C31B26A2DD276),
    a("FUSIL A POMPE A DEUX CANONS", "weapon_shotgun_double", 0x77710C3E, 0x5B788198CC0FBF75),
    a("FUSIL A POMPE A POMPE", "weapon_shotgun_pumpaction", 0x24690BAA, 0x456FCA96A4873CB9),
    a("FUSIL A POMPE AUTOMATIQUE", "weapon_shotgun_auto", 0xC619B3F6, 0x55D94D1FA28173F7),
    a("FUSIL A POMPE CANON SCIE", "weapon_shotgun_sbs", 0x3D2B5E55, 0x7983CE4BBF1B3C63),
    a("FUSIL A POMPE D ASSAUT", "weapon_shotgun_assault", 0x69CBA836, 0x8B2E5990AA9B62A2),
    a("FUSIL A POMPE DE COMBAT", "weapon_shotgun_combat", 0x78FC1023, 0x25B9CC26DD6DF414),
    a("FUSIL A POMPE SEMI AUTO", "weapon_shotgun_semiauto", 0x6D9BB970, 0x5B800CEB27FF52D6),
    a("FUSIL AUTO BULLPUP", "weapon_autorifle_bullpup", 0x9FDF45FC, 0x2A2D2B3478B4B789),
    a("FUSIL AUTO CARABINE", "weapon_autorifle_carbine", 0x90B5D44C, 0xE4A58A5898FF7D26),
    a("FUSIL AUTO D ASSAUT", "weapon_autorifle_assault", 0x77CB0C4D, 0xAAFC999429B8BBF8),
    a("FUSIL AUTO DE BATAILLE", "weapon_autorifle_battle", 0x2DC278D6, 0x19F41F7850964E57),
    a("FUSIL AUTO SPECIAL", "weapon_autorifle_special", 0x99099ECD, 0xD921D5A56AF7F055),
    a("FUSIL TACTIQUE CARABINE", "weapon_tacrifle_carbine", 0xABAAB924, 0xAA45CCDF348A302F),
    a("FUSIL TACTIQUE DE CHASSE", "weapon_tacrifle_hunting", 0xDA6EA1DD, 0x8710A01D8BFAB385),
    a("FUSIL TACTIQUE DE PRECISION", "weapon_tacrifle_marksman", 0x26CE0483, 0xC84C4C48F3B1D909),
    a("FUSIL TACTIQUE DE TIR", "weapon_tacrifle_sporting", 0x1EF1556B, 0xD7850E880C9DE616),
    a("LANCEUR A GRENADES", "weapon_launched_grenade", 0xCCE1EA26, 0xA8485EEA1204943B),
    a("LANCEUR HARPON", "weapon_launched_speargun", 0xC2053771, 0x2001B95E9252711D),
    a("LANCEUR LANCE GRENADES", "weapon_launched_compactgl", 0x75086B75, 0x09FA6550859581BF),
    a("LANCEUR RPG", "weapon_launched_rpg", 0x81F9D8A3, 0xD3557ED29D8CE998),
    a("MITRAILLETTE COMPACT", "weapon_smg_compact", 0x2600A487, 0x843C1254C25B781A),
    a("MITRAILLETTE D ASSAUT", "weapon_smg_assault", 0x3841E9AE, 0x043A5B22292643C0),
    a("MITRAILLETTE LOURD", "weapon_smg_heavy", 0xE0F3BAF0, 0xF2A41FC36AA05037),
    a("MITRAILLETTE MACHINE", "weapon_smg_machine", 0x1808B7E2, 0x3C86BF896C3EE579),
    a("MITRAILLETTE MICRO", "weapon_smg_micro", 0x19849D5C, 0xEE774D1F7DF52B4E),
    a("MITRAILLETTE PDW DE COMBAT", "weapon_smg_combatpdw", 0xE0C9BF6C, 0x8E6AA2F5C7BE6E31),
    a("MITRAILLETTE TACTIQUE", "weapon_smg_tactical", 0x25C3E55B, 0xD3B9BC703494E875),
    a("OUTIL APPAREIL PHOTO", "weapon_tool_camera", 0xD0F2F2E7, 0x2D555748DD2F9998),
    a("OUTIL BIDON D ESSENCE", "weapon_tool_fuelcan", 0x018F98F8, 0x1D979B094AD99823),
    a("OUTIL DETECTEUR", "weapon_tool_detector", 0x0A79C7CC, 0x78614B12372E9FC1),
    a("OUTIL JUMELLES", "weapon_tool_binoculars", 0x39E0C0CD, 0x3C7CB1AB23C1F49B),
    a("OUTIL LAMPE", "weapon_tool_flashlight", 0xE7085172, 0x6B0ED834B961D889),
    a("PIEGE MINE DE PROXIMITE", "weapon_proximity_mine", 0x8B204E99, 0x8B60C71A7841F08E),
    a("PISTOLET CALIBRE 50", "weapon_pistol_fiftycal", 0xDF1F5308, 0x7AA7646EB9A47C26),
    a("PISTOLET CIVIL", "weapon_pistol_civilian", 0x809294A5, 0x0D776819BAC293DF),
    a("PISTOLET DE SERVICE", "weapon_pistol_service", 0x62FDA717, 0x87FF7A0A8DAF1AF0),
    a("PISTOLET MILITAIRE", "weapon_pistol_military", 0xD5DC4865, 0x578272D0E411D025),
    a("PISTOLET POLYMERE", "weapon_pistol_polymer", 0x63573CFA, 0x857DA2C54DA2804F),
    a("PISTOLET TACTIQUE", "weapon_pistol_tactical", 0x20BEE50F, 0xAF290145AD223D94),
    a("REVOLVER CIVIL", "weapon_revolver_civilian", 0xF1C1575A, 0xAA70407E66BA3B04),
    a("REVOLVER COMPACT", "weapon_revolver_compact", 0x904E93C4, 0xC331C1D9A2D2D234),
    a("REVOLVER LONG", "weapon_revolver_long", 0xA5DBC466, 0xEC5D3334A16CEB5E),
    a("REVOLVER LOURD", "weapon_revolver_heavy", 0xDF7BBA8C, 0x5388EF06D1E43F7C),
    a("REVOLVER MAGNUM", "weapon_revolver_magnum", 0x02D20B5C, 0xB4CC8F1FFBD85B10),
    a("SNIPER DE CAMPAGNE", "weapon_sniper_country", 0x785B75A9, 0x8A03095594C28538),
    a("SNIPER DE CHASSE", "weapon_sniper_hunter", 0xFE6C6C73, 0x24C0A40A0F16F4EA),
    a("SNIPER DE SERVICE", "weapon_sniper_service", 0x681AF4EE, 0x03A492DDA0F77724),
    a("SNIPER LOURD", "weapon_sniper_heavy", 0xA1AF081F, 0x29A2CA3134DB2A70),
    a("SPECIAL PISTOLET DE DETRESSE", "weapon_special_flaregun", 0xBD241CA3, 0x1006B8F38D1CF304),
    a("SPECIAL TASER", "weapon_special_stungun", 0x4B741DB7, 0x80AFCA2F43D9B449),
    a("SPORT BALLON DE BASKET", "weapon_sports_basketball", 0x2CB4FDBE, 0x504DF7C495904495),
    a("SPORT BALLON DE FOOT US", "weapon_sports_american_football", 0x056AB8BD, 0xDFC71BEC1CA458BD),
    a("SPORT CANNE A PECHE", "weapon_sports_fishingrod", 0xF71EAF88, 0x9AABA726E8DDBC18),
    a("SPORT CLUB DE GOLF", "weapon_sports_golfclub", 0x0B7318B4, 0xDBA52701694F9810),
    a("SPORT FRISBEE", "weapon_sports_flying_disc", 0x19B78236, 0x08C7C19A21C158A2),
    a("SPORT RAQUETTE", "weapon_sports_tennis_racket", 0x359273AB, 0x74D15167BD885F51),
    a("SPORT VOLLEY", "weapon_sports_volleyball", 0xD5AC2328, 0x37D6E9E1837EE4D0),
    // 04/12 : posee EN FIN de table expres. Les armes sont rangees par nom
    // francais, mais Billy connait la position des siennes ; une insertion
    // alphabetique decalerait tout le menu.
    //
    // Les poings manquaient alors qu'ils sont dans le releve DurtyFree. C'est
    // le seul moyen PROPRE de ranger ses armes : sans eux, le menu peut
    // donner une arme mais jamais en sortir.
    a("MAINS NUES RANGE LES ARMES", "weapon_unarmed", 0xA271_9263, 0xBF0B_0068_7D67_0C91),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn joaat(nom: &str) -> u32 {
        let mut h: u32 = 0;
        for c in nom.to_ascii_lowercase().bytes() {
            h = h.wrapping_add(u32::from(c));
            h = h.wrapping_add(h << 10);
            h ^= h >> 6;
        }
        h = h.wrapping_add(h << 3);
        h ^= h >> 11;
        h.wrapping_add(h << 15)
    }

    /// Chaque arme porte bien son empreinte : une faute de frappe dans un nom
    /// donnerait une arme que le jeu ne connait pas, en silence.
    #[test]
    fn chaque_arme_porte_son_empreinte() {
        for arme in &ARMES {
            assert_eq!(joaat(arme.interne), arme.hash, "{}", arme.interne);
        }
    }

    #[test]
    fn aucun_doublon() {
        let mut vus = std::collections::HashSet::new();
        for arme in &ARMES {
            assert!(vus.insert(arme.hash), "deux fois : {}", arme.interne);
        }
    }

    /// Les noms affiches tiennent dans la boite et n'ont que des majuscules :
    /// la police du moteur n'a ni minuscules ni accents.
    #[test]
    fn les_noms_sont_affichables() {
        for arme in &ARMES {
            assert!(arme.nom.len() <= 30, "trop long : {}", arme.nom);
            assert!(
                arme.nom.bytes().all(|b| b.is_ascii_uppercase() || b == b' ' || b.is_ascii_digit()),
                "pas en majuscules : {}",
                arme.nom
            );
        }
    }
}
