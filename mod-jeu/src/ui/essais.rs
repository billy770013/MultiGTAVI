//! Les fonctions du jeu que le menu peut essayer telles quelles.
//!
//! Engendré depuis `natives-1794606036.json` (build Xbox 1.0.2.1). On ne garde
//! que celles dont on sait remplir les arguments sans rien deviner : rien du
//! tout, le joueur seul, ou le joueur et une valeur. Les autres demanderaient
//! un modèle, une empreinte de nom ou un personnage précis.
//!
//! Ce ne sont pas des promesses : le niveau de confiance vient de la table et
//! la plupart n'ont jamais été appelées en jeu. C'est le but de la page
//! ESSAIS : celles qui marchent vont se ranger d'elles-mêmes dans la rubrique
//! donnée ici, les autres sont mises de côté.

/// Comment remplir les arguments d'une fonction à essayer.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Forme {
    /// Aucun argument.
    Rien,
    /// Le joueur.
    Joueur,
    /// Le joueur, puis oui ou non.
    JoueurOui,
    /// Le joueur, puis un nombre à virgule.
    JoueurNombre,
    /// Le joueur, puis un entier.
    JoueurEntier,
    /// Oui ou non.
    Oui,
    /// Un nombre à virgule.
    Nombre,
    /// Un entier.
    Entier,
}

impl Forme {
    /// Si la fonction attend une valeur qu'on peut régler.
    #[must_use]
    pub fn reglable(self) -> bool {
        !matches!(self, Forme::Rien | Forme::Joueur)
    }
}

/// La rubrique du menu où une fonction ira se ranger une fois validée.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cat {
    Moi,
    Armes,
    Vehicule,
    Monde,
}

/// Ce que la table des natives déclare savoir d'une fonction.
///
/// C'est un aveu, pas une promesse. Le menu l'affiche pour que personne ne
/// croie qu'un joli nom en majuscules vaut une vérification : sur les 6 829
/// natives de la 1.0.2.1, **62 seulement** sont vérifiées à la main.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conf {
    /// `verified-*` : quelqu'un a lu le code de la fonction. C'est sûr.
    Verifiee,
    /// `corroborated` : deux sources indépendantes disent la même chose.
    Corroboree,
    /// `inferred-*` : déduit du voisinage ou de la signature. À essayer.
    Deduite,
    /// `guide` : un nom repris d'un guide, sans aucune vérification.
    Guide,
    /// `guide-order-conflict` : le nom contredit l'ordre du code. Piège à
    /// appel ignoré en silence.
    Piege,
}

impl Conf {
    /// Ce que Billy lit dans le menu. Majuscules sans accents : la police du
    /// moteur n'a rien d'autre.
    #[must_use]
    pub const fn mot(self) -> &'static str {
        match self {
            Conf::Verifiee => "SURE, CODE LU",
            Conf::Corroboree => "DEUX SOURCES D ACCORD",
            Conf::Deduite => "DEDUITE, A ESSAYER",
            Conf::Guide => "NOM REPRIS, NON VERIFIE",
            Conf::Piege => "PIEGE, NOM EN CONFLIT",
        }
    }
}

/// Le nom, l'adresse dans l'image du jeu, comment l'appeler, où la ranger, et
/// ce qu'on sait d'elle.
pub struct Essai {
    pub nom: &'static str,
    pub rva: u32,
    pub forme: Forme,
    pub cat: Cat,
    pub conf: Conf,
}

const fn e(nom: &'static str, rva: u32, forme: Forme, cat: Cat, conf: Conf) -> Essai {
    Essai { nom, rva, forme, cat, conf }
}

/// Les adresses qu'on n'appelle JAMAIS, quoi qu'il arrive.
///
/// La table des natives 1.0.2.1 contient des fonctions dont le seul travail
/// est de faire planter le jeu : Rockstar les appelle quand un script a trouvé
/// une incohérence qui ne se répare pas. Elles tiennent leur promesse. Comme
/// la page ESSAIS sert justement à appeler des fonctions dont on ne sait pas
/// ce qu'elles font, elle finirait tôt ou tard par tomber dessus.
///
/// Chaque entrée : l'adresse en 1.0.2.1, et son nom tel que la table le donne.
/// Les adresses ne valent que pour **1.0.2.1** ; en ajouter une ici ne coûte
/// rien, l'oublier coûte une partie perdue.
pub const INTERDITES: [(u32, &str); 52] = [
    // Elles font planter le jeu quand un script trouve une incoherence.
    (0x3CC_FB90, "VI_CRASH_NOW_INT"),
    (0x3CC_FBE0, "VI_CRASH_NOW_STRING"),

    // 04/12 : les 50 natives reseau. Aucune native de cet exe ne peut ouvrir
    // ni rejoindre une session (verifie : 0 resultat sur SESSION, JOIN, INVITE,
    // MULTIPLAYER). Mais celles-ci publient une entite, declarent le script
    // utilisable en partie reseau, lisent l'identite du compte, ou ouvrent un
    // menu de signalement. En solo elles n'apportent rien, et elles coutent cher.
    // SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES etait DANS la table des essais, avec
    // un compte de cellules juste : l'appel serait parti pour de bon.
    (0x3CD_A630, "_DECOR_REGISTER_NETWORKED"),
    (0x3E9_2930, "NETWORK_SET_SCRIPT_IS_SAFE_FOR_NETWORK_GAME"),
    (0x44C_C2B0, "OPEN_REPORTUGC_MENU"),
    (0x4BD_B460, "_SET_REMOVE_PED_NETWORKED"),
    (0x4C1_4800, "_0x12B59CE98E74147F"),
    (0x4C1_4960, "NETWORK_CHECK_ACCESS_AND_ALERT_IF_FAIL"),
    (0x4C1_4B60, "NETWORK_GET_LOCAL_HANDLE"),
    (0x4C1_4C60, "_0x3F5312683BF8A426"),
    (0x4C1_4D00, "NETWORK_HANDLE_FROM_FRIEND"),
    (0x4C1_4D40, "NETWORK_HANDLE_FROM_MEMBER_ID"),
    (0x4C1_4DB0, "NETWORK_HANDLE_FROM_PLAYER"),
    (0x4C1_4E00, "_0x16F673F7EF8D8444"),
    (0x4C1_4E70, "NETWORK_HANDLE_FROM_USER_ID"),
    (0x4C1_52B0, "NETWORK_REQUEST_CONTROL_OF_NETWORK_ID"),
    (0x4C1_52F0, "_NETWORK_RESURRECT_LOCAL_PLAYER_2"),
    (0x4C1_5360, "NETWORK_RESURRECT_LOCAL_PLAYER"),
    (0x4C1_53E0, "_0xB156FF787B8057AC"),
    (0x4C1_5430, "_0xB84489C0821288C7"),
    (0x4C1_5470, "NETWORK_SET_SCRIPT_READY_FOR_EVENTS"),
    (0x4C1_54C0, "_0x07B414C1EA578383"),
    (0x4C1_5560, "_0xF790D5CA9BC464E8"),
    (0x4C1_55C0, "_0xB29ADB63B686DF13"),
    (0x4C1_5610, "_0xC0451B94F722C6BE"),
    (0x4C1_5660, "_0xC40F157BEC0A6D03"),
    (0x4C1_56D0, "_0xE0ACE4E7BFA22104"),
    (0x4C1_5730, "_0x075D4E7737AA2C14"),
    (0x4C1_5770, "_0x948D6884F406F344"),
    (0x4C1_57B0, "_0x5A73D8FC1A9CBB6E"),
    (0x4C1_5800, "NETWORK_SPAWN_CONFIG_SET_FLAGS"),
    (0x4C1_5850, "NETWORK_SPAWN_CONFIG_SET_GROUND_TO_ROOT_OFFSET"),
    (0x4C1_58A0, "_0x110CC45544E1373D"),
    (0x4C1_5910, "_0x0434E92F06C192B2"),
    (0x4C1_5960, "_0x9949A125D979426A"),
    (0x4C1_59C0, "_NETWORK_SPAWN_CONFIG_SET_LEVEL_WATER_DEPTH"),
    (0x4C1_5A10, "_0x80B8CBB6ACCA7A53"),
    (0x4C1_5A60, "_0x6C9D7ED984C00D2E"),
    (0x4C1_5AB0, "_0xE7D5CA98441B87C8"),
    (0x4C1_5B00, "_0x2C2F8EDD73C80E8F"),
    (0x4C1_5B50, "NETWORK_SPAWN_CONFIG_SET_TUNING_FLOAT"),
    (0x4C1_5BA0, "_0x086F87AEE620131E"),
    (0x4C1_5BF0, "_0x2B84C7B230DC54A4"),
    (0x4C1_5C50, "_0xF0DFFDE059C1B0FA"),
    (0x4C1_5C90, "_0x865ECCD833FB256E"),
    (0x4C1_5D40, "_0xFCD1F30D09AB4611"),
    (0x4C1_5EC0, "NETWORK_UNREGISTER_NETWORKED_ENTITY"),
    (0x4C1_5F00, "NETWORK_USE_LOGARITHMIC_BLENDING_THIS_FRAME"),
    (0x4C1_6210, "RELEASE_ALL_COMMERCE_ITEM_IMAGES"),
    (0x4C1_6F00, "SET_NETWORK_ID_EXISTS_ON_ALL_MACHINES"),
    (0x4C1_7F00, "NETWORK_TRY_ACCESS_TUNABLE_BOOL_HASH"),
    (0x4C1_8020, "NETWORK_TRY_ACCESS_TUNABLE_INT_HASH"),
];

/// Si cette adresse est sur la liste noire, rend son nom.
///
/// À interroger AVANT un appel engendré depuis une table, jamais après.
#[must_use]
pub const fn interdite(rva: u32) -> Option<&'static str> {
    let mut i = 0;
    while i < INTERDITES.len() {
        if INTERDITES[i].0 == rva {
            return Some(INTERDITES[i].1);
        }
        i += 1;
    }
    None
}

pub const ESSAIS: [Essai; 213] = [
    e("CLEAR_CONVERSATION_HISTORY", 0x4BF2900, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("CLEAR_ENTITY_LAST_DAMAGE_ENTITY", 0x3C063A0, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("CLEAR_FACIAL_IDLE_ANIM_OVERRIDE", 0x4BC79F0, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("CLEAR_FOCUS", 0x445C750, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("CLEAR_HD_AREA", 0x445CE50, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("CLEAR_OVERRIDE_WEATHER", 0x3E830B0, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("CLEAR_PED_BLOOD_DAMAGE", 0x4BC7CA0, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("CLEAR_PED_BLOOD_DAMAGE_BY_ZONE", 0x4BC7C20, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("CLEAR_PED_ENV_DIRT", 0x4BC7E70, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("CLEAR_PED_LAST_WEAPON_DAMAGE", 0x4A7FBD0, Forme::Joueur, Cat::Armes, Conf::Corroboree),
    e("CLEAR_PED_SECONDARY_TASK", 0x44BD4D0, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("CLEAR_PED_WETNESS", 0x4BC8650, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("CLEAR_PLAYER_WANTED_LEVEL", 0x3E83400, Forme::Joueur, Cat::Moi, Conf::Verifiee),
    e("CLEAR_ROOM_FOR_ENTITY", 0x3E83270, Forme::Joueur, Cat::Monde, Conf::Corroboree),
    e("CLEAR_TIMECYCLE_MODIFIER", 0x3C066F0, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("CLEAR_WEATHER_TYPE_PERSIST", 0x3E83470, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("FREEZE_ENTITY_POSITION", 0x3C08A00, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("REMOVE_ALL_SHOCKING_EVENTS", 0x3C10A40, Forme::Oui, Cat::Monde, Conf::Corroboree),
    e("REMOVE_ANIM_DICT", 0x4469C50, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("REMOVE_CLIP_SET", 0x4469CA0, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("REMOVE_COVER_POINT", 0x44C20D0, Forme::Entier, Cat::Moi, Conf::Corroboree),
    e("REMOVE_DECAL", 0x3C10C00, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("REMOVE_DECALS_FROM_OBJECT", 0x3C10C50, Forme::Joueur, Cat::Monde, Conf::Corroboree),
    e("REMOVE_DISPATCH_SPAWN_BLOCKING_AREA", 0x3E8EFB0, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("REMOVE_ENTITY_FROM_AUDIO_MIX_GROUP", 0x4BF7D50, Forme::JoueurNombre, Cat::Monde, Conf::Corroboree),
    e("REMOVE_GROUP", 0x4BD3F00, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("REMOVE_PED_DEFENSIVE_AREA", 0x3CD5DF0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("REMOVE_PED_FROM_GROUP", 0x4BD43F0, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("REMOVE_PICKUP", 0x4C16310, Forme::Joueur, Cat::Monde, Conf::Corroboree),
    e("REMOVE_SCENARIO_BLOCKING_AREAS", 0x4460F20, Forme::Rien, Cat::Moi, Conf::Corroboree),
    e("REMOVE_SHOCKING_EVENT", 0x3C11630, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("REMOVE_SHOCKING_EVENT_SPAWN_BLOCKING_AREAS", 0x3C115F0, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("REMOVE_VEHICLE_ASSET", 0x4A8D110, Forme::Entier, Cat::Vehicule, Conf::Corroboree),
    e("REMOVE_VEHICLE_WINDOW", 0x4A8D2D0, Forme::JoueurEntier, Cat::Vehicule, Conf::Corroboree),
    e("REMOVE_WAYPOINT_RECORDING", 0x4A8D380, Forme::Entier, Cat::Moi, Conf::Corroboree),
    e("RESET_AI_MELEE_WEAPON_DAMAGE_MODIFIER", 0x4BDD150, Forme::Rien, Cat::Moi, Conf::Corroboree),
    e("RESET_ENTITY_ALPHA", 0x3C11D20, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("RESET_PARTICLE_FX_OVERRIDE", 0x3C11E80, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("RESET_PED_LAST_VEHICLE", 0x4BF8190, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("RESET_PLAYER_ARREST_STATE", 0x3E8F900, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("RESET_PLAYER_INPUT_GAIT", 0x4505C00, Forme::Entier, Cat::Moi, Conf::Corroboree),
    e("RESET_VEHICLE_STUCK_TIMER", 0x4A8D900, Forme::JoueurEntier, Cat::Vehicule, Conf::Corroboree),
    e("RESET_WANTED_LEVEL_DIFFICULTY", 0x3E8FBD0, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("SET_ACTIVATE_OBJECT_PHYSICS_AS_SOON_AS_IT_IS_UNFROZEN", 0x4C16A20, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_AI_MELEE_WEAPON_DAMAGE_MODIFIER", 0x4BDD200, Forme::Nombre, Cat::Moi, Conf::Corroboree),
    e("SET_ALLOW_ANY_WEAPON_DROP", 0x4A8DF90, Forme::JoueurOui, Cat::Armes, Conf::Corroboree),
    e("SET_ALLOW_VEHICLE_EXPLODES_ON_CONTACT", 0x4A8DFF0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_ALL_NEUTRAL_RANDOM_PEDS_FLEE_THIS_FRAME", 0x3E8FE80, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("SET_ALL_RANDOM_PEDS_FLEE_THIS_FRAME", 0x3E90040, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("SET_ALL_VEHICLE_GENERATORS_ACTIVE", 0x4A8DF50, Forme::Rien, Cat::Vehicule, Conf::Corroboree),
    e("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS", 0x4BD5CB0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_BLOCKING_OF_NON_TEMPORARY_EVENTS_FOR_AMBIENT_PEDS_THIS_FRAME", 0x4BD5C60, Forme::Oui, Cat::Moi, Conf::Corroboree),
    e("SET_BOAT_ANCHOR", 0x4A8E620, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_BOAT_DISABLE_AVOIDANCE", 0x4A8E680, Forme::JoueurOui, Cat::Vehicule, Conf::Deduite),
    e("SET_BOAT_LOW_LOD_ANCHOR_DISTANCE", 0x4A8E740, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_BOAT_SINKS_WHEN_WRECKED", 0x4A8E810, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_CAN_ADJUST_GROUND_CLEARANCE", 0x4A8E8C0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_CAN_AUTO_VAULT_ON_ENTITY", 0x3C12930, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_CAN_CLIMB_ON_ENTITY", 0x3C129F0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_CORPSE_RAGDOLL_FRICTION", 0x4BD5ED0, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_CREATE_RANDOM_COPS", 0x4BD5F60, Forme::Oui, Cat::Moi, Conf::Corroboree),
    e("SET_DECISION_MAKER_TO_DEFAULT", 0x3C12D40, Forme::Joueur, Cat::Monde, Conf::Corroboree),
    e("SET_DISABLE_BREAKING", 0x450B820, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_DISABLE_FRAG_DAMAGE", 0x450B880, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_DISABLE_RANDOM_TRAINS_THIS_FRAME", 0x4A8EFB0, Forme::Oui, Cat::Vehicule, Conf::Corroboree),
    e("SET_DISABLE_SUPERDUMMY", 0x4A8EFF0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_DISABLE_VEHICLE_ENGINE_FIRES", 0x4A80870, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_DISABLE_VEHICLE_PETROL_TANK_DAMAGE", 0x4A808D0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_DISABLE_VEHICLE_PETROL_TANK_FIRES", 0x4A80930, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_DONT_ALLOW_PLAYER_TO_ENTER_VEHICLE_IF_LOCKED_FOR_PLAYER", 0x4A8F050, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_DRIVER_ABILITY", 0x4BD6770, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_DRIVER_AGGRESSIVENESS", 0x4BD6800, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_DRIVER_RACING_MODIFIER", 0x4BD6890, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_DRIVE_TASK_CRUISE_SPEED", 0x44C2D50, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_DRIVE_TASK_MAX_CRUISE_SPEED", 0x44C2E30, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_ENABLE_BOUND_ANKLES", 0x4BD69B0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENABLE_VEHICLE_SLIPSTREAMING", 0x4A8F420, Forme::Oui, Cat::Vehicule, Conf::Corroboree),
    e("SET_ENTITY_CAN_BE_DAMAGED", 0x3C13310, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_CAN_BE_TARGETED_WITHOUT_LOS", 0x3C13370, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_DYNAMIC", 0x3C138E0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_HAS_GRAVITY", 0x3C13B20, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_HEADING", 0x3C13B80, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_INVINCIBLE", 0x3C14370, Forme::JoueurOui, Cat::Moi, Conf::Verifiee),
    e("SET_ENTITY_IS_TARGET_PRIORITY", 0x3C14430, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_LOAD_COLLISION_FLAG", 0x3C14600, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_LOD_DIST", 0x3C14660, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_MAX_HEALTH", 0x3C14790, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_NOWEAPONDECALS", 0x3C148C0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_ONLY_DAMAGED_BY_PLAYER", 0x3C14980, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_SHOULD_FREEZE_WAITING_ON_COLLISION", 0x3C14D70, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_ENTITY_VISIBLE", 0x3C14F80, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_EVERYONE_IGNORE_PLAYER", 0x3E90490, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_FOCUS_ENTITY", 0x446A1C0, Forme::Joueur, Cat::Monde, Conf::Corroboree),
    e("SET_FORCE_VEHICLE_ENGINE_DAMAGE_BY_BULLET", 0x4A8F7F0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_GAMEPLAY_CAM_SHAKE_AMPLITUDE", 0x3CD74B0, Forme::Nombre, Cat::Monde, Conf::Corroboree),
    e("SET_GAME_PAUSED", 0x3E906E0, Forme::Oui, Cat::Monde, Conf::Corroboree),
    e("SET_GROUP_FORMATION", 0x4BD7040, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_GROUP_SEPARATION_RANGE", 0x4BD70A0, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_HORN_ENABLED", 0x4BF8AE0, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_IS_SCRIPTED_SPEECH_DISABLED", 0x4BF8C90, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_MAX_WANTED_LEVEL", 0x3E90B70, Forme::Entier, Cat::Moi, Conf::Verifiee),
    e("SET_NO_LOADING_SCREEN", 0x4460930, Forme::Oui, Cat::Monde, Conf::Corroboree),
    e("SET_OBJECT_ALLOW_LOW_LOD_BUOYANCY", 0x4C16F40, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_OBJECT_FORCE_VEHICLES_TO_AVOID", 0x4C17250, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_OBJECT_TAKES_DAMAGE_FROM_COLLIDING_WITH_BUILDINGS", 0x4C17A70, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_OBJECT_TARGETTABLE", 0x4C17690, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_OBJECT_TINT_INDEX", 0x4C176F0, Forme::JoueurEntier, Cat::Monde, Conf::Corroboree),
    e("SET_PARKED_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", 0x4A908C0, Forme::Nombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_PARTICLE_FX_NON_LOOPED_ALPHA", 0x3C16870, Forme::Nombre, Cat::Monde, Conf::Corroboree),
    e("SET_PED_ACCURACY", 0x4BD78E0, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_ARM_IK", 0x4BD7EF0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_BE_KNOCKED_OFF_VEHICLE", 0x4BF8DA0, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_BE_TARGETED_WHEN_INJURED", 0x4BD80F0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_HEAD_IK", 0x4BD8170, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_PLAY_AMBIENT_ANIMS", 0x4BD81F0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_PLAY_AMBIENT_BASE_ANIMS", 0x4BD8250, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_RAGDOLL", 0x4BD83B0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_RAGDOLL_FROM_PLAYER_IMPACT", 0x4BD8330, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_CAN_USE_AUTO_CONVERSATION_LOOKAT", 0x4BD84A0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_COMBAT_ABILITY", 0x3CD79C0, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_COMBAT_MOVEMENT", 0x3CD7CC0, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_COMBAT_RANGE", 0x3CD7D40, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_DESIRED_HEADING", 0x4BD89B0, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_PED_DESIRED_MOVE_BLEND_RATIO", 0x44C3900, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_PED_GRAVITY", 0x4BD8F40, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_GROUP_MEMBER_PASSENGER_INDEX", 0x4BF8E20, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_INFINITE_AMMO_CLIP", 0x4A90C30, Forme::JoueurOui, Cat::Armes, Conf::Corroboree),
    e("SET_PED_IS_IGNORED_BY_AUTO_OPEN_DOORS", 0x4BD9360, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_KEEP_TASK", 0x4BD95E0, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_LEG_IK_MODE", 0x4BD9740, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_MAX_HEALTH", 0x4BD9830, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_MAX_TIME_IN_WATER", 0x4BD99C0, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_PED_MAX_TIME_UNDERWATER", 0x4BD9A50, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_PED_MONEY", 0x4BDA140, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_MOVE_RATE_OVERRIDE", 0x4BD6370, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_PED_OFF_TRANSPORT_SEAT", 0x4BF8F90, Forme::JoueurEntier, Cat::Monde, Conf::Corroboree),
    e("SET_PED_PLAYS_HEAD_ON_HORN_ANIM_WHEN_DIES_IN_VEHICLE", 0x4BDA400, Forme::JoueurOui, Cat::Moi, Conf::Corroboree),
    e("SET_PED_SHOOT_RATE", 0x3CD84D0, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_SHOULD_PLAY_IMMEDIATE_SCENARIO_EXIT", 0x4462480, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("SET_PED_SHOULD_PLAY_NORMAL_SCENARIO_EXIT", 0x44624F0, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("SET_PED_SWEAT", 0x4BDA790, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_PED_TARGET_LOSS_RESPONSE", 0x3CD8610, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_PED_WETNESS_ENABLED_THIS_FRAME", 0x4BDAB50, Forme::Joueur, Cat::Moi, Conf::Corroboree),
    e("SET_PED_WETNESS_HEIGHT", 0x4BDAC40, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_PICKUP_NOT_LOOTABLE", 0x4C17930, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_POLICE_IGNORE_PLAYER", 0x3E90FF0, Forme::JoueurOui, Cat::Moi, Conf::Deduite),
    e("SET_RAGDOLL_BLOCKING_FLAGS", 0x4BDB3B0, Forme::JoueurEntier, Cat::Moi, Conf::Corroboree),
    e("SET_RAIN", 0x3E913F0, Forme::Nombre, Cat::Monde, Conf::Corroboree),
    e("SET_RANDOM_BOATS", 0x4A90F30, Forme::Oui, Cat::Vehicule, Conf::Corroboree),
    e("SET_RANDOM_TRAINS", 0x4A90F80, Forme::Oui, Cat::Vehicule, Conf::Corroboree),
    e("SET_RANDOM_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", 0x4A90FD0, Forme::Nombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_SCENARIO_PED_DENSITY_MULTIPLIER_THIS_FRAME", 0x4BDB5E0, Forme::Nombre, Cat::Moi, Conf::Corroboree),
    e("SET_SCRIPT_GFX_DRAW_ORDER", 0x3C15F20, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("SET_SIREN_WITH_NO_DRIVER", 0x4BF9430, Forme::JoueurOui, Cat::Monde, Conf::Corroboree),
    e("SET_TASK_VEHICLE_CHASE_IDEAL_PURSUIT_DISTANCE", 0x44C3DC0, Forme::JoueurNombre, Cat::Moi, Conf::Corroboree),
    e("SET_TEXT_RENDER_ID", 0x44C3F40, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("SET_THIS_SCRIPT_CAN_BE_PAUSED", 0x3E82970, Forme::Oui, Cat::Monde, Conf::Corroboree),
    e("SET_THIS_THREAD_PRIORITY", 0x3DDF2C0, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("SET_TIMECYCLE_MODIFIER_STRENGTH", 0x3C16580, Forme::Nombre, Cat::Monde, Conf::Corroboree),
    e("SET_TIME_SCALE", 0x3E91720, Forme::Nombre, Cat::Monde, Conf::Corroboree),
    e("SET_TRAIN_CRUISE_SPEED", 0x4A91610, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_TRAIN_SPEED", 0x4A916D0, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_TRAIN_STOPS_FOR_STATIONS", 0x4A91790, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_TRANSITION_OUT_OF_TIMECYCLE_MODIFIER", 0x3C167D0, Forme::Nombre, Cat::Monde, Conf::Corroboree),
    e("SET_VEHICLE_AI_CAN_USE_EXCLUSIVE_SEATS", 0x4A919C0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_ALLOW_HOMING_MISSLE_LOCKON", 0x4A91C60, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_BODY_HEALTH", 0x4A91FD0, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_CAN_BE_TARGETTED", 0x4A921B0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_CAN_BE_USED_BY_FLEEING_PEDS", 0x4A92210, Forme::JoueurOui, Cat::Vehicule, Conf::Deduite),
    e("SET_VEHICLE_CAN_BE_VISIBLY_DAMAGED", 0x4A92270, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_CAN_BREAK", 0x4A922D0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_DENSITY_MULTIPLIER_THIS_FRAME", 0x4A92990, Forme::Nombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_DIRT_LEVEL", 0x4A92AA0, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_DOORS_LOCKED", 0x4A92FE0, Forme::JoueurEntier, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_DOORS_LOCKED_FOR_ALL_PLAYERS", 0x4A92EF0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_DOORS_SHUT", 0x4A93040, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_ENGINE_CAN_DEGRADE", 0x4A930A0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_ENGINE_HEALTH", 0x4A93100, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_EXPLODES_ON_HIGH_EXPLOSION_DAMAGE", 0x4A93240, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_FIXED", 0x4A93300, Forme::Joueur, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_FRICTION_OVERRIDE", 0x4A93420, Forme::JoueurNombre, Cat::Vehicule, Conf::Deduite),
    e("SET_VEHICLE_HANDBRAKE", 0x4A93540, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_HAS_BEEN_OWNED_BY_PLAYER", 0x4A935A0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_HAS_MUTED_SIRENS", 0x4A93600, Forme::JoueurOui, Cat::Vehicule, Conf::Deduite),
    e("SET_VEHICLE_HAS_STRONG_AXLES", 0x4A936C0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_HAS_UNBREAKABLE_LIGHTS", 0x4A93720, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_INFLUENCES_WANTED_LEVEL", 0x4A93970, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_INTERIORLIGHT", 0x4A939D0, Forme::JoueurOui, Cat::Vehicule, Conf::Deduite),
    e("SET_VEHICLE_IS_CONSIDERED_BY_PLAYER", 0x4A93A30, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_IS_RACING", 0x4A93A90, Forme::JoueurOui, Cat::Vehicule, Conf::Deduite),
    e("SET_VEHICLE_IS_STOLEN", 0x4A93AF0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_KEEP_ENGINE_ON_WHEN_ABANDONED", 0x4A93B50, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_LIGHTS", 0x4A93C10, Forme::JoueurEntier, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_LIMIT_SPEED_WHEN_PLAYER_INACTIVE", 0x4A93C70, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_LOD_MULTIPLIER", 0x4A93CD0, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_NOT_STEALABLE_AMBIENTLY", 0x4A93FC0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_PETROL_TANK_HEALTH", 0x4A94170, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_STAYS_FROZEN_WHEN_CLEANED_UP", 0x4A948A0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_STEER_BIAS", 0x4A94900, Forme::JoueurNombre, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_STOP_INSTANTLY_WHEN_PLAYER_INACTIVE", 0x4A94960, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_STRONG", 0x4A949C0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_TYRES_CAN_BURST", 0x4A94D40, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_UNDRIVEABLE", 0x4A94DA0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_WHEELS_CAN_BREAK", 0x4A94F50, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_VEHICLE_WHEELS_CAN_BREAK_OFF_WHEN_BLOW_UP", 0x4A94EF0, Forme::JoueurOui, Cat::Vehicule, Conf::Corroboree),
    e("SET_WAYPOINT_OFF", 0x44C4050, Forme::Rien, Cat::Monde, Conf::Corroboree),
    e("SET_WIND_SPEED", 0x3E921A0, Forme::Nombre, Cat::Monde, Conf::Corroboree),
    e("STOP_BRINGING_VEHICLE_TO_HALT", 0x4A958C0, Forme::Joueur, Cat::Vehicule, Conf::Corroboree),
    e("STOP_CAM_POINTING", 0x3CD9240, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("STOP_CONTROL_SHAKE", 0x4BDC380, Forme::Entier, Cat::Monde, Conf::Corroboree),
    e("STOP_CURRENT_PLAYING_SPEECH", 0x4BF9AF0, Forme::JoueurEntier, Cat::Monde, Conf::Corroboree),
    e("STOP_GAMEPLAY_CAM_SHAKING", 0x3CD9380, Forme::Oui, Cat::Monde, Conf::Corroboree),
    e("STOP_PLAYER_TELEPORT", 0x45093D0, Forme::Rien, Cat::Moi, Conf::Corroboree),
];

#[cfg(test)]
mod tests {
    use super::*;

    /// Les adresses sont dans l'image du jeu, et les noms n'emploient que des
    /// lettres que la police du moteur connaît.
    #[test]
    fn la_table_est_saine() {
        assert!(ESSAIS.len() > 100, "la table a l'air tronquee : {}", ESSAIS.len());
        for essai in &ESSAIS {
            assert!(essai.rva > 0x1000, "{} : adresse douteuse", essai.nom);
            assert!(essai.rva < 0x0B00_0000, "{} : adresse hors image", essai.nom);
            assert!(
                essai.nom.bytes().all(|b| b.is_ascii_uppercase() || b == b'_' || b.is_ascii_digit()),
                "{} : la police n'a que des majuscules",
                essai.nom
            );
        }
    }

    /// Aucune n'apparaît deux fois.
    #[test]
    fn aucun_doublon() {
        let mut noms: Vec<&str> = ESSAIS.iter().map(|e| e.nom).collect();
        noms.sort_unstable();
        let avant = noms.len();
        noms.dedup();
        assert_eq!(noms.len(), avant);
    }

    /// Aucune fonction de la liste noire n'a pu se glisser dans la table.
    ///
    /// C'est le garde-fou de la mission 24 : la table est engendrée depuis le
    /// fichier des natives, donc une régénération pourrait très bien y faire
    /// entrer `VI_CRASH_NOW_*`. Ce test fait échouer la compilation des tests
    /// avant que Billy n'appuie sur le bouton.
    #[test]
    fn aucune_interdite_dans_la_table() {
        for essai in &ESSAIS {
            assert!(
                interdite(essai.rva).is_none(),
                "{} ({:#X}) est sur la liste noire : elle fait planter le jeu expres",
                essai.nom,
                essai.rva
            );
        }
        // Et la liste noire elle-même reste cohérente.
        assert_eq!(interdite(0x3CC_FB90), Some("VI_CRASH_NOW_INT"));
        assert_eq!(interdite(0x3C1_4370), None, "SET_ENTITY_INVINCIBLE doit rester permise");
    }

    /// Aucune fonction de la table n'est un piège ni un simple nom de guide.
    ///
    /// La table a été filtrée à la génération : c'est ce test qui dit que le
    /// filtre a tenu. Si une régénération y laissait entrer une `guide`, le
    /// menu l'afficherait honnêtement, mais autant ne pas l'y mettre.
    #[test]
    fn la_table_ne_garde_que_le_solide() {
        for essai in &ESSAIS {
            assert!(
                matches!(essai.conf, Conf::Verifiee | Conf::Corroboree | Conf::Deduite),
                "{} est {:?} : elle n'a rien a faire dans les essais",
                essai.nom,
                essai.conf
            );
            assert!(!essai.conf.mot().is_empty());
        }
    }

    /// Chaque rubrique reçoit au moins une fonction : sinon un onglet du menu
    /// resterait vide pour toujours.
    #[test]
    fn chaque_rubrique_est_servie() {
        for cat in [Cat::Moi, Cat::Armes, Cat::Vehicule, Cat::Monde] {
            assert!(ESSAIS.iter().any(|e| e.cat == cat), "{cat:?} n'a aucune fonction");
        }
    }
}
