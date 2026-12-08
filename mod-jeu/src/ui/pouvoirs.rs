//! Les fonctions du jeu rangees dans les pages du menu.
//!
//! Billy, le 05/12/2026 : « je veut tout sa ». Les sept pages qu'il a
//! listees (Moi, Vehicule, Armes, Monde, PNJ/Police, Camera, Divers)
//! viennent de l'etude du Bureau GTA 6, fiche
//! `01-natives/2026-12-04-fonctions-pour-billycheat.md`.
//!
//! Pourquoi une TABLE et pas 88 fonctions ecrites a la main : les recettes
//! de la fiche sont des hypotheses, pas des certitudes. Recopier 276
//! adresses a la main garantissait une faute de frappe, et une adresse
//! fausse n'affiche aucune erreur : elle appelle autre chose. Cette table
//! est donc ENGENDREE depuis la fiche, sans recopie.
//!
//! La forme des arguments est DEDUITE du nombre de cellules et du nom. Ce
//! n'est pas une certitude non plus : une forme fausse fait un appel ignore
//! en silence, jamais un plantage. C'est pour ca que chaque entree porte son
//! niveau de confiance, affiche a cote du bouton.
//!
//! Les 52 adresses de la liste noire de `essais.rs` ont ete croisees avec
//! cette table : aucune n'y entre. Le verrou de `essai()` s'applique quand
//! meme a l'execution.

use crate::ui::essais::Conf;

/// La page du menu ou la fonction se range.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Moi,
    Armes,
    Vehicule,
    Monde,
    Pnj,
    Ecran,
    Divers,
}

impl Page {
    /// Le titre tel que Billy le lit.
    #[must_use]
    pub const fn titre(self) -> &'static str {
        match self {
            Page::Moi => "MOI",
            Page::Armes => "ARMES",
            Page::Vehicule => "VEHICULE",
            Page::Monde => "MONDE",
            Page::Pnj => "PNJ ET POLICE",
            Page::Ecran => "CAMERA ET ECRAN",
            Page::Divers => "DIVERS",
        }
    }

    /// Sur quoi la fonction agit par defaut.
    ///
    /// Une fonction de vehicule attend la VOITURE : lui passer le personnage
    /// ne ferait rien, et on croirait la fonction morte.
    #[must_use]
    pub const fn vise_la_voiture(self) -> bool {
        matches!(self, Page::Vehicule)
    }
}

/// Comment remplir les arguments.
///
/// `VN` = l'entite puis N valeurs ; `ValeurN` = N valeurs sans entite. Seule
/// la PREMIERE valeur est reglable depuis le menu ; les suivantes partent a
/// zero, ce que la fiche suggere presque partout (« (ped,false,false) »).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Forme {
    Rien,
    Entite,
    EntiteV1,
    EntiteV2,
    EntiteV3,
    EntiteV4,
    EntiteV5,
    Valeur1,
    Valeur2,
    Valeur3,
    Valeur4,
}

impl Forme {
    /// Combien de cellules l'appel occupe. **Un compte faux = appel ignore en
    /// silence**, donc ce nombre vient du dump, pas d'une estimation.
    #[must_use]
    pub const fn cellules(self) -> usize {
        match self {
            Forme::Rien => 0,
            Forme::Valeur1 => 1,
            Forme::Entite | Forme::Valeur2 => 2,
            Forme::EntiteV1 | Forme::Valeur3 => 3,
            Forme::EntiteV2 | Forme::Valeur4 => 4,
            Forme::EntiteV3 => 5,
            Forme::EntiteV4 => 6,
            Forme::EntiteV5 => 7,
        }
    }

    /// Si Billy peut regler une valeur avant d'appuyer.
    #[must_use]
    pub const fn reglable(self) -> bool {
        !matches!(self, Forme::Rien | Forme::Entite)
    }
}

/// Une fonction du jeu, prete a etre appelee depuis une page du menu.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Pouvoir {
    /// Le nom de la native, tel que la table le donne.
    pub nom: &'static str,
    /// L'adresse, relative a la base du module. **1.0.2.1 uniquement.**
    pub rva: u32,
    pub forme: Forme,
    pub page: Page,
    pub conf: Conf,
    /// L'option de la fiche d'ou elle vient : c'est ce que Billy cherchait.
    pub a_propos: &'static str,
}

const fn p(
    nom: &'static str,
    rva: u32,
    forme: Forme,
    page: Page,
    conf: Conf,
    a_propos: &'static str,
) -> Pouvoir {
    Pouvoir { nom, rva, forme, page, conf, a_propos }
}

/// Les 276 fonctions, rangees par page puis par nom.
pub const POUVOIRS: [Pouvoir; 276] = [
    p("GET_BEST_PED_WEAPON", 0x4A821A0, Forme::EntiteV2, Page::Armes, Conf::Corroboree, "Mettre la meilleure arme en main"),
    p("GET_ENTITY_PLAYER_IS_FREE_AIMING_AT", 0x44FF1E0, Forme::Entite, Page::Armes, Conf::Corroboree, "Tirs explosifs / tir mortel sur la cible visée"),
    p("GET_MAX_AMMO", 0x4A842E0, Forme::Valeur4, Page::Armes, Conf::Corroboree, "Remplir TOUTES les munitions de l'arme en main"),
    p("GET_PED_AMMO_TYPE_FROM_WEAPON", 0x4A84FB0, Forme::EntiteV1, Page::Armes, Conf::Corroboree, "Remplir TOUTES les munitions de l'arme en main"),
    p("IS_ENTITY_A_PED", 0x3C0D880, Forme::Entite, Page::Armes, Conf::Corroboree, "Tirs explosifs / tir mortel sur la cible visée"),
    p("IS_PED_SHOOTING", 0x4BD1930, Forme::Entite, Page::Armes, Conf::Corroboree, "Tirs explosifs / tir mortel sur la cible visée"),
    p("MAKE_PED_DROP_WEAPON", 0x4A8BCE0, Forme::EntiteV4, Page::Armes, Conf::Corroboree, "PNJ désarmés / ne lâchent plus d'armes"),
    p("MAKE_PED_RELOAD", 0x4A8BDA0, Forme::Entite, Page::Armes, Conf::Corroboree, "Recharger tout de suite"),
    p("RESET_AI_MELEE_WEAPON_DAMAGE_MODIFIER", 0x4BDD150, Forme::Rien, Page::Armes, Conf::Corroboree, "Dégâts des armes (joueur vs PNJ) et headshot"),
    p("SET_AI_MELEE_WEAPON_DAMAGE_MODIFIER", 0x4BDD200, Forme::Valeur1, Page::Armes, Conf::Corroboree, "Dégâts des armes (joueur vs PNJ) et headshot"),
    p("SET_ALLOW_ANY_WEAPON_DROP", 0x4A8DF90, Forme::Valeur3, Page::Armes, Conf::Corroboree, "PNJ désarmés / ne lâchent plus d'armes"),
    p("SET_ENTITY_HEALTH", 0x3C13BE0, Forme::EntiteV5, Page::Armes, Conf::Verifiee, "Tirs explosifs / tir mortel sur la cible visée"),
    p("SET_PED_AMMO_BY_TYPE", 0x4A90910, Forme::EntiteV3, Page::Armes, Conf::Corroboree, "Remplir TOUTES les munitions de l'arme en main"),
    p("SET_PED_CURRENT_WEAPON_VISIBLE", 0x4A90A10, Forme::EntiteV3, Page::Armes, Conf::Corroboree, "Retirer toutes les munitions / ranger les armes"),
    p("SET_PED_DROPS_WEAPONS_WHEN_DEAD", 0x4A90D10, Forme::EntiteV2, Page::Armes, Conf::Piege, "PNJ désarmés / ne lâchent plus d'armes"),
    p("SET_PED_TO_PLAYER_WEAPON_DAMAGE_MODIFIER", 0x4BDD460, Forme::EntiteV1, Page::Armes, Conf::Piege, "Dégâts des armes (joueur vs PNJ) et headshot"),
    p("_GET_PED_CURRENT_HELD_WEAPON", 0x4A85C40, Forme::Entite, Page::Armes, Conf::Guide, "Remplir TOUTES les munitions de l'arme en main"),
    p("_HIDE_PED_WEAPONS", 0x4A885A0, Forme::EntiteV2, Page::Armes, Conf::Guide, "Retirer toutes les munitions / ranger les armes"),
    p("_REMOVE_ALL_PED_AMMO", 0x4A8CD80, Forme::Entite, Page::Armes, Conf::Guide, "Retirer toutes les munitions / ranger les armes"),
    p("_SET_AI_PLAYER_DEFENSE_MODIFIER_AGAINST_AI", 0x4505F10, Forme::Valeur2, Page::Armes, Conf::Guide, "Dégâts des armes (joueur vs PNJ) et headshot"),
    p("_SET_PED_HEADSHOT_DAMAGE_MULTIPLIER", 0x4BD90D0, Forme::EntiteV1, Page::Armes, Conf::Guide, "Dégâts des armes (joueur vs PNJ) et headshot"),
    p("BEGIN_TAKE_HIGH_QUALITY_PHOTO", 0x3C05CC0, Forme::Rien, Page::Divers, Conf::Corroboree, "Photo haute qualité (pour les vidéos)"),
    p("CHAL_IS_GOAL_ACTIVE", 0x3CCDF30, Forme::Valeur2, Page::Divers, Conf::Corroboree, "Déverrouillages (lecture)"),
    p("FREE_MEMORY_FOR_HIGH_QUALITY_PHOTO", 0x3C08970, Forme::Rien, Page::Divers, Conf::Corroboree, "Photo haute qualité (pour les vidéos)"),
    p("GET_ENTITY_HEADING", 0x3C09ED0, Forme::Entite, Page::Divers, Conf::Corroboree, "Vitesse / coordonnées / cap en direct"),
    p("GET_ENTITY_HEIGHT_ABOVE_GROUND", 0x3C09FB0, Forme::EntiteV1, Page::Divers, Conf::Verifiee, "Vitesse / coordonnées / cap en direct"),
    p("GET_ENTITY_SPEED", 0x3C0A900, Forme::Entite, Page::Divers, Conf::Corroboree, "Vitesse / coordonnées / cap en direct"),
    p("GET_STATUS_OF_SAVE_HIGH_QUALITY_PHOTO", 0x3C0C7C0, Forme::Rien, Page::Divers, Conf::Corroboree, "Photo haute qualité (pour les vidéos)"),
    p("GET_STATUS_OF_TAKE_HIGH_QUALITY_PHOTO", 0x3C0C860, Forme::Rien, Page::Divers, Conf::Corroboree, "Photo haute qualité (pour les vidéos)"),
    p("IS_THREAD_ACTIVE", 0x4469A40, Forme::Valeur2, Page::Divers, Conf::Corroboree, "Lister les scripts actifs"),
    p("SAVE_HIGH_QUALITY_PHOTO", 0x3C12140, Forme::Valeur1, Page::Divers, Conf::Corroboree, "Photo haute qualité (pour les vidéos)"),
    p("SCRIPT_THREAD_ITERATOR_GET_NEXT_THREAD_ID", 0x4461F50, Forme::Rien, Page::Divers, Conf::Corroboree, "Lister les scripts actifs"),
    p("SCRIPT_THREAD_ITERATOR_RESET", 0x4461FA0, Forme::Rien, Page::Divers, Conf::Corroboree, "Lister les scripts actifs"),
    p("UNLOCK_IS_UNLOCKED", 0x44CB870, Forme::Valeur2, Page::Divers, Conf::Corroboree, "Déverrouillages (lecture)"),
    p("UNLOCK_IS_VISIBLE", 0x44CB930, Forme::Valeur2, Page::Divers, Conf::Corroboree, "Déverrouillages (lecture)"),
    p("_COLLECTABLE_CATEGORY_GET_NUM_COLLECTABLES", 0x3CCE730, Forme::Valeur2, Page::Divers, Conf::Guide, "Lire les collectibles trouvés"),
    p("_COLLECTABLE_CATEGORY_GET_NUM_FOUND", 0x3CCEBC0, Forme::Valeur2, Page::Divers, Conf::Guide, "Lire les collectibles trouvés"),
    p("_COLLECTABLE_GET_NUM_FOUND", 0x3CCF1C0, Forme::Valeur1, Page::Divers, Conf::Guide, "Lire les collectibles trouvés"),
    p("_COLLECTABLE_INCREMENT_NUM_FOUND", 0x3CCF500, Forme::Valeur2, Page::Divers, Conf::Guide, "Lire les collectibles trouvés"),
    p("_GET_HASH_OF_THREAD", 0x445E410, Forme::Valeur1, Page::Divers, Conf::Guide, "Lister les scripts actifs"),
    p("_GET_STATUS_OF_SAVEGAME_OPERATION", 0x3E87D00, Forme::Valeur1, Page::Divers, Conf::Guide, "Sauvegarder maintenant"),
    p("_QUEUE_SAVEGAME_OPERATION", 0x3E8EB30, Forme::Valeur1, Page::Divers, Conf::Guide, "Sauvegarder maintenant"),
    p("ACTIVATE_AUDIO_SLOWMO_MODE", 0x4BF0730, Forme::Valeur1, Page::Ecran, Conf::Corroboree, "Ralenti audio"),
    p("ALLOW_MOTION_BLUR_DECAY", 0x3CCD830, Forme::Valeur2, Page::Ecran, Conf::Corroboree, "Flou de mouvement"),
    p("AUDIO_IS_MUSIC_PLAYING", 0x4BF5880, Forme::Rien, Page::Ecran, Conf::Corroboree, "Radio suivante, musique"),
    p("CLEAR_TIMECYCLE_MODIFIER", 0x3C066F0, Forme::Rien, Page::Ecran, Conf::Corroboree, "Filtres d'image par index (timecycle)"),
    p("DEACTIVATE_AUDIO_SLOWMO_MODE", 0x4BF3490, Forme::Valeur1, Page::Ecran, Conf::Corroboree, "Ralenti audio"),
    p("DESTROY_CAM", 0x3CD00E0, Forme::Entite, Page::Ecran, Conf::Corroboree, "Caméra libre / photo / changer le FOV"),
    p("DISABLE_CONTROL_ACTION", 0x4BC94F0, Forme::Valeur3, Page::Ecran, Conf::Verifiee, "Bloquer / forcer une touche (macro)"),
    p("DISABLE_PED_PAIN_AUDIO", 0x4BF8BC0, Forme::EntiteV1, Page::Ecran, Conf::Piege, "Muet / plus de cris"),
    p("ENABLE_CONTROL_ACTION", 0x4BC9A60, Forme::Valeur3, Page::Ecran, Conf::Verifiee, "Bloquer / forcer une touche (macro)"),
    p("GET_CONTROL_NORMAL", 0x4BCA980, Forme::Valeur2, Page::Ecran, Conf::Corroboree, "Bloquer / forcer une touche (macro)"),
    p("GET_TIMECYCLE_MODIFIER_INDEX", 0x3C0C9D0, Forme::Rien, Page::Ecran, Conf::Corroboree, "Filtres d'image par index (timecycle)"),
    p("IS_CONTROL_PRESSED", 0x4BCF600, Forme::Valeur2, Page::Ecran, Conf::Verifiee, "Bloquer / forcer une touche (macro)"),
    p("POINT_CAM_AT_ENTITY", 0x3CD5560, Forme::EntiteV4, Page::Ecran, Conf::Corroboree, "Caméra libre / photo / changer le FOV"),
    p("RENDER_SCRIPT_CAMS", 0x3CD5EE0, Forme::EntiteV4, Page::Ecran, Conf::Corroboree, "Caméra libre / photo / changer le FOV"),
    p("SET_CAM_ACTIVE", 0x3CD64A0, Forme::Entite, Page::Ecran, Conf::Corroboree, "Caméra libre / photo / changer le FOV"),
    p("SET_CAM_COORD", 0x3CD6540, Forme::EntiteV2, Page::Ecran, Conf::Corroboree, "Caméra libre / photo / changer le FOV"),
    p("SET_CAM_FOV", 0x3CD6640, Forme::Entite, Page::Ecran, Conf::Corroboree, "Caméra libre / photo / changer le FOV"),
    p("SET_CAM_MOTION_BLUR_STRENGTH", 0x3CD6690, Forme::Entite, Page::Ecran, Conf::Corroboree, "Flou de mouvement"),
    p("SET_CAM_ROT", 0x3CD67E0, Forme::EntiteV3, Page::Ecran, Conf::Corroboree, "Caméra libre / photo / changer le FOV"),
    p("SET_CONTROL_SHAKE", 0x4BDBE10, Forme::Valeur3, Page::Ecran, Conf::Corroboree, "Vibration de manette"),
    p("SET_CONTROL_VALUE_NEXT_FRAME", 0x4BD5E70, Forme::Valeur3, Page::Ecran, Conf::Corroboree, "Bloquer / forcer une touche (macro)"),
    p("SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE", 0x3CD74B0, Forme::Valeur1, Page::Ecran, Conf::Corroboree, "Secousse de caméra"),
    p("SET_HORN_ENABLED", 0x4BF8AE0, Forme::Valeur3, Page::Ecran, Conf::Corroboree, "Muet / plus de cris"),
    p("SET_IS_SCRIPTED_SPEECH_DISABLED", 0x4BF8C90, Forme::Valeur3, Page::Ecran, Conf::Corroboree, "Muet / plus de cris"),
    p("SET_TIMECYCLE_MODIFIER_STRENGTH", 0x3C16580, Forme::Valeur1, Page::Ecran, Conf::Corroboree, "Filtres d'image par index (timecycle)"),
    p("SET_TRANSITION_TIMECYCLE_MODIFIER", 0x3C16820, Forme::Valeur2, Page::Ecran, Conf::Corroboree, "Filtres d'image par index (timecycle)"),
    p("SHAKE_GAMEPLAY_CAM", 0x3CD8DF0, Forme::Entite, Page::Ecran, Conf::Corroboree, "Secousse de caméra"),
    p("SKIP_RADIO_FORWARD", 0x4BF9810, Forme::Rien, Page::Ecran, Conf::Corroboree, "Radio suivante, musique"),
    p("STOP_CONTROL_SHAKE", 0x4BDC380, Forme::Valeur1, Page::Ecran, Conf::Corroboree, "Vibration de manette"),
    p("STOP_GAMEPLAY_CAM_SHAKING", 0x3CD9380, Forme::Valeur1, Page::Ecran, Conf::Corroboree, "Secousse de caméra"),
    p("STOP_PED_SPEAKING", 0x4BF8B40, Forme::EntiteV1, Page::Ecran, Conf::Piege, "Muet / plus de cris"),
    p("_TRIGGER_MUSIC_EVENT_WITH_HASH", 0x4BFA2B0, Forme::Valeur1, Page::Ecran, Conf::Guide, "Radio suivante, musique"),
    p("APPLY_PED_BLOOD_DAMAGE_BY_ZONE", 0x4BC6910, Forme::EntiteV4, Page::Moi, Conf::Deduite, "Ivresse, mouillé, sueur, saleté"),
    p("CLEAR_PED_ENV_DIRT", 0x4BC7E70, Forme::Entite, Page::Moi, Conf::Corroboree, "Ivresse, mouillé, sueur, saleté"),
    p("CLEAR_PED_SECONDARY_TASK", 0x44BD4D0, Forme::Entite, Page::Moi, Conf::Corroboree, "Me libérer d'une animation bloquée"),
    p("CLEAR_PED_TASKS", 0x44BD630, Forme::EntiteV2, Page::Moi, Conf::Corroboree, "Me libérer d'une animation bloquée"),
    p("CLEAR_PED_TASKS_IMMEDIATELY", 0x44BD5C0, Forme::EntiteV2, Page::Moi, Conf::Corroboree, "Me libérer d'une animation bloquée"),
    p("CLEAR_PED_WETNESS", 0x4BC8650, Forme::Entite, Page::Moi, Conf::Corroboree, "Ivresse, mouillé, sueur, saleté"),
    p("CUFF_PED", 0x44BD9E0, Forme::Entite, Page::Moi, Conf::Corroboree, "Me menotter / me libérer des menottes"),
    p("FORCE_PED_MOTION_STATE", 0x4BCA100, Forme::EntiteV4, Page::Moi, Conf::Corroboree, "Mode « action » forcé / mouvement forcé"),
    p("FORCE_PED_TO_OPEN_PARACHUTE", 0x4BCA190, Forme::Entite, Page::Moi, Conf::Corroboree, "Parachute instantané / chute libre"),
    p("FREEZE_ENTITY_POSITION", 0x3C08A00, Forme::EntiteV1, Page::Moi, Conf::Corroboree, "Vol libre / traverser les murs (noclip)"),
    p("GET_ENTITY_COORDS", 0x3C09D00, Forme::EntiteV1, Page::Moi, Conf::Verifiee, "Vol libre / traverser les murs (noclip)"),
    p("GET_FRAME_TIME", 0x3E85740, Forme::Rien, Page::Moi, Conf::Verifiee, "Vol libre / traverser les murs (noclip)"),
    p("GET_GAMEPLAY_CAM_COORD", 0x3CD1E40, Forme::Rien, Page::Moi, Conf::Corroboree, "Vol libre / traverser les murs (noclip)"),
    p("GET_PED_MONEY", 0x4BCD440, Forme::Entite, Page::Moi, Conf::Corroboree, "Argent porté (HYPOTHESE : pas le portefeuille)"),
    p("GET_PED_PARACHUTE_STATE", 0x4BCD4C0, Forme::Entite, Page::Moi, Conf::Corroboree, "Parachute instantané / chute libre"),
    p("IS_PED_DEAD_OR_DYING", 0x4BD0030, Forme::EntiteV1, Page::Moi, Conf::Corroboree, "Réanimation automatique à la mort"),
    p("IS_PLAYER_BEING_ARRESTED", 0x3E8BB00, Forme::Valeur3, Page::Moi, Conf::Piege, "Annuler une arrestation"),
    p("IS_SPECIAL_ABILITY_ACTIVE", 0x45038E0, Forme::Valeur3, Page::Moi, Conf::Corroboree, "Capacité spéciale (jauge) pleine / remise à zéro"),
    p("IS_SPECIAL_ABILITY_ENABLED", 0x4503960, Forme::Valeur3, Page::Moi, Conf::Corroboree, "Capacité spéciale (jauge) pleine / remise à zéro"),
    p("KNOCK_OFF_PED_PROP", 0x4BD25E0, Forme::EntiteV4, Page::Moi, Conf::Corroboree, "Faire tomber le couvre-chef"),
    p("RESET_ENTITY_ALPHA", 0x3C11D20, Forme::Entite, Page::Moi, Conf::Corroboree, "Transparence du joueur (semi-fantôme)"),
    p("RESET_PLAYER_ARREST_STATE", 0x3E8F900, Forme::Valeur2, Page::Moi, Conf::Corroboree, "Annuler une arrestation"),
    p("RESURRECT_PED", 0x4BD5550, Forme::Entite, Page::Moi, Conf::Corroboree, "Réanimation automatique à la mort"),
    p("REVIVE_INJURED_PED", 0x4BD5680, Forme::Entite, Page::Moi, Conf::Corroboree, "Réanimation automatique à la mort"),
    p("SET_ENABLE_HANDCUFFS", 0x4BD6B10, Forme::Valeur4, Page::Moi, Conf::Corroboree, "Me menotter / me libérer des menottes"),
    p("SET_ENTITY_ALPHA", 0x3C12E30, Forme::EntiteV2, Page::Moi, Conf::Corroboree, "Transparence du joueur (semi-fantôme)"),
    p("SET_ENTITY_COLLISION", 0x3C134D0, Forme::EntiteV3, Page::Moi, Conf::Corroboree, "Vol libre / traverser les murs (noclip)"),
    p("SET_ENTITY_HAS_GRAVITY", 0x3C13B20, Forme::EntiteV1, Page::Moi, Conf::Corroboree, "Gravité propre au joueur / à une entité"),
    p("SET_PED_GRAVITY", 0x4BD8F40, Forme::EntiteV1, Page::Moi, Conf::Corroboree, "Gravité propre au joueur / à une entité"),
    p("SET_PED_MONEY", 0x4BDA140, Forme::EntiteV1, Page::Moi, Conf::Corroboree, "Argent porté (HYPOTHESE : pas le portefeuille)"),
    p("SET_PED_SWEAT", 0x4BDA790, Forme::EntiteV1, Page::Moi, Conf::Corroboree, "Ivresse, mouillé, sueur, saleté"),
    p("SET_PED_USING_ACTION_MODE", 0x4BDA960, Forme::EntiteV2, Page::Moi, Conf::Corroboree, "Mode « action » forcé / mouvement forcé"),
    p("SET_PED_WETNESS_HEIGHT", 0x4BDAC40, Forme::EntiteV1, Page::Moi, Conf::Corroboree, "Ivresse, mouillé, sueur, saleté"),
    p("SET_PLAYER_HEALTH_RECHARGE_MULTIPLIER", 0x4507FD0, Forme::Valeur2, Page::Moi, Conf::Corroboree, "Régénération de vie accélérée"),
    p("TASK_PARACHUTE", 0x44C7670, Forme::Valeur4, Page::Moi, Conf::Corroboree, "Parachute instantané / chute libre"),
    p("TASK_SKY_DIVE", 0x44C8480, Forme::Valeur3, Page::Moi, Conf::Corroboree, "Parachute instantané / chute libre"),
    p("UNCUFF_PED", 0x44CB630, Forme::Entite, Page::Moi, Conf::Corroboree, "Me menotter / me libérer des menottes"),
    p("VI_FILL_PLAYER_SPECIAL_ABILITY_PART", 0x4505C50, Forme::Valeur4, Page::Moi, Conf::Deduite, "Capacité spéciale (jauge) pleine / remise à zéro"),
    p("VI_GET_PLAYER_SPECIAL_ABILITY_AMOUNT", 0x4501440, Forme::Valeur3, Page::Moi, Conf::Deduite, "Capacité spéciale (jauge) pleine / remise à zéro"),
    p("VI_RESET_PLAYER_SPECIAL_ABILITY", 0x4505CD0, Forme::Valeur3, Page::Moi, Conf::Deduite, "Capacité spéciale (jauge) pleine / remise à zéro"),
    p("_GET_PED_MAX_STAMINA", 0x4BCD340, Forme::Entite, Page::Moi, Conf::Guide, "Endurance de sprint infinie (pas le souffle sous l'eau)"),
    p("_GET_PED_STAMINA", 0x4BCD8D0, Forme::Entite, Page::Moi, Conf::Guide, "Endurance de sprint infinie (pas le souffle sous l'eau)"),
    p("_RESTORE_PED_STAMINA", 0x4BD54C0, Forme::EntiteV1, Page::Moi, Conf::Guide, "Endurance de sprint infinie (pas le souffle sous l'eau)"),
    p("_SET_HEALTH_RECHARGE_MULTIPLIER", 0x4BD71C0, Forme::Valeur3, Page::Moi, Conf::Guide, "Régénération de vie accélérée"),
    p("_SET_PED_DAMAGE_CLEANLINESS", 0x4BD86D0, Forme::EntiteV1, Page::Moi, Conf::Guide, "Ivresse, mouillé, sueur, saleté"),
    p("_SET_PED_DRUNKNESS", 0x4BD8C40, Forme::EntiteV2, Page::Moi, Conf::Guide, "Ivresse, mouillé, sueur, saleté"),
    p("_SET_PED_WETNESS_AMOUNT", 0x4BDAAC0, Forme::EntiteV1, Page::Moi, Conf::Guide, "Ivresse, mouillé, sueur, saleté"),
    p("_SET_PLAYER_CAN_PICKUP_HAT", 0x4507D10, Forme::Valeur2, Page::Moi, Conf::Guide, "Faire tomber le couvre-chef"),
    p("_SET_STAMINA_DEPLETION_MULTIPLIER", 0x4BDB850, Forme::Valeur3, Page::Moi, Conf::Guide, "Endurance de sprint infinie (pas le souffle sous l'eau)"),
    p("_SET_STAMINA_RECHARGE_MULTIPLIER", 0x4BDB8B0, Forme::Valeur3, Page::Moi, Conf::Guide, "Endurance de sprint infinie (pas le souffle sous l'eau)"),
    p("_SPECIAL_ABILITY_SET_ACTIVATE", 0x45091D0, Forme::Valeur3, Page::Moi, Conf::Guide, "Capacité spéciale (jauge) pleine / remise à zéro"),
    p("_SPECIAL_ABILITY_SET_DISABLED", 0x4509250, Forme::Valeur4, Page::Moi, Conf::Guide, "Capacité spéciale (jauge) pleine / remise à zéro"),
    p("ADD_TO_CLOCK_TIME", 0x3CCD6D0, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Date et durée du jour"),
    p("ADVANCE_CLOCK_TIME_TO", 0x3CCD7E0, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Date et durée du jour"),
    p("CLEAR_AREA", 0x3E82F40, Forme::Valeur4, Page::Monde, Conf::Corroboree, "Zone sans PNJ autour de moi"),
    p("DISABLE_AMBIENT_ROAD_POPULATION", 0x44FE260, Forme::Valeur2, Page::Monde, Conf::Corroboree, "Pas de flics / trains / bateaux aléatoires"),
    p("ENABLE_AMBIENT_ROAD_POPULATION", 0x44FE670, Forme::Rien, Page::Monde, Conf::Corroboree, "Pas de flics / trains / bateaux aléatoires"),
    p("FORCE_LIGHTNING_FLASH", 0x3E84720, Forme::Rien, Page::Monde, Conf::Corroboree, "Éclair"),
    p("GET_MILLISECONDS_PER_GAME_MINUTE", 0x3CD24F0, Forme::Rien, Page::Monde, Conf::Corroboree, "Date et durée du jour"),
    p("GET_NUMBER_OF_FIRES_IN_RANGE", 0x3C0BC20, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Allumer un feu devant moi / m'éteindre"),
    p("INSTANTLY_FILL_PED_POPULATION", 0x4BCF1D0, Forme::Rien, Page::Monde, Conf::Corroboree, "Remplir le monde instantanément"),
    p("INSTANTLY_FILL_VEHICLE_POPULATION", 0x4A88660, Forme::Rien, Page::Monde, Conf::Corroboree, "Remplir le monde instantanément"),
    p("IS_LOAD_SCENE_LOADED", 0x445FA60, Forme::Rien, Page::Monde, Conf::Piege, "Précharger le décor autour d'un point"),
    p("IS_WAYPOINT_ACTIVE", 0x44C0DE0, Forme::Rien, Page::Monde, Conf::Corroboree, "Supprimer le repère / lire le repère par la native"),
    p("NEW_LOAD_SCENE_START_SPHERE", 0x4460840, Forme::Valeur4, Page::Monde, Conf::Deduite, "Précharger le décor autour d'un point"),
    p("NEW_LOAD_SCENE_STOP", 0x44608B0, Forme::Rien, Page::Monde, Conf::Deduite, "Précharger le décor autour d'un point"),
    p("REMOVE_DECALS_IN_RANGE", 0x3C10D10, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Zone sans PNJ autour de moi"),
    p("REMOVE_PARTICLE_FX_IN_RANGE", 0x3C11470, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Zone sans PNJ autour de moi"),
    p("RESET_MINIMAP_FOW", 0x44C25C0, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Révéler la carte (brouillard de guerre)"),
    p("SET_CALMED_WAVE_HEIGHT_SCALER", 0x4A8E870, Forme::Valeur1, Page::Monde, Conf::Deduite, "Figer la météo, météo aléatoire, vagues"),
    p("SET_CLOCK_DATE", 0x3CD68F0, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Date et durée du jour"),
    p("SET_CREATE_RANDOM_COPS", 0x4BD5F60, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Pas de flics / trains / bateaux aléatoires"),
    p("SET_GAME_PAUSED", 0x3E906E0, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Gel du monde (pause)"),
    p("SET_MINIMAP_FOW_REVEAL_COORDINATE", 0x44C26C0, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Révéler la carte (brouillard de guerre)"),
    p("SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", 0x4A908C0, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Densité de circulation et de piétons (rues vides ... bondées)"),
    p("SET_PED_DENSITY_MULTIPLIER_THIS_FRAME", 0x4BD8960, Forme::Valeur1, Page::Monde, Conf::Deduite, "Densité de circulation et de piétons (rues vides ... bondées)"),
    p("SET_POP_CONTROL_SPHERE_THIS_FRAME", 0x4BDBB90, Forme::Valeur4, Page::Monde, Conf::Deduite, "Zone sans PNJ autour de moi"),
    p("SET_RAIN", 0x3E913F0, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Figer la météo, météo aléatoire, vagues"),
    p("SET_RANDOM_BOATS", 0x4A90F30, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Pas de flics / trains / bateaux aléatoires"),
    p("SET_RANDOM_TRAINS", 0x4A90F80, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Pas de flics / trains / bateaux aléatoires"),
    p("SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", 0x4A90FD0, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Densité de circulation et de piétons (rues vides ... bondées)"),
    p("SET_RANDOM_WEATHER_TYPE", 0x3E91440, Forme::Valeur2, Page::Monde, Conf::Corroboree, "Figer la météo, météo aléatoire, vagues"),
    p("SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME", 0x4BDB5E0, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Densité de circulation et de piétons (rues vides ... bondées)"),
    p("SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", 0x4A92990, Forme::Valeur1, Page::Monde, Conf::Corroboree, "Densité de circulation et de piétons (rues vides ... bondées)"),
    p("SET_WAYPOINT_OFF", 0x44C4050, Forme::Rien, Page::Monde, Conf::Corroboree, "Supprimer le repère / lire le repère par la native"),
    p("STOP_ENTITY_FIRE", 0x3C17470, Forme::EntiteV2, Page::Monde, Conf::Corroboree, "Allumer un feu devant moi / m'éteindre"),
    p("STOP_FIRE_IN_RANGE", 0x3C174E0, Forme::Valeur3, Page::Monde, Conf::Corroboree, "Zone sans PNJ autour de moi"),
    p("WATER_OVERRIDE_SET_STRENGTH", 0x3E91F70, Forme::Valeur1, Page::Monde, Conf::Deduite, "Figer la météo, météo aléatoire, vagues"),
    p("_DISABLE_FAR_ARTIFICIAL_LIGHTS", 0x3C07380, Forme::Valeur1, Page::Monde, Conf::Guide, "Lampe autour de moi (lumière dessinée)"),
    p("_FORCE_LIGHTNING_FLASH_AT_COORDS", 0x3E84760, Forme::Valeur2, Page::Monde, Conf::Guide, "Éclair"),
    p("_GET_WAYPOINT_COORDS", 0x44BE440, Forme::Rien, Page::Monde, Conf::Guide, "Supprimer le repère / lire le repère par la native"),
    p("_SET_MILLISECONDS_PER_GAME_MINUTE", 0x3CD7780, Forme::Valeur1, Page::Monde, Conf::Guide, "Date et durée du jour"),
    p("_SET_MINIMAP_FOW_SHOULD_UPDATE", 0x44C36E0, Forme::Valeur2, Page::Monde, Conf::Guide, "Révéler la carte (brouillard de guerre)"),
    p("_SET_WEATHER_TYPE_FROZEN", 0x3E91FC0, Forme::Valeur1, Page::Monde, Conf::Guide, "Figer la météo, météo aléatoire, vagues"),
    p("ARE_WITNESSES_ACTIVE", 0x3E82BD0, Forme::Valeur2, Page::Pnj, Conf::Corroboree, "Police : difficulté, renforts, témoins"),
    p("CANCEL_ALL_POLICE_REPORTS", 0x4BF26C0, Forme::Rien, Page::Pnj, Conf::Corroboree, "Police : difficulté, renforts, témoins"),
    p("GET_IS_ANIMAL", 0x3C0B060, Forme::Valeur2, Page::Pnj, Conf::Corroboree, "Animaux : sauvage / apprivoisé"),
    p("GET_PED_GROUP_INDEX", 0x4BCC890, Forme::Entite, Page::Pnj, Conf::Corroboree, "Recruter le PNJ visé comme garde du corps"),
    p("GET_PED_RELATIONSHIP_GROUP_HASH", 0x4BCD6A0, Forme::Entite, Page::Pnj, Conf::Corroboree, "Recruter le PNJ visé comme garde du corps"),
    p("GET_WANTED_SCORE", 0x3E88620, Forme::Valeur2, Page::Pnj, Conf::Corroboree, "Lire depuis combien de temps la police me cherche"),
    p("REMOVE_ALL_SHOCKING_EVENTS", 0x3C10A40, Forme::Valeur1, Page::Pnj, Conf::Corroboree, "Tout le monde fuit / tout le monde ignore"),
    p("REPORT_CRIME", 0x3E8F370, Forme::Valeur1, Page::Pnj, Conf::Corroboree, "Appeler la police sur moi"),
    p("REPORT_POLICE_SPOTTED_PLAYER", 0x3E8F3C0, Forme::Valeur3, Page::Pnj, Conf::Corroboree, "Appeler la police sur moi"),
    p("RESET_WANTED_LEVEL_DIFFICULTY", 0x3E8FBD0, Forme::Valeur2, Page::Pnj, Conf::Corroboree, "Police : difficulté, renforts, témoins"),
    p("SET_ALL_NEUTRAL_RANDOM_PEDS_FLEE_THIS_FRAME", 0x3E8FE80, Forme::Entite, Page::Pnj, Conf::Corroboree, "Tout le monde fuit / tout le monde ignore"),
    p("SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME", 0x3E90040, Forme::Entite, Page::Pnj, Conf::Corroboree, "Tout le monde fuit / tout le monde ignore"),
    p("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS_FOR_AMBIENT_PEDS_THIS_FRAME", 0x4BD5C60, Forme::Valeur1, Page::Pnj, Conf::Corroboree, "Tout le monde fuit / tout le monde ignore"),
    p("SET_MAX_WANTED_LEVEL", 0x3E90B70, Forme::Valeur1, Page::Pnj, Conf::Verifiee, "Fixer le niveau de recherche à N étoiles"),
    p("SET_PED_ACCURACY", 0x4BD78E0, Forme::EntiteV1, Page::Pnj, Conf::Corroboree, "PNJ : précision, courage, portée de combat"),
    p("SET_PED_AS_GROUP_MEMBER", 0x4BD7B80, Forme::EntiteV2, Page::Pnj, Conf::Corroboree, "Recruter le PNJ visé comme garde du corps"),
    p("SET_PED_CAN_TELEPORT_TO_GROUP_LEADER", 0x4BD8430, Forme::EntiteV3, Page::Pnj, Conf::Corroboree, "Recruter le PNJ visé comme garde du corps"),
    p("SET_PED_COMBAT_ABILITY", 0x3CD79C0, Forme::EntiteV1, Page::Pnj, Conf::Corroboree, "PNJ : précision, courage, portée de combat"),
    p("SET_PED_COMBAT_ATTRIBUTES", 0x3CD7A40, Forme::EntiteV2, Page::Pnj, Conf::Corroboree, "Recruter le PNJ visé comme garde du corps"),
    p("SET_PED_COMBAT_MOVEMENT", 0x3CD7CC0, Forme::EntiteV1, Page::Pnj, Conf::Corroboree, "PNJ : précision, courage, portée de combat"),
    p("SET_PED_COMBAT_RANGE", 0x3CD7D40, Forme::EntiteV1, Page::Pnj, Conf::Corroboree, "PNJ : précision, courage, portée de combat"),
    p("SET_PED_FLEE_ATTRIBUTES", 0x4BD8D60, Forme::EntiteV2, Page::Pnj, Conf::Piege, "PNJ : précision, courage, portée de combat"),
    p("SET_PED_KEEP_TASK", 0x4BD95E0, Forme::EntiteV1, Page::Pnj, Conf::Corroboree, "PNJ visé : le faire me suivre / aller quelque part"),
    p("SET_PED_RELATIONSHIP_GROUP_HASH", 0x4BDA5D0, Forme::EntiteV1, Page::Pnj, Conf::Corroboree, "Recruter le PNJ visé comme garde du corps"),
    p("SET_WANTED_LEVEL_DIFFICULTY", 0x3E91D20, Forme::Valeur3, Page::Pnj, Conf::Deduite, "Police : difficulté, renforts, témoins"),
    p("SUPPRESS_SHOCKING_EVENTS_NEXT_FRAME", 0x3C17800, Forme::Rien, Page::Pnj, Conf::Corroboree, "Tout le monde fuit / tout le monde ignore"),
    p("TASK_FLEE_PED", 0x44C5260, Forme::EntiteV4, Page::Pnj, Conf::Corroboree, "PNJ visé : tuer, menotter, relever, désarmer, assommer"),
    p("TASK_FOLLOW_NAV_MESH_TO_COORD", 0x44C56C0, Forme::Valeur3, Page::Pnj, Conf::Corroboree, "PNJ visé : le faire me suivre / aller quelque part"),
    p("TASK_GO_TO_ENTITY", 0x44C6440, Forme::EntiteV5, Page::Pnj, Conf::Corroboree, "PNJ visé : le faire me suivre / aller quelque part"),
    p("TASK_KNOCKED_OUT", 0x44C7010, Forme::Valeur4, Page::Pnj, Conf::Corroboree, "PNJ visé : tuer, menotter, relever, désarmer, assommer"),
    p("TASK_STAND_STILL", 0x44C84E0, Forme::Valeur3, Page::Pnj, Conf::Corroboree, "PNJ visé : le faire me suivre / aller quelque part"),
    p("VI_GET_PERSISTENT_CHARACTER", 0x4BD3B00, Forme::Valeur1, Page::Pnj, Conf::Guide, "Faire apparaître un personnage persistant nommé"),
    p("VI_RAISE_PLAYER_WANTED_LEVEL", 0x3E91DB0, Forme::Valeur3, Page::Pnj, Conf::Deduite, "Fixer le niveau de recherche à N étoiles"),
    p("_ENABLE_DISPATCH_LAW_2", 0x3E92890, Forme::Valeur3, Page::Pnj, Conf::Guide, "Police : difficulté, renforts, témoins"),
    p("_FORCE_LAW_ON_LOCAL_PLAYER_IMMEDIATELY", 0x3E83770, Forme::Valeur4, Page::Pnj, Conf::Guide, "Appeler la police sur moi"),
    p("_FORCE_SPAWN_PERSCHAR", 0x4BCA310, Forme::Valeur2, Page::Pnj, Conf::Guide, "Faire apparaître un personnage persistant nommé"),
    p("_GET_IS_BIRD", 0x3C0B0C0, Forme::Valeur2, Page::Pnj, Conf::Guide, "Animaux : sauvage / apprivoisé"),
    p("_GET_TIME_SINCE_LAST_SEEN_BY_LAW", 0x3E87F20, Forme::Valeur4, Page::Pnj, Conf::Guide, "Lire depuis combien de temps la police me cherche"),
    p("_HAS_PLAYER_BEEN_FOUND_BY_LAW_ACTIVE_SEARCH", 0x3E88D40, Forme::Valeur4, Page::Pnj, Conf::Guide, "Lire depuis combien de temps la police me cherche"),
    p("_REVIVE_PERSCHAR", 0x4BD56F0, Forme::Valeur2, Page::Pnj, Conf::Guide, "Faire apparaître un personnage persistant nommé"),
    p("_SET_ANIMAL_IS_WILD", 0x3C05330, Forme::Valeur3, Page::Pnj, Conf::Guide, "Animaux : sauvage / apprivoisé"),
    p("_SET_DISABLE_PLAYER_WANTED_LEVEL", 0x3E91860, Forme::Valeur3, Page::Pnj, Conf::Guide, "Fixer le niveau de recherche à N étoiles"),
    p("_SET_PED_LAW_BEHAVIOUR", 0x3E90CC0, Forme::EntiteV1, Page::Pnj, Conf::Guide, "Police : difficulté, renforts, témoins"),
    p("_SET_PERSCHAR_OUTFIT", 0x4BDAE40, Forme::Valeur2, Page::Pnj, Conf::Guide, "Faire apparaître un personnage persistant nommé"),
    p("BRING_VEHICLE_TO_HALT", 0x4A7F340, Forme::EntiteV4, Page::Vehicule, Conf::Corroboree, "Arrêt d'urgence / frein à main"),
    p("EXPLODE_VEHICLE", 0x4A81600, Forme::EntiteV4, Page::Vehicule, Conf::Corroboree, "Faire exploser mon véhicule"),
    p("GET_CLOSEST_VEHICLE", 0x4A824C0, Forme::EntiteV3, Page::Vehicule, Conf::Corroboree, "Monter dans le véhicule le plus proche"),
    p("GET_DRIVER_OF_VEHICLE", 0x4A82E70, Forme::Entite, Page::Vehicule, Conf::Corroboree, "Éjecter le conducteur / me sortir"),
    p("KNOCK_PED_OFF_VEHICLE", 0x4BF6CB0, Forme::Entite, Page::Vehicule, Conf::Corroboree, "Éjecter le conducteur / me sortir"),
    p("MODIFY_VEHICLE_TOP_SPEED", 0x4A8BE20, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Vitesse maximale du véhicule"),
    p("REMOVE_VEHICLE_WINDOW", 0x4A8D2D0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Vitres : baisser, monter, retirer"),
    p("ROLL_DOWN_WINDOW", 0x4A8DA70, Forme::Valeur3, Page::Vehicule, Conf::Deduite, "Vitres : baisser, monter, retirer"),
    p("ROLL_DOWN_WINDOWS", 0x4A8DAD0, Forme::Valeur2, Page::Vehicule, Conf::Deduite, "Vitres : baisser, monter, retirer"),
    p("ROLL_UP_WINDOW", 0x4A8DB30, Forme::Valeur3, Page::Vehicule, Conf::Deduite, "Vitres : baisser, monter, retirer"),
    p("SET_ALLOW_VEHICLE_EXPLODES_ON_CONTACT", 0x4A8DFF0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Voiture qui ne prend pas feu / n'explose pas"),
    p("SET_BOAT_ANCHOR", 0x4A8E620, Forme::Valeur3, Page::Vehicule, Conf::Corroboree, "Bateau : ancre, ne coule pas"),
    p("SET_BOAT_SINKS_WHEN_WRECKED", 0x4A8E810, Forme::Valeur3, Page::Vehicule, Conf::Corroboree, "Bateau : ancre, ne coule pas"),
    p("SET_DISABLE_VEHICLE_ENGINE_FIRES", 0x4A80870, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Voiture qui ne prend pas feu / n'explose pas"),
    p("SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE", 0x4A808D0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Voiture qui ne prend pas feu / n'explose pas"),
    p("SET_DISABLE_VEHICLE_PETROL_TANK_FIRES", 0x4A80930, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Voiture qui ne prend pas feu / n'explose pas"),
    p("SET_ENTITY_COMPLETELY_DISABLE_COLLISION", 0x3C13540, Forme::EntiteV2, Page::Vehicule, Conf::Corroboree, "Voiture à travers les murs (collision coupée)"),
    p("SET_ENTITY_MAX_SPEED", 0x3C147F0, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Vitesse maximale du véhicule"),
    p("SET_PED_INTO_VEHICLE", 0x4BF8EA0, Forme::EntiteV3, Page::Vehicule, Conf::Corroboree, "Monter dans le véhicule le plus proche"),
    p("SET_SPECIAL_FLIGHT_MODE_RATIO", 0x4A7E2B0, Forme::Valeur3, Page::Vehicule, Conf::Deduite, "Mode vol spécial (ratio)"),
    p("SET_TRAIN_CRUISE_SPEED", 0x4A91610, Forme::Valeur3, Page::Vehicule, Conf::Corroboree, "Train : vitesse, départ, sifflet"),
    p("SET_TRAIN_SPEED", 0x4A916D0, Forme::Valeur3, Page::Vehicule, Conf::Corroboree, "Train : vitesse, départ, sifflet"),
    p("SET_TRAIN_STOPS_FOR_STATIONS", 0x4A91790, Forme::Valeur3, Page::Vehicule, Conf::Corroboree, "Train : vitesse, départ, sifflet"),
    p("SET_VEHICLE_ALARM", 0x4A91BA0, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Phares, feux de route, clignotants, alarme"),
    p("SET_VEHICLE_ALLOW_HOMING_MISSLE_LOCKON", 0x4A91C60, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Missiles ne verrouillent plus mon véhicule"),
    p("SET_VEHICLE_BURNOUT", 0x4A92150, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Cabrer / burnout"),
    p("SET_VEHICLE_CAN_BE_TARGETTED", 0x4A921B0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Missiles ne verrouillent plus mon véhicule"),
    p("SET_VEHICLE_CHEAT_POWER_INCREASE", 0x4A92630, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Puissance moteur x2..x50"),
    p("SET_VEHICLE_DIRT_LEVEL", 0x4A92AA0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Boue / mouillé"),
    p("SET_VEHICLE_DOORS_LOCKED", 0x4A92FE0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Verrouiller / déverrouiller les portes"),
    p("SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS", 0x4A92EF0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Verrouiller / déverrouiller les portes"),
    p("SET_VEHICLE_DOORS_SHUT", 0x4A93040, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Portes : ouvrir, fermer, arracher"),
    p("SET_VEHICLE_DOOR_BROKEN", 0x4A92BC0, Forme::EntiteV2, Page::Vehicule, Conf::Corroboree, "Portes : ouvrir, fermer, arracher"),
    p("SET_VEHICLE_DOOR_CONTROL", 0x4A92C20, Forme::EntiteV3, Page::Vehicule, Conf::Corroboree, "Portes : ouvrir, fermer, arracher"),
    p("SET_VEHICLE_DOOR_OPEN", 0x4A92E20, Forme::EntiteV3, Page::Vehicule, Conf::Corroboree, "Portes : ouvrir, fermer, arracher"),
    p("SET_VEHICLE_DOOR_SHUT", 0x4A92E90, Forme::EntiteV2, Page::Vehicule, Conf::Corroboree, "Portes : ouvrir, fermer, arracher"),
    p("SET_VEHICLE_ENGINE_ON", 0x4A93160, Forme::EntiteV3, Page::Vehicule, Conf::Corroboree, "Allumer / éteindre le moteur, le laisser tourner"),
    p("SET_VEHICLE_EXPLODES_ON_HIGH_EXPLOSION_DAMAGE", 0x4A93240, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Voiture qui ne prend pas feu / n'explose pas"),
    p("SET_VEHICLE_FRICTION_OVERRIDE", 0x4A93420, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Adhérence / dérapage / gravité du véhicule"),
    p("SET_VEHICLE_FULLBEAM", 0x4A93480, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Phares, feux de route, clignotants, alarme"),
    p("SET_VEHICLE_GRAVITY", 0x4A934E0, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Adhérence / dérapage / gravité du véhicule"),
    p("SET_VEHICLE_HANDBRAKE", 0x4A93540, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Arrêt d'urgence / frein à main"),
    p("SET_VEHICLE_HAS_STRONG_AXLES", 0x4A936C0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Adhérence / dérapage / gravité du véhicule"),
    p("SET_VEHICLE_INDICATOR_LIGHTS", 0x4A938A0, Forme::EntiteV2, Page::Vehicule, Conf::Deduite, "Phares, feux de route, clignotants, alarme"),
    p("SET_VEHICLE_INFLUENCES_WANTED_LEVEL", 0x4A93970, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Véhicule qui n'attire pas la police / non volé"),
    p("SET_VEHICLE_INTERIORLIGHT", 0x4A939D0, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Phares, feux de route, clignotants, alarme"),
    p("SET_VEHICLE_IS_CONSIDERED_BY_PLAYER", 0x4A93A30, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Véhicule qui n'attire pas la police / non volé"),
    p("SET_VEHICLE_IS_STOLEN", 0x4A93AF0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Véhicule qui n'attire pas la police / non volé"),
    p("SET_VEHICLE_KEEP_ENGINE_ON_WHEN_ABANDONED", 0x4A93B50, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Allumer / éteindre le moteur, le laisser tourner"),
    p("SET_VEHICLE_LIGHTS", 0x4A93C10, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Phares, feux de route, clignotants, alarme"),
    p("SET_VEHICLE_MAX_SPEED", 0x4A93D30, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Vitesse maximale du véhicule"),
    p("SET_VEHICLE_NOT_STEALABLE_AMBIENTLY", 0x4A93FC0, Forme::EntiteV1, Page::Vehicule, Conf::Corroboree, "Verrouiller / déverrouiller les portes"),
    p("SET_VEHICLE_ON_GROUND_PROPERLY", 0x4A94020, Forme::EntiteV3, Page::Vehicule, Conf::Corroboree, "Remettre sur les roues"),
    p("SET_VEHICLE_TYRE_BURST", 0x4A94C70, Forme::EntiteV3, Page::Vehicule, Conf::Deduite, "Crever / réparer un pneu précis"),
    p("SET_VEHICLE_TYRE_FIXED", 0x4A94CE0, Forme::EntiteV1, Page::Vehicule, Conf::Deduite, "Crever / réparer un pneu précis"),
    p("SET_WHEELIE_ENABLED", 0x4A95440, Forme::Valeur3, Page::Vehicule, Conf::Deduite, "Cabrer / burnout"),
    p("STOP_BRINGING_VEHICLE_TO_HALT", 0x4A958C0, Forme::Entite, Page::Vehicule, Conf::Corroboree, "Arrêt d'urgence / frein à main"),
    p("TASK_LEAVE_ANY_VEHICLE", 0x44C7440, Forme::EntiteV2, Page::Vehicule, Conf::Corroboree, "Éjecter le conducteur / me sortir"),
    p("TASK_VEHICLE_DRIVE_WANDER", 0x44C9430, Forme::EntiteV5, Page::Vehicule, Conf::Corroboree, "Pilote automatique jusqu'au repère"),
    p("TASK_WARP_PED_INTO_VEHICLE", 0x4BFA240, Forme::EntiteV3, Page::Vehicule, Conf::Corroboree, "Monter dans le véhicule le plus proche"),
    p("_SET_TRAIN_LEAVE_STATION", 0x4A962D0, Forme::Valeur2, Page::Vehicule, Conf::Guide, "Train : vitesse, départ, sifflet"),
    p("_SET_VEHICLE_MUD_LEVEL", 0x4A906D0, Forme::EntiteV1, Page::Vehicule, Conf::Guide, "Boue / mouillé"),
    p("_SET_VEHICLE_WET_LEVEL", 0x4A94E90, Forme::EntiteV1, Page::Vehicule, Conf::Guide, "Boue / mouillé"),
    p("_WARP_PED_OUT_OF_VEHICLE", 0x4BFAA50, Forme::Entite, Page::Vehicule, Conf::Guide, "Éjecter le conducteur / me sortir"),
];

#[cfg(test)]
mod tests {
    use super::{Page, Pouvoir, POUVOIRS};
    use crate::ui::essais::interdite;
    use std::collections::HashSet;

    /// Une adresse de la liste noire fait planter le jeu a coup sur. La table
    /// est engendree, donc une regeneration pourrait en faire entrer une.
    #[test]
    fn aucune_adresse_interdite() {
        for p in POUVOIRS {
            assert!(
                interdite(p.rva).is_none(),
                "{} ({:#X}) est sur la liste noire",
                p.nom,
                p.rva
            );
        }
    }

    /// Deux entrees sur la meme adresse, c'est un doublon dans le menu.
    #[test]
    fn pas_de_doublon() {
        let mut vues = HashSet::new();
        for p in POUVOIRS {
            assert!(vues.insert(p.rva), "{} : adresse en double", p.nom);
        }
    }

    /// Une adresse nulle ou absurde veut dire que la generation a rate une
    /// ligne. Le module du jeu fait une centaine de Mo.
    #[test]
    fn les_adresses_tiennent_debout() {
        for p in POUVOIRS {
            assert!(
                p.rva > 0x10_0000 && p.rva < 0x1000_0000,
                "{} : adresse invraisemblable {:#X}",
                p.nom,
                p.rva
            );
        }
    }

    /// Chaque page doit avoir de quoi s'afficher, sinon Billy ouvre une page
    /// vide sans savoir pourquoi.
    #[test]
    fn chaque_page_est_servie() {
        for page in [
            Page::Moi,
            Page::Armes,
            Page::Vehicule,
            Page::Monde,
            Page::Pnj,
            Page::Ecran,
            Page::Divers,
        ] {
            let n = POUVOIRS.iter().filter(|p: &&Pouvoir| p.page == page).count();
            assert!(n > 0, "{} n'a aucune fonction", page.titre());
        }
    }
}
