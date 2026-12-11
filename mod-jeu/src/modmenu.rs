//! Le menu de triche (F10), côté jeu.
//!
//! Ce module appelle les *natives* de GTA 6 : les fonctions que les scripts du
//! jeu utilisent eux-mêmes pour soigner, téléporter ou rendre invincible. C'est
//! la seule façon qui tienne. Écrire directement dans la mémoire du joueur ne
//! marche pas : le moteur réécrit ces valeurs à chaque image, et l'écriture est
//! annulée avant d'avoir servi.
//!
//! Trois règles, apprises à la dure et vérifiées dans le binaire :
//!
//! 1. **Une native ne s'appelle que depuis un fil de script du jeu.** Les
//!    scripts tournent sur les fils de travail du moteur, et presque tous
//!    appellent `PLAYER_PED_ID` à chaque image. On se greffe donc sur cette
//!    fonction-là : quand elle s'exécute, on est au bon endroit.
//!
//! 2. **Beaucoup de drapeaux (invincible, invisible, figé) appartiennent au
//!    script qui les a posés.** Un drapeau posé depuis un fil ne peut être
//!    retiré que depuis ce même fil. On élit donc un fil au démarrage et on ne
//!    travaille que depuis celui-là, sinon on reste invincible pour toujours.
//!
//! 3. **Les arguments sont des cellules de 8 octets.** Un personnage occupe
//!    DEUX cellules (c'est une référence de 16 octets, pas un numéro), et une
//!    position aussi (x et y empaquetés dans la première, z dans la seconde).
//!    `argc` compte les cellules, pas les arguments.
//!
//! Adresses relevées sur le build Xbox 1.0.2.1 (`game_scarlett_master.exe`,
//! horodatage PE 1794606036). Voir la mémoire `gta6-natives-1021`.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{SystemTime, UNIX_EPOCH};
use std::sync::atomic::Ordering::{Acquire, Relaxed, Release};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, AtomicUsize};

use crate::portefeuille;
use crate::vspawn;
use crate::multiplayer;

use crate::callhook::{self, Regs};
use crate::ui;

// ---------------------------------------------------------------------------
// Les adresses (RVA : à ajouter à la base de l'image du jeu)
// ---------------------------------------------------------------------------

/// `PLAYER_PED_ID` : notre point de greffe. Les scripts l'appellent sans arrêt.
const PLAYER_PED_ID: usize = 0x0450_4480;
/// Ses 7 premiers octets : `push rsi; push rdi; push rbx; sub rsp, 0x30`.
/// Des instructions entières, indépendantes de l'adresse : greffables.
const PLAYER_PED_ID_PROLOGUE: [u8; 7] = [0x56, 0x57, 0x53, 0x48, 0x83, 0xEC, 0x30];

const GET_ID_OF_THIS_THREAD: usize = 0x0446_8FF0;
const GET_FRAME_COUNT: usize = 0x03E8_5700;

const GET_ENTITY_COORDS: usize = 0x03C0_9D00;
const SET_ENTITY_COORDS: usize = 0x03C1_3760;
/// `SET_ENTITY_CAN_BE_DAMAGED` — relevé dans la table 1.0.2.1 (corroboré).
const SET_ENTITY_CAN_BE_DAMAGED: usize = 0x3C13310;
/// `SET_BLOCKING_OF_NON_TEMPORARY_EVENTS` — le PNJ ignore ce qui l'entoure.
const SET_BLOCKING_OF_NON_TEMPORARY_EVENTS: usize = 0x4BD5CB0;
/// `DELETE_PED` — pour ranger un fantôme quand son joueur s'en va.
const DELETE_PED: usize = 0x4BC9280;
/// Donne au PNJ une vraie tâche de marche vers la position du joueur distant.
const TASK_GO_STRAIGHT_TO_COORD: usize = 0x044C_5BE0;
const IS_PED_WALKING: usize = 0x44C09C0;
const SET_ENTITY_COORDS_NO_OFFSET: usize = 0x03C1_36D0;
const GET_ENTITY_HEADING: usize = 0x03C0_9ED0;
// 10/12 super-pouvoirs (table 1.0.2.1, « corroborated »)
const IS_PED_JUMPING: usize = 0x04BD_0EA0;
const TASK_VEHICLE_DRIVE_TO_COORD: usize = 0x044C_9120;
const HAS_ENTITY_BEEN_DAMAGED_BY_ANY_PED: usize = 0x03C0_D050;
const GET_PED_SOURCE_OF_DEATH: usize = 0x04BC_D860;
const IS_PED_SHOOTING: usize = 0x04BD_1930;
const IS_ENTITY_UPSIDEDOWN: usize = 0x03C0_E6F0;

// --- Les « vitales » du personnage (mission 21/59, posé le 04/12) ---------
//
// GTA 6 a, à côté de la santé, un jeu de jauges indexées que la table nomme
// « vitales ». Deux outils indépendants bouclent dessus de 0 à 5 : oakboat
// les appelle « armure par partie du corps », vicehook les appelle « vitals »
// et les remplit en même temps que la santé. **Personne n'a prouvé laquelle
// des deux lectures est la bonne.**
//
// Les quatre sont `verified-descriptive` dans notre table, donc sûres à
// appeler. Ce qui n'est pas sûr, c'est ce que l'index VEUT DIRE : c'est pour
// ça que le menu n'offre pour l'instant qu'une LECTURE.
//
// Attention à l'ordre du SET : entité, puis la VALEUR, puis l'INDEX. Dans
// cet ordre-là, et pas l'inverse, sinon le jeu ignore l'appel en silence.
const VI_GET_PED_VITAL: usize = 0x04BC_B960;
const VI_GET_PED_VITAL_MAX: usize = 0x04BC_D1B0;
const VI_IS_PED_USABLE: usize = 0x04BC_FBB0;

// --- Le téléport propre (mission 33/34, posé le 04/12) --------------------
//
// `SET_ENTITY_COORDS` seul dépose Billy avant que le décor soit arrivé : il
// traverse le sol et tombe sous la carte. Le menu contournait ça en le
// lâchant de 300 m de haut. Ces cinq fonctions font la chose dans l'ordre :
// on dit au moteur de REGARDER là-bas, on demande la collision, on attend
// qu'elle soit chargée, on demande la hauteur du sol, puis on pose.
//
// Les cinq sont « corroborated » dans la table 1.0.2.1, pas « verified ».
// Adresses relevées dans `natives-1794606036.json`, valables pour 1.0.2.1
// et pour elle seule.
const SET_FOCUS_POS_AND_VEL: usize = 0x0446_A220;
const REQUEST_ADDITIONAL_COLLISION_AT_COORD: usize = 0x0445_C680;
const HAS_COLLISION_LOADED_AROUND_POSITION: usize = 0x03C0_CEC0;
const CLEAR_FOCUS: usize = 0x0445_C750;
const GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD: usize = 0x03E8_5910;

const GET_ENTITY_HEALTH: usize = 0x03C0_9F50;
const SET_ENTITY_HEALTH: usize = 0x03C1_3BE0;
const GET_PED_MAX_HEALTH: usize = 0x04BC_D2C0;
const DOES_ENTITY_EXIST: usize = 0x03C0_7510;
const IS_ENTITY_A_PED: usize = 0x03C0_D880;
const GET_ENTITY_PLAYER_IS_FREE_AIMING_AT: usize = 0x044F_F1E0;
const GET_PED_GROUP_INDEX: usize = 0x04BC_C890;
const CREATE_GROUP: usize = 0x04BC_8C20;
const SET_PED_AS_GROUP_LEADER: usize = 0x04BD_7AF0;
const SET_PED_AS_GROUP_MEMBER: usize = 0x04BD_7B80;
const REMOVE_PED_FROM_GROUP: usize = 0x04BD_43F0;
const REMOVE_GROUP: usize = 0x04BD_3F00;
const SET_PED_CAN_TELEPORT_TO_GROUP_LEADER: usize = 0x04BD_8430;
const SET_PED_KEEP_TASK: usize = 0x04BD_95E0;
const TASK_STAND_STILL: usize = 0x044C_84E0;
const TASK_COMBAT_PED: usize = 0x044C_4990;
const CLEAR_PED_TASKS: usize = 0x044B_D630;
const HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY: usize = 0x03C0_D1A0;
const CLEAR_ENTITY_LAST_DAMAGE_ENTITY: usize = 0x03C0_63A0;
const GET_PED_CONFIG_FLAG: usize = 0x04BC_C150;
const SET_PED_CONFIG_FLAG: usize = 0x04BD_8670;
const IS_PED_IN_MELEE_COMBAT: usize = 0x04BD_0AF0;
const GET_PED_RELATIONSHIP_GROUP_HASH: usize = 0x04BC_D6A0;
const SET_PED_RELATIONSHIP_GROUP_HASH: usize = 0x04BD_A5D0;
const GET_RELATIONSHIP_BETWEEN_PEDS: usize = 0x04BC_E450;
const HATES_PLAYER_GROUP: u32 = 0x84DC_FAAD;
const TASK_COMBAT_HATED_TARGETS: usize = 0x044C_4890;
const GET_PLAYER_WANTED_LEVEL: usize = 0x03E8_85A0;
const HAS_PED_GOT_WEAPON: usize = 0x04A8_81D0;
// Repère de carte attaché au PNJ (NativeDB 1.0.2.1, 8 cellules).
const BLIP_ADD_FOR_ENTITY: usize = 0x044B_C040;
const BLIP_ADD_FOR_COORDS: usize = 0x044B_BFE0;
const DOES_BLIP_EXIST: usize = 0x044B_DB20;
const REMOVE_BLIP: usize = 0x044C_2080;
const SET_BLIP_COORDS: usize = 0x044C_28C0;
const SET_BLIP_SPRITE: usize = 0x044C_29C0;
static COMPAGNON_BLIP: AtomicI64 = AtomicI64::new(0);
/// Lire l'argent liquide d'un ped. 2 cellules : l'entite seule.
const GET_PED_MONEY: usize = 0x04BC_D440;
/// Poser l'argent liquide d'un ped. 3 cellules : l'entite (2) + le montant.
const SET_PED_MONEY: usize = 0x04BD_A140;
const SET_ENTITY_INVINCIBLE: usize = 0x03C1_4370;

const SET_ENTITY_VISIBLE: usize = 0x03C1_4F80;
/// Tourner une entite (3 cellules : entite + cap en degres).
const SET_ENTITY_HEADING: usize = 0x03C1_3B80;
/// Marquer une entite comme « de mission » : le jeu arrete de la decharger.
const SET_ENTITY_AS_MISSION_ENTITY: usize = 0x03C1_2F00;
/// Ce modele est-il bien un personnage ?
const IS_MODEL_A_PED: usize = 0x0446_04E0;
/// La rotation de la camera de jeu (1 cellule : l'ordre des axes).
const GET_GAMEPLAY_CAM_ROT: usize = 0x03CD_1FC0;
const GET_GAMEPLAY_CAM_COORD: usize = 0x03CD_1E40;
/// La rotation de la camera VRAIMENT affichee : notre secours.
const GET_FINAL_RENDERED_CAM_ROT: usize = 0x03CD_3090;
/// Rendre une entite semi-transparente (4 cellules).
const SET_ENTITY_ALPHA: usize = 0x03C1_2E30;
/// Remettre l'opacite normale (2 cellules).
const RESET_ENTITY_ALPHA: usize = 0x03C1_1D20;
const FREEZE_ENTITY_POSITION: usize = 0x03C0_8A00;
const SET_PED_MOVE_RATE_OVERRIDE: usize = 0x04BD_6370;
const SET_PED_MAX_TIME_UNDERWATER: usize = 0x04BD_9A50;
const SET_POLICE_IGNORE_PLAYER: usize = 0x03E9_0FF0;
const SET_EVERYONE_IGNORE_PLAYER: usize = 0x03E9_0490;
const CLEAR_PLAYER_WANTED_LEVEL: usize = 0x03E8_3400;
const SET_MAX_WANTED_LEVEL: usize = 0x03E9_0B70;

const SET_ENTITY_PROOFS: usize = 0x03C1_4AC0;
const SET_PED_CAN_RAGDOLL: usize = 0x04BD_83B0;
const CLEAR_PED_BLOOD_DAMAGE: usize = 0x04BC_7CA0;
const SET_ENTITY_VELOCITY: usize = 0x03C1_4F10;
const GET_VEHICLE_PED_IS_USING: usize = 0x04BF_5050;
const SET_PED_INTO_VEHICLE: usize = 0x04BF_8EA0;
const DELETE_VEHICLE: usize = 0x04A8_0530;
const SET_VEHICLE_ENGINE_ON: usize = 0x04A9_3160;
const SET_ENTITY_ROTATION: usize = 0x03C1_4D00;
const START_ENTITY_FIRE: usize = 0x03C1_6D70;
const ADD_EXPLOSION: usize = 0x03C0_4930;

const SET_PED_INFINITE_AMMO_CLIP: usize = 0x04A9_0C30;

/// Donner une arme. GTA 6 n'a PLUS `GIVE_WEAPON_TO_PED` : les armes sont des
/// objets d'inventaire, et celle-ci est la seule fonction de don que le jeu
/// expose. Son adresse n'est que « guide », la moins sure : si l'arme
/// n'arrive pas, c'est le premier soupcon.
/// `(ped, empreinte de l'arme, munitions)` — 4 cellules, l'entite en vaut 2.
const GIVE_WEAPON_COLLECTION_TO_PED: usize = 0x04A8_7EA0;
/// Mettre l'arme en main. `(ped, arme, forcer, 0, false, false, 0)`.
const SET_CURRENT_PED_WEAPON: usize = 0x04A8_ECA0;
/// Remplir le chargeur de l'arme tenue.
const REFILL_AMMO_IN_CURRENT_PED_WEAPON: usize = 0x04A8_CA20;
const SET_PED_ACCURACY: usize = 0x04BD_78E0;
const SET_PED_SHOOT_RATE: usize = 0x03CD_84D0;

const GET_PLAYERS_LAST_VEHICLE: usize = 0x0450_1530;
const SET_VEHICLE_FIXED: usize = 0x04A9_3300;
const SET_VEHICLE_STRONG: usize = 0x04A9_49C0;
const SET_VEHICLE_CAN_BREAK: usize = 0x04A9_22D0;
const SET_VEHICLE_TYRES_CAN_BURST: usize = 0x04A9_4D40;
const SET_VEHICLE_DIRT_LEVEL: usize = 0x04A9_2AA0;
const SET_VEHICLE_ENGINE_HEALTH: usize = 0x04A9_3100;
const SET_VEHICLE_FORWARD_SPEED: usize = 0x04A9_33C0;
const SET_VEHICLE_ON_GROUND_PROPERLY: usize = 0x04A9_4020;

const SET_WEATHER_TYPE: usize = 0x03E9_20D0;
/// Les noms de météo viennent de GTA 5 et rien ne garantit qu'ils aient
/// survécu. Ces trois-là permettent de poser la question au jeu plutôt que de
/// supposer : on lit l'empreinte qu'il emploie vraiment, et on efface les
/// surcharges qu'un script de mission aurait posées par-dessus.
const GET_NEXT_WEATHER_TYPE_HASH_NAME: usize = 0x03E8_6810;
const CLEAR_OVERRIDE_WEATHER: usize = 0x03E8_30B0;
const CLEAR_WEATHER_TYPE_PERSIST: usize = 0x03E8_3470;
const SET_CURR_WEATHER_STATE: usize = 0x03E9_2010;
const PAUSE_CLOCK: usize = 0x03CD_53C0;
const SET_WIND_SPEED: usize = 0x03E9_21A0;
const SET_CLOCK_TIME: usize = 0x03CD_69A0;
const SET_TIME_SCALE: usize = 0x03E9_1720;
const SET_GRAVITY_LEVEL: usize = 0x03E9_07E0;

/// Le repère posé sur la carte, trouvé à la main dans la mémoire le 02/12.
/// Ce n'est pas une native : celle qui lit le repère n'est pas identifiée
/// dans ce build.
const MAP_WAYPOINT: usize = 0x0AB5_56F0;
/// 10/12 : le VRAI repère vient des natives du jeu (vérifié en direct avec Billy :
/// repère posé à 63 m → la native rend un point à 63,6 m ; 0x0AB556F0 donnait ~470 m à côté).
const IS_WAYPOINT_ACTIVE: usize = 0x044C_0DE0;
const GET_WAYPOINT_COORDS: usize = 0x044B_E440;

/// Position (x, y) du repère posé sur la carte, ou None s'il n'y en a pas.
fn repere_natif(base: usize) -> Option<(f32, f32)> {
    let mut c = Call::new();
    // SAFETY: fil de script élu ; 0 argument, rend un bool.
    if !unsafe { c.run(base, IS_WAYPOINT_ACTIVE) } || c.as_int() == 0 { return None; }
    let mut c = Call::new();
    // SAFETY: fil de script élu ; 0 argument, rend un Vector3.
    if !unsafe { c.run(base, GET_WAYPOINT_COORDS) } { return None; }
    let (x, y, _) = c.as_vector();
    if !x.is_finite() || !y.is_finite() || (x == 0.0 && y == 0.0) { return None; }
    Some((x, y))
}

/// Changer d'apparence. Le modèle doit être chargé en mémoire avant d'être
/// porté, d'où `REQUEST_MODEL` puis l'attente de `HAS_MODEL_LOADED`.
const GET_PLAYER_INDEX: usize = 0x0450_1320;
const IS_MODEL_VALID: usize = 0x0445_F9B0;
/// Le modèle d'une entité. Sert d'étalon : on demande au jeu ce que le joueur
/// porte déjà, et on voit si notre table et `IS_MODEL_VALID` le reconnaissent.
const GET_ENTITY_MODEL: usize = 0x03C0_A460;
const REQUEST_MODEL: usize = 0x0446_1060;
// 03/12 : 0x0446_95E0 etait FAUX. C'est `_0x622A2E49ED7C4747`, une fonction
// que personne n'a identifiee : elle repondait « pas pret » pour toujours, et
// on renoncait au bout de 600 images. La vraie, croisee entre
// `native-handlers-scarlett-1.0.2.1.tsv` (adresse) et le dumper de
// GamingCommunityCC (nom), est 0x0446_1000, juste avant REQUEST_MODEL.
const HAS_MODEL_LOADED: usize = 0x0446_1000;
/// Celle qu'emploient ViceHook et oakboat, tous deux avec une clé 64 bits, et
/// qui leur répond. Le test du 03/12 l'avait écartée — mais il envoyait une
/// clé 32 bits, donc il ne prouvait rien. On interroge les deux (C12).
const HAS_MODEL_LOADED_VICEHOOK: usize = 0x0446_95E0;
const SET_PLAYER_MODEL: usize = 0x044F_CDC0;

/// `CHANGE_PLAYER_PED` : donner le controle a un ped qui existe deja.
///
/// 04/12 : trouvee a 0x80 octets de [`SET_PLAYER_MODEL`], sans nom dans notre
/// table (`_0x0AB768C90340657C`), mais nommee `CHANGE_PLAYER_PED` par quatre
/// sources tierces concordantes qui donnent toutes cette meme RVA. Signature
/// `iebbb -> bool` : SIX cellules, parce que le ped est une ENTITE.
///
/// Dans GTA V, c'est elle qui fait passer d'un heros a l'autre, la ou
/// `SET_PLAYER_MODEL` ne change que l'apparence. C'est l'explication la plus
/// probable du `ok=true` sans effet qu'on obtient depuis des jours.
/// Confiance PROBABLE : jamais appelee sur ce build.
const CHANGE_PLAYER_PED: usize = 0x044F_CEA0;

// Ces poignees ne valent que pour la partie en cours. Une nouvelle DLL part
// toujours de zero ; on ne les ecrit jamais dans une sauvegarde.
static COMPAGNON_PED_0: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_PED_1: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_GROUPE_0: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_GROUPE_1: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_GROUPE_CREE: AtomicBool = AtomicBool::new(false);
// La fenêtre BillyCheat retire le focus du jeu. On mémorise donc brièvement
// le PNJ réellement visé pendant que la visée du jeu est encore active.
static COMPAGNON_CIBLE_0: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_CIBLE_1: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_CIBLE_MS: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_COUP_DEBUT_MS: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_COUP_SANTE: AtomicI64 = AtomicI64::new(0);
static COMPAGNON_COUP_AMICAL_AVANT: AtomicBool = AtomicBool::new(false);
static COMPAGNON_COUP_GROUPE_AVANT: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_PROTECTION_ON: AtomicBool = AtomicBool::new(false);
static COMPAGNON_DEFENSE_MS: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_DEFENSE_CIBLE_0: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_DEFENSE_CIBLE_1: AtomicU64 = AtomicU64::new(0);
static COMPAGNON_DEFENSE_CIBLE_MS: AtomicU64 = AtomicU64::new(0);

/// L'autre heros. Verifiee a la main (`verified-descriptive`), aucun argument.
const GET_SECONDARY_PLAYER_PED: usize = 0x0450_0980;

/// Le personnage d'un ped, par son hachage. Verifiee a la main.
const GET_PERSCHAR_CHARACTER_HASH: usize = 0x04BC_DE10;

/// Le personnage d'un joueur, par son hachage. Verifiee a la main.
const GET_PLAYER_CHARACTER_HASH: usize = 0x0450_0A90;

/// Un personnage persistant, par son hachage joaat. Verifiee a la main.
const GET_PERSISTENT_CHARACTER: usize = 0x04BD_3B00;

/// Une bascule de heros est-elle en cours ? A lire avant d'en declencher une.
const IS_PLAYER_SWITCH_IN_PROGRESS: usize = 0x0445_FE00;

/// Les hachages joaat des deux heros, pour reconnaitre ce que le jeu repond.
/// Modeles releves dans `peds.json` (CERTAIN) : `player_story000_00` et
/// `player_story000_01`.
const MODELE_LUCIA: u32 = 0xE472_B687;
const MODELE_JASON: u32 = 0xAE24_49EF;
/// joaat des mots « lucia » et « jason », calcules. Qu'ils servent d'argument
/// aux fonctions de personnage est une HYPOTHESE.
const JOAAT_LUCIA: u32 = 0x2FE5_AF54;
const JOAAT_JASON: u32 = 0x257E_5BAC;
const SET_MODEL_AS_NO_LONGER_NEEDED: usize = 0x0446_0770;

/// Couper ou rendre la collision d'une entite : la moitie du vol libre.
///
/// CINQ cellules : l'entite en vaut deux, puis trois booleens. Confiance
/// `corroborated` (fiche `fonctions-pour-billycheat`, id
/// `0xF6BAC47309907DF6`). Sans elle, figer le joueur le cloue au sol au lieu
/// de le faire voler — le reproche de Billy du 05/12.
const SET_ENTITY_COLLISION: usize = 0x03C1_34D0;

/// Au bout de ce nombre d'images sans que le modèle charge, on renonce : un
/// modèle qui n'arrive pas est soit absent du disque, soit refusé par le jeu,
/// et attendre pour toujours figerait la ligne d'état du menu.
const PEAU_PATIENCE: u32 = 600;
const MAP_WAYPOINT_X: usize = 0x10;
const MAP_WAYPOINT_Y: usize = 0x14;

/// Les temps qu'il fait, avec l'empreinte que le jeu leur donne.
///
/// Ce ne sont PAS ceux de GTA 5 : la liste a été relevée le 03/12/2026 dans
/// la table des météos de LeonidaLoader (mod menu PS5), puis recoupée avec
/// les noms de fichiers du jeu. `overcastdark` et `sandstorm` en viennent.
/// L'ordre est celui de la table : du beau fixe à la tempête de sable.
pub const METEOS: [(&str, u32); 15] = [
    ("SUNNY", 0x614A_1F91),
    ("CLEAR", 0x36A8_3D84),
    ("CLOUDS", 0x30FD_AF5C),
    ("OVERCAST", 0xBB89_8D2D),
    ("OVERCASTDARK", 0x19D4_F1D9),
    ("MISTY", 0x5974_E8E5),
    ("FOG", 0xD61B_DE01),
    ("DRIZZLE", 0x995C_7F44),
    ("SHOWER", 0xE726_79D5),
    ("RAIN", 0x54A6_9840),
    ("THUNDER", 0xB677_829F),
    ("THUNDERSTORM", 0x7C1C_4A13),
    ("HURRICANE", 0x320D_0951),
    ("SANDSTORM", 0xB17F_6111),
    // 10/12/2026 : la seule météo de weather.xml avec `Snow = 1.0` (essai NEIGE).
    ("HAIL", 0x75A9_E268),
];

/// L'empreinte « joaat » d'un nom, telle que le moteur la calcule.
fn joaat(nom: &str) -> u32 {
    let mut h: u32 = 0;
    for b in nom.as_bytes() {
        h = h.wrapping_add(u32::from(b.to_ascii_lowercase()));
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h.wrapping_add(h << 15)
}

// ---------------------------------------------------------------------------
// L'appel d'une native
// ---------------------------------------------------------------------------

/// Ce que le jeu passe à une native. Les fonctions qu'on utilise commencent
/// toutes par `cmp dword [rcx+0x10], 0` : elles lisent `argc` à l'offset 0x10
/// de cette structure, ce qui confirme sa disposition.
#[repr(C)]
struct Context {
    args: *mut u64,
    ret: *mut u64,
    argc: i32,
    retc: i32,
}

type Handler = unsafe extern "C" fn(*mut Context);

/// Un appel en préparation. Les cellules sont alignées sur 16 octets, comme
/// le moteur les attend.
#[repr(C, align(16))]
struct Call {
    args: [u64; 32],
    ret: [u64; 8],
    argc: usize,
}

impl Call {
    const fn new() -> Self {
        Self { args: [0; 32], ret: [0; 8], argc: 0 }
    }

    /// Une cellule brute.
    fn cell(&mut self, c: u64) -> &mut Self {
        if self.argc < self.args.len() {
            self.args[self.argc] = c;
            self.argc += 1;
        }
        self
    }

    fn int(&mut self, v: i32) -> &mut Self {
        self.cell(u64::from(v as u32))
    }

    fn flag(&mut self, v: bool) -> &mut Self {
        self.cell(u64::from(v))
    }

    fn float(&mut self, v: f32) -> &mut Self {
        self.cell(u64::from(v.to_bits()))
    }

    /// Un personnage, un véhicule, un objet : DEUX cellules.
    fn entity(&mut self, e: [u64; 2]) -> &mut Self {
        self.cell(e[0]).cell(e[1])
    }

    /// Une position : x et y empaquetés dans une cellule, z dans la suivante.
    fn vector(&mut self, x: f32, y: f32, z: f32) -> &mut Self {
        let xy = u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32);
        self.cell(xy).cell(u64::from(z.to_bits()))
    }

    /// Exécute la native à `base + rva`.
    ///
    /// # Safety
    /// `base + rva` est le début d'une native de ce build, et l'appelant est
    /// sur un fil de script du jeu.
    unsafe fn run(&mut self, base: usize, rva: usize) -> bool {
        self.ret = [0; 8];
        let at = base.wrapping_add(rva);
        if !code_ok(at) {
            return false;
        }
        let mut ctx = Context {
            args: self.args.as_mut_ptr(),
            ret: self.ret.as_mut_ptr(),
            argc: self.argc as i32,
            retc: 4,
        };
        // SAFETY: la promesse de l'appelant. Les adresses ont été relevées
        // octet par octet dans l'exe avant d'être écrites ici.
        let done = catch_unwind(AssertUnwindSafe(|| unsafe {
            let f: Handler = std::mem::transmute(at);
            f(&raw mut ctx);
        }));
        CALLS.fetch_add(1, Relaxed);
        if done.is_err() {
            FAULTS.fetch_add(1, Relaxed);
            return false;
        }
        true
    }

    /// Le résultat d'une native qui rend un entier.
    fn as_int(&self) -> i32 {
        self.ret[0] as u32 as i32
    }

    /// La cellule de résultat ENTIÈRE, sans la tronquer.
    ///
    /// 04/12 : `as_int` coupe à 32 bits, ce qui est juste pour un entier de
    /// script mais détruit une clé de modèle, qui en fait 64. Lire le modèle
    /// porté par le joueur avec `as_int` donnait toujours « HORS TABLE ».
    fn as_cell(&self) -> u64 {
        self.ret[0]
    }

    /// Le résultat d'une native qui rend un flottant.
    fn as_float(&self) -> f32 {
        f32::from_bits(self.ret[0] as u32)
    }

    /// Le résultat d'une native qui rend un personnage ou un véhicule.
    fn as_entity(&self) -> [u64; 2] {
        [self.ret[0], self.ret[1]]
    }

    /// Le résultat d'une native qui rend une position.
    fn as_vector(&self) -> (f32, f32, f32) {
        let xy = self.ret[0];
        (
            f32::from_bits(xy as u32),
            f32::from_bits((xy >> 32) as u32),
            f32::from_bits(self.ret[1] as u32),
        )
    }
}

/// Une adresse qui a une chance d'être du code exécutable.
fn code_ok(at: usize) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0
}

/// Une adresse de 4 octets qu'on peut lire sans trop de risque.
fn read_ok(at: usize) -> bool {
    at >= 0x1_0000 && (at >> 47) == 0 && (at & 3) == 0
}

/// Lit 4 octets de la mémoire du jeu.
fn read32(at: usize) -> Option<u32> {
    if !read_ok(at) {
        return None;
    }
    // SAFETY: adresse contrôlée ; lecture alignée de 4 octets dans l'image du
    // jeu, déjà chargée.
    catch_unwind(|| unsafe { (at as *const u32).read_volatile() }).ok()
}

// ---------------------------------------------------------------------------
// L'état
// ---------------------------------------------------------------------------

static BASE: AtomicUsize = AtomicUsize::new(0);
static CALLS: AtomicU64 = AtomicU64::new(0);
static FAULTS: AtomicU64 = AtomicU64::new(0);
static INSTALLED: AtomicBool = AtomicBool::new(false);

/// Le fil de script élu.
static ELECTED: AtomicI64 = AtomicI64::new(0);
static LAST_FRAME: AtomicI64 = AtomicI64::new(-1);

// ---- 11/12/2026 : BillyCheat ne doit presque rien coûter au jeu ----
// Mesure de Billy sous Vodka : 26 FPS sans BillyCheat.asi, 11-16 avec.
// La greffe est sur PLAYER_PED_ID, que les scripts du jeu appellent des
// centaines de fois par image : chaque passage coûtait au moins un appel de
// native (GET_FRAME_COUNT). Désormais, une fois le fil élu, on sort tout de
// suite, sans aucun appel au jeu, si le dernier tour date de moins de
// TOUR_MIN ; et les lectures pour l'affichage ne tournent qu'un tour sur 5.
const TOUR_MIN_US: u64 = 40_000; // 25 tours par seconde au plus
static DEBUT: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
static DERNIER_TOUR_US: AtomicU64 = AtomicU64::new(0);
static TOURS: AtomicU64 = AtomicU64::new(0);

fn maintenant_us() -> u64 {
    DEBUT.get_or_init(std::time::Instant::now).elapsed().as_micros() as u64 + 1
}

// ---- 11/12/2026 soir : CHRONO. Billy : 27 FPS sans BillyCheat.asi, 15 avec.
// On mesure au compteur du processeur (rdtsc, ~20 cycles, pas d'appel
// système) : le nombre de passages dans la greffe, le temps passé dans le
// chemin rapide et dans chaque morceau du tour, et on l'écrit au journal
// toutes les 10 s. Le chemin rapide lui-même passe à rdtsc.
#[inline(always)]
fn cycles() -> u64 { unsafe { core::arch::x86_64::_rdtsc() } }
/// Cycles du processeur par microseconde (mesuré au premier tour).
static CYC_PAR_US: AtomicU64 = AtomicU64::new(0);
static CYC_REF: std::sync::OnceLock<(u64, std::time::Instant)> = std::sync::OnceLock::new();
static DERNIER_TOUR_CYC: AtomicU64 = AtomicU64::new(0);
static TOUR_MIN_CYC: AtomicU64 = AtomicU64::new(0);
static PASSAGES: AtomicU64 = AtomicU64::new(0);
static PASSAGES_LENTS: AtomicU64 = AtomicU64::new(0);
static CYC_LENTS: AtomicU64 = AtomicU64::new(0);
const NOMS_MORCEAUX: [&str; 20] = ["entree", "publish", "apply+act", "compagnon", "apparence+tp", "noclip+pouvoirs", "apparaitre+escorte", "armes+vehicules+devenir", "manette", "multijoueur", "recettes", "meteo", "mp.position+camera", "mp.voiture", "mp.envoi", "mp.essai", "mp.tenue", "mp.metaped", "mp.fantome", "mp.proxy"];
static MORCEAUX: [AtomicU64; 20] = [const { AtomicU64::new(0) }; 20];
fn sous_chrono() -> impl FnMut(usize) { let mut t = cycles(); move |i| { let n = cycles(); MORCEAUX[i].fetch_add(n.wrapping_sub(t), Relaxed); t = n; } }
static CHRONO_DEBUT: AtomicU64 = AtomicU64::new(0);

fn etalonner() {
    if CYC_PAR_US.load(Relaxed) != 0 { return; }
    let (c0, t0) = *CYC_REF.get_or_init(|| (cycles(), std::time::Instant::now()));
    let us = t0.elapsed().as_micros() as u64;
    if us >= 200_000 {
        let par_us = ((cycles() - c0) / us).max(1);
        CYC_PAR_US.store(par_us, Relaxed);
        TOUR_MIN_CYC.store(par_us * TOUR_MIN_US, Relaxed);
        CHRONO_DEBUT.store(cycles(), Relaxed);
    }
}

fn chrono_bilan() {
    let par_us = CYC_PAR_US.load(Relaxed);
    if par_us == 0 { return; }
    let debut = CHRONO_DEBUT.load(Relaxed);
    let maintenant = cycles();
    let duree_us = (maintenant - debut) / par_us;
    if duree_us < 10_000_000 { return; }
    if CHRONO_DEBUT.compare_exchange(debut, maintenant, Relaxed, Relaxed).is_err() { return; }
    let s = duree_us as f64 / 1e6;
    let ms_par_s = |c: u64| c as f64 / par_us as f64 / 1000.0 / s;
    let mut detail = String::new();
    let mut total = 0u64;
    for (i, m) in MORCEAUX.iter().enumerate() {
        let c = m.swap(0, Relaxed);
        total += c;
        if c > 0 { detail.push_str(&format!("{}={:.1} ", NOMS_MORCEAUX[i], ms_par_s(c))); }
    }
    tracing::info!(
        passages_par_s = (PASSAGES.swap(0, Relaxed) as f64 / s) as u64,
        passages_lents_par_s = (PASSAGES_LENTS.swap(0, Relaxed) as f64 / s) as u64,
        lents_ms_par_s = format_args!("{:.1}", ms_par_s(CYC_LENTS.swap(0, Relaxed))),
        tours_ms_par_s = format_args!("{:.1}", ms_par_s(total)),
        detail = %detail,
        "CHRONO (ms de jeu consommes par seconde)"
    );
}

thread_local! {
    /// Empêche notre greffe de se rappeler elle-même : on appelle
    /// `PLAYER_PED_ID` depuis l'intérieur de sa propre greffe, et sans ce
    /// garde-fou on tournerait en rond jusqu'au débordement de pile.
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

/// Les fils candidats, pesés sur les premières images.
const ELECT_FRAMES: i64 = 90;
const SEEN_MAX: usize = 8;
static SEEN_ID: [AtomicI64; SEEN_MAX] = [const { AtomicI64::new(0) }; SEEN_MAX];
static SEEN_HITS: [AtomicI64; SEEN_MAX] = [const { AtomicI64::new(0) }; SEEN_MAX];
static ELECT_START: AtomicI64 = AtomicI64::new(-1);

/// Les emplacements de position que le joueur sauvegarde lui-même.
pub const SLOTS: usize = 5;
static SLOT_SET: [AtomicBool; SLOTS] = [const { AtomicBool::new(false) }; SLOTS];
static SLOT_XY: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];
static SLOT_Z: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];

/// Où en est le téléport propre. Il dure plusieurs images, donc il a besoin
/// d'une mémoire entre deux tours de menu.
///
/// 0 = rien en cours · 1 = on attend le décor · 2 = posé, on vérifie.
static TP_ETAPE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// La destination : x et y empaquetés, puis z à part.
static TP_XY: AtomicU64 = AtomicU64::new(0);
static TP_Z: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// L'image où on a commencé, et celle où on a posé Billy.
static TP_IMAGE0: AtomicI64 = AtomicI64::new(0);
static TP_POSE: AtomicI64 = AtomicI64::new(0);
/// Combien d'images de suite la collision s'est déclarée chargée. On en veut
/// trois : une seule réponse peut être un hasard de chargement.
/// Le vol libre est-il allume ? Reapplique a chaque image : le jeu remet la
/// collision tout seul des qu'une cinematique ou un chargement passe.
static NOCLIP: AtomicBool = AtomicBool::new(false);

/// La derniere image ou le vol libre a ete reapplique, pour ne pas appeler
/// deux natives soixante fois par seconde sans raison.
static NOCLIP_IMAGE: AtomicI64 = AtomicI64::new(-1);

/// Tous les combien de reposer collision et gel, en images. Le jeu ne les
/// defait qu'aux changements de scene : trente images suffisent, et c'est
/// le rythme deja retenu pour les cases a cocher (`REFRESH`).
const NOCLIP_RAFRAICHIR: i64 = 30;

/// Ou le vol libre veut poser le joueur : x et y empaquetes, puis z.
///
/// On garde la position NOUS-MEMES au lieu de la relire a chaque image :
/// le jeu, lui, ramene sans arret une entite gelee a l'endroit qu'il
/// connait, et on n'avancerait jamais.
/// Ou en est le changement de personnage.
/// 0 = rien, 1 = ped en cours de creation, 2 = on attend la commande.
static DEV_ETAPE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static DEV_PORTEUR: [AtomicU64; 4] =
    [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static DEV_POIGNEE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static DEV_INDICE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static DEV_IMAGE0: AtomicI64 = AtomicI64::new(0);
/// Le NOUVEAU ped, une fois la tache finie.
static DEV_NEUF: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// L'ANCIEN, pour le cacher une fois la commande passee.
static DEV_VIEUX: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
/// Ou Billy etait, pour y reposer le nouveau corps.
static DEV_XY: AtomicU64 = AtomicU64::new(0);
static DEV_Z: AtomicU64 = AtomicU64::new(0);
static DEV_CAP: AtomicU64 = AtomicU64::new(0);
/// Au-dela, on abandonne.
const DEV_IMAGES_MAX: i64 = 600;

/// Ou en est la creation de vehicule. 0 = rien, 1 = tache lancee.
static VEH_ETAPE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Le porteur de la poignee forte de la tache, a rendre tel quel.
static VEH_PORTEUR: [AtomicU64; 4] =
    [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static VEH_POIGNEE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static VEH_INDICE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static VEH_IMAGE0: AtomicI64 = AtomicI64::new(0);
/// Au-dela, on abandonne la surveillance (sans desepingler).
const VEH_IMAGES_MAX: i64 = 600;

static NOCLIP_XY: AtomicU64 = AtomicU64::new(0);
static NOCLIP_Z: AtomicU64 = AtomicU64::new(0);
/// Vrai une fois la position de depart prise.
static NOCLIP_PRET: AtomicBool = AtomicBool::new(false);
/// Le dernier endroit ou on a POSE le joueur, pour voir si quelque chose
/// d'autre l'a deplace entre-temps (un teleport, une cinematique).
static NOCLIP_DERNIER_XY: AtomicU64 = AtomicU64::new(0);
static NOCLIP_DERNIER_Z: AtomicU64 = AtomicU64::new(0);
/// L'horodatage de l'image precedente, en millisecondes depuis le lancement,
/// pour que la vitesse soit en metres par seconde et pas par image.
static NOCLIP_MS: AtomicU64 = AtomicU64::new(0);
/// La vitesse de croisiere, en dixiemes : 10 = 10 m/s. Reglable plus tard.
const NOCLIP_VITESSE: f32 = 10.0;
/// Vitesse choisie dans BillyCheat (1..20), 10 par défaut.
static NOCLIP_VITESSE_CHOISIE: AtomicU64 = AtomicU64::new(10);
/// La transparence pendant le vol, en pourcent.
const NOCLIP_TRANSPARENCE: f32 = 60.0;

static TP_PRETS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// On abandonne au bout de ça, même si le décor n'est jamais arrivé. 12 s à
/// 60 images par seconde ; à 30 images ce sera 24 s, c'est sans gravité.
const TP_ABANDON: i64 = 720;
/// Le minimum d'attente avant de poser, même si tout a l'air prêt tout de
/// suite. Le moteur annonce la collision avant d'avoir fini de la poser.
const TP_ATTENTE_MIN: i64 = 12;
/// Combien d'images après la pose on relit la position pour vérifier.
const TP_VERIF: i64 = 6;

// ---------------------------------------------------------------------------
// L'installation
// ---------------------------------------------------------------------------

/// Greffe le menu sur `PLAYER_PED_ID`.
///
/// # Safety
/// `base` est l'image du jeu, chargée, et aucun fil n'exécute encore son code.
pub unsafe fn install(base: usize) {
    if base == 0 || INSTALLED.load(Acquire) {
        return;
    }
    BASE.store(base, Release);
    // SAFETY: la promesse de l'appelant ; `hook_entry` vérifie les 7 octets
    // exacts et ne touche à rien s'ils diffèrent.
    match unsafe {
        callhook::hook_entry(base + PLAYER_PED_ID, &PLAYER_PED_ID_PROLOGUE, player_ped_id_entered)
    } {
        Ok(()) => {
            INSTALLED.store(true, Release);
            ui::MODMENU_HOOKED.store(true, Release);
            tracing::info!(
                at = format_args!("{:#x}", 0x1_4000_0000usize + PLAYER_PED_ID),
                "menu de triche greffé sur PLAYER_PED_ID (F10)"
            );
            // CANAL EXTERNAL (04/12). Billy veut piloter BillyCheat depuis le
            // VPS, sans ouvrir le menu. L'agent BillyCheat sait ECRIRE des
            // octets dans le processus, mais il ne sait PAS appeler une
            // fonction du jeu : il ouvre le processus avec les droits 0x0438,
            // sans PROCESS_CREATE_THREAD, et n'a ni VirtualAllocEx ni
            // CreateRemoteThread. Appeler une native depuis l'exterieur est
            // donc hors de portee aujourd'hui.
            //
            // Mais ce n'est pas necessaire : le menu lit deja ses ordres dans
            // deux variables de NOTRE exe. Si l'agent y ecrit, le fil de
            // script elu execute l'action a l'image suivante, exactement
            // comme si Billy avait appuye sur le bouton. Un simple
            // WriteProcessMemory suffit donc a tout declencher.
            //
            // On publie leurs adresses absolues au demarrage : elles changent
            // a chaque lancement (ASLR), et sans elles le VPS ne peut pas
            // viser. Ecrire ARG d'abord, puis ACTION (le jeu remet ACTION a 0
            // quand il a consomme l'ordre).
            tracing::info!(
                action = format_args!("{:#x}", &ui::MODMENU_ACTION as *const _ as usize),
                arg = format_args!("{:#x}", &ui::MODMENU_ARG as *const _ as usize),
                flags = format_args!("{:#x}", &ui::MODMENU_FLAGS as *const _ as usize),
                externe = format_args!("{:#x}", &ui::MODMENU_EXTERNE as *const _ as usize),
                compagnon = format_args!("{:#x}", &ui::COMPAGNON_ETAT as *const _ as usize),
                compagnon_mode = format_args!("{:#x}", &ui::COMPAGNON_MODE as *const _ as usize),
                pad = format_args!("{:#x}", &ui::MODMENU_MANETTE as *const _ as usize),
                padbloque =
                    format_args!("{:#x}", &ui::MODMENU_BLOQUE_MANETTE as *const _ as usize),
                garderobe = format_args!(
                    "{:#x}",
                    std::ptr::addr_of!(crate::garderobe::TABLE) as usize
                ),
                reglages = format_args!("{:#x}", &FANTOME_REGLAGES as *const _ as usize),
                tenue = format_args!("{:#x}", std::ptr::addr_of!(TENUE_PORTEE) as usize),
                essai_rva = format_args!("{:#x}", &ESSAI_RVA as *const _ as usize),
                essai_nb = format_args!("{:#x}", &ESSAI_NB as *const _ as usize),
                essai_cellules = format_args!("{:#x}", &ESSAI_CELLULES as *const _ as usize),
                essai_resultat = format_args!("{:#x}", &ESSAI_RESULTAT as *const _ as usize),
                "CANAL EXTERNAL : adresses des ordres, pour le VPS"
            );
        }
        Err(e) => {
            ui::MODMENU_HOOKED.store(false, Release);
            tracing::warn!(
                error = %e,
                "menu de triche non greffé : les octets de PLAYER_PED_ID diffèrent (autre build ?)"
            );
        }
    }
}

/// Notre code, exécuté chaque fois qu'un script du jeu demande le joueur.
///
/// # Safety
/// Appelé par la greffe, sur un fil de script du jeu.
unsafe extern "C" fn player_ped_id_entered(_regs: *mut Regs) {
    PASSAGES.fetch_add(1, Relaxed);
    // Chemin rapide : fil élu et dernier tour trop récent → rien du tout.
    if ELECTED.load(Relaxed) != 0
        && cycles().wrapping_sub(DERNIER_TOUR_CYC.load(Relaxed)) < TOUR_MIN_CYC.load(Relaxed)
    {
        return;
    }
    let c0 = cycles();
    PASSAGES_LENTS.fetch_add(1, Relaxed);
    // Déjà à l'intérieur : c'est notre propre appel qui repasse par ici. On
    // laisse filer vers la vraie fonction, qui rendra le joueur.
    if BUSY.with(|b| b.replace(true)) {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(tick));
    BUSY.with(|b| b.set(false));
    CYC_LENTS.fetch_add(cycles().wrapping_sub(c0), Relaxed);
}

/// Un tour de menu, une fois par image, sur le fil élu.
fn tick() {
    let base = BASE.load(Acquire);
    if base == 0 {
        return;
    }
    etalonner();

    let frame = i64::from(call_int(base, GET_FRAME_COUNT));
    if frame == LAST_FRAME.load(Relaxed) {
        return;
    }

    let thread = i64::from(call_int(base, GET_ID_OF_THIS_THREAD));
    if thread <= 0 || !elected(frame, thread) {
        return;
    }
    LAST_FRAME.store(frame, Relaxed);
    DERNIER_TOUR_US.store(maintenant_us(), Relaxed);
    DERNIER_TOUR_CYC.store(cycles(), Relaxed);
    chrono_bilan();
    let mut t = cycles();
    let mut marque = |i: usize| { let n = cycles(); MORCEAUX[i].fetch_add(n.wrapping_sub(t), Relaxed); t = n; };
    // Un tour sur 5 (~5 par seconde) : ce qui ne sert qu'à l'affichage.
    let lent = TOURS.fetch_add(1, Relaxed) % 5 == 0;

    // Qui est le joueur ? On passe par notre propre greffe : le garde-fou
    // ci-dessus la laisse filer, et la vraie fonction nous rend le résultat.
    let mut c = Call::new();
    // SAFETY: on est sur le fil de script élu ; l'adresse vient de l'exe.
    if !unsafe { c.run(base, PLAYER_PED_ID) } {
        return;
    }
    let ped = c.as_entity();
    let found = ped != [0, 0];
    ui::MODMENU_PED_OK.store(found, Relaxed);
    if !found {
        return;
    }

    marque(0);
    if lent {
        publish(base, ped);
        memoriser_pnj_vise(base, ped);
        mon_modele(base, ped);
    }
    marque(1);
    apply(base, ped);
    act(base, ped);
    marque(2);
    compagnon_coup_suite(base, ped);
    compagnon_defense_suite(base, ped);
    marque(3);
    // Un changement d'apparence demandé plus tôt avance d'une image.
    apparence_suite(base);
    // Un téléport propre demandé plus tôt avance d'une image.
    tp_propre_suite(base, ped);
    marque(4);
    noclip_suite(base, ped);
    // 11/12 : vue 1re personne.
    // Billy le 11/12 : chez lui la caméra 1re personne ne se fige pas en voiture → on la garde partout.
    if crate::premiere::VOULU.load(Relaxed) {
        crate::premiere::tick(base, false);
    }
    pouvoirs_suite(base, ped);
    permanent_suite(base, ped);
    marque(5);
    apparaitre_suite(base, ped);
    escorte_suite(base, ped);
    marque(6);
    // Un don d'arme lance plus tot avance d'une image.
    armes_suite(base, ped);
    vehicules_suite(base);
    devenir_suite(base, ped);
    marque(7);
    // Couper (ou rendre) la manette au jeu, selon ce que BillyCheat demande.
    crate::sdlpad::suivre(ui::MODMENU_BLOQUE_MANETTE.load(Relaxed) != 0);
    marque(8);
    multiplayer_tick(base, ped);
    marque(9);
    recettes_suite(base, ped);
    marque(10);
    if lent {
        meteo_vue(base);
    }
    marque(11);
}

/// Le réseau tourne sur son propre fil ; ici on ne fait que lire les états
/// déjà reçus. Le PNJ recruté sert de doublure distante uniquement si Billy
/// a coché cette option dans le launcher avant de démarrer le jeu.
fn multiplayer_tick(base: usize, ped: [u64; 2]) {
    let mut m = sous_chrono();
    let Some((x, y, z)) = ou_suis_je(base, ped) else { return };
    let mut c = Call::new();
    c.entity(ped);
    let heading = if unsafe { c.run(base, GET_ENTITY_HEADING) } { c.as_float() } else { 0.0 };
    // Position et rotation de la caméra envoyées au HUD local pour projeter
    // l'étiquette au-dessus du personnage, sans toucher à sa sauvegarde.
    let mut camera_pos = Call::new();
    let mut camera_rot = Call::new();
    camera_rot.int(2);
    let camera = if unsafe { camera_pos.run(base, GET_GAMEPLAY_CAM_COORD) }
        && unsafe { camera_rot.run(base, GET_GAMEPLAY_CAM_ROT) } {
        let (cx, cy, cz) = camera_pos.as_vector();
        let (rx, ry, rz) = camera_rot.as_vector();
        let values = [cx, cy, cz, rx, ry, rz];
        values.iter().all(|v| v.is_finite() && v.abs() < 1_000_000.0).then_some(values)
    } else { None };
    m(12);
    // **Dans quoi roule Billy ?** Sans ca, l'autre le verrait flotter le
    // long de la route, assis dans le vide.
    let (en_voiture, modele) = match voiture_de(base, ped) {
        Some(v) => (true, modele_de(base, v)),
        None => (false, 0),
    };
    m(13);
    let remote = multiplayer::publish([x, y, z], heading, en_voiture, modele, camera);

    m(14);
    // Une fonction a essayer, envoyee par le VPS pendant que Billy joue.
    essai_tick(base, ped);

    // Un changement d'habit en cours : le ticket arrive quelques images plus tard.
    m(15);
    tenue_tick(base, ped);
    m(16);
    mp_tick(base, ped);
    m(17);

    // **Le corps du joueur distant.** C'est lui qu'on voit en jeu.
    fantome_tick(base, ped, [x, y, z], remote);
    m(18);

    let Some(remote) = remote else { return };
    if std::env::var_os("BILLY_MP_COMPANION_PROXY").as_deref() != Some(std::ffi::OsStr::new("1")) { return; }
    if COMPAGNON_COUP_DEBUT_MS.load(Relaxed) != 0 || COMPAGNON_PROTECTION_ON.load(Relaxed) { return; }
    let target = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
    if !entite_existe(base, target) || target == ped { return; }
    let [rx, ry, rz] = remote.position;
    let distance2 = (rx - x).powi(2) + (ry - y).powi(2);
    if distance2 > 300.0 * 300.0 || (rz - z).abs() > 100.0 { return; }
    // Jamais la position du joueur local. Le compagnon peut être libéré à
    // tout moment ; au tick suivant sa poignée n'existe plus.
    let mut c = Call::new();
    c.entity(target).vector(rx, ry, rz).flag(false).flag(false).flag(true).float(0.0);
    unsafe { c.run(base, SET_ENTITY_COORDS_NO_OFFSET) };
}

/// Élit le fil de script sur lequel on travaillera, et seulement celui-là.
fn elected(frame: i64, thread: i64) -> bool {
    let chosen = ELECTED.load(Relaxed);
    if chosen != 0 {
        return chosen == thread;
    }
    let start = ELECT_START.load(Relaxed);
    if start < 0 {
        ELECT_START.store(frame, Relaxed);
        return false;
    }
    for i in 0..SEEN_MAX {
        let id = SEEN_ID[i].load(Relaxed);
        if id == thread {
            SEEN_HITS[i].fetch_add(1, Relaxed);
            break;
        }
        if id == 0 && SEEN_ID[i].compare_exchange(0, thread, Relaxed, Relaxed).is_ok() {
            SEEN_HITS[i].store(1, Relaxed);
            break;
        }
    }
    if frame - start < ELECT_FRAMES {
        return false;
    }
    // Le fil qui s'est présenté le plus souvent gagne.
    let mut best = (0i64, 0i64);
    for i in 0..SEEN_MAX {
        let hits = SEEN_HITS[i].load(Relaxed);
        if hits > best.1 {
            best = (SEEN_ID[i].load(Relaxed), hits);
        }
    }
    if best.0 == 0 {
        return false;
    }
    ELECTED.store(best.0, Relaxed);
    ui::MODMENU_THREAD.store(best.0 as u64, Relaxed);
    tracing::info!(thread = best.0, images = best.1, "fil de script élu pour le menu");
    best.0 == thread
}

/// Appelle une native sans argument qui rend un entier.
fn call_int(base: usize, rva: usize) -> i32 {
    let mut c = Call::new();
    // SAFETY: appelé depuis la greffe, donc sur un fil de script.
    if unsafe { c.run(base, rva) } { c.as_int() } else { 0 }
}

// ---------------------------------------------------------------------------
// Ce que le menu affiche
// ---------------------------------------------------------------------------

/// Relève la position et la vie, pour que l'affichage les montre en direct.
/// Relève l'empreinte de la météo en cours. C'est notre seul moyen de savoir
/// quels noms GTA 6 emploie : si elle ne correspond à aucun des nôtres, nos
/// noms sont ceux de GTA 5 et il faut les retrouver autrement.
fn meteo_vue(base: usize) {
    let mut c = Call::new();
    // SAFETY: fil de script élu ; aucun argument.
    if unsafe { c.run(base, GET_NEXT_WEATHER_TYPE_HASH_NAME) } {
        let vue = c.as_int() as u32;
        ui::MODMENU_METEO_VUE.store(vue, Relaxed);
        // Le rapprochement se fait ici : l'affichage ne sait pas calculer une
        // empreinte, et n'a pas à le savoir.
        let rang = METEOS.iter().position(|&(_, h)| h == vue).map_or(0, |i| i as u32 + 1);
        ui::MODMENU_METEO_NOM.store(rang, Relaxed);
    }
}

/// Demande au jeu le modèle que porte le joueur, et vérifie si notre table et
/// `IS_MODEL_VALID` le reconnaissent. Deux renseignements d'un coup : si la
/// table le contient elle vaut pour ce build, et si `IS_MODEL_VALID` refuse un
/// modèle que le joueur porte, c'est cette fonction qui est à revoir.
fn mon_modele(base: usize, ped: [u64; 2]) {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    if !unsafe { c.run(base, GET_ENTITY_MODEL) } {
        return;
    }
    // Surtout PAS de `as u32` ici : une cle de modele fait 64 bits, et la
    // tronquer detruisait la moitie haute (bug du 04/12).
    let cle = c.as_cell();
    if cle == 0 {
        return;
    }
    ui::MODMENU_MOI_MODELE.store(cle, Relaxed);
    let rang =
        ui::peds::PEDS.iter().position(|p| p.cle == cle).map_or(0, |i| i as u32 + 1);
    ui::MODMENU_MOI_NOM.store(rang, Relaxed);

    let mut c = Call::new();
    c.cell(cle);
    // SAFETY: idem.
    let valide = unsafe { c.run(base, IS_MODEL_VALID) } && c.as_int() != 0;
    ui::MODMENU_VALIDE_SE_TROMPE.store(!valide, Relaxed);
}

fn publish(base: usize, ped: [u64; 2]) {
    if let Some((x, y, z)) = ou_suis_je(base, ped) {
        ui::MODMENU_X.store(x.to_bits(), Relaxed);
        ui::MODMENU_Y.store(y.to_bits(), Relaxed);
        ui::MODMENU_Z.store(z.to_bits(), Relaxed);
    }

    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu, adresse vérifiée.
    if unsafe { c.run(base, GET_ENTITY_HEALTH) } {
        ui::MODMENU_HEALTH.store(c.as_int(), Relaxed);
    }

    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: idem.
    if unsafe { c.run(base, GET_PED_MAX_HEALTH) } {
        ui::MODMENU_HEALTH_MAX.store(c.as_int(), Relaxed);
    }

    let (x, y) = repere_natif(base).unwrap_or((0.0, 0.0));
    ui::MODMENU_MAP_X.store(x.to_bits(), Relaxed);
    ui::MODMENU_MAP_Y.store(y.to_bits(), Relaxed);

    ui::MODMENU_CALLS.store(CALLS.load(Relaxed), Relaxed);
    ui::MODMENU_FAULTS.store(FAULTS.load(Relaxed), Relaxed);
}

// ---------------------------------------------------------------------------
// Les options qui restent allumées
// ---------------------------------------------------------------------------

/// Combien d'images entre deux rappels d'un drapeau. Le jeu les oublie
/// parfois ; on les repose régulièrement, sans le faire à chaque image.
const REFRESH: i64 = 30;

/// Réapplique les options cochées.
fn apply(base: usize, ped: [u64; 2]) {
    let flags = ui::MODMENU_FLAGS.load(Relaxed);
    let was = ui::MODMENU_FLAGS_DONE.load(Relaxed);
    let refresh = LAST_FRAME.load(Relaxed) % REFRESH == 0;

    // Un drapeau est reposé quand il vient d'être coché, quand il vient d'être
    // décoché (pour l'éteindre), ou de temps en temps tant qu'il est coché.
    let touched = |bit: u64| -> Option<bool> {
        let on = flags & bit != 0;
        if on != (was & bit != 0) || (on && refresh) { Some(on) } else { None }
    };

    if let Some(on) = touched(ui::FLAG_INVINCIBLE) {
        let mut c = Call::new();
        c.entity(ped).flag(on);
        // SAFETY: fil de script élu, adresse vérifiée.
        unsafe { c.run(base, SET_ENTITY_INVINCIBLE) };
    }

    if let Some(on) = touched(ui::FLAG_SOUFFLE) {
        let mut c = Call::new();
        c.entity(ped).float(if on { 1000.0 } else { 10.0 });
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_MAX_TIME_UNDERWATER) };
    }

    if let Some(on) = touched(ui::FLAG_INVISIBLE) {
        let mut c = Call::new();
        c.entity(ped).flag(!on);
        // SAFETY: idem.
        unsafe { c.run(base, SET_ENTITY_VISIBLE) };
    }

    if let Some(on) = touched(ui::FLAG_VITE) {
        let mut c = Call::new();
        c.entity(ped).float(if on { 1.49 } else { 1.0 });
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_MOVE_RATE_OVERRIDE) };
    }

    if let Some(on) = touched(ui::FLAG_FIGE) {
        let mut c = Call::new();
        c.entity(ped).flag(on);
        // SAFETY: idem.
        unsafe { c.run(base, FREEZE_ENTITY_POSITION) };
    }

    if let Some(on) = touched(ui::FLAG_POLICE) {
        let mut c = Call::new();
        c.entity(ped).flag(on);
        // SAFETY: idem.
        unsafe { c.run(base, SET_POLICE_IGNORE_PLAYER) };
        let mut c = Call::new();
        c.entity(ped).flag(on);
        // SAFETY: idem.
        unsafe { c.run(base, SET_EVERYONE_IGNORE_PLAYER) };
        let mut c = Call::new();
        c.int(if on { 0 } else { 5 });
        // SAFETY: idem.
        unsafe { c.run(base, SET_MAX_WANTED_LEVEL) };
    }

    if let Some(on) = touched(ui::FLAG_BALLES) {
        // (entité, quels types de dégâts, oui/non) : on les prend tous.
        let mut c = Call::new();
        c.entity(ped).int(255).flag(on);
        // SAFETY: idem.
        unsafe { c.run(base, SET_ENTITY_PROOFS) };
    }

    if let Some(on) = touched(ui::FLAG_PAS_CHUTE) {
        let mut c = Call::new();
        c.entity(ped).flag(!on);
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_CAN_RAGDOLL) };
    }

    if let Some(on) = touched(ui::FLAG_MUNITIONS) {
        let mut c = Call::new();
        c.entity(ped).flag(on);
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_INFINITE_AMMO_CLIP) };
    }

    if let Some(on) = touched(ui::FLAG_VOITURE_SOLIDE)
        && let Some(v) = ma_voiture(base)
    {
        for (rva, valeur) in [
            (SET_VEHICLE_STRONG, on),
            (SET_VEHICLE_CAN_BREAK, !on),
            (SET_VEHICLE_TYRES_CAN_BURST, !on),
        ] {
            let mut c = Call::new();
            c.entity(v).flag(valeur);
            // SAFETY: idem.
            unsafe { c.run(base, rva) };
        }
    }

    ui::MODMENU_FLAGS_DONE.store(flags, Relaxed);
}

/// La voiture du joueur, s'il en a une. Sans argument : le jeu sait laquelle.
fn ma_voiture(base: usize) -> Option<[u64; 2]> {
    let mut c = Call::new();
    // SAFETY: fil de script élu.
    if !unsafe { c.run(base, GET_PLAYERS_LAST_VEHICLE) } {
        return None;
    }
    let v = c.as_entity();
    (v != [0, 0]).then_some(v)
}

/// La voiture dans laquelle le joueur se trouve EN CE MOMENT.
///
/// A ne pas confondre avec [`ma_voiture`], qui rend la derniere voiture
/// utilisee — elle repond encore quand on en est sorti, et le multijoueur
/// afficherait alors une voiture fantome autour d'un joueur a pied.
fn voiture_de(base: usize, ped: [u64; 2]) -> Option<[u64; 2]> {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    if !unsafe { c.run(base, GET_VEHICLE_PED_IS_USING) } {
        return None;
    }
    let v = c.as_entity();
    (v != [0, 0]).then_some(v)
}

/// La cle du modele d'une entite : c'est elle qu'on envoie a l'autre
/// joueur pour qu'il fasse apparaitre la meme voiture.
fn modele_de(base: usize, entite: [u64; 2]) -> u64 {
    let mut c = Call::new();
    c.entity(entite);
    // SAFETY: fil de script élu.
    if unsafe { c.run(base, GET_ENTITY_MODEL) } { c.as_cell() } else { 0 }
}

// ---------------------------------------------------------------------------
// Les actions qu'on déclenche une fois
// ---------------------------------------------------------------------------

/// Exécute l'action demandée par l'affichage, puis la consomme.
/// Demande le modèle d'un personnage. Le changement lui-même attendra que le
/// modèle soit chargé : voir [`apparence_suite`].
fn apparence_demander(base: usize, i: usize) -> bool {
    let Some(p) = ui::peds::PEDS.get(i) else {
        return false;
    };
    // `IS_MODEL_VALID` refusait TOUS les modèles, y compris celui que le joueur
    // porte déjà (voir `MODMENU_VALIDE_SE_TROMPE`) : son adresse n'est que
    // « corroborated » et elle est probablement fausse. On garde la réponse
    // pour l'afficher, mais on ne s'en sert plus pour renoncer — sinon rien ne
    // part jamais. Nos empreintes viennent des fichiers du jeu et un modèle
    // inconnu se contente de ne pas charger : on abandonne au bout de
    // `PEAU_PATIENCE` images.
    let mut c = Call::new();
    c.cell(p.cle);
    // SAFETY: fil de script élu ; adresse relevée dans l'exe.
    let dit_valide = unsafe { c.run(base, IS_MODEL_VALID) } && c.as_int() != 0;
    tracing::info!(modele = p.nom, cle = format!("{:#018X}", p.cle), dit_valide, "on demande le modele");
    ui::MODMENU_PEAU.store(p.cle, Relaxed);
    ui::MODMENU_PEAU_ATTENTE.store(1, Relaxed);
    true
}

/// Fait avancer un changement d'apparence : redemande le modèle tant qu'il
/// n'est pas prêt, puis le porte. Appelé à chaque image.
fn apparence_suite(base: usize) {
    let attente = ui::MODMENU_PEAU_ATTENTE.load(Relaxed);
    if attente == 0 {
        return;
    }
    let cle = ui::MODMENU_PEAU.load(Relaxed);
    if attente > PEAU_PATIENCE {
        tracing::warn!(cle = format!("{cle:#018X}"), "modele jamais charge, on renonce");
        ui::MODMENU_PEAU_ATTENTE.store(0, Relaxed);
        return;
    }

    // Nos sources se contredisent sur l'adresse de HAS_MODEL_LOADED
    // (contradiction C12). On interroge LES DEUX et on retient celle qui
    // repond oui : un mauvais appel est ignore en silence, donc demander deux
    // fois ne coute qu'un appel de plus, et le journal nous dira laquelle est
    // la bonne. C'est la seule facon de trancher sans faire rejouer Billy.
    let mut c = Call::new();
    c.cell(cle);
    // SAFETY: fil de script élu ; adresse relevée dans l'exe.
    let pret_a = unsafe { c.run(base, HAS_MODEL_LOADED) } && c.as_int() != 0;
    let mut c = Call::new();
    c.cell(cle);
    // SAFETY: idem.
    let pret_b = unsafe { c.run(base, HAS_MODEL_LOADED_VICEHOOK) } && c.as_int() != 0;
    let pret = pret_a || pret_b;
    if !pret {
        // On redemande : le jeu libère ce qu'on cesse de réclamer.
        let mut c = Call::new();
        // Nos deux sources se contredisent sur le nombre de cellules :
        // `native-handlers-scarlett-1.0.2.1.tsv` donne « Hash model » seul
        // (UNE cellule), la table des natives donne uint + bool (DEUX). Un
        // mauvais compte n'echoue pas : le jeu IGNORE l'appel en silence.
        // Alors on alterne d'une image a l'autre, et le journal dira lequel
        // a fini par charger le modele.
        let une_cellule = attente % 2 == 1;
        if une_cellule {
            c.cell(cle);
        } else {
            c.cell(cle).flag(false);
        }
        // SAFETY: idem.
        let demande = unsafe { c.run(base, REQUEST_MODEL) };
        if attente == 1 || attente % 60 == 0 {
            tracing::info!(cle = format!("{cle:#018X}"), attente, demande, une_cellule,
                pret_a, pret_b, "on attend le modele");
        }
        ui::MODMENU_PEAU_ATTENTE.store(attente + 1, Relaxed);
        return;
    }

    // Le modèle est là : on l'enfile.
    let mut c = Call::new();
    // SAFETY: idem.
    let joueur = if unsafe { c.run(base, GET_PLAYER_INDEX) } { c.as_int() } else { 0 };
    let mut c = Call::new();
    c.int(joueur).cell(cle).flag(false);
    // SAFETY: idem.
    let appel_parti = unsafe { c.run(base, SET_PLAYER_MODEL) };

    // ON RELIT. `run` ne dit que « la native n'a pas plante » : elle a
    // repondu `true` pendant des jours sur une apparence qui ne changeait
    // pas. Le seul juge est le modele que porte le joueur APRES l'appel.
    //
    // Il faut reprendre l'identite du ped : changer de modele en fabrique un
    // nouveau, et l'ancienne poignee ne designe plus personne.
    let mut c = Call::new();
    // SAFETY: idem.
    let ped = if unsafe { c.run(base, PLAYER_PED_ID) } { c.as_entity() } else { [0, 0] };
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: idem.
    let porte = if unsafe { c.run(base, GET_ENTITY_MODEL) } { c.as_cell() } else { 0 };

    // `porte == 0` veut dire qu'on n'a pas su relire : on ne sait pas, et on
    // ne pretend pas que ca a marche.
    let ok = porte != 0 && porte == cle;
    tracing::info!(cle = format!("{cle:#018X}"), images = attente,
        avec_une_cellule = attente % 2 == 0, pret_a, pret_b, appel_parti,
        porte = format!("{porte:#018X}"), vraiment_change = ok,
        "modele charge, on le porte");
    if appel_parti && !ok {
        tracing::warn!(
            demande = format!("{cle:#018X}"), porte = format!("{porte:#018X}"),
            "SET_PLAYER_MODEL a repondu sans rien changer : il faut une \
             creation de ped, pas un changement de modele"
        );
    }
    // Et on cesse de le réclamer, sinon il reste en mémoire pour rien.
    let mut c = Call::new();
    c.cell(cle);
    // SAFETY: idem.
    unsafe { c.run(base, SET_MODEL_AS_NO_LONGER_NEEDED) };

    ui::MODMENU_PEAU_ATTENTE.store(0, Relaxed);
    ui::MODMENU_LAST_OK.store(ok, Relaxed);
    tracing::info!(cle = format!("{cle:#018X}"), joueur, ok, "apparence changee");
}

/// Releve tout ce que le jeu sait des deux heros, SANS rien changer.
///
/// Huit lectures, toutes par des natives verifiees a la main. Le journal
/// garde les valeurs brutes : ce sont elles qui diront si Jason et Lucia sont
/// des « personnages persistants » nommes par joaat, ou tout autre chose.
/// Voir `ACT_DIAG_HEROS`.
fn diag_heros(base: usize, ped: [u64; 2]) -> bool {
    let lire_ent = |adr: usize| -> [u64; 2] {
        let mut c = Call::new();
        // SAFETY: fil de script elu ; adresse verifiee a la main dans la table.
        if unsafe { c.run(base, adr) } { c.as_entity() } else { [0, 0] }
    };
    let lire_int = |adr: usize| -> i32 {
        let mut c = Call::new();
        // SAFETY: idem.
        if unsafe { c.run(base, adr) } { c.as_int() } else { 0 }
    };
    let hash_de_ped = |cible: [u64; 2]| -> i32 {
        let mut c = Call::new();
        c.entity(cible);
        // SAFETY: idem.
        if unsafe { c.run(base, GET_PERSCHAR_CHARACTER_HASH) } { c.as_int() } else { 0 }
    };

    let autre = lire_ent(GET_SECONDARY_PLAYER_PED);
    let joueur = lire_int(GET_PLAYER_INDEX);
    let bascule = lire_int(IS_PLAYER_SWITCH_IN_PROGRESS);

    tracing::info!(
        moi = format!("{:#X}:{:#X}", ped[0], ped[1]),
        autre = format!("{:#X}:{:#X}", autre[0], autre[1]),
        different = autre != ped && autre != [0, 0],
        joueur,
        bascule_en_cours = bascule,
        "DIAG HEROS 1-3 : les deux peds"
    );

    let h_moi = hash_de_ped(ped);
    let h_autre = if autre == [0, 0] { 0 } else { hash_de_ped(autre) };
    let nommer = |h: i32| -> &'static str {
        match h as u32 {
            MODELE_JASON => "modele JASON",
            MODELE_LUCIA => "modele LUCIA",
            JOAAT_JASON => "joaat jason",
            JOAAT_LUCIA => "joaat lucia",
            0 => "rien",
            _ => "inconnu",
        }
    };
    tracing::info!(
        hash_moi = format!("{h_moi:#010X}"), est_moi = nommer(h_moi),
        hash_autre = format!("{h_autre:#010X}"), est_autre = nommer(h_autre),
        "DIAG HEROS 4 : personnage de chaque ped"
    );

    // L'`int` de cette fonction est-il un index de joueur ou un indice de
    // heros ? On lit les trois premiers pour trancher.
    let mut par_joueur = [0i32; 3];
    for (i, sortie) in par_joueur.iter_mut().enumerate() {
        let mut c = Call::new();
        c.int(i as i32);
        // SAFETY: idem.
        *sortie = if unsafe { c.run(base, GET_PLAYER_CHARACTER_HASH) } { c.as_int() } else { 0 };
    }
    tracing::info!(
        pour_0 = format!("{:#010X}", par_joueur[0]),
        pour_1 = format!("{:#010X}", par_joueur[1]),
        pour_2 = format!("{:#010X}", par_joueur[2]),
        "DIAG HEROS 5 : personnage par index de joueur"
    );

    // Et dans l'autre sens : un hachage donne-t-il un ped ?
    for (nom, h) in [("jason", JOAAT_JASON), ("lucia", JOAAT_LUCIA)] {
        let mut c = Call::new();
        c.cell(u64::from(h));
        // SAFETY: idem.
        let e = if unsafe { c.run(base, GET_PERSISTENT_CHARACTER) } { c.as_entity() } else { [0, 0] };
        tracing::info!(
            nom, hash = format!("{h:#010X}"),
            ped = format!("{:#X}:{:#X}", e[0], e[1]),
            est_moi = e == ped, est_autre = e == autre,
            "DIAG HEROS 6 : personnage persistant par hachage"
        );
    }

    ui::MODMENU_LAST_OK.store(autre != [0, 0] && autre != ped, Relaxed);
    true
}

/// Donne le controle a l'autre heros. Voir `ACT_BASCULER`.
///
/// L'argument porte les trois drapeaux inconnus dans ses trois bits de poids
/// faible : le menu les fait varier sans recompiler.
fn basculer(base: usize, ped: [u64; 2], drapeaux: u64) -> bool {
    let mut c = Call::new();
    // SAFETY: fil de script elu.
    let autre = if unsafe { c.run(base, GET_SECONDARY_PLAYER_PED) } { c.as_entity() } else { [0, 0] };
    if autre == [0, 0] || autre == ped {
        tracing::warn!("bascule refusee : pas d autre heros sous la main");
        return false;
    }

    let mut c = Call::new();
    // SAFETY: idem.
    let en_cours = unsafe { c.run(base, IS_PLAYER_SWITCH_IN_PROGRESS) } && c.as_int() != 0;
    if en_cours {
        tracing::warn!("bascule refusee : le jeu en fait deja une");
        return false;
    }

    let mut c = Call::new();
    // SAFETY: idem.
    let joueur = if unsafe { c.run(base, GET_PLAYER_INDEX) } { c.as_int() } else { 0 };

    let (p2, p3, p4) = (drapeaux & 1 != 0, drapeaux & 2 != 0, drapeaux & 4 != 0);
    let mut c = Call::new();
    // SIX cellules : le ped est une ENTITE, donc deux. Comptees comme une
    // seule, l'appel en enverrait cinq et le jeu l'ignorerait EN SILENCE.
    c.int(joueur).entity(autre).flag(p2).flag(p3).flag(p4);
    // SAFETY: idem. Adresse PROBABLE (quatre sources tierces concordantes),
    // jamais appelee sur ce build : d'ou le journal detaille.
    let ok = unsafe { c.run(base, CHANGE_PLAYER_PED) };
    let repond = c.as_int();

    tracing::info!(
        joueur, cible = format!("{:#X}:{:#X}", autre[0], autre[1]),
        p2, p3, p4, ok, repond,
        "BASCULE : CHANGE_PLAYER_PED appelee"
    );
    ui::MODMENU_LAST_OK.store(ok && repond != 0, Relaxed);
    ok
}

fn entite_existe(base: usize, entite: [u64; 2]) -> bool {
    if entite == [0, 0] { return false; }
    let mut c = Call::new();
    c.entity(entite);
    // SAFETY: fil de script élu ; adresse de ce build.
    (unsafe { c.run(base, DOES_ENTITY_EXIST) }) && c.as_int() != 0
}

fn groupe_de(base: usize, ped: [u64; 2]) -> [u64; 2] {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu ; adresse de ce build.
    if unsafe { c.run(base, GET_PED_GROUP_INDEX) } { c.as_entity() } else { [0, 0] }
}

fn retirer_blip(base: usize) {
    let mut blip = COMPAGNON_BLIP.swap(0, Relaxed) as i32;
    if blip == 0 { return; }
    let mut c = Call::new();
    c.cell((&mut blip as *mut i32) as u64);
    // SAFETY: appel depuis le fil de script élu ; pointeur local valide.
    let _ = unsafe { c.run(base, REMOVE_BLIP) };
}

/// Pose un repère de carte sur le compagnon — en SONDANT le bon style.
///
/// # Pourquoi une sonde et pas un seul appel
///
/// Le 06/12 le blip ne s'affichait pas, et il y avait DEUX inconnues en même
/// temps, ce qui rend le diagnostic impossible à l'œil :
///
/// 1. **La forme de la clé.** Le code appelait `joaat("BLIP_STYLE_FRIENDLY")`,
///    une empreinte 32 bits. Or GTA 6 attend ailleurs du MurmurHash3 x64-128
///    (graine 0, 64 bits bas, nom en MINUSCULES) : c'est déjà ce qui avait
///    fait échouer en silence les modèles de ped, puis les armes. Deux fois
///    le même piège.
/// 2. **Le nom du style.** `BLIP_STYLE_FRIENDLY` est une supposition : aucun
///    nom de style de blip n'apparaît nulle part dans la base de savoir.
///
/// On essaie donc les candidats l'un après l'autre et on s'arrête au premier
/// que `DOES_BLIP_EXIST` confirme. Un style inconnu fait seulement rendre 0 à
/// la native, donc sonder ne risque rien. Le journal nomme le gagnant — et
/// la réponse vaudra sans doute aussi pour les armes.
///
/// La signature vient de la table : `BLIP_ADD_FOR_ENTITY` rva 0x44BC040,
/// **8 cellules**, `(uint, entity, uint, int, vector3, bool)`, rend un `int`,
/// confiance « corroborated ». Le compte de cellules du code était déjà bon :
/// seule la valeur du premier argument était en cause.
fn poser_blip(base: usize, pnj: [u64; 2]) {
    retirer_blip(base);

    /// Les styles à essayer, du plus probable au moins probable.
    /// Les valeurs 64 bits sont le Murmur3 x64-128 du nom en minuscules,
    /// calculé avec `/root/outils/murmur_modele.py`, dont l'algorithme est
    /// vérifié sur une clé connue (`player_story000_00` = 0x6B13B6B43F959856).
    const CANDIDATS: [(&str, u64); 5] = [
        ("murmur64 blip_style_friendly", 0xA298_B464_E5DF_E885),
        ("murmur64 blip_style_default", 0xCD3C_FAB8_8C65_E098),
        // Le style 0 : si la native accepte un défaut, c'est le plus sûr
        // moyen de voir UN point sur la carte, même sans la bonne couleur.
        ("defaut 0", 0),
        ("joaat32 BLIP_STYLE_FRIENDLY", joaat_const("BLIP_STYLE_FRIENDLY")),
        ("joaat32 blip_style_friendly", joaat_const("blip_style_friendly")),
    ];

    for (nom, style) in CANDIDATS {
        let mut c = Call::new();
        c.cell(style)
            .entity(pnj)
            .int(0)
            .int(0)
            .vector(0.0, 0.0, 0.0)
            .flag(false);
        // SAFETY: fil de script élu ; 8 cellules, comme la table l'annonce.
        let parti = unsafe { c.run(base, BLIP_ADD_FOR_ENTITY) };
        let blip = if parti { c.as_int() } else { 0 };

        let mut verif = Call::new();
        verif.int(blip);
        // SAFETY: idem.
        let existe =
            blip != 0 && unsafe { verif.run(base, DOES_BLIP_EXIST) } && verif.as_int() != 0;

        tracing::info!(
            essai = nom,
            style = format_args!("{style:#018X}"),
            parti,
            blip,
            existe,
            "compagnon : repère de carte, essai"
        );

        if existe {
            COMPAGNON_BLIP.store(i64::from(blip), Relaxed);
            tracing::info!(essai = nom, blip, "compagnon : repère de carte POSÉ");
            return;
        }
    }

    tracing::warn!(
        "compagnon : aucun des 5 styles n'a posé de repère. Le compte de \
         cellules (8) vient pourtant de la table et est confirmé. Piste \
         suivante : BLIP_ADD_FOR_COORDS (0x44BBFE0, 3 cellules, corroborated) \
         rafraîchi à chaque image, qui n'a pas besoin de style."
    );
}

/// `joaat` utilisable dans une constante.
///
/// La `joaat` ordinaire prend un `&str` à l'exécution ; ici il en faut une
/// que le compilateur sait calculer pour remplir `CANDIDATS`.
const fn joaat_const(nom: &str) -> u64 {
    let o = nom.as_bytes();
    let mut h: u32 = 0;
    let mut i = 0;
    while i < o.len() {
        let c = o[i];
        let c = if c.is_ascii_uppercase() { c + 32 } else { c };
        h = h.wrapping_add(c as u32);
        h = h.wrapping_add(h << 10);
        h ^= h >> 6;
        i += 1;
    }
    h = h.wrapping_add(h << 3);
    h ^= h >> 11;
    h = h.wrapping_add(h << 15);
    h as u64
}

/// Premiere etape du compagnon : Billy vise un passant et le recrute.
/// Aucun modele n'est change. Un resultat n'est annonce qu'apres relecture
/// du groupe, car `Call::run` signifie seulement « l'appel n'a pas plante ».
fn maintenant_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64).unwrap_or(0)
}

fn pnj_vise(base: usize, ped: [u64; 2]) -> Option<[u64; 2]> {
    let mut joueur = Call::new();
    let index = if unsafe { joueur.run(base, GET_PLAYER_INDEX) } { joueur.as_int() } else { return None };
    let mut vise = [0u64; 2];
    let mut c = Call::new();
    c.int(index).cell((&mut vise as *mut [u64; 2]) as u64);
    if !unsafe { c.run(base, GET_ENTITY_PLAYER_IS_FREE_AIMING_AT) } || c.as_int() == 0
        || vise == ped || !entite_existe(base, vise) {
        return None;
    }
    let mut c = Call::new();
    c.entity(vise);
    if !unsafe { c.run(base, IS_ENTITY_A_PED) } || c.as_int() == 0 { return None; }
    Some(vise)
}

fn memoriser_pnj_vise(base: usize, ped: [u64; 2]) {
    if let Some(vise) = pnj_vise(base, ped) {
        COMPAGNON_CIBLE_0.store(vise[0], Relaxed);
        COMPAGNON_CIBLE_1.store(vise[1], Relaxed);
        COMPAGNON_CIBLE_MS.store(maintenant_ms(), Relaxed);
    }
}

fn compagnon_recruter(base: usize, ped: [u64; 2]) -> bool {
    let ancien = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
    if entite_existe(base, ancien) {
        ui::COMPAGNON_ETAT.store(1, Relaxed);
        tracing::warn!("compagnon deja present : liberer avant de recruter un autre PNJ");
        return false;
    }

    let vise = pnj_vise(base, ped).or_else(|| {
        let age = maintenant_ms().saturating_sub(COMPAGNON_CIBLE_MS.load(Relaxed));
        if age > 15_000 { return None; }
        let cible = [COMPAGNON_CIBLE_0.load(Relaxed), COMPAGNON_CIBLE_1.load(Relaxed)];
        if cible != ped && entite_existe(base, cible) { Some(cible) } else { None }
    });
    let Some(vise) = vise else {
        ui::COMPAGNON_ETAT.store(2, Relaxed);
        tracing::info!("compagnon : aucun PNJ vise ou memorise depuis 15 s");
        return false;
    };

    let mut groupe = groupe_de(base, ped);
    let mut cree = false;
    if groupe == [0, 0] {
        let mut c = Call::new();
        c.int(0);
        // SAFETY: fil de script élu.
        if unsafe { c.run(base, CREATE_GROUP) } { groupe = c.as_entity(); }
        if groupe == [0, 0] {
            ui::COMPAGNON_ETAT.store(3, Relaxed);
            return false;
        }
        cree = true;
        let mut c = Call::new();
        c.entity(ped).entity(groupe).flag(false);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, SET_PED_AS_GROUP_LEADER) };
        if groupe_de(base, ped) != groupe {
            ui::COMPAGNON_ETAT.store(3, Relaxed);
            return false;
        }
    }
    let mut c = Call::new();
    c.entity(vise).entity(groupe);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_PED_AS_GROUP_MEMBER) };
    let ok = groupe_de(base, vise) == groupe;
    if ok {
        COMPAGNON_PED_0.store(vise[0], Relaxed);
        COMPAGNON_PED_1.store(vise[1], Relaxed);
        COMPAGNON_GROUPE_0.store(groupe[0], Relaxed);
        COMPAGNON_GROUPE_1.store(groupe[1], Relaxed);
        COMPAGNON_GROUPE_CREE.store(cree, Relaxed);
        ui::COMPAGNON_ETAT.store(1, Relaxed);
        ui::COMPAGNON_MODE.store(1, Relaxed);
        let mut c = Call::new();
        c.entity(vise).entity(ped).flag(true);
        unsafe { c.run(base, SET_PED_CAN_TELEPORT_TO_GROUP_LEADER) };
        poser_blip(base, vise);
    } else {
        ui::COMPAGNON_ETAT.store(3, Relaxed);
    }
    tracing::info!(vise = format!("{:#x}:{:#x}", vise[0], vise[1]), ok,
        groupe = format!("{:#x}:{:#x}", groupe[0], groupe[1]),
        "compagnon : recrutement");
    ok
}

fn compagnon_liberer(base: usize) -> bool {
    COMPAGNON_PROTECTION_ON.store(false, Relaxed);
    COMPAGNON_DEFENSE_CIBLE_0.store(0, Relaxed);
    COMPAGNON_DEFENSE_CIBLE_1.store(0, Relaxed);
    if COMPAGNON_COUP_DEBUT_MS.swap(0, Relaxed) != 0 {
        let cible = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
        let mut c = Call::new();
        c.entity(cible).int(33).flag(COMPAGNON_COUP_AMICAL_AVANT.load(Relaxed));
        unsafe { c.run(base, SET_PED_CONFIG_FLAG) };
        let mut c = Call::new();
        c.entity(cible).cell(COMPAGNON_COUP_GROUPE_AVANT.load(Relaxed));
        unsafe { c.run(base, SET_PED_RELATIONSHIP_GROUP_HASH) };
    }
    retirer_blip(base);
    let cible = [COMPAGNON_PED_0.swap(0, Relaxed), COMPAGNON_PED_1.swap(0, Relaxed)];
    let groupe = [COMPAGNON_GROUPE_0.swap(0, Relaxed), COMPAGNON_GROUPE_1.swap(0, Relaxed)];
    let cree = COMPAGNON_GROUPE_CREE.swap(false, Relaxed);
    if entite_existe(base, cible) {
        let mut c = Call::new();
        c.entity(cible);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, REMOVE_PED_FROM_GROUP) };
    }
    if cree && groupe != [0, 0] {
        let mut c = Call::new();
        c.entity(groupe);
        // SAFETY: groupe cree par ce module, jamais un groupe de mission.
        unsafe { c.run(base, REMOVE_GROUP) };
    }
    ui::COMPAGNON_ETAT.store(0, Relaxed);
    ui::COMPAGNON_MODE.store(0, Relaxed);
    tracing::info!("compagnon : libere");
    true
}

fn compagnon_cible(base: usize) -> Option<[u64; 2]> {
    let cible = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
    if entite_existe(base, cible) { Some(cible) } else {
        retirer_blip(base);
        ui::COMPAGNON_ETAT.store(0, Relaxed);
        ui::COMPAGNON_MODE.store(0, Relaxed);
        None
    }
}

fn compagnon_attendre(base: usize) -> bool {
    COMPAGNON_PROTECTION_ON.store(false, Relaxed);
    COMPAGNON_DEFENSE_CIBLE_0.store(0, Relaxed);
    COMPAGNON_DEFENSE_CIBLE_1.store(0, Relaxed);
    let Some(cible) = compagnon_cible(base) else { return false };
    let mut c = Call::new();
    c.entity(cible);
    unsafe { c.run(base, REMOVE_PED_FROM_GROUP) };
    let mut c = Call::new();
    c.entity(cible).int(-1);
    let ok = unsafe { c.run(base, TASK_STAND_STILL) };
    if ok {
        let mut c = Call::new();
        c.entity(cible).flag(true);
        unsafe { c.run(base, SET_PED_KEEP_TASK) };
        ui::COMPAGNON_MODE.store(2, Relaxed);
    }
    tracing::info!(ok, "compagnon : attendre");
    ok
}

fn compagnon_suivre(base: usize, ped: [u64; 2]) -> bool {
    let Some(cible) = compagnon_cible(base) else { return false };
    let groupe = [COMPAGNON_GROUPE_0.load(Relaxed), COMPAGNON_GROUPE_1.load(Relaxed)];
    if groupe == [0, 0] { return false; }
    let mut c = Call::new();
    c.entity(cible).flag(false);
    unsafe { c.run(base, SET_PED_KEEP_TASK) };
    let mut c = Call::new();
    c.entity(cible).int(1);
    unsafe { c.run(base, TASK_STAND_STILL) };
    let mut c = Call::new();
    c.entity(cible).entity(groupe);
    unsafe { c.run(base, SET_PED_AS_GROUP_MEMBER) };
    let ok = groupe_de(base, cible) == groupe && groupe_de(base, ped) == groupe;
    if ok { ui::COMPAGNON_MODE.store(1, Relaxed); }
    tracing::info!(ok, "compagnon : suivre");
    ok
}

fn compagnon_rappeler(base: usize, ped: [u64; 2]) -> bool {
    let Some(cible) = compagnon_cible(base) else { return false };
    let Some((x, y, z)) = ou_suis_je(base, ped) else { return false };
    let Some((cx, cy, cz)) = ou_suis_je(base, cible) else { return false };
    let dist2 = (x-cx)*(x-cx) + (y-cy)*(y-cy) + (z-cz)*(z-cz);
    if dist2 < 100.0 { return compagnon_suivre(base, ped); }
    // L'utilisateur doit demander explicitement le rappel. Jamais de
    // teleportation automatique pendant une mission ou en voiture.
    let ok = poser(base, cible, x + 1.5, y + 1.5, z + 0.3)
        && compagnon_suivre(base, ped);
    tracing::info!(ok, distance = dist2.sqrt(), "compagnon : rappeler");
    ok
}

fn sante_entite(base: usize, ped: [u64; 2]) -> Option<i32> {
    let mut c = Call::new();
    c.entity(ped);
    if unsafe { c.run(base, GET_ENTITY_HEALTH) } { Some(c.as_int()) } else { None }
}

/// Ordre d'essai : le compagnon ne doit donner qu'un coup à mains nues.
/// Le suivi normal reprend dès le premier dégât confirmé, ou au plus tard
/// après deux secondes si le coup n'atteint pas le joueur.
fn compagnon_un_coup(base: usize, ped: [u64; 2]) -> bool {
    let Some(cible) = compagnon_cible(base) else { return false };
    if COMPAGNON_COUP_DEBUT_MS.load(Relaxed) != 0 { return false; }
    let (Some((x, y, z)), Some((cx, cy, cz)), Some(sante)) =
        (ou_suis_je(base, ped), ou_suis_je(base, cible), sante_entite(base, ped)) else { return false };
    if (x-cx).powi(2) + (y-cy).powi(2) > 3.0f32.powi(2) || (z-cz).abs() > 2.0 { return false; }
    // Un PNJ armé pourrait tirer. On lui impose les poings avant le combat.
    let mut c = Call::new();
    c.entity(cible).cell(0xA271_9263).flag(true).cell(0).flag(false).flag(false).cell(0);
    if !unsafe { c.run(base, SET_CURRENT_PED_WEAPON) } { return false; }
    let mut c = Call::new();
    c.entity(cible).int(33);
    let amical_avant = if unsafe { c.run(base, GET_PED_CONFIG_FLAG) } { c.as_int() != 0 } else { return false; };
    let mut c = Call::new();
    c.entity(cible);
    let groupe_avant = if unsafe { c.run(base, GET_PED_RELATIONSHIP_GROUP_HASH) } { c.as_int() as u32 } else { return false; };
    let mut c = Call::new();
    c.entity(cible).int(33).flag(true);
    if !unsafe { c.run(base, SET_PED_CONFIG_FLAG) } { return false; }
    let mut c = Call::new();
    c.entity(cible).cell(u64::from(HATES_PLAYER_GROUP));
    unsafe { c.run(base, SET_PED_RELATIONSHIP_GROUP_HASH) };
    let mut c = Call::new();
    c.entity(cible).entity(ped);
    let relation = if unsafe { c.run(base, GET_RELATIONSHIP_BETWEEN_PEDS) } { c.as_int() } else { -1 };
    let mut c = Call::new();
    c.entity(cible);
    if !unsafe { c.run(base, REMOVE_PED_FROM_GROUP) } {
        let mut c = Call::new();
        c.entity(cible).int(33).flag(amical_avant);
        unsafe { c.run(base, SET_PED_CONFIG_FLAG) };
        let mut c = Call::new();
        c.entity(cible).cell(u64::from(groupe_avant));
        unsafe { c.run(base, SET_PED_RELATIONSHIP_GROUP_HASH) };
        return false;
    }
    let mut c = Call::new();
    c.entity(ped);
    unsafe { c.run(base, CLEAR_ENTITY_LAST_DAMAGE_ENTITY) };
    let mut c = Call::new();
    c.entity(cible).entity(ped).cell(0).int(0).int(0).int(0);
    let ok = unsafe { c.run(base, TASK_COMBAT_PED) };
    if ok {
        COMPAGNON_COUP_AMICAL_AVANT.store(amical_avant, Relaxed);
        COMPAGNON_COUP_GROUPE_AVANT.store(u64::from(groupe_avant), Relaxed);
        COMPAGNON_COUP_SANTE.store(i64::from(sante), Relaxed);
        COMPAGNON_COUP_DEBUT_MS.store(maintenant_ms().max(1), Relaxed);
        tracing::info!(groupe_avant = format_args!("{groupe_avant:#x}"), relation,
            "compagnon : essai d'un coup à mains nues commencé");
    } else {
        let mut c = Call::new();
        c.entity(cible).int(33).flag(amical_avant);
        unsafe { c.run(base, SET_PED_CONFIG_FLAG) };
        let mut c = Call::new();
        c.entity(cible).cell(u64::from(groupe_avant));
        unsafe { c.run(base, SET_PED_RELATIONSHIP_GROUP_HASH) };
        compagnon_suivre(base, ped);
    }
    ok
}

fn compagnon_coup_suite(base: usize, ped: [u64; 2]) {
    let debut = COMPAGNON_COUP_DEBUT_MS.load(Relaxed);
    if debut == 0 { return; }
    let cible = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
    if !entite_existe(base, cible) {
        COMPAGNON_COUP_DEBUT_MS.store(0, Relaxed);
        return;
    }
    let mut c = Call::new();
    c.entity(ped).entity(cible).flag(false).flag(false);
    let a_touche = unsafe { c.run(base, HAS_ENTITY_BEEN_DAMAGED_BY_ENTITY) } && c.as_int() != 0;
    let vie_baisse = sante_entite(base, ped)
        .is_some_and(|v| i64::from(v) < COMPAGNON_COUP_SANTE.load(Relaxed));
    let timeout = maintenant_ms().saturating_sub(debut) >= 4_000;
    if !(a_touche || vie_baisse || timeout) { return; }
    COMPAGNON_COUP_DEBUT_MS.store(0, Relaxed);
    let mut c = Call::new();
    c.entity(cible);
    let combat_rapproche = unsafe { c.run(base, IS_PED_IN_MELEE_COMBAT) } && c.as_int() != 0;
    let mut c = Call::new();
    c.entity(cible).flag(false).flag(false);
    unsafe { c.run(base, CLEAR_PED_TASKS) };
    let mut c = Call::new();
    c.entity(cible).int(33).flag(COMPAGNON_COUP_AMICAL_AVANT.load(Relaxed));
    unsafe { c.run(base, SET_PED_CONFIG_FLAG) };
    let mut c = Call::new();
    c.entity(cible).cell(COMPAGNON_COUP_GROUPE_AVANT.load(Relaxed));
    unsafe { c.run(base, SET_PED_RELATIONSHIP_GROUP_HASH) };
    let suit = compagnon_suivre(base, ped);
    if suit && COMPAGNON_PROTECTION_ON.load(Relaxed) { ui::COMPAGNON_MODE.store(3, Relaxed); }
    tracing::info!(a_touche, vie_baisse, timeout, combat_rapproche, suit, "compagnon : fin de l'essai d'un coup");
}

/// Don direct à un PNJ non joueur, puis vérification dans son inventaire.
fn compagnon_equiper(base: usize) -> bool {
    let Some(cible) = compagnon_cible(base) else { return false };
    // 10/12 (Billy : « le garde du corps a une mitraillette avec balles infinies ») : mitraillette
    // d'assaut d'abord, le pistolet de service seulement si elle manque.
    let arme = ["weapon_smg_assault", "weapon_smg_combatpdw", "weapon_pistol_service"]
        .iter().find_map(|n| ui::armes::ARMES.iter().find(|a| a.interne == *n));
    let Some(arme) = arme else { return false };
    // 10/12 : le journal disait « possede=false » à chaque fois : GIVE_WEAPON_COLLECTION_TO_PED ne donne
    // rien dans ce build. On passe par le même chemin que le don d'arme au joueur (VI_GIVE_ITEM_TO_PED_ASYNC).
    if let Some(i) = ui::armes::ARMES.iter().position(|a| std::ptr::eq(a, arme)) {
        let lance = donner_arme(base, cible, i);
        tracing::info!(lance, arme = arme.interne, "compagnon : arme par la voie du joueur");
    }
    let mut c = Call::new();
    c.entity(cible).cell(arme.cle).int(9999);
    let parti = unsafe { c.run(base, GIVE_WEAPON_COLLECTION_TO_PED) };
    let mut c = Call::new();
    c.entity(cible).cell(arme.cle).int(0).flag(false);
    let possede = unsafe { c.run(base, HAS_PED_GOT_WEAPON) } && c.as_int() != 0;
    if possede {
        let mut c = Call::new();
        c.entity(cible).cell(arme.cle).flag(true).cell(0).flag(false).flag(false).cell(0);
        unsafe { c.run(base, SET_CURRENT_PED_WEAPON) };
    }
    // Chargeur infini : il ne recharge jamais et ne tombe jamais à sec.
    let mut c = Call::new();
    c.entity(cible).flag(true);
    // SAFETY: fil de script élu ; même forme que pour le joueur (MUNITIONS INFINIES).
    unsafe { c.run(base, SET_PED_INFINITE_AMMO_CLIP) };
    // 10/12 : l'arme donnée interrompait sa tâche (Billy : « quand je lui donne l'arme il reste bloqué »).
    ESC_ORDRE_MS[0].store(0, Relaxed);
    tracing::info!(parti, possede, arme = arme.interne, "compagnon : équipement");
    possede
}

fn compagnon_proteger(base: usize, ped: [u64; 2]) -> bool {
    if !compagnon_suivre(base, ped) { return false; }
    let arme = compagnon_equiper(base);
    COMPAGNON_PROTECTION_ON.store(true, Relaxed);
    COMPAGNON_DEFENSE_CIBLE_0.store(0, Relaxed);
    COMPAGNON_DEFENSE_CIBLE_1.store(0, Relaxed);
    COMPAGNON_DEFENSE_MS.store(0, Relaxed);
    ui::COMPAGNON_MODE.store(3, Relaxed);
    tracing::info!(arme, "compagnon : protection activée");
    true
}

fn compagnon_attaquer_cible(base: usize, ped: [u64; 2]) -> bool {
    let Some(compagnon) = compagnon_cible(base) else { return false };
    let vise = pnj_vise(base, ped).or_else(|| {
        if maintenant_ms().saturating_sub(COMPAGNON_CIBLE_MS.load(Relaxed)) > 15_000 { return None; }
        let cible = [COMPAGNON_CIBLE_0.load(Relaxed), COMPAGNON_CIBLE_1.load(Relaxed)];
        if entite_existe(base, cible) { Some(cible) } else { None }
    });
    let Some(vise) = vise else { return false };
    if vise == compagnon || vise == ped { return false; }
    let mut c = Call::new();
    c.entity(compagnon);
    if !unsafe { c.run(base, REMOVE_PED_FROM_GROUP) } { return false; }
    let mut c = Call::new();
    c.entity(compagnon).entity(vise).cell(0).int(0).int(0).int(0);
    let parti = unsafe { c.run(base, TASK_COMBAT_PED) };
    if parti {
        COMPAGNON_PROTECTION_ON.store(true, Relaxed);
        COMPAGNON_DEFENSE_CIBLE_0.store(vise[0], Relaxed);
        COMPAGNON_DEFENSE_CIBLE_1.store(vise[1], Relaxed);
        COMPAGNON_DEFENSE_CIBLE_MS.store(maintenant_ms(), Relaxed);
        ui::COMPAGNON_MODE.store(3, Relaxed);
    } else {
        compagnon_suivre(base, ped);
    }
    tracing::info!(parti, "compagnon : attaque de la cible visée");
    parti
}

fn compagnon_defense_suite(base: usize, ped: [u64; 2]) {
    if !COMPAGNON_PROTECTION_ON.load(Relaxed) || COMPAGNON_COUP_DEBUT_MS.load(Relaxed) != 0 { return; }
    let maintenant = maintenant_ms();
    let cible_manuelle = [COMPAGNON_DEFENSE_CIBLE_0.load(Relaxed), COMPAGNON_DEFENSE_CIBLE_1.load(Relaxed)];
    if cible_manuelle != [0, 0] {
        if entite_existe(base, cible_manuelle)
            && sante_entite(base, cible_manuelle).is_some_and(|vie| vie > 0)
            && maintenant.saturating_sub(COMPAGNON_DEFENSE_CIBLE_MS.load(Relaxed)) < 20_000 {
            return;
        }
        COMPAGNON_DEFENSE_CIBLE_0.store(0, Relaxed);
        COMPAGNON_DEFENSE_CIBLE_1.store(0, Relaxed);
        if compagnon_suivre(base, ped) { ui::COMPAGNON_MODE.store(3, Relaxed); }
    }
    if maintenant.saturating_sub(COMPAGNON_DEFENSE_MS.load(Relaxed)) < 4_000 { return; }
    COMPAGNON_DEFENSE_MS.store(maintenant, Relaxed);
    let Some(cible) = compagnon_cible(base) else {
        COMPAGNON_PROTECTION_ON.store(false, Relaxed);
        return;
    };
    let mut c = Call::new();
    c.entity(ped);
    let recherche = if unsafe { c.run(base, GET_PLAYER_WANTED_LEVEL) } { c.as_int() } else { 0 };
    if recherche <= 0 { return; }
    let Some((x, y, z)) = ou_suis_je(base, ped) else { return };
    let mut c = Call::new();
    c.entity(cible).vector(x, y, z).float(35.0).int(0).int(0).int(0).int(0).float(0.0);
    let parti = unsafe { c.run(base, TASK_COMBAT_HATED_TARGETS) };
    tracing::info!(recherche, parti, "compagnon : défense contre cibles hostiles proches");
}

fn act(base: usize, ped: [u64; 2]) {
    let what = ui::MODMENU_ACTION.swap(0, Relaxed);
    if what == 0 {
        return;
    }
    let arg = ui::MODMENU_ARG.load(Relaxed);
    let ok = match what {
        ui::ACT_SOIGNER => soigner(base, ped),
        ui::ACT_TP_REPERE => tp_repere(base, ped),
        ui::ACT_TP_PROPRE => tp_propre(base, ped),
        ui::ACT_TP_AVANT => tp_relatif(base, ped, 50.0, 0.0),
        ui::ACT_TP_HAUT => tp_relatif(base, ped, 0.0, 10.0),
        ui::ACT_TP_BAS => tp_relatif(base, ped, 0.0, -10.0),
        ui::ACT_SAUVER => sauver(base, ped, arg as usize),
        ui::ACT_RAPPELER => rappeler(base, ped, arg as usize),
        ui::ACT_POLICE_OFF => police_off(base, ped),
        ui::ACT_HEURE => heure(base, arg as i32),
        ui::ACT_RALENTI => ralenti(base, f32::from_bits(arg as u32)),
        ui::ACT_GRAVITE => gravite(base, arg as i32),
        ui::ACT_NETTOYER => nettoyer(base, ped),
        ui::ACT_SAUT => saut(base, ped),
        ui::ACT_FEU => feu(base, ped),
        ui::ACT_EXPLOSION => explosion(base, ped),
        ui::ACT_PRECISION => precision(base, ped),
        ui::ACT_METEO => meteo(base, arg as usize),
        ui::ACT_HORLOGE => horloge(base, arg != 0),
        ui::ACT_VENT => vent(base, f32::from_bits(arg as u32)),
        ui::ACT_V_REPARER => voiture_simple(base, SET_VEHICLE_FIXED, None),
        ui::ACT_V_LAVER => voiture_simple(base, SET_VEHICLE_DIRT_LEVEL, Some(0.0)),
        ui::ACT_V_MOTEUR => voiture_simple(base, SET_VEHICLE_ENGINE_HEALTH, Some(1000.0)),
        ui::ACT_V_ROUES => voiture_roues(base),
        ui::ACT_V_POUSSER => voiture_pousser(base),
        ui::ACT_ESSAI => essai(base, ped, arg as usize),
        ui::ACT_POUVOIR => pouvoir(base, ped, arg),
        ui::ACT_DIAG_HEROS => diag_heros(base, ped),
        ui::ACT_DIAG_VITALES => diag_vitales(base, ped),
        ui::ACT_BASCULER => basculer(base, ped, arg),
        ui::ACT_NOCLIP => noclip(base, ped, arg != 0),
        ui::ACT_APPARENCE => {
            tracing::warn!("apparence desactivee : SET_PLAYER_MODEL n'a pas change le ped et a precede un crash");
            false
        },
        ui::ACT_ARME => donner_arme(base, ped, arg as usize),
        ui::ACT_ARGENT => donner_argent(base, ped, arg),
        ui::ACT_LIQUIDE => argent_poser(base, portefeuille::Poche::Liquide, arg),
        ui::ACT_BANQUE => argent_poser(base, portefeuille::Poche::Banque, arg),
        ui::ACT_ARGENT_LIRE => argent_lire(base),
        ui::ACT_VEHICULE => vehicule_creer(base, ped, arg as usize),
        ui::ACT_DEVENIR => devenir(base, ped, arg as usize),
        ui::ACT_GARDEROBE_LIRE => garderobe_lire(base, ped),
        ui::ACT_GARDEROBE_PORTER => garderobe_porter(base, arg as usize, true),
        ui::ACT_GARDEROBE_RETIRER => garderobe_porter(base, arg as usize, false),
        ui::ACT_HABIT_RETIRER_AUSSI => tenue_aussi(arg),
        ui::ACT_PREMIERE => crate::premiere::basculer(base, arg != 0),
        // 11/12 : habits par MetaPed (méthode Kerosene). L'ancien chemin
        // « tenue complète » (tenue_changer) n'est plus appelé : il faisait planter.
        ui::ACT_HABIT_CHANGER => mp_changer(base, ped, arg, false),
        ui::ACT_HABIT_ENLEVER => mp_changer(base, ped, arg, true),
        ui::ACT_TENUE_LIRE => mp_lire(base, ped) || tenue_lire(base, ped),
        ui::ACT_REDEVENIR => redevenir(base, ped),
        ui::ACT_CHAUFFEUR => chauffeur(base, ped),
        ui::ACT_CHIEN => chien(base, ped, arg),
        ui::ACT_TP_COORD => {
            let x = (arg & 0x1F_FFFF) as f32 / 100.0 - 10_000.0;
            let y = ((arg >> 21) & 0x1F_FFFF) as f32 / 100.0 - 10_000.0;
            let z = (arg >> 42) as f32 / 100.0 - 1_000.0;
            tp_moi(base, ped, x, y, z)
        }
        ui::ACT_FAIRE_APPARAITRE => apparaitre(base, ped, arg),
        ui::ACT_PERSO_PERMANENT => { PERMANENT.store(arg as i64 - 1, Relaxed); PERM_ESSAIS.store(0, Relaxed); true }
        ui::ACT_NOCLIP_VITESSE => { NOCLIP_VITESSE_CHOISIE.store(arg.clamp(1, 20), Relaxed); true }
        ui::ACT_COMPAGNON_RECRUTER => compagnon_recruter(base, ped),
        ui::ACT_COMPAGNON_LIBERER => compagnon_liberer(base),
        ui::ACT_COMPAGNON_SUIVRE => {
            COMPAGNON_PROTECTION_ON.store(false, Relaxed);
            COMPAGNON_DEFENSE_CIBLE_0.store(0, Relaxed);
            COMPAGNON_DEFENSE_CIBLE_1.store(0, Relaxed);
            compagnon_suivre(base, ped)
        },
        ui::ACT_COMPAGNON_ATTENDRE => compagnon_attendre(base),
        ui::ACT_COMPAGNON_RAPPELER => compagnon_rappeler(base, ped),
        ui::ACT_COMPAGNON_UN_COUP => compagnon_un_coup(base, ped),
        ui::ACT_COMPAGNON_EQUIPER => compagnon_equiper(base),
        ui::ACT_COMPAGNON_PROTEGER => compagnon_proteger(base, ped),
        ui::ACT_COMPAGNON_ATTAQUER_CIBLE => compagnon_attaquer_cible(base, ped),
        ACT_RECETTE => recette(base, ped, arg),
        _ => false,
    };
    ui::MODMENU_LAST_OK.store(ok, Relaxed);
}

/// **Poser un montant d'argent**, par l'inventaire du jeu.
///
/// Voie Kerosene (`portefeuille.rs`), celle qui marche. L'ancienne
/// (`donner_argent`, `SET_PED_MONEY`) est gardee juste au-dessous : elle
/// ecrit un autre champ, « l'argent que ce ped porte sur lui », et n'a
/// jamais touche le portefeuille du joueur.
///
/// On rend vrai seulement si **le compteur du jeu** a suivi. Un ok qui ne
/// veut rien dire, Billy en a deja eu assez avec les armes.
fn argent_poser(base: usize, poche: portefeuille::Poche, arg: u64) -> bool {
    let montant = arg.min(portefeuille::PLAFOND_BANQUE as u64) as i64;
    let (reponse, avant, apres) = portefeuille::regler(base, poche, true, montant);
    let ok = reponse == portefeuille::Reponse::Ok && apres != avant;
    tracing::info!(montant, avant, apres, ok, phrase = reponse.phrase(), "argent pose");
    ok
}

/// Lire les quatre compteurs d'argent du jeu, sans rien changer.
fn argent_lire(base: usize) -> bool {
    match portefeuille::lire(base) {
        Some([liquide, banque, planque, total]) => {
            tracing::info!(liquide, banque, planque, total, "argent du joueur");
            true
        },
        None => {
            tracing::warn!("argent : lecture impossible (pas le bon build, ou pas de personnage)");
            false
        },
    }
}

/// Lit l'argent liquide que le jeu attribue a ce ped.
///
/// Rend `None` si la native ne repond pas, ce qui n'est pas la meme chose
/// que zero : un portefeuille vide et une lecture ratee ne se soignent pas
/// pareil.
fn lire_argent(base: usize, ped: [u64; 2]) -> Option<i32> {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu ; adresse relevée dans la table des natives.
    if !unsafe { c.run(base, GET_PED_MONEY) } {
        return None;
    }
    Some(c.as_int())
}

/// Se donner de l'argent, et VERIFIER tout de suite si ca a pris.
///
/// Le montant arrive du canal en u64 ; le jeu, lui, rend un entier 32 bits.
/// On borne donc a `i32::MAX` au lieu de laisser un grand nombre se replier
/// en negatif : se retrouver avec une dette parce qu'on a demande trop,
/// ce serait la triche a l'envers.
///
/// La verification n'est pas du luxe : c'est tout l'interet de cet ordre.
/// Personne n'a jamais appele ces deux natives sur ce build, et le plus
/// probable est qu'elles touchent l'argent « que ce ped porte sur lui »
/// plutot que le portefeuille du joueur (voir `ui::ACT_ARGENT`). En lisant
/// avant et apres, un seul clic de Billy nous dit laquelle des deux voies
/// est la bonne, au lieu d'une soiree a deviner.
///
/// On rend vrai seulement si la relecture confirme. Billy a deja perdu du
/// temps sur un « ok=true » qui ne voulait rien dire, avec les armes : ici
/// `ok` veut dire « j'ai revu la valeur changee », pas « l'appel n'a pas
/// plante ».
fn donner_argent(base: usize, ped: [u64; 2], demande: u64) -> bool {
    let montant = demande.min(i32::MAX as u64) as i32;
    let avant = lire_argent(base, ped);

    let mut c = Call::new();
    c.entity(ped).cell(montant as u64);
    // SAFETY: fil de script élu ; adresse relevée dans la table des natives.
    let appel_parti = unsafe { c.run(base, SET_PED_MONEY) };

    let apres = lire_argent(base, ped);
    let vraiment_change = matches!((avant, apres), (Some(a), Some(b)) if a != b);
    let ok = vraiment_change && apres == Some(montant);

    tracing::info!(
        montant,
        avant = avant.map_or("illisible".to_string(), |v| v.to_string()),
        apres = apres.map_or("illisible".to_string(), |v| v.to_string()),
        appel_parti,
        vraiment_change,
        ok,
        "on se donne de l'argent"
    );
    if appel_parti && !vraiment_change {
        tracing::warn!(
            "l'argent n'a pas bouge : SET_PED_MONEY ne touche pas ce portefeuille. \
             Voie suivante = l'inventaire (oakboat player_progress.cpp, \
             0x00B1EF00(inventaire, 0x7C407083, 0x96F2DE61))"
        );
    }
    ok
}

/// Donne une arme au joueur, la lui met en main, et remplit le chargeur.
///
/// Les trois appels sont faits meme si le premier dit non : l'adresse du don
/// n'est que « guide », et on prefere voir l'arme arriver sans que le jeu
/// l'avoue plutot que de renoncer sur une reponse qui ne veut peut-etre rien
/// dire. On rend vrai si l'un des trois a repondu.
/// Où en est le don d'arme en cours. 0 = rien, 1 = tâche lancée.
static ARME_ETAPE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Le porteur de la poignée forte, à garder tel quel jusqu'au désépinglage.
static ARME_PORTEUR: [AtomicU64; 4] = [
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
    AtomicU64::new(0),
];
static ARME_POIGNEE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static ARME_IMAGE0: std::sync::atomic::AtomicI64 = std::sync::atomic::AtomicI64::new(0);
/// L'indice de l'arme demandée, pour la mettre en main une fois reçue.
static ARME_INDICE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// 10/12 : à qui on donne l'arme (le joueur, ou le garde du corps). [0,0] = le joueur.
static ARME_CIBLE: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// Combien d'images on laisse à la tâche. Kerosene en donne 90 ; un don
/// répond normalement en quelques images.
const ARME_IMAGES_MAX: i64 = 90;

/// Donne une arme au joueur — par l'INVENTAIRE, la seule voie qui marche.
///
/// # Pourquoi tout a changé ici
///
/// On appelait `_GIVE_WEAPON_COLLECTION_TO_PED`. Le jeu répondait `oui` et
/// Billy n'avait rien. La réponse est écrite noir sur blanc dans
/// `src/weapons.cpp` de **Kerosene** (licence MIT, même build que nous) :
/// cette native **ne touche pas l'inventaire d'un personnage HISTOIRE**.
/// Billy joue Lucia — on tapait à côté depuis le début.
///
/// La vraie voie passe par `VI_GIVE_ITEM_TO_PED_ASYNC` : dans GTA VI une
/// arme est un **objet d'inventaire**, et on le donne en montant une tâche
/// asynchrone qui réclame un jeton de type trouvé à l'exécution (voir
/// [`vspawn`]). Chez eux, testé en jeu le 02/12/2026.
///
/// # Pourquoi une machine à états
///
/// La tâche met quelques images à aboutir. Kerosene boucle avec `WAIT(0)`,
/// ce qui rend la main au jeu entre deux tours. Nous, on tourne dans le fil
/// de script élu pendant une seule image : boucler ici figerait le jeu. On
/// lance donc la tâche sur une image, et [`armes_suite`] la surveille aux
/// images suivantes — exactement le patron déjà employé par `tp_propre`.
/// **Lire la garde-robe du personnage** et la publier pour BillyCheat.
///
/// Porté de `wardrobe.cpp` de Kerosene (MIT). Voir [`crate::garderobe`]
/// pour l'arbre de l'inventaire et la limite connue (l'apparence a
/// l'ecran ne suit pas toujours).
fn garderobe_lire(base: usize, ped: [u64; 2]) -> bool {
    use crate::garderobe as g;

    g::oublier();
    if ped == [0, 0] {
        return false;
    }
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    let ok = unsafe { c.run(base, g::GET_INVENTORY_ID) };
    let inv = if ok { c.as_int() } else { -1 };
    if inv < 0 {
        tracing::warn!("garde-robe : ce personnage n'en a pas (seuls les heros en ont une)");
        return false;
    }

    // N'importe quelle garde-robe, puis on remonte jusqu'a la racine.
    let zero = [0u64; 4];
    let mut gid = [0u64; 4];
    let mut c = Call::new();
    c.cell(inv as u32 as u64)
        .cell(zero.as_ptr() as u64)
        .cell(u64::from(g::ITEM_GARDEROBE))
        .cell(u64::from(g::CASE_GARDEROBE))
        .cell(gid.as_mut_ptr() as u64);
    // SAFETY: fil de script élu ; 5 cellules, ce que la table annonce.
    if !unsafe { c.run(base, g::GUID_FROM_ITEM) } || c.as_int() == 0 {
        tracing::warn!("garde-robe : aucune dans l'inventaire de ce personnage");
        return false;
    }
    let mut e = g::Entree::vide();
    for _ in 0..8 {
        if !lire_entree(base, inv, &gid, &mut e) || !e.a_un_parent() {
            break;
        }
        let p = e.guid_parent();
        gid = [p[0], p[1], 0, 0];
    }

    let mut racine = g::Entree::vide();
    if !lire_entree(base, inv, &gid, &mut racine) {
        tracing::warn!("garde-robe : racine illisible");
        return false;
    }

    // Chaque personnage sous la racine, chaque garde-robe sous lui, chaque
    // piece sous elle. On publie tout : BillyCheat trie.
    let mut n = 0usize;
    let mut portees = 0usize;
    for i in 0..racine.enfants().min(64) {
        let mut perso = g::Entree::vide();
        if !lire_enfant(base, inv, &racine.guid(), i as i32, &mut perso)
            || perso.objet() != g::ITEM_PERSONNAGE
        {
            continue;
        }
        for j in 0..perso.enfants().min(256) {
            let mut armoire = g::Entree::vide();
            if !lire_enfant(base, inv, &perso.guid(), j as i32, &mut armoire)
                || armoire.objet() != g::ITEM_GARDEROBE
            {
                continue;
            }
            for k in 0..armoire.enfants().min(8192) {
                let mut piece = g::Entree::vide();
                if !lire_enfant(base, inv, &armoire.guid(), k as i32, &mut piece) {
                    continue;
                }
                if piece.porte() {
                    portees += 1;
                }
                if !g::publier(n, piece.objet(), piece.case_(), piece.porte(), piece.guid()) {
                    break;
                }
                n += 1;
            }
        }
    }
    g::TABLE[0].store(n as u64, Relaxed);
    g::TABLE[1].store(inv as u32 as u64, Relaxed);
    tracing::info!(inv, pieces = n, portees, "garde-robe lue");
    n > 0
}

/// Lire une entree d'inventaire par son GUID.
fn lire_entree(base: usize, inv: i32, guid: &[u64; 4], sortie: &mut crate::garderobe::Entree) -> bool {
    *sortie = crate::garderobe::Entree::vide();
    let mut c = Call::new();
    c.cell(inv as u32 as u64)
        .cell(guid.as_ptr() as u64)
        .cell(sortie.o.as_mut_ptr() as u64)
        .flag(false);
    // SAFETY: fil de script élu ; 4 cellules, ce que la table annonce.
    unsafe { c.run(base, crate::garderobe::GET_ITEM) && c.as_int() != 0 }
}

/// Lire la n-ieme entree fille.
fn lire_enfant(
    base: usize,
    inv: i32,
    guid: &[u64; 2],
    i: i32,
    sortie: &mut crate::garderobe::Entree,
) -> bool {
    *sortie = crate::garderobe::Entree::vide();
    let g4 = [guid[0], guid[1], 0u64, 0u64];
    let mut c = Call::new();
    c.cell(inv as u32 as u64)
        .cell(g4.as_ptr() as u64)
        .int(i)
        .cell(sortie.o.as_mut_ptr() as u64);
    // SAFETY: fil de script élu ; 4 cellules, ce que la table annonce.
    unsafe { c.run(base, crate::garderobe::GET_CHILD) && c.as_int() != 0 }
}

/// **Enfiler une piece** deja publiee. L'argument est son rang.
fn garderobe_porter(base: usize, i: usize, mettre: bool) -> bool {
    use crate::garderobe as g;
    let Some(guid) = g::guid_publie(i) else {
        tracing::warn!(rang = i, "garde-robe : rang inconnu, relis la garde-robe d'abord");
        return false;
    };
    let inv = g::TABLE[1].load(Relaxed) as u32 as i32;
    let g4 = [guid[0], guid[1], 0u64, 0u64];
    let mut c = Call::new();
    c.cell(inv as u32 as u64)
        .cell(g4.as_ptr() as u64)
        .flag(mettre)
        .cell(0);
    // SAFETY: fil de script élu ; 4 cellules, ce que la table annonce.
    let ok = unsafe { c.run(base, g::EQUIP) };
    tracing::info!(rang = i, mettre, ok, rendu = c.as_int(), "garde-robe : habillage");
    if ok {
        // Le drapeau « porte » de notre table suit, pour que BillyCheat
        // l'affiche tout de suite sans relire tout l'arbre.
        g::TABLE[2 + i * 4 + 1].store(u64::from(mettre), Relaxed);
    }
    ok
}

/// **Devenir n'importe quel personnage du jeu.**
///
/// Porte de `setPlayerModel` dans `game.cpp` de Kerosene (MIT).
///
/// # Pourquoi notre ancienne facon plantait
///
/// On appelait `SET_PLAYER_MODEL`. Le 06/12 ca ne changeait pas le ped et
/// precedait un crash, et le bouton avait ete desactive. Kerosene ne
/// l'utilise pas DU TOUT. Leur facon de faire :
///
/// 1. creer un ped du modele voulu, juste a cote (un peu plus haut, pour ne
///    pas le faire naitre dans la capsule de Billy) ;
/// 2. **donner la commande du joueur a ce ped** (`CHANGE_PLAYER_PED`) ;
/// 3. cacher l'ancien corps et reposer le nouveau exactement ou Billy etait.
///
/// L'ancien corps est **cache, pas supprime** : c'est le personnage de
/// l'histoire, et le supprimer casserait la partie.
///
/// Tout ca prend plusieurs images (creation asynchrone, puis la commande
/// qui met un moment a passer), d'ou la machine a etats dans
/// [`devenir_suite`].
fn devenir(base: usize, ped: [u64; 2], i: usize) -> bool {
    let Some(perso) = ui::peds::PEDS.get(i) else {
        return false;
    };
    if DEV_ETAPE.load(Relaxed) != 0 {
        tracing::warn!("un changement de personnage est deja en cours");
        return false;
    }
    if ped == [0, 0] {
        return false;
    }
    let prog = vspawn::programme_courant(base);
    if prog == 0 {
        tracing::warn!("pas de programme de script : impossible de creer un ped");
        return false;
    }
    let jeton = vspawn::jeton_pour(prog, vspawn::TYPE_PED);
    if jeton == 0 {
        tracing::warn!("aucun type de tache ped dans ce programme");
        return false;
    }

    // Le modele doit etre en memoire. On le demande ; s'il n'est pas pret
    // tout de suite, la creation le chargera elle-meme.
    let mut c = Call::new();
    c.cell(perso.cle);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, REQUEST_MODEL) };
    let mut c = Call::new();
    c.cell(perso.cle);
    // SAFETY: fil de script élu.
    let est_ped = unsafe { c.run(base, IS_MODEL_A_PED) } && c.as_int() != 0;
    if !est_ped {
        tracing::warn!(
            perso = perso.nom,
            cle = format_args!("{:#018X}", perso.cle),
            "ce modele n'est pas un personnage dans ce build"
        );
    }

    let Some((x, y, z)) = ou_suis_je(base, ped) else {
        return false;
    };
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    let cap = if unsafe { c.run(base, GET_ENTITY_HEADING) } { c.as_float() } else { 0.0 };

    let mut c = Call::new();
    // Un demi-metre plus haut : sinon le nouveau corps nait DANS celui de
    // Billy, et le jeu les repousse n'importe comment.
    for cellule in vspawn::bloc_ped(perso.cle, x, y, z + 0.5, cap, jeton) {
        c.cell(cellule);
    }
    // SAFETY: fil de script élu ; 14 cellules, ce que la table annonce pour
    // VI_CREATE_PED_ASYNC.
    let parti = unsafe { c.run(base, vspawn::CREATE_PED_ASYNC) };
    let tache = if parti { c.as_cell() } else { 0 };
    tracing::info!(
        perso = perso.nom,
        cle = format_args!("{:#018X}", perso.cle),
        jeton,
        est_ped,
        parti,
        tache = format_args!("{tache:#x}"),
        "devenir : creation du nouveau corps lancee"
    );
    if tache == 0 {
        return false;
    }
    // SAFETY: fil de script élu ; adresse relevée par Kerosene sur ce build.
    let (porteur, poignee) = unsafe { vspawn::epingler(base, tache) };
    if poignee == 0 {
        tracing::warn!("devenir : impossible d'epingler la tache");
        return false;
    }
    for (slot, v) in DEV_PORTEUR.iter().zip(porteur) {
        slot.store(v, Relaxed);
    }
    DEV_POIGNEE.store(poignee, Relaxed);
    DEV_INDICE.store(i as u32, Relaxed);
    DEV_IMAGE0.store(LAST_FRAME.load(Relaxed), Relaxed);
    DEV_VIEUX[0].store(ped[0], Relaxed);
    DEV_VIEUX[1].store(ped[1], Relaxed);
    // 10/12 : on retient le VRAI héros (Jason/Lucia) une seule fois, pour « redevenir » même après
    // plusieurs changements (Lucia -> Billy -> chat : DEV_VIEUX ne garde que le dernier corps).
    let cle_moi = ui::MODMENU_MOI_MODELE.load(Relaxed);
    if cle_moi == CLE_JASON || cle_moi == CLE_LUCIA {
        ORIGINAL[0].store(ped[0], Relaxed);
        ORIGINAL[1].store(ped[1], Relaxed);
    }
    DEV_XY.store(u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32), Relaxed);
    DEV_Z.store(u64::from(z.to_bits()), Relaxed);
    DEV_CAP.store(u64::from(cap.to_bits()), Relaxed);
    DEV_ETAPE.store(1, Relaxed);
    true
}

/// La suite du changement de personnage, une image a la fois.
/// 10/12 MODE PERMANENT (Billy veut « Billy » du jeu à la place de Jason) : si le jeu remet Jason ou
/// Lucia, on refait `devenir` vers le perso choisi. Jamais pendant un changement de héros, jamais deux
/// essais à moins de 10 s ; après 3 retours en 2 minutes (une mission impose son héros), pause 5 minutes.
static PERMANENT: AtomicI64 = AtomicI64::new(-1);
static PERM_DERNIER: AtomicI64 = AtomicI64::new(-100_000);
static PERM_ESSAIS: AtomicI64 = AtomicI64::new(0);
static PERM_FENETRE: AtomicI64 = AtomicI64::new(0);
const CLE_JASON: u64 = 0xFBF1_DAE4_1545_B75D;
const CLE_LUCIA: u64 = 0x6B13_B6B4_3F95_9856;
fn permanent_suite(base: usize, ped: [u64; 2]) {
    let i = PERMANENT.load(Relaxed);
    let image = LAST_FRAME.load(Relaxed);
    if i < 0 || image % 60 != 0 || DEV_ETAPE.load(Relaxed) != 0 || ped == [0, 0] { return; }
    let Some(perso) = ui::peds::PEDS.get(i as usize) else { return; };
    let cle = ui::MODMENU_MOI_MODELE.load(Relaxed);
    if cle == perso.cle || (cle != CLE_JASON && cle != CLE_LUCIA) { return; }
    let mut c = Call::new();
    // SAFETY: fil de script élu ; 0 argument, rend un bool.
    if unsafe { c.run(base, IS_PLAYER_SWITCH_IN_PROGRESS) } && c.as_int() != 0 { return; }
    if image - PERM_DERNIER.load(Relaxed) < 600 { return; }
    if image - PERM_FENETRE.load(Relaxed) > 7200 { PERM_FENETRE.store(image, Relaxed); PERM_ESSAIS.store(0, Relaxed); }
    if PERM_ESSAIS.load(Relaxed) >= 3 {
        if image - PERM_DERNIER.load(Relaxed) < 18_000 { return; }
        PERM_ESSAIS.store(0, Relaxed); PERM_FENETRE.store(image, Relaxed);
    }
    PERM_DERNIER.store(image, Relaxed);
    PERM_ESSAIS.fetch_add(1, Relaxed);
    tracing::info!(cle = format_args!("{cle:#x}"), vers = i, "mode permanent : le jeu a remis le heros, je refais devenir");
    devenir(base, ped, i as usize);
}

static ORIGINAL: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

/// 10/12 REDEVENIR LE HÉROS ORIGINAL (Billy : « un bouton pour redevenir la Lucia original »).
/// L'original n'a jamais été supprimé : il est caché, figé, 25 m sous terre. On le remonte à notre
/// place, on lui rend la commande, et le corps emprunté part sous terre à son tour (étape 3).
fn redevenir(base: usize, ped: [u64; 2]) -> bool {
    let orig = [ORIGINAL[0].load(Relaxed), ORIGINAL[1].load(Relaxed)];
    if orig == [0, 0] || orig == ped || DEV_ETAPE.load(Relaxed) != 0 {
        tracing::warn!("redevenir : pas d'original connu (ou déjà lui)");
        return false;
    }
    let mut c = Call::new();
    c.entity(orig);
    // SAFETY: fil de script élu.
    if !(unsafe { c.run(base, DOES_ENTITY_EXIST) } && c.as_int() != 0) {
        tracing::warn!("redevenir : l'original n'existe plus (rechargement ?)");
        ORIGINAL[0].store(0, Relaxed);
        ORIGINAL[1].store(0, Relaxed);
        return false;
    }
    PERMANENT.store(-1, Relaxed);
    let Some((x, y, z)) = ou_suis_je(base, ped) else { return false };
    let mut h = Call::new();
    h.entity(ped);
    // SAFETY: idem.
    let cap = if unsafe { h.run(base, GET_ENTITY_HEADING) } { h.as_float() } else { 0.0 };
    let mut c = Call::new();
    c.entity(orig).flag(false);
    // SAFETY: idem.
    unsafe { c.run(base, FREEZE_ENTITY_POSITION) };
    let mut c = Call::new();
    c.entity(orig).flag(true).flag(true).flag(false);
    // SAFETY: idem.
    unsafe { c.run(base, SET_ENTITY_COLLISION) };
    montrer(base, orig);
    poser(base, orig, x, y, z);
    let mut c = Call::new();
    c.entity(orig).float(cap);
    // SAFETY: idem.
    unsafe { c.run(base, SET_ENTITY_HEADING) };
    let mut c = Call::new();
    // SAFETY: idem.
    let joueur = if unsafe { c.run(base, GET_PLAYER_INDEX) } { c.as_int() } else { 0 };
    let mut c = Call::new();
    c.int(joueur).entity(orig).flag(true).flag(false).flag(false);
    // SAFETY: idem ; même forme que dans devenir_suite.
    let passe = unsafe { c.run(base, CHANGE_PLAYER_PED) };
    // L'étape 3 de devenir_suite remontre le corps courant et coule « le vieux » (ici l'emprunté).
    DEV_VIEUX[0].store(ped[0], Relaxed);
    DEV_VIEUX[1].store(ped[1], Relaxed);
    DEV_IMAGE0.store(LAST_FRAME.load(Relaxed) - 1, Relaxed);
    DEV_ETAPE.store(3, Relaxed);
    tracing::info!(passe, "redevenir : le héros original reprend la main");
    passe
}

/// 10/12 FAIRE APPARAÎTRE UN PERSO (Billy : « je veux pouvoir faire spawn des ped »).
/// Même création que `devenir` (VI_CREATE_PED_ASYNC), 4 m devant, puis selon le mode :
/// 0 passant (il vit sa vie), 1 garde du corps (recruté comme le compagnon), 2 ennemi (il m'attaque).
static APP_ETAPE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static APP_PORTEUR: [AtomicU64; 4] = [AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0)];
static APP_POIGNEE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static APP_MODE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static APP_CLE: AtomicU64 = AtomicU64::new(0);
static APP_IMAGE0: AtomicI64 = AtomicI64::new(0);

fn apparaitre(base: usize, ped: [u64; 2], arg: u64) -> bool {
    let i = (arg & 0xFFFF) as usize;
    let mode = ((arg >> 16) & 0xFF) as u32;
    let Some(perso) = ui::peds::PEDS.get(i) else { return false };
    if APP_ETAPE.load(Relaxed) != 0 || ped == [0, 0] {
        tracing::warn!("apparaitre : une creation est deja en cours");
        return false;
    }
    let prog = vspawn::programme_courant(base);
    if prog == 0 { return false; }
    let jeton = vspawn::jeton_pour(prog, vspawn::TYPE_PED);
    if jeton == 0 { return false; }
    let mut c = Call::new();
    c.cell(perso.cle);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, REQUEST_MODEL) };
    let Some((x, y, z)) = ou_suis_je(base, ped) else { return false };
    let mut h = Call::new();
    h.entity(ped);
    // SAFETY: idem ; cap en radians dans GTA 6.
    let cap = if unsafe { h.run(base, GET_ENTITY_HEADING) } { h.as_float() } else { 0.0 };
    let (dx, dy) = (-cap.sin() * 4.0, cap.cos() * 4.0);
    // Il nous regarde : demi-tour par rapport à notre cap.
    let son_cap = cap + std::f32::consts::PI;
    let mut c = Call::new();
    for cellule in vspawn::bloc_ped(perso.cle, x + dx, y + dy, z + 0.5, son_cap, jeton) {
        c.cell(cellule);
    }
    // SAFETY: idem ; 14 cellules, comme dans devenir.
    let parti = unsafe { c.run(base, vspawn::CREATE_PED_ASYNC) };
    let tache = if parti { c.as_cell() } else { 0 };
    if tache == 0 { return false; }
    // SAFETY: adresse relevée par Kerosene sur ce build.
    let (porteur, poignee) = unsafe { vspawn::epingler(base, tache) };
    if poignee == 0 { return false; }
    for (slot, v) in APP_PORTEUR.iter().zip(porteur) { slot.store(v, Relaxed); }
    APP_POIGNEE.store(poignee, Relaxed);
    APP_MODE.store(mode, Relaxed);
    APP_CLE.store(perso.cle, Relaxed);
    APP_IMAGE0.store(LAST_FRAME.load(Relaxed), Relaxed);
    APP_ETAPE.store(1, Relaxed);
    tracing::info!(perso = perso.nom, mode, "apparaitre : creation lancee");
    true
}

fn apparaitre_suite(base: usize, ped: [u64; 2]) {
    if APP_ETAPE.load(Relaxed) == 0 { return; }
    if LAST_FRAME.load(Relaxed) - APP_IMAGE0.load(Relaxed) > 600 {
        APP_ETAPE.store(0, Relaxed);
        tracing::warn!("apparaitre : trop long, on abandonne");
        return;
    }
    let Some(etat) = vspawn::etat_tache(APP_POIGNEE.load(Relaxed)) else { return };
    if etat.statut < 5 { return; }
    let mut porteur = [0u64; 4];
    for (v, slot) in porteur.iter_mut().zip(APP_PORTEUR.iter()) { *v = slot.load(Relaxed); }
    // SAFETY: la tâche est terminée (statut >= 5), seul cas sûr.
    unsafe { vspawn::desepingler(base, &mut porteur) };
    APP_ETAPE.store(0, Relaxed);
    let neuf = etat.entite;
    if neuf == [0, 0] || etat.erreur != 0 {
        tracing::warn!(erreur = format_args!("{:#x}", etat.erreur), "apparaitre : pas cree");
        return;
    }
    montrer(base, neuf);
    let mut c = Call::new();
    c.cell(APP_CLE.load(Relaxed));
    // SAFETY: fil de script élu : on rend le modèle au jeu.
    unsafe { c.run(base, SET_MODEL_AS_NO_LONGER_NEEDED) };
    match APP_MODE.load(Relaxed) {
        1 => {
            // Garde du corps : on le désigne comme cible récente, et le recrutement du compagnon le prend.
            COMPAGNON_CIBLE_0.store(neuf[0], Relaxed);
            COMPAGNON_CIBLE_1.store(neuf[1], Relaxed);
            COMPAGNON_CIBLE_MS.store(maintenant_ms(), Relaxed);
            let ok = compagnon_recruter(base, ped);
            // Le garde du corps qu'on fait apparaître arrive armé et protège tout de suite.
            if ok { compagnon_proteger(base, ped); }
            tracing::info!(ok, "apparaitre : garde du corps");
        }
        2 => {
            let mut c = Call::new();
            c.entity(neuf).entity(ped).cell(0).int(0).int(0).int(0);
            // SAFETY: idem ; même forme que compagnon_un_coup.
            let ok = unsafe { c.run(base, TASK_COMBAT_PED) };
            tracing::info!(ok, "apparaitre : ennemi");
        }
        3 => {
            // Le pitbull : invincible, dans mon groupe (il me suit et défend son chef).
            CHIEN[0].store(neuf[0], Relaxed);
            CHIEN[1].store(neuf[1], Relaxed);
            let mut c = Call::new();
            c.entity(neuf).flag(true).flag(true);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, SET_ENTITY_AS_MISSION_ENTITY) };
            let mut c = Call::new();
            c.entity(neuf).flag(true);
            // SAFETY: idem.
            unsafe { c.run(base, SET_ENTITY_INVINCIBLE) };
            let ok = dans_mon_groupe(base, ped, neuf);
            sans_peur(base, ped, neuf);
            tracing::info!(ok, "apparaitre : animal");
        }
        _ => tracing::info!("apparaitre : passant"),
    }
}

// 10/12 mains nues (fiche 01-natives/2026-12-10-melee-impossible-apres-devenir.md)
const GET_DEFAULT_UNARMED_WEAPON_HASH: usize = 0x04A8_2C80;
const GET_CURRENT_PED_WEAPON: usize = 0x04A8_2950;
const IS_PED_CARRYING_WEAPON: usize = 0x04A8_92B0;
const SET_DISABLE_AMBIENT_MELEE_MOVE: usize = 0x03E9_0100;

/// Donne au corps courant l'arme « mains nues » pour que le coup de poing remarche.
/// Le bon hachage n'est pas prouvé : on essaie celui que le jeu donne, puis 0x5595784F (Kerosene),
/// puis 0xA2719263 (weapon_unarmed), et on garde le premier que le ped dit porter. Tout est journalisé.
fn mains_nues(base: usize, p: [u64; 2]) {
    let mut tampon: [u64; 2] = [0; 2];
    let mut c = Call::new();
    c.entity(p).cell(tampon.as_mut_ptr() as u64).int(0).flag(false);
    // SAFETY: fil de script élu ; le pointeur désigne notre tampon local, vivant pendant l'appel.
    let lu = unsafe { c.run(base, GET_CURRENT_PED_WEAPON) };
    let mut c = Call::new();
    c.entity(p);
    // SAFETY: idem.
    let defaut = if unsafe { c.run(base, GET_DEFAULT_UNARMED_WEAPON_HASH) } { c.as_cell() & 0xFFFF_FFFF } else { 0 };
    tracing::info!(lu, arme_actuelle = format_args!("{:#x}", tampon[0]), defaut = format_args!("{defaut:#x}"),
        "mains nues : avant");
    let mut choisi = 0u64;
    for h in [defaut, 0x5595_784F, 0xA271_9263] {
        if h == 0 { continue; }
        let mut c = Call::new();
        c.entity(p).cell(h).flag(true).int(0).flag(false).flag(false).int(0);
        // SAFETY: idem ; 8 cellules, forme corroborée.
        unsafe { c.run(base, SET_CURRENT_PED_WEAPON) };
        let mut c = Call::new();
        c.entity(p).cell(h);
        // SAFETY: idem.
        let porte = unsafe { c.run(base, IS_PED_CARRYING_WEAPON) } && c.as_int() != 0;
        tracing::info!(hachage = format_args!("{h:#x}"), porte, "mains nues : essai");
        if porte { choisi = h; break; }
    }
    let mut c = Call::new();
    c.entity(p).flag(false);
    // SAFETY: idem.
    unsafe { c.run(base, SET_DISABLE_AMBIENT_MELEE_MOVE) };
    tracing::info!(choisi = format_args!("{choisi:#x}"), "mains nues : fini");
}

/// 10/12 LE PITBULL (Billy : « je veux le pitbull, et si je monte en voiture il monte avec moi »).
static CHIEN: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
const PITBULL: &str = "CRM_DOG_TERRIERBULLPITAMERICAN_M_00";

fn chien_actuel(base: usize) -> Option<[u64; 2]> {
    let c = [CHIEN[0].load(Relaxed), CHIEN[1].load(Relaxed)];
    (c != [0, 0] && entite_existe(base, c)).then_some(c)
}

fn dans_mon_groupe(base: usize, moi: [u64; 2], membre: [u64; 2]) -> bool {
    let mut groupe = groupe_de(base, moi);
    if groupe == [0, 0] {
        let mut c = Call::new();
        c.int(0);
        // SAFETY: fil de script élu.
        if unsafe { c.run(base, CREATE_GROUP) } { groupe = c.as_entity(); }
        if groupe == [0, 0] { return false; }
        let mut c = Call::new();
        c.entity(moi).entity(groupe).flag(false);
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_AS_GROUP_LEADER) };
    }
    let mut c = Call::new();
    c.entity(membre).entity(groupe);
    // SAFETY: idem.
    unsafe { c.run(base, SET_PED_AS_GROUP_MEMBER) };
    let mut c = Call::new();
    c.entity(membre).entity(moi).flag(true);
    // SAFETY: idem.
    unsafe { c.run(base, SET_PED_CAN_TELEPORT_TO_GROUP_LEADER) };
    groupe_de(base, membre) == groupe
}

/// arg 0 = renvoyer l'animal ; sinon arg = indice PEDS + 1 de l'animal choisi (Billy : « c'est moi qui choisis, un tigre ou autre »).
fn chien(base: usize, ped: [u64; 2], arg: u64) -> bool {
    let voulu = if arg == 0 { None } else { ui::peds::PEDS.get(arg as usize - 1).map(|_| arg as usize - 1) };
    // Un autre animal est demandé : on renvoie l'ancien d'abord.
    if let (Some(i), Some(c0)) = (voulu, chien_actuel(base)) {
        let mut m = Call::new();
        m.entity(c0);
        // SAFETY: fil de script élu.
        let cle = if unsafe { m.run(base, GET_ENTITY_MODEL) } { m.as_cell() } else { 0 };
        if cle != ui::peds::PEDS[i].cle { chien(base, ped, 0); }
    }
    let appeler = voulu.is_some();
    if !appeler {
        if let Some(c0) = chien_actuel(base) {
            let mut c = Call::new();
            c.entity(c0);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, REMOVE_PED_FROM_GROUP) };
            let mut c = Call::new();
            c.entity(c0).flag(false);
            // SAFETY: idem.
            unsafe { c.run(base, SET_ENTITY_INVINCIBLE) };
        }
        CHIEN[0].store(0, Relaxed);
        CHIEN[1].store(0, Relaxed);
        return true;
    }
    if chien_actuel(base).is_some() { return true; }
    let i = voulu.or_else(|| ui::peds::PEDS.iter().position(|p| p.nom == PITBULL)).unwrap_or(0);
    apparaitre(base, ped, i as u64 | (3 << 16))
}

/// Deux fois par seconde : en voiture, le chien monte derrière ; à pied, il ressort à côté de moi.
static ESC_VIE: AtomicI64 = AtomicI64::new(-1);
static ESC_COMBAT_MS: AtomicU64 = AtomicU64::new(0);
static ESC_ORDRE_MS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
const SET_PED_FLEE_ATTRIBUTES: usize = 0x04BD_8D60;
const SET_PED_COMBAT_ATTRIBUTES: usize = 0x03CD_7A40;
const TASK_FOLLOW_TO_OFFSET_OF_ENTITY: usize = 0x044C_58A0;

/// 10/12 L'ESCORTE (Billy : le garde du corps reste bloqué après l'arme, ne me protège pas, ne monte
/// pas en voiture, a peur quand je tire ; le chien ne suit pas non plus). Deux fois par seconde, pour le
/// garde du corps ET l'animal : jamais peur, il me suit à pied, monte dans ma voiture, ressort avec moi,
/// revient si je suis loin, et attaque celui qui me fait mal.
fn escorte_suite(base: usize, ped: [u64; 2]) {
    if LAST_FRAME.load(Relaxed) % 30 != 0 || ped == [0, 0] { return; }
    let garde = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
    let garde = (garde != [0, 0] && garde != ped && entite_existe(base, garde)
        && ui::COMPAGNON_MODE.load(Relaxed) != 2).then_some(garde);   // 2 = « attends-moi » : on le laisse
    let animal = chien_actuel(base);
    if garde.is_none() && animal.is_none() { return; }
    let maintenant = maintenant_ms();

    // 1. Quelqu'un me fait mal → tous sur lui.
    let vie = sante_entite(base, ped).map_or(-1, i64::from);
    let avant = ESC_VIE.swap(vie, Relaxed);
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    let touche = unsafe { c.run(base, HAS_ENTITY_BEEN_DAMAGED_BY_ANY_PED) } && c.as_int() != 0;
    if (touche || (avant > 0 && vie >= 0 && vie < avant))
        && maintenant.saturating_sub(ESC_COMBAT_MS.load(Relaxed)) > 3_000 {
        let mut c = Call::new();
        c.entity(ped);
        // SAFETY: idem.
        let agresseur = if unsafe { c.run(base, GET_PED_SOURCE_OF_DEATH) } { c.as_entity() } else { [0, 0] };
        for f in [garde, animal].into_iter().flatten() {
            let ok = if agresseur != [0, 0] && agresseur != ped && agresseur != f && Some(agresseur) != garde
                && Some(agresseur) != animal && entite_existe(base, agresseur) {
                let mut c = Call::new();
                c.entity(f).entity(agresseur).cell(0).int(0).int(0).int(0);
                // SAFETY: idem ; même forme que compagnon_un_coup.
                unsafe { c.run(base, TASK_COMBAT_PED) }
            } else if let Some((x, y, z)) = ou_suis_je(base, ped) {
                let mut c = Call::new();
                c.entity(f).vector(x, y, z).float(40.0).int(0).int(0).int(0).int(0).float(0.0);
                // SAFETY: idem.
                unsafe { c.run(base, TASK_COMBAT_HATED_TARGETS) }
            } else { false };
            tracing::info!(ok, agresseur = format_args!("{:#x}", agresseur[0]), "escorte : il me défend");
        }
        ESC_COMBAT_MS.store(maintenant, Relaxed);
        let mut c = Call::new();
        c.entity(ped);
        // SAFETY: idem.
        unsafe { c.run(base, CLEAR_ENTITY_LAST_DAMAGE_ENTITY) };
        return;
    }
    let en_combat = maintenant.saturating_sub(ESC_COMBAT_MS.load(Relaxed)) < 12_000;

    let ma = voiture_de(base, ped);
    let Some((x, y, z)) = ou_suis_je(base, ped) else { return };
    for (k, f) in [garde, animal].into_iter().enumerate() {
        let Some(f) = f else { continue };
        // Toutes les 5 s : jamais peur (le jeu remet ses réflexes après une arme, un combat, une voiture).
        if LAST_FRAME.load(Relaxed) % 300 == 0 { sans_peur(base, ped, f); }
        let la_sienne = voiture_de(base, f);
        match ma {
            // 2. Je suis en voiture : il monte (passager pour le garde, derrière pour l'animal).
            Some(v) => {
                if la_sienne == Some(v) { continue; }
                let sieges: &[i32] = if k == 0 { &[0, 1, 2] } else { &[1, 2, 0] };
                for &siege in sieges {
                    let mut c = Call::new();
                    c.entity(f).entity(v).int(siege);
                    // SAFETY: idem ; 5 cellules (ped, véhicule, siège).
                    unsafe { c.run(base, SET_PED_INTO_VEHICLE) };
                    if voiture_de(base, f) == Some(v) { break; }
                }
            }
            None => {
                // 3. Je suis à pied et lui encore en voiture : il ressort à côté de moi.
                if la_sienne.is_some() {
                    poser(base, f, x + if k == 0 { 1.5 } else { -1.5 }, y, z);
                    continue;
                }
                let Some((fx, fy, fz)) = ou_suis_je(base, f) else { continue };
                let d = ((fx - x).powi(2) + (fy - y).powi(2) + (fz - z).powi(2)).sqrt();
                // 4. Trop loin (téléport, chute…) : il revient d'un coup.
                if d > 60.0 {
                    poser(base, f, x + if k == 0 { 1.5 } else { -1.5 }, y, z);
                    continue;
                }
                // 5. Il me suit en courant, sans jamais avoir peur — sauf s'il est en train de se battre.
                if en_combat || d < 5.0 { continue; }
                if maintenant.saturating_sub(ESC_ORDRE_MS[k].load(Relaxed)) < 3_000 { continue; }
                ESC_ORDRE_MS[k].store(maintenant, Relaxed);
                sans_peur(base, ped, f);
                let mut c = Call::new();
                c.entity(f).entity(ped).vector(if k == 0 { 1.2 } else { -1.2 }, -1.5, 0.0)
                    .float(3.0).int(-1).float(2.0).flag(true).flag(false).flag(false).flag(false).flag(false);
                // SAFETY: idem ; 14 cellules, ce que la table annonce.
                unsafe { c.run(base, TASK_FOLLOW_TO_OFFSET_OF_ENTITY) };
            }
        }
    }
}

/// Jamais peur, toujours prêt à se battre, et dans le même camp que moi.
fn sans_peur(base: usize, moi: [u64; 2], f: [u64; 2]) {
    let mut c = Call::new();
    c.entity(f).int(0).flag(false);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_PED_FLEE_ATTRIBUTES) };
    for attribut in [5, 46] {   // 5 = se bat même contre plus armé, 46 = se bat toujours
        let mut c = Call::new();
        c.entity(f).int(attribut).flag(true);
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_COMBAT_ATTRIBUTES) };
    }
    let mut c = Call::new();
    c.entity(moi);
    // SAFETY: idem.
    let camp = if unsafe { c.run(base, GET_PED_RELATIONSHIP_GROUP_HASH) } { c.as_cell() & 0xFFFF_FFFF } else { 0 };
    if camp != 0 {
        let mut c = Call::new();
        c.entity(f).cell(camp);
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_RELATIONSHIP_GROUP_HASH) };
    }
}

static CHAUFFEUR_MS: AtomicU64 = AtomicU64::new(0);
const GET_CLOSEST_VEHICLE: usize = 0x04A8_24C0;
/// 10/12 CHAUFFEUR : le garde du corps conduit, moi passager, direction le repère de la carte.
fn chauffeur(base: usize, ped: [u64; 2]) -> bool {
    let garde = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
    if garde == [0, 0] || !entite_existe(base, garde) {
        tracing::warn!("chauffeur : pas de garde du corps");
        return false;
    }
    let proche = || {
        let (x, y, z) = ou_suis_je(base, ped)?;
        let mut c = Call::new();
        c.vector(x, y, z).float(40.0).cell(0).int(70);
        // SAFETY: fil de script élu ; 5 cellules (position, rayon, modèle 0 = tous, drapeaux).
        if !unsafe { c.run(base, GET_CLOSEST_VEHICLE) } { return None; }
        let v = c.as_entity();
        (v != [0, 0]).then_some(v)
    };
    let Some(v) = voiture_de(base, ped).or_else(|| ma_voiture(base)).or_else(proche) else {
        tracing::warn!("chauffeur : pas de voiture");
        return false;
    };
    let Some((x, y)) = repere_natif(base) else {
        tracing::warn!("chauffeur : pas de repère sur la carte");
        return false;
    };
    let z = hauteur_du_sol(base, x, y).unwrap_or(30.0);
    // Il ne doit pas descendre se battre en route.
    COMPAGNON_PROTECTION_ON.store(false, Relaxed);
    // D'abord MOI à la place passager (sinon le siège conducteur est encore pris par moi), puis lui au volant.
    let mut c = Call::new();
    c.entity(ped).entity(v).int(0);
    // SAFETY: fil de script élu ; siège 0 = passager avant.
    unsafe { c.run(base, SET_PED_INTO_VEHICLE) };
    let mut c = Call::new();
    c.entity(garde).entity(v).int(-1);
    // SAFETY: idem ; siège -1 = conducteur.
    unsafe { c.run(base, SET_PED_INTO_VEHICLE) };
    CHAUFFEUR_MS.store(maintenant_ms(), Relaxed);
    let mut m = Call::new();
    m.entity(v);
    // SAFETY: idem.
    let modele = if unsafe { m.run(base, GET_ENTITY_MODEL) } { m.as_cell() } else { 0 };
    let mut c = Call::new();
    // (conducteur, véhicule, destination, vitesse, ?, modèle, style « pressé mais prudent », arrêt à 15 m, ?)
    c.entity(garde).entity(v).vector(x, y, z).float(30.0).int(0).cell(modele).int(786_469).float(15.0).float(-1.0);
    // SAFETY: idem ; 12 cellules, ce que la table annonce.
    let ok = unsafe { c.run(base, TASK_VEHICLE_DRIVE_TO_COORD) };
    tracing::info!(ok, x, y, z, "chauffeur : en route vers le repère");
    ok
}

fn devenir_suite(base: usize, ped: [u64; 2]) {
    let etape = DEV_ETAPE.load(Relaxed);
    if etape == 0 {
        return;
    }
    let depuis = LAST_FRAME.load(Relaxed) - DEV_IMAGE0.load(Relaxed);
    if depuis > DEV_IMAGES_MAX {
        DEV_ETAPE.store(0, Relaxed);
        tracing::warn!(images = depuis, etape, "devenir : trop long, on abandonne");
        return;
    }

    if etape == 3 {
        // Deux secondes a remontrer le nouveau corps, et a faire couler
        // l'ancien 25 m sous Billy pour qu'il ne gene plus rien.
        let ped_courant = ped;
        if ped_courant != [0, 0] {
            montrer(base, ped_courant);
        }
        if depuis % 30 == 0 {
            let vieux = [DEV_VIEUX[0].load(Relaxed), DEV_VIEUX[1].load(Relaxed)];
            if vieux != [0, 0] && vieux != ped_courant {
                if let Some((x, y, z)) = ou_suis_je(base, ped_courant) {
                    poser(base, vieux, x, y, z - 25.0);
                }
            }
        }
        // 10/12 : le nouveau corps ne frappe pas (tous persos + animaux) → lui rendre les mains nues.
        if (depuis == 20 || depuis == 100) && ped_courant != [0, 0] {
            mains_nues(base, ped_courant);
        }
        if depuis > 120 {
            DEV_ETAPE.store(0, Relaxed);
            tracing::info!("devenir : c'est fait, le nouveau corps est visible");
        }
        return;
    }

    if etape == 1 {
        let poignee = DEV_POIGNEE.load(Relaxed);
        let Some(etat) = vspawn::etat_tache(poignee) else { return };
        if etat.statut < 5 {
            return;
        }
        let mut porteur = [0u64; 4];
        for (v, slot) in porteur.iter_mut().zip(DEV_PORTEUR.iter()) {
            *v = slot.load(Relaxed);
        }
        // SAFETY: la tâche est terminée (statut >= 5), seul cas sûr.
        unsafe { vspawn::desepingler(base, &mut porteur) };
        let neuf = etat.entite;
        if neuf == [0, 0] || etat.erreur != 0 {
            DEV_ETAPE.store(0, Relaxed);
            tracing::warn!(
                erreur = format_args!("{:#x}", etat.erreur),
                "devenir : le nouveau corps n'a pas ete cree"
            );
            return;
        }
        DEV_NEUF[0].store(neuf[0], Relaxed);
        DEV_NEUF[1].store(neuf[1], Relaxed);

        // Entite de mission : sinon le jeu la decharge pendant qu'on lui
        // passe la commande.
        let mut c = Call::new();
        c.entity(neuf).flag(true).flag(true);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, SET_ENTITY_AS_MISSION_ENTITY) };
        // **Et on le rend visible.** Un ped cree par le jeu ne l'est pas
        // forcement, et Kerosene fait pareil (`show(np)` avant l'echange).
        montrer(base, neuf);

        let mut c = Call::new();
        // SAFETY: fil de script élu.
        let joueur = if unsafe { c.run(base, GET_PLAYER_INDEX) } { c.as_int() } else { 0 };
        let mut c = Call::new();
        c.int(joueur).entity(neuf).flag(true).flag(false).flag(false);
        // SAFETY: fil de script élu ; 6 cellules, ce que la table annonce.
        let passe = unsafe { c.run(base, CHANGE_PLAYER_PED) };
        tracing::info!(
            joueur,
            neuf = format_args!("{:#x} {:#x}", neuf[0], neuf[1]),
            passe,
            images = depuis,
            "devenir : corps cree, commande demandee"
        );
        DEV_ETAPE.store(2, Relaxed);
        return;
    }

    // Etape 2 : on attend que le jeu nous rende VRAIMENT le nouveau corps.
    let neuf = [DEV_NEUF[0].load(Relaxed), DEV_NEUF[1].load(Relaxed)];
    if ped != neuf {
        return;
    }
    let vieux = [DEV_VIEUX[0].load(Relaxed), DEV_VIEUX[1].load(Relaxed)];
    // L'ancien corps est CACHE, jamais supprime : c'est le personnage de
    // l'histoire de Billy.
    if vieux != [0, 0] {
        let mut c = Call::new();
        c.entity(vieux).flag(false).flag(false);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, SET_ENTITY_VISIBLE) };
        let mut c = Call::new();
        c.entity(vieux).flag(false).flag(false).flag(false);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, SET_ENTITY_COLLISION) };
        let mut c = Call::new();
        c.entity(vieux).flag(true);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, FREEZE_ENTITY_POSITION) };
    }
    // Et on repose le nouveau exactement la ou Billy etait.
    let xy = DEV_XY.load(Relaxed);
    let (x, y) = (f32::from_bits(xy as u32), f32::from_bits((xy >> 32) as u32));
    let z = f32::from_bits(DEV_Z.load(Relaxed) as u32);
    let cap = f32::from_bits(DEV_CAP.load(Relaxed) as u32);
    poser(base, neuf, x, y, z);
    let mut c = Call::new();
    c.entity(neuf).float(cap);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_ENTITY_HEADING) };

    let i = DEV_INDICE.load(Relaxed) as usize;
    if let Some(perso) = ui::peds::PEDS.get(i) {
        let mut c = Call::new();
        c.cell(perso.cle);
        // SAFETY: fil de script élu : on rend le modele au jeu.
        unsafe { c.run(base, SET_MODEL_AS_NO_LONGER_NEEDED) };
        tracing::info!(perso = perso.nom, images = depuis, "devenir : commande passee");
    }
    // **On ne s'arrete pas la.** Billy le 06/12 : « pour changer de ped ca
    // le change oui mais visuellement il s'affiche pas, je suis
    // invisible ». Le jeu RECACHE le nouveau corps une ou deux fois juste
    // apres l'echange. Kerosene a le meme probleme et le reglе pareil : il
    // le remontre pendant deux secondes. D'ou l'etape 3.
    DEV_IMAGE0.store(LAST_FRAME.load(Relaxed), Relaxed);
    DEV_ETAPE.store(3, Relaxed);
}

/// Rendre une entite visible et opaque.
fn montrer(base: usize, e: [u64; 2]) {
    let mut c = Call::new();
    c.entity(e).flag(true);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_ENTITY_VISIBLE) };
    let mut c = Call::new();
    c.entity(e);
    // SAFETY: fil de script élu : l'alpha a pu rester a 150 (vol libre).
    unsafe { c.run(base, RESET_ENTITY_ALPHA) };
}

/// **Faire apparaitre un vehicule** a quelques metres devant Billy.
///
/// Meme moteur que les armes : `VI_CREATE_VEHICLE_ASYNC` monte une TACHE,
/// qu'il faut epingler puis surveiller image par image. On ne peut pas
/// attendre dans cette fonction : notre DLL travaille en une seule image,
/// elle n'a nulle part ou attendre. D'ou la machine a etats, comme
/// `armes_suite`.
///
/// Le vehicule est pose a 6 m devant, et tourne dans le meme sens que
/// Billy : pose sur lui, il le ferait tomber a travers le toit.
fn vehicule_creer(base: usize, ped: [u64; 2], i: usize) -> bool {
    let Some(veh) = ui::vehicules::VEHICULES.get(i) else {
        return false;
    };
    if VEH_ETAPE.load(Relaxed) != 0 {
        tracing::warn!("une creation de vehicule est deja en cours, on attend qu'elle finisse");
        return false;
    }
    let prog = vspawn::programme_courant(base);
    if prog == 0 {
        tracing::warn!("pas de programme de script sur les 128 creneaux TLS");
        return false;
    }
    let jeton = vspawn::jeton_pour(prog, vspawn::TYPE_VEHICULE);
    if jeton == 0 {
        tracing::warn!(prog = format_args!("{prog:#x}"), "aucun type de tache vehicule");
        return false;
    }
    let Some((mx, my, mz)) = ou_suis_je(base, ped) else {
        tracing::warn!("vehicule : position du joueur illisible");
        return false;
    };
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    let cap = if unsafe { c.run(base, GET_ENTITY_HEADING) } { c.as_float() } else { 0.0 };
    let rad = cap.to_radians();
    let (x, y, z) = (mx - rad.sin() * 6.0, my + rad.cos() * 6.0, mz);

    let mut c = Call::new();
    for cellule in vspawn::bloc_vehicule(veh.cle, x, y, z, cap, jeton) {
        c.cell(cellule);
    }
    // SAFETY: fil de script élu ; 14 cellules, ce que la table annonce pour
    // VI_CREATE_VEHICLE_ASYNC.
    let parti = unsafe { c.run(base, vspawn::CREATE_VEHICLE_ASYNC) };
    let tache = if parti { c.as_cell() } else { 0 };
    tracing::info!(
        vehicule = veh.interne,
        cle = format_args!("{:#018X}", veh.cle),
        jeton,
        ou = format_args!("{x:.1} {y:.1} {z:.1}"),
        cap,
        parti,
        tache = format_args!("{tache:#x}"),
        "vehicule : tache de creation lancee"
    );
    if tache == 0 {
        return false;
    }
    // SAFETY: fil de script élu ; adresse relevée par Kerosene sur ce build.
    let (porteur, poignee) = unsafe { vspawn::epingler(base, tache) };
    if poignee == 0 {
        tracing::warn!("vehicule : impossible d'epingler la tache");
        return false;
    }
    for (slot, v) in VEH_PORTEUR.iter().zip(porteur) {
        slot.store(v, Relaxed);
    }
    VEH_POIGNEE.store(poignee, Relaxed);
    VEH_INDICE.store(i as u32, Relaxed);
    VEH_IMAGE0.store(LAST_FRAME.load(Relaxed), Relaxed);
    VEH_ETAPE.store(1, Relaxed);
    true
}

/// Surveille la creation de vehicule, une image a la fois.
///
/// **Une tache encore en cours n'est JAMAIS desepinglee** : chez ViceHook
/// ca a corrompu le tas. En cas d'abandon on la laisse epinglee ; une
/// poignee qui fuit vaut mieux que la partie de Billy perdue.
fn vehicules_suite(base: usize) {
    if VEH_ETAPE.load(Relaxed) == 0 {
        return;
    }
    let poignee = VEH_POIGNEE.load(Relaxed);
    let depuis = LAST_FRAME.load(Relaxed) - VEH_IMAGE0.load(Relaxed);
    if let Some(etat) = vspawn::etat_tache(poignee) {
        if etat.statut >= 5 {
            let mut porteur = [0u64; 4];
            for (v, slot) in porteur.iter_mut().zip(VEH_PORTEUR.iter()) {
                *v = slot.load(Relaxed);
            }
            // SAFETY: la tâche est terminée (statut >= 5), seul cas sûr.
            unsafe { vspawn::desepingler(base, &mut porteur) };
            VEH_ETAPE.store(0, Relaxed);
            let i = VEH_INDICE.load(Relaxed) as usize;
            tracing::info!(
                vehicule = ui::vehicules::VEHICULES.get(i).map_or("?", |v| v.interne),
                statut = etat.statut,
                erreur = format_args!("{:#x}", etat.erreur),
                images = depuis,
                entite = format_args!("{:#x} {:#x}", etat.entite[0], etat.entite[1]),
                "vehicule : tache finie"
            );
            return;
        }
    }
    if depuis > VEH_IMAGES_MAX {
        VEH_ETAPE.store(0, Relaxed);
        tracing::warn!(
            images = depuis,
            "vehicule : tache toujours en cours, on laisse tomber (et on la laisse epinglee)"
        );
    }
}

fn donner_arme(base: usize, ped: [u64; 2], i: usize) -> bool {
    let Some(arme) = ui::armes::ARMES.get(i) else {
        return false;
    };
    if ARME_ETAPE.load(Relaxed) != 0 {
        tracing::warn!("un don d'arme est deja en cours, on attend qu'il finisse");
        return false;
    }

    let prog = vspawn::programme_courant(base);
    if prog == 0 {
        tracing::warn!(
            "pas de programme de script sur les 128 creneaux TLS : impossible \
             de donner un objet. Le don d'arme a besoin du jeton de type."
        );
        return false;
    }
    // Un don d'objet n'a pas de type à lui : Kerosene réutilise celui du
    // véhicule, et c'est ce qui a marché chez eux.
    let jeton = vspawn::jeton_pour(prog, vspawn::TYPE_VEHICULE);
    if jeton == 0 {
        tracing::warn!(prog = format_args!("{prog:#x}"), "aucun type de tache dans ce programme");
        return false;
    }

    // L'identifiant d'objet est sur 32 BITS chez Kerosene (leur exemple :
    // Klose K17 = 0x5875B5DC), pas la clé 64 bits des modèles. On envoie
    // donc le joaat, et le journal dira si le jeu l'accepte.
    let objet = arme.hash;
    let bloc = vspawn::bloc_objet(objet, 1);

    let mut c = Call::new();
    c.entity(ped);
    for cellule in bloc {
        c.cell(cellule);
    }
    c.cell(0).cell(u64::from(jeton)); // jeton d'annulation, puis type
    // SAFETY: fil de script élu ; 2 + 6 + 1 + 1 = 10 cellules, ce que la
    // table annonce pour VI_GIVE_ITEM_TO_PED_ASYNC.
    let parti = unsafe { c.run(base, vspawn::GIVE_ITEM_TO_PED_ASYNC) };
    let tache = if parti { c.as_cell() } else { 0 };

    tracing::info!(
        arme = arme.interne,
        objet = format_args!("{objet:#010X}"),
        jeton,
        parti,
        tache = format_args!("{tache:#x}"),
        "arme : tache de don lancee"
    );
    if tache == 0 {
        return false;
    }

    // SAFETY: fil de script élu ; adresse relevée par Kerosene sur ce build.
    let (porteur, poignee) = unsafe { vspawn::epingler(base, tache) };
    if poignee == 0 {
        tracing::warn!("arme : impossible d'epingler la tache");
        return false;
    }
    for (slot, v) in ARME_PORTEUR.iter().zip(porteur) {
        slot.store(v, Relaxed);
    }
    ARME_POIGNEE.store(poignee, Relaxed);
    ARME_INDICE.store(i as u32, Relaxed);
    ARME_CIBLE[0].store(ped[0], Relaxed);
    ARME_CIBLE[1].store(ped[1], Relaxed);
    ARME_IMAGE0.store(LAST_FRAME.load(Relaxed), Relaxed);
    ARME_ETAPE.store(1, Relaxed);
    true
}

/// Surveille le don d'arme lancé plus tôt, une image à la fois.
///
/// Statut 5 = la tâche a abouti. On désépingle alors, et on met l'arme en
/// main. **Une tâche encore en cours n'est jamais désépinglée** : chez
/// ViceHook ça a corrompu le tas, donc en cas d'abandon on la laisse
/// épinglée. Une poignée qui fuit vaut mieux que la partie de Billy perdue.
fn armes_suite(base: usize, ped: [u64; 2]) {
    if ARME_ETAPE.load(Relaxed) == 0 {
        return;
    }
    let poignee = ARME_POIGNEE.load(Relaxed);
    let depuis = LAST_FRAME.load(Relaxed) - ARME_IMAGE0.load(Relaxed);

    if let Some(etat) = vspawn::etat_tache(poignee) {
        if etat.statut >= 5 {
            let mut porteur = [0u64; 4];
            for (v, slot) in porteur.iter_mut().zip(ARME_PORTEUR.iter()) {
                *v = slot.load(Relaxed);
            }
            // SAFETY: la tâche est terminée (statut >= 5), seul cas où le
            // désépinglage est sûr.
            unsafe { vspawn::desepingler(base, &mut porteur) };
            ARME_ETAPE.store(0, Relaxed);

            let i = ARME_INDICE.load(Relaxed) as usize;
            let cible = [ARME_CIBLE[0].load(Relaxed), ARME_CIBLE[1].load(Relaxed)];
            let qui = if cible != [0, 0] { cible } else { ped };
            let en_main = ui::armes::ARMES.get(i).is_some_and(|arme| {
                let mut c = Call::new();
                c.entity(qui)
                    .cell(u64::from(arme.hash))
                    .flag(true)
                    .cell(0)
                    .flag(false)
                    .flag(false)
                    .cell(0);
                // SAFETY: fil de script élu ; 8 cellules.
                unsafe { c.run(base, SET_CURRENT_PED_WEAPON) }
            });
            tracing::info!(
                statut = etat.statut,
                erreur = format_args!("{:#x}", etat.erreur),
                images = depuis,
                en_main,
                "arme : tache finie"
            );
            return;
        }
    }

    if depuis > ARME_IMAGES_MAX {
        // On abandonne la surveillance SANS desepingler : voir plus haut.
        ARME_ETAPE.store(0, Relaxed);
        tracing::warn!(
            images = depuis,
            "arme : tache toujours en cours, on laisse tomber (et on la laisse epinglee)"
        );
    }
}

fn soigner(base: usize, ped: [u64; 2]) -> bool {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    let max = if unsafe { c.run(base, GET_PED_MAX_HEALTH) } { c.as_int() } else { 0 };
    if max <= 0 {
        return false;
    }
    // SET_ENTITY_HEALTH : 7 cellules — (qui, combien, QUI A FRAPPÉ, deux
    // drapeaux). Le troisième argument est une ENTITÉ, donc deux cellules :
    // compté comme un simple entier, l'appel n'envoyait que 6 cellules et le
    // jeu l'ignorait en silence. Personne ne frappe, donc entité nulle.
    let mut c = Call::new();
    c.entity(ped).int(max).entity([0, 0]).flag(false).flag(false);
    // SAFETY: idem.
    unsafe { c.run(base, SET_ENTITY_HEALTH) }
}

/// La position du joueur, par la native : c'est le jeu qui répond, et non une
/// lecture d'offset qui peut viser à côté.
fn ou_suis_je(base: usize, ped: [u64; 2]) -> Option<(f32, f32, f32)> {
    let mut c = Call::new();
    c.entity(ped).flag(true);
    // SAFETY: fil de script élu.
    if unsafe { c.run(base, GET_ENTITY_COORDS) } { Some(c.as_vector()) } else { None }
}

/// Pose le joueur à un endroit. Deux fonctions voisines existent dans ce
/// build et les deux sources ne disent pas la même chose : le menu bascule
/// entre elles pour trancher en jeu.
fn poser(base: usize, ped: [u64; 2], x: f32, y: f32, z: f32) -> bool {
    if !x.is_finite() || !y.is_finite() || !z.is_finite() {
        return false;
    }
    if ui::MODMENU_TP_MODE.load(Relaxed) == 0 {
        // SET_ENTITY_COORDS : 9 cellules.
        let mut c = Call::new();
        c.entity(ped)
            .vector(x, y, z)
            .flag(false)
            .flag(false)
            .flag(false)
            .flag(true)
            .float(0.0);
        // SAFETY: fil de script élu, adresse vérifiée dans l'exe.
        unsafe { c.run(base, SET_ENTITY_COORDS) }
    } else {
        // SET_ENTITY_COORDS_NO_OFFSET : 8 cellules.
        let mut c = Call::new();
        c.entity(ped).vector(x, y, z).flag(false).flag(false).flag(true).float(0.0);
        // SAFETY: idem.
        unsafe { c.run(base, SET_ENTITY_COORDS_NO_OFFSET) }
    }
}

/// 10/12 (Billy : « si je suis dans une voiture la voiture vient avec moi, sinon ça nique la mission ») :
/// tout téléport du joueur passe par ici ; en voiture, c'est la VOITURE qu'on déplace (le joueur suit dedans).
fn tp_moi(base: usize, ped: [u64; 2], x: f32, y: f32, z: f32) -> bool {
    let voiture = voiture_de(base, ped);
    let ok = match voiture {
        Some(v) => {
            tracing::info!("teleport : avec la voiture");
            poser(base, v, x, y, z)
        }
        None => poser(base, ped, x, y, z),
    };
    // 10/12 (Billy : « quand je me tp mon garde du corps se tp pas à moi ») : le compagnon suit.
    // En voiture il monte à la place passager (siège 0), à pied il arrive à 1,5 m.
    let garde = [COMPAGNON_PED_0.load(Relaxed), COMPAGNON_PED_1.load(Relaxed)];
    if ok && garde != [0, 0] && garde != ped && entite_existe(base, garde) {
        let mut assis = false;
        if let Some(v) = voiture {
            let mut c = Call::new();
            c.entity(garde).entity(v).int(0);
            // SAFETY: fil de script élu ; 5 cellules (ped, véhicule, siège).
            assis = unsafe { c.run(base, SET_PED_INTO_VEHICLE) };
        }
        if !assis {
            poser(base, garde, x + 1.5, y, z);
        }
        tracing::info!(assis, "teleport : le garde du corps suit");
    }
    if ok {
        if let Some(chien) = chien_actuel(base) {
            let mut assis = false;
            if let Some(v) = voiture {
                let mut c = Call::new();
                c.entity(chien).entity(v).int(1);
                // SAFETY: fil de script élu.
                assis = unsafe { c.run(base, SET_PED_INTO_VEHICLE) };
            }
            if !assis { poser(base, chien, x - 1.5, y, z); }
        }
    }
    ok
}

fn tp_relatif(base: usize, ped: [u64; 2], avant: f32, haut: f32) -> bool {
    let Some((x, y, z)) = ou_suis_je(base, ped) else {
        return false;
    };
    if avant == 0.0 {
        return tp_moi(base, ped, x, y, z + haut);
    }
    // Vers où regarde-t-il ? Le cap est en degrés, 0 = nord.
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    let cap = if unsafe { c.run(base, GET_ENTITY_HEADING) } { c.as_float() } else { 0.0 };
    let r = cap.to_radians();
    tp_moi(base, ped, x - r.sin() * avant, y + r.cos() * avant, z + haut)
}

fn tp_repere(base: usize, ped: [u64; 2]) -> bool {
    let Some((x, y)) = repere_natif(base) else {
        tracing::warn!("repere : aucun repere pose sur la carte (IS_WAYPOINT_ACTIVE)");
        return false;
    };
    let (mx, my) = (x.to_bits(), y.to_bits());
    // Le 06/12 ce teleport ne faisait rien chez Billy, et sans trace on ne
    // pouvait pas dire si le repere etait vide ou si l'adresse etait fausse.
    // Elle avait ete relevee a la main le 02/12 et jamais reverifiee.
    tracing::info!(
        adresse = format_args!("{:#x}", base + MAP_WAYPOINT),
        brut_x = format_args!("{mx:#010X}"),
        brut_y = format_args!("{my:#010X}"),
        x,
        y,
        "repere : ce que je lis sur la carte"
    );
    if !x.is_finite() || !y.is_finite() || (x == 0.0 && y == 0.0) {
        tracing::warn!("repere : rien de pose sur la carte, ou mauvaise adresse");
        return false;
    }
    // Billy, le 06/12 : « ça me tp dans les airs TRÈS LOIN de mon repère ».
    // L'adresse est bonne (confirmée dans le journal du jeu), donc ce sont
    // les offsets X et Y dans la structure qui sont faux : 0x10 et 0x14 ont
    // été relevés à la main le 02/12 et jamais reconfirmés. On recrache donc
    // toute la zone en flottants, avec la position réelle du joueur à côté :
    // la paire qui correspond à un endroit de la carte saute aux yeux, et on
    // arrête de deviner.
    let moi = ou_suis_je(base, ped);
    if let Some((px, py, pz)) = moi {
        let mut vus = [0f32; 16];
        for (i, v) in vus.iter_mut().enumerate() {
            *v = read32(base + MAP_WAYPOINT + i * 4).map_or(f32::NAN, f32::from_bits);
        }
        tracing::info!(
            moi = format_args!("{px:.1} / {py:.1} / {pz:.1}"),
            zone = format_args!("{vus:.1?}"),
            "repere : toute la zone en flottants, et ou je suis vraiment"
        );
    }

    // La hauteur : le repère est posé à plat sur la carte, elle n'y est pas.
    // On gardait `z.max(300.0)`, ce qui larguait Billy à 300 m de haut À
    // CHAQUE FOIS — c'est le « dans les airs » qu'il décrit. On prend sa
    // hauteur actuelle : d'un bout à l'autre de la ville le sol est à peu
    // près au même niveau, donc il arrive à hauteur d'homme.
    //
    // (`tp_propre`, lui, garde ses 300 m : là c'est une altitude d'ATTENTE
    // pendant que le décor charge, et il cherche ensuite la hauteur du sol.)
    let z = moi.map_or(50.0, |(_, _, z)| z);
    tp_moi(base, ped, x, y, z)
}

/// Demande la hauteur du sol à la verticale d'un point.
///
/// `GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD` rend sa réponse en ÉCRIVANT dans
/// deux adresses qu'on lui donne : un flottant pour la hauteur, trois pour la
/// normale. On lui passe donc des pointeurs vers notre propre tampon, jamais
/// vers de la mémoire du jeu : au pire il gribouille nos seize octets à nous.
///
/// On sonde depuis très haut, sinon le rayon part sous le décor et ne touche
/// rien. Confiance HYPOTHESE : la table dit « corroborated », mais personne
/// n'a jamais appelé celle-ci depuis notre greffe, et on ne sait pas de source
/// sûre que ce moteur attend des pointeurs de l'hôte.
fn hauteur_du_sol(base: usize, x: f32, y: f32) -> Option<f32> {
    // 4 cellules : la position (2), puis deux pointeurs (1 + 1).
    let mut sortie: [f32; 4] = [0.0; 4];
    let p_z = sortie.as_mut_ptr() as u64;
    let p_normale = unsafe { sortie.as_mut_ptr().add(1) } as u64;
    let mut c = Call::new();
    c.vector(x, y, 1000.0).cell(p_z).cell(p_normale);
    // SAFETY: fil de script élu, adresse relevée dans l'exe, et les deux
    // pointeurs désignent notre tampon local, vivant pendant tout l'appel.
    if !unsafe { c.run(base, GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD) } {
        return None;
    }
    if c.as_int() == 0 {
        return None;
    }
    let z = sortie[0];
    // Le monde de GTA 6 tient entre le fond de la mer et le ciel. Une valeur
    // hors de ces bornes veut dire qu'on a mal lu, pas que le sol est là.
    if z.is_finite() && (-300.0..3000.0).contains(&z) { Some(z) } else { None }
}

/// Lance un téléport propre vers le repère de la carte.
///
/// Ne pose RIEN tout de suite : il demande le décor et rend la main. C'est
/// `tp_propre_suite` qui finit le travail, image par image.
fn tp_propre(base: usize, ped: [u64; 2]) -> bool {
    if TP_ETAPE.load(Relaxed) != 0 {
        // Un téléport est déjà en route : deux à la fois se marcheraient
        // dessus, et Billy appuie souvent deux fois.
        return false;
    }
    let Some((x, y)) = repere_natif(base) else {
        tracing::warn!("repere : aucun repere pose sur la carte (IS_WAYPOINT_ACTIVE)");
        return false;
    };
    let (mx, my) = (x.to_bits(), y.to_bits());
    // Le 06/12 ce teleport ne faisait rien chez Billy, et sans trace on ne
    // pouvait pas dire si le repere etait vide ou si l'adresse etait fausse.
    // Elle avait ete relevee a la main le 02/12 et jamais reverifiee.
    tracing::info!(
        adresse = format_args!("{:#x}", base + MAP_WAYPOINT),
        brut_x = format_args!("{mx:#010X}"),
        brut_y = format_args!("{my:#010X}"),
        x,
        y,
        "repere : ce que je lis sur la carte"
    );
    if !x.is_finite() || !y.is_finite() || (x == 0.0 && y == 0.0) {
        tracing::warn!("repere : rien de pose sur la carte, ou mauvaise adresse");
        return false;
    }
    // Une hauteur d'attente, le temps que le décor arrive. On ne s'en sert
    // que si la hauteur du sol reste introuvable.
    let z = ou_suis_je(base, ped).map_or(300.0, |(_, _, z)| z.max(300.0));
    TP_XY.store(u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32), Relaxed);
    TP_Z.store(z.to_bits(), Relaxed);
    TP_PRETS.store(0, Relaxed);
    TP_IMAGE0.store(LAST_FRAME.load(Relaxed), Relaxed);
    TP_ETAPE.store(1, Relaxed);

    // On dit au moteur de regarder là-bas : c'est ce qui déclenche le
    // chargement du décor loin du joueur.
    let mut c = Call::new();
    c.vector(x, y, z).vector(0.0, 0.0, 0.0);
    // SAFETY: fil de script élu, adresses relevées dans l'exe.
    unsafe { c.run(base, SET_FOCUS_POS_AND_VEL) };
    let mut c = Call::new();
    c.vector(x, y, z);
    // SAFETY: idem.
    unsafe { c.run(base, REQUEST_ADDITIONAL_COLLISION_AT_COORD) };
    tracing::info!(x, y, z, "TP PROPRE : decor demande, on attend la collision");
    true
}

/// Arrête le téléport propre et rend sa caméra au moteur.
fn tp_propre_fin(base: usize, pourquoi: &'static str) {
    TP_ETAPE.store(0, Relaxed);
    TP_PRETS.store(0, Relaxed);
    let mut c = Call::new();
    // SAFETY: fil de script élu, adresse relevée dans l'exe.
    unsafe { c.run(base, CLEAR_FOCUS) };
    tracing::info!(pourquoi, "TP PROPRE : fini");
}

/// Une image de téléport propre. Appelée à chaque tour de menu.
/// Allumer ou eteindre le vol libre.
///
/// Billy le 05/12 : « quand j'active le noclip je reste fige sur place ».
/// Il avait raison : l'option n'envoyait que `FREEZE_ENTITY_POSITION`, qui
/// cloue au sol. Voler demande les deux ensemble — plus de collision pour
/// traverser, et le gel pour ne pas tomber — et de se deplacer ensuite par
/// les teleportations relatives (AVANT, HAUT, BAS), qui deviennent le
/// manche a balai.
fn noclip(base: usize, ped: [u64; 2], on: bool) -> bool {
    NOCLIP.store(on, Relaxed);
    // Au prochain passage de `noclip_suite`, quoi qu'il arrive.
    NOCLIP_IMAGE.store(-1, Relaxed);
    // La position de vol se reprend au depart a chaque allumage.
    NOCLIP_PRET.store(false, Relaxed);
    NOCLIP_MS.store(0, Relaxed);
    // On remesure lequel des trois nombres est le cap de la camera.
    CAM_RANG.store(3, Relaxed);
    let ok = noclip_poser(base, ped, on);
    if !on && ped != [0, 0] {
        // On rend tout : l'opacite, l'invincibilite. Sans ca Billy reste
        // un fantome invincible apres avoir coupe le vol.
        let mut c = Call::new();
        c.entity(ped);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, RESET_ENTITY_ALPHA) };
        let mut c = Call::new();
        c.entity(ped).flag(false);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, SET_ENTITY_INVINCIBLE) };
    }
    tracing::info!(on, ok, "vol libre");
    ok
}

/// Poser l'etat du vol libre sur le joueur. Separe de [`noclip`] parce que
/// la suite l'appelle aussi, sans rien journaliser.
fn noclip_poser(base: usize, ped: [u64; 2], on: bool) -> bool {
    if ped == [0, 0] {
        return false;
    }
    // CINQ cellules : l'entite en vaut deux, puis trois booleens. En vol
    // libre on coupe la collision ; au retour on la rend.
    let mut c = Call::new();
    c.entity(ped).flag(!on).flag(!on).flag(!on);
    // SAFETY: fil de script élu ; adresse relevée dans l'exe.
    let collision = unsafe { c.run(base, SET_ENTITY_COLLISION) };

    // TROIS cellules : l'entite, puis le gel. Sans lui, sans collision, le
    // joueur tombe a travers la carte.
    let mut c = Call::new();
    c.entity(ped).flag(on);
    // SAFETY: idem.
    let gel = unsafe { c.run(base, FREEZE_ENTITY_POSITION) };

    collision && gel
}

/// Est-ce que cette touche est enfoncee en ce moment ?
///
/// `GetAsyncKeyState` lit le clavier physique, sans passer par la fenetre :
/// ca marche meme quand le jeu a le focus et que notre DLL n'a pas de
/// fenetre a elle.
fn touche(vk: i32) -> bool {
    // SAFETY: appel Win32 sans effet de bord, valable depuis n'importe quel fil.
    (unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState(vk) } as u16
        & 0x8000)
        != 0
}

/// Ce que la manette demande pour le vol libre.
///
/// Les valeurs viennent de [`ui::MODMENU_MANETTE`], que BillyCheat remplit
/// a chaque rapport HID de la DualSense. Rend `(avant, cote, haut, rapide)`,
/// chacun entre -1 et 1.
///
/// Une zone morte de 18 % : une DualSense ne revient jamais exactement au
/// centre, et sans elle Billy deriverait tout seul.
fn noclip_manette() -> (f32, f32, f32, bool) {
    let brut = ui::MODMENU_MANETTE.load(Relaxed);
    if brut == 0 {
        return (0.0, 0.0, 0.0, false);
    }
    let axe = |decalage: u32| {
        let v = ((brut >> decalage) as u16) as i16;
        let f = f32::from(v) / 32767.0;
        if f.abs() < 0.18 { 0.0 } else { f }
    };
    // Le joystick rend Y vers le bas : on l'inverse pour que pousser en
    // avant fasse avancer.
    (-axe(16), axe(0), axe(32), brut & ui::MANETTE_R1 != 0)
}

/// Les touches de deplacement, en acceptant AZERTY **et** QWERTY.
///
/// Sur le clavier de Billy, la touche marquee Z donne le code de W. On
/// accepte donc les deux a chaque fois : personne ne presse Z et W ensemble,
/// et ca evite de lui demander de changer de clavier.
fn noclip_direction() -> (f32, f32, f32) {
    const W: i32 = 0x57;
    const Z: i32 = 0x5A;
    const S: i32 = 0x53;
    const A: i32 = 0x41;
    const Q: i32 = 0x51;
    const D: i32 = 0x44;
    const ESPACE: i32 = 0x20;
    const CTRL: i32 = 0x11;
    let avant = f32::from(touche(W) || touche(Z)) - f32::from(touche(S));
    let cote = f32::from(touche(D)) - f32::from(touche(A) || touche(Q));
    let haut = f32::from(touche(ESPACE)) - f32::from(touche(CTRL));
    (avant, cote, haut)
}

/// La rotation de la camera, en degres : `(hauteur, cap)`.
///
/// # Deux fois le meme symptome, deux causes differentes
///
/// Billy, le 06/12 : « le noclip est bizarre, il est regle que pour une
/// direction, donc si je tourne la cam a 180 degres je dois reculer pour
/// avancer ». Puis, apres une premiere correction : « le noclip bug
/// encore ».
///
/// Le journal a tranche : `GET_GAMEPLAY_CAM_ROT` **repond bien**
/// (`cap=-1.985`). Ce n'etait donc pas un zero bloque. Mais -1,985 degre,
/// ce n'est pas un cap : c'est une HAUTEUR de camera, legerement vers le
/// bas. On lisait la bonne fonction au mauvais endroit : les trois
/// nombres rendus ne sont pas ranges comme on le croyait.
///
/// Plutot que de deviner lequel des trois est le cap, **on le mesure** :
/// au moment ou le vol s'allume, la camera est derriere Billy, donc le
/// cap de la camera est proche du cap de son personnage. On compare les
/// trois nombres a ce cap-la et on garde celui qui colle. Le choix est
/// ecrit dans le journal, et il tient pour tout le vol.
fn camera_rot(base: usize, ped: [u64; 2]) -> Option<(f32, f32)> {
    let mut c = Call::new();
    c.int(2);
    // SAFETY: fil de script élu ; RVA relevee dans la table des natives.
    let ok = unsafe { c.run(base, GET_GAMEPLAY_CAM_ROT) };
    let (a, b, d) = if ok { c.as_vector() } else { (0.0, 0.0, 0.0) };
    // 10/12 VÉRIFIÉ EN DIRECT avec Billy : GTA 6 rend la rotation de la caméra en RADIANS
    // (regard à l'horizon -0,14 ; vers le ciel 1,52 ≈ 87°). Le code croyait à des degrés :
    // le cap ne bougeait presque pas et le vol libre partait toujours du même côté.
    let trois = [a.to_degrees(), b.to_degrees(), d.to_degrees()];
    if !trois.iter().all(|v| v.is_finite()) {
        return None;
    }

    // Le cap du personnage, notre reference.
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    let a_son_cap = ped != [0, 0] && unsafe { c.run(base, GET_ENTITY_HEADING) };
    let cap_perso = c.as_float();

    // 10/12 (journal du jeu) : x=tangage, y=roulis (~0), z=cap — et le cap du perso est AUSSI
    // en radians (4,1 = 235°). Le choix automatique prenait le roulis (toujours 0) : le vol libre
    // allait toujours dans la même direction. Le cap est le 3e nombre, point.
    CAM_RANG.store(2, Relaxed);
    let mut rang = CAM_RANG.load(Relaxed);
    if rang > 2 {
        // Pas encore choisi : on mesure, cette image-ci.
        rang = if a_son_cap && cap_perso.is_finite() {
            let ecart = |v: f32| {
                let d = (v - cap_perso).rem_euclid(360.0);
                if d > 180.0 { 360.0 - d } else { d }
            };
            let mut meilleur = 2usize;
            for i in 0..3 {
                if ecart(trois[i]) < ecart(trois[meilleur]) {
                    meilleur = i;
                }
            }
            meilleur as u32
        } else {
            2
        };
        CAM_RANG.store(rang, Relaxed);
        tracing::info!(
            repond = ok,
            x = a,
            y = b,
            z = d,
            cap_du_perso = cap_perso,
            rang_retenu = rang,
            "vol libre : lequel des trois nombres est le cap de la camera"
        );
    }

    let cap = trois[rang as usize];
    // La hauteur : le nombre qui reste le plus souvent petit. On prend le
    // premier qui n'est pas le cap et qui tient dans -90..90.
    let hauteur = trois
        .iter()
        .enumerate()
        .find(|(i, v)| *i != rang as usize && v.abs() <= 90.0)
        .map_or(0.0, |(_, v)| *v);
    Some((hauteur, cap))
}

/// Lequel des trois nombres rendus est le cap. 3 = pas encore mesure.
static CAM_RANG: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(3);

/// **Le vol libre, appele a chaque image.**
///
/// Porte de `src/noclip.cpp` de Kerosene (MIT). Notre ancienne version
/// gelait le joueur et coupait sa collision : il traversait les murs, mais
/// il ne BOUGEAIT pas. Il manquait la boucle : chaque image, on avance une
/// position qu'on garde nous-memes, et on repose le joueur dessus.
///
/// Trois details qui comptent, pris chez eux :
/// - la position est a NOUS. Relire celle du jeu a chaque image ferait du
///   surplace, puisque le jeu ramene une entite gelee ou il croit qu'elle est ;
/// - mais si elle s'est deplacee de plus de 3 m sans nous (teleport,
///   cinematique), on repart de la : sinon le vol ramenerait Billy en arriere ;
/// - le gel, la collision, l'invincibilite et la transparence sont reposes
///   deux fois par seconde : les scripts du jeu les enlevent tout seuls.
fn noclip_suite(base: usize, ped: [u64; 2]) {
    if !NOCLIP.load(Relaxed) || ped == [0, 0] {
        return;
    }

    // Le temps ecoule depuis l'image precedente, pour une vitesse en
    // metres par seconde plutot que par image.
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    let avant_ms = NOCLIP_MS.swap(ms, Relaxed);
    let dt = if avant_ms == 0 || ms <= avant_ms {
        0.016
    } else {
        ((ms - avant_ms) as f32 / 1000.0).min(0.2)
    };

    // La position de depart, ou celle d'avant si quelque chose a deplace
    // Billy sans nous.
    let ici = ou_suis_je(base, ped);
    if !NOCLIP_PRET.load(Relaxed) {
        let Some((x, y, z)) = ici else { return };
        noclip_memoriser(x, y, z);
        NOCLIP_PRET.store(true, Relaxed);
    } else if let Some((x, y, z)) = ici {
        let dxy = NOCLIP_DERNIER_XY.load(Relaxed);
        let (lx, ly) = (f32::from_bits(dxy as u32), f32::from_bits((dxy >> 32) as u32));
        let lz = f32::from_bits(NOCLIP_DERNIER_Z.load(Relaxed) as u32);
        let ecart = ((x - lx).powi(2) + (y - ly).powi(2) + (z - lz).powi(2)).sqrt();
        if ecart > 3.0 {
            noclip_memoriser(x, y, z);
        }
    }

    let xy = NOCLIP_XY.load(Relaxed);
    let (mut px, mut py) = (f32::from_bits(xy as u32), f32::from_bits((xy >> 32) as u32));
    let mut pz = f32::from_bits(NOCLIP_Z.load(Relaxed) as u32);

    let (mut avant, mut cote, mut haut) = noclip_direction();
    // La manette, deposee par BillyCheat (le jeu la lit par SDL3, nous pas).
    // Elle s'ajoute au clavier : les deux marchent en meme temps.
    let (mavant, mcote, mhaut, mrapide) = noclip_manette();
    avant = (avant + mavant).clamp(-1.0, 1.0);
    cote = (cote + mcote).clamp(-1.0, 1.0);
    haut = (haut + mhaut).clamp(-1.0, 1.0);
    let (pitch_deg, yaw_deg) = camera_rot(base, ped).unwrap_or((0.0, 0.0));
    let yaw = yaw_deg.to_radians();
    let pitch = pitch_deg.to_radians();

    // Majuscule = quatre fois plus vite, Alt = quatre fois moins.
    const MAJ: i32 = 0x10;
    const ALT: i32 = 0x12;
    let mult = if touche(MAJ) || mrapide { 4.0 } else { 1.0 } * if touche(ALT) { 0.25 } else { 1.0 };
    let v = (NOCLIP_VITESSE_CHOISIE.load(Relaxed).clamp(1, 20) as f32) * mult * dt;
    let _ = NOCLIP_VITESSE;

    // « Avant » suit le regard, hauteur comprise ; le pas de cote reste a plat.
    let (fx, fy, fz) = (-yaw.sin() * pitch.cos(), yaw.cos() * pitch.cos(), pitch.sin());
    let (rx, ry) = (yaw.cos(), yaw.sin());
    px += (fx * avant + rx * cote) * v;
    py += (fy * avant + ry * cote) * v;
    pz += (fz * avant + haut) * v;

    if px.is_finite() && py.is_finite() && pz.is_finite() {
        noclip_memoriser(px, py, pz);
        poser(base, ped, px, py, pz);
        let mut c = Call::new();
        // GTA 6 : cap en RADIANS (GET_ENTITY_HEADING rend 0..6,28), donc on le donne en radians.
        c.entity(ped).float(yaw);
        // SAFETY: fil de script élu ; RVA relevee dans la table des natives.
        unsafe { c.run(base, SET_ENTITY_HEADING) };
        // La ou le jeu dit qu'il est VRAIMENT, pour ne pas prendre un
        // decalage de pivot pour un teleport a l'image suivante.
        if let Some((ax, ay, az)) = ou_suis_je(base, ped) {
            NOCLIP_DERNIER_XY
                .store(u64::from(ax.to_bits()) | (u64::from(ay.to_bits()) << 32), Relaxed);
            NOCLIP_DERNIER_Z.store(u64::from(az.to_bits()), Relaxed);
        }
    }

    // Le jeu remet la collision tout seul apres une cinematique, un
    // chargement ou une mort : on repose tout deux fois par seconde.
    let image = call_int(base, GET_FRAME_COUNT) as i64;
    let precedente = NOCLIP_IMAGE.load(Relaxed);
    if precedente < 0 || image.wrapping_sub(precedente) >= NOCLIP_RAFRAICHIR {
        NOCLIP_IMAGE.store(image, Relaxed);
        noclip_poser(base, ped, true);
        let mut c = Call::new();
        c.entity(ped).flag(true);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, SET_ENTITY_INVINCIBLE) };
        let opacite = (255.0 * (1.0 - NOCLIP_TRANSPARENCE / 100.0) + 0.5) as i32;
        let mut c = Call::new();
        c.entity(ped).int(opacite).flag(false);
        // SAFETY: fil de script élu.
        unsafe { c.run(base, SET_ENTITY_ALPHA) };
    }
}

/// Retenir ou on veut poser Billy.
fn noclip_memoriser(x: f32, y: f32, z: f32) {
    NOCLIP_XY.store(u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32), Relaxed);
    NOCLIP_Z.store(u64::from(z.to_bits()), Relaxed);
    NOCLIP_DERNIER_XY.store(u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32), Relaxed);
    NOCLIP_DERNIER_Z.store(u64::from(z.to_bits()), Relaxed);
}

fn tp_propre_suite(base: usize, ped: [u64; 2]) {
    let etape = TP_ETAPE.load(Relaxed);
    if etape == 0 {
        return;
    }
    let frame = LAST_FRAME.load(Relaxed);
    let depuis = frame - TP_IMAGE0.load(Relaxed);
    if depuis > TP_ABANDON {
        // Le décor n'est jamais venu. On ne pose pas Billy à l'aveugle :
        // l'ancien bouton est toujours là pour ça.
        tp_propre_fin(base, "abandon : la collision ne s est jamais chargee");
        ui::MODMENU_LAST_OK.store(false, Relaxed);
        return;
    }
    let xy = TP_XY.load(Relaxed);
    let (x, y) = (f32::from_bits(xy as u32), f32::from_bits((xy >> 32) as u32));
    let z = f32::from_bits(TP_Z.load(Relaxed));

    if etape == 2 {
        // Posé. On laisse passer quelques images, puis on relit la position :
        // c'est le seul moyen de savoir s'il est vraiment arrivé.
        if frame - TP_POSE.load(Relaxed) < TP_VERIF {
            return;
        }
        let arrive = ou_suis_je(base, ped);
        match arrive {
            Some((ax, ay, az)) => {
                let ecart = ((ax - x).powi(2) + (ay - y).powi(2)).sqrt();
                tracing::info!(
                    vise = format!("{x:.1} {y:.1} {z:.1}"),
                    arrive = format!("{ax:.1} {ay:.1} {az:.1}"),
                    ecart,
                    "TP PROPRE : verification"
                );
                ui::MODMENU_LAST_OK.store(ecart < 10.0, Relaxed);
            }
            None => ui::MODMENU_LAST_OK.store(false, Relaxed),
        }
        tp_propre_fin(base, "arrive");
        return;
    }

    // Étape 1 : on redemande la collision à chaque image. Le moteur oublie
    // la demande dès qu'on cesse de la répéter.
    let mut c = Call::new();
    c.vector(x, y, z);
    // SAFETY: fil de script élu, adresse relevée dans l'exe.
    unsafe { c.run(base, REQUEST_ADDITIONAL_COLLISION_AT_COORD) };

    let mut c = Call::new();
    c.vector(x, y, z);
    // SAFETY: idem.
    let chargee =
        unsafe { c.run(base, HAS_COLLISION_LOADED_AROUND_POSITION) } && c.as_int() != 0;
    if !chargee {
        // Le compteur repart de zéro : on veut trois OUI d'affilée.
        TP_PRETS.store(0, Relaxed);
        return;
    }
    if TP_PRETS.fetch_add(1, Relaxed) + 1 < 3 || depuis < TP_ATTENTE_MIN {
        return;
    }

    // Le décor est là. Maintenant on peut demander la hauteur du sol : avant
    // le chargement, elle n'aurait rien voulu dire.
    let zf = match hauteur_du_sol(base, x, y) {
        Some(sol) => sol + 1.0,
        // Pas de hauteur : on retombe sur l'ancienne méthode, mais cette
        // fois le sol EXISTE sous lui, donc il atterrit au lieu de passer
        // à travers.
        None => z,
    };
    let pose = tp_moi(base, ped, x, y, zf);
    tracing::info!(x, y, zf, pose, images = depuis, "TP PROPRE : pose");
    TP_POSE.store(frame, Relaxed);
    TP_ETAPE.store(2, Relaxed);
}

/// Relève les « vitales » du personnage. **Ne change RIEN** : que des
/// lectures.
///
/// On va jusqu'à l'index 11 alors que les deux outils connus s'arrêtent à 5 :
/// leur 6 est une constante écrite à la main, lue nulle part dans le jeu. Si
/// les index 6 à 11 répondent aussi, c'est que la borne est ailleurs.
///
/// Les valeurs sont journalisées en décimal ET en hexadécimal, parce qu'un
/// `NaN` et un zéro se ressemblent en décimal et ne veulent pas dire la même
/// chose : `NaN` = la jauge n'existe pas, 0 = elle existe et elle est vide.
fn diag_vitales(base: usize, ped: [u64; 2]) -> bool {
    let sante = call_entity_float(base, GET_ENTITY_HEALTH, ped);
    let sante_max = call_entity_float(base, GET_PED_MAX_HEALTH, ped);
    tracing::info!(sante, sante_max, "DIAG VITALES : la sante, pour comparer");

    let mut repondues = 0;
    for i in 0..12i32 {
        let mut c = Call::new();
        c.entity(ped).int(i);
        // SAFETY: fil de script élu ; adresse vérifiée à la main dans la table.
        let utilisable = unsafe { c.run(base, VI_IS_PED_USABLE) } && c.as_int() != 0;

        let mut c = Call::new();
        c.entity(ped).int(i);
        // SAFETY: idem.
        let v = if unsafe { c.run(base, VI_GET_PED_VITAL) } { c.as_float() } else { f32::NAN };

        let mut c = Call::new();
        c.entity(ped).int(i);
        // SAFETY: idem.
        let vmax =
            if unsafe { c.run(base, VI_GET_PED_VITAL_MAX) } { c.as_float() } else { f32::NAN };

        if v.is_finite() || vmax.is_finite() {
            repondues += 1;
        }
        tracing::info!(
            index = i,
            utilisable,
            valeur = v,
            maximum = vmax,
            brut = format!("{:#010X} {:#010X}", v.to_bits(), vmax.to_bits()),
            "DIAG VITALES"
        );
    }
    tracing::info!(repondues, "DIAG VITALES : fini, RIEN n a ete modifie");
    repondues > 0
}

/// Une native qui prend une entité et rend un flottant.
fn call_entity_float(base: usize, rva: usize, ped: [u64; 2]) -> f32 {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu ; adresse vérifiée dans l'exe.
    if unsafe { c.run(base, rva) } { c.as_float() } else { f32::NAN }
}

fn sauver(base: usize, ped: [u64; 2], slot: usize) -> bool {
    if slot >= SLOTS {
        return false;
    }
    let Some((x, y, z)) = ou_suis_je(base, ped) else {
        return false;
    };
    SLOT_XY[slot].store(u64::from(x.to_bits()) | (u64::from(y.to_bits()) << 32), Relaxed);
    SLOT_Z[slot].store(u64::from(z.to_bits()), Relaxed);
    SLOT_SET[slot].store(true, Relaxed);
    ui::MODMENU_SLOTS.fetch_or(1 << slot, Relaxed);
    true
}

fn rappeler(base: usize, ped: [u64; 2], slot: usize) -> bool {
    if slot >= SLOTS || !SLOT_SET[slot].load(Relaxed) {
        return false;
    }
    let xy = SLOT_XY[slot].load(Relaxed);
    poser(
        base,
        ped,
        f32::from_bits(xy as u32),
        f32::from_bits((xy >> 32) as u32),
        f32::from_bits(SLOT_Z[slot].load(Relaxed) as u32),
    )
}

fn police_off(base: usize, ped: [u64; 2]) -> bool {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, CLEAR_PLAYER_WANTED_LEVEL) }
}

fn heure(base: usize, h: i32) -> bool {
    let mut c = Call::new();
    c.int(h.clamp(0, 23)).int(0).int(0).flag(true);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_CLOCK_TIME) }
}

fn ralenti(base: usize, v: f32) -> bool {
    let mut c = Call::new();
    c.float(v.clamp(0.05, 1.0));
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_TIME_SCALE) }
}

fn gravite(base: usize, niveau: i32) -> bool {
    let mut c = Call::new();
    c.int(niveau.clamp(0, 3));
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_GRAVITY_LEVEL) }
}

fn nettoyer(base: usize, ped: [u64; 2]) -> bool {
    let mut c = Call::new();
    c.entity(ped);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, CLEAR_PED_BLOOD_DAMAGE) }
}

/// Un coup de pouce vers le haut : le super saut.
fn saut(base: usize, ped: [u64; 2]) -> bool {
    let mut c = Call::new();
    c.entity(ped).vector(0.0, 0.0, 20.0);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_ENTITY_VELOCITY) }
}

fn feu(base: usize, ped: [u64; 2]) -> bool {
    let mut c = Call::new();
    c.entity(ped).float(10.0).int(0).int(0);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, START_ENTITY_FIRE) }
}

/// Une explosion à quelques mètres devant, jamais sur le joueur.
fn explosion(base: usize, ped: [u64; 2]) -> bool {
    let Some((x, y, z)) = ou_suis_je(base, ped) else {
        return false;
    };
    let mut c = Call::new();
    // (position, genre, puissance, bruit, onde de choc, dégâts de caméra)
    c.vector(x, y + 12.0, z).int(0).float(1.0).flag(true).flag(false).float(0.0);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, ADD_EXPLOSION) }
}

fn precision(base: usize, ped: [u64; 2]) -> bool {
    let mut c = Call::new();
    c.entity(ped).int(100);
    // SAFETY: fil de script élu.
    let a = unsafe { c.run(base, SET_PED_ACCURACY) };
    let mut c = Call::new();
    c.entity(ped).int(500);
    // SAFETY: idem.
    a | unsafe { c.run(base, SET_PED_SHOOT_RATE) }
}

fn meteo(base: usize, index: usize) -> bool {
    let Some(&(_, hash)) = METEOS.get(index) else {
        return false;
    };

    // Une mission peut avoir imposé sa météo : tant qu'on ne l'efface pas,
    // elle écrase la nôtre à l'image suivante.
    let mut c = Call::new();
    // SAFETY: fil de script élu ; aucun argument.
    unsafe { c.run(base, CLEAR_OVERRIDE_WEATHER) };
    let mut c = Call::new();
    // SAFETY: idem.
    unsafe { c.run(base, CLEAR_WEATHER_TYPE_PERSIST) };

    let mut c = Call::new();
    // (temps, et six réglages de transition que les scripts laissent ainsi)
    c.cell(u64::from(hash))
        .flag(true)
        .flag(false)
        .flag(false)
        .float(0.0)
        .flag(false)
        .flag(false);
    // SAFETY: idem.
    let pose = unsafe { c.run(base, SET_WEATHER_TYPE) };

    // Et tout de suite, sans transition : la même météo des deux côtés du
    // mélange, le curseur à fond. C'est ce qui rend le changement visible
    // immédiatement au lieu d'attendre une fonte de plusieurs minutes.
    let mut c = Call::new();
    c.cell(u64::from(hash)).cell(u64::from(hash)).float(1.0).flag(false);
    // SAFETY: idem.
    let force = unsafe { c.run(base, SET_CURR_WEATHER_STATE) };

    pose || force
}

fn horloge(base: usize, figee: bool) -> bool {
    let mut c = Call::new();
    c.flag(figee).flag(false);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, PAUSE_CLOCK) }
}

fn vent(base: usize, v: f32) -> bool {
    let mut c = Call::new();
    c.float(v.clamp(0.0, 12.0));
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_WIND_SPEED) }
}

/// Une fonction de véhicule qui prend la voiture, et au plus un nombre.
fn voiture_simple(base: usize, rva: usize, valeur: Option<f32>) -> bool {
    let Some(v) = ma_voiture(base) else {
        return false;
    };
    let mut c = Call::new();
    c.entity(v);
    if let Some(n) = valeur {
        c.float(n);
    }
    // SAFETY: fil de script élu.
    unsafe { c.run(base, rva) }
}

/// 10/12 SUPER-POUVOIRS + ANTI-TONNEAU, appelé à chaque image. Les natives « THIS_FRAME » de GTA V
/// n'existent pas dans GTA 6 : on les imite comme vicehook (menu.cpp tickSuperJump / tickAimedShots).
static SAUT_PRECEDENT: AtomicBool = AtomicBool::new(false);
static L3_PRECEDENT: AtomicBool = AtomicBool::new(false);
static TIR_IMAGE: AtomicI64 = AtomicI64::new(-100);
fn pouvoirs_suite(base: usize, ped: [u64; 2]) {
    let flags = ui::MODMENU_FLAGS.load(Relaxed);
    let image = LAST_FRAME.load(Relaxed);
    if ped == [0, 0] { return; }

    // Super saut : au début de chaque saut, une grosse poussée vers le haut et vers l'avant.
    if flags & ui::FLAG_SUPER_SAUT != 0 {
        let mut c = Call::new();
        c.entity(ped);
        // SAFETY: fil de script élu.
        let saute = unsafe { c.run(base, IS_PED_JUMPING) } && c.as_int() != 0;
        if saute && !SAUT_PRECEDENT.load(Relaxed) {
            let mut h = Call::new();
            h.entity(ped);
            // SAFETY: idem ; GTA 6 rend le cap en radians.
            let cap = if unsafe { h.run(base, GET_ENTITY_HEADING) } { h.as_float() } else { 0.0 };
            let (fx, fy) = (-cap.sin(), cap.cos());
            let mut v = Call::new();
            v.entity(ped).vector(fx * 8.0, fy * 8.0, 16.0);
            // SAFETY: idem.
            unsafe { v.run(base, SET_ENTITY_VELOCITY) };
        }
        SAUT_PRECEDENT.store(saute, Relaxed);
    }

    // Balles explosives / incendiaires : sur ce que le joueur vise quand il tire (une fois toutes les 8 images).
    if flags & (ui::FLAG_BALLES_EXPLOSIVES | ui::FLAG_BALLES_FEU | ui::FLAG_CANON_VOITURES) != 0 && image - TIR_IMAGE.load(Relaxed) >= 8 {
        let mut c = Call::new();
        c.entity(ped);
        // SAFETY: fil de script élu.
        let tire = unsafe { c.run(base, IS_PED_SHOOTING) } && c.as_int() != 0;
        if tire {
            let mut j = Call::new();
            // SAFETY: idem.
            let joueur = if unsafe { j.run(base, GET_PLAYER_INDEX) } { j.as_int() } else { 0 };
            let mut cible: [u64; 2] = [0, 0];
            let mut a = Call::new();
            a.int(joueur).cell(cible.as_mut_ptr() as u64);
            // SAFETY: idem ; le pointeur désigne notre tampon local, vivant pendant l'appel.
            let vise = unsafe { a.run(base, GET_ENTITY_PLAYER_IS_FREE_AIMING_AT) } && a.as_int() != 0;
            if vise && cible != [0, 0] && cible != ped {
                TIR_IMAGE.store(image, Relaxed);
                if flags & ui::FLAG_BALLES_EXPLOSIVES != 0 {
                    if let Some((x, y, z)) = ou_suis_je(base, cible) {
                        let mut e = Call::new();
                        e.vector(x, y, z).int(2).float(1.0).flag(true).flag(false).float(0.5);
                        // SAFETY: idem.
                        unsafe { e.run(base, ADD_EXPLOSION) };
                    }
                }
                if flags & ui::FLAG_CANON_VOITURES != 0 {
                    let mut t = Call::new();
                    t.entity(cible);
                    // SAFETY: idem.
                    let est_ped = unsafe { t.run(base, IS_ENTITY_A_PED) } && t.as_int() != 0;
                    if !est_ped {
                        let mut h = Call::new();
                        h.entity(ped);
                        // SAFETY: idem ; cap en radians.
                        let cap = if unsafe { h.run(base, GET_ENTITY_HEADING) } { h.as_float() } else { 0.0 };
                        let mut v = Call::new();
                        v.entity(cible).vector(-cap.sin() * 45.0, cap.cos() * 45.0, 18.0);
                        // SAFETY: idem.
                        unsafe { v.run(base, SET_ENTITY_VELOCITY) };
                    }
                }
                if flags & ui::FLAG_BALLES_FEU != 0 {
                    let mut f = Call::new();
                    f.entity(cible).float(10.0).int(0).int(0);
                    // SAFETY: idem.
                    unsafe { f.run(base, START_ENTITY_FIRE) };
                }
            }
        }
    }

    // Boost L3 : en voiture, un appui sur L3 (front montant) pousse la voiture à 40 m/s.
    if flags & ui::FLAG_BOOST_L3 != 0 {
        // DualSense : lue par BillyCheat et déposée dans MODMENU_MANETTE (bit L3) ;
        // XInput reste pour une manette Xbox.
        let l3 = ui::MODMENU_MANETTE.load(Relaxed) & ui::MANETTE_L3 != 0
            || crate::sdlpad::bouton_appuye(0x0040);
        if l3 && !L3_PRECEDENT.load(Relaxed) {
            if let Some(v) = voiture_de(base, ped) {
                let mut c = Call::new();
                c.entity(v).float(40.0).flag(true);
                // SAFETY: fil de script élu ; même appel que voiture_pousser.
                unsafe { c.run(base, SET_VEHICLE_FORWARD_SPEED) };
            }
        }
        L3_PRECEDENT.store(l3, Relaxed);
    }

    // Anti-tonneau : si la voiture est sur le toit, on la remet sur ses roues (deux fois par seconde).
    if flags & ui::FLAG_ANTI_TONNEAU != 0 && image % 30 == 0 {
        if let Some(v) = ma_voiture(base) {
            let mut c = Call::new();
            c.entity(v);
            // SAFETY: fil de script élu.
            if unsafe { c.run(base, IS_ENTITY_UPSIDEDOWN) } && c.as_int() != 0 {
                voiture_roues(base);
            }
        }
    }
}

fn voiture_roues(base: usize) -> bool {
    let Some(v) = ma_voiture(base) else {
        return false;
    };
    let mut c = Call::new();
    c.entity(v).flag(true).int(0).flag(true);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_VEHICLE_ON_GROUND_PROPERLY) }
}

fn voiture_pousser(base: usize) -> bool {
    let Some(v) = ma_voiture(base) else {
        return false;
    };
    let mut c = Call::new();
    c.entity(v).float(40.0).flag(true);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_VEHICLE_FORWARD_SPEED) }
}

/// Essaie une fonction de la table `victory_gpu::essais`, avec la valeur que
/// l'affichage a réglée. C'est ce qui permet d'explorer les 214 fonctions sans
/// recompiler : le menu range ensuite celles qui répondent.
/// Appelle une des fonctions rangees dans les pages du menu.
///
/// `arg` porte l'indice dans `POUVOIRS` en haut, la valeur en bas. Voir
/// `ACT_POUVOIR`.
///
/// La forme des arguments est DEDUITE du nombre de cellules et du nom de la
/// fonction, pas verifiee une par une : la fiche du Bureau GTA 6 donne les
/// comptes de cellules, pas les types. Une forme fausse fait un appel ignore
/// en silence — jamais un plantage —, et c'est pour cela que le menu affiche
/// le niveau de confiance a cote de chaque bouton.
///
/// Seule la PREMIERE valeur est reglable ; les suivantes partent a zero, ce
/// que la fiche suggere presque partout (« (ped,false,false) »).
fn pouvoir(base: usize, ped: [u64; 2], arg: u64) -> bool {
    use ui::pouvoirs::{Forme, POUVOIRS};
    // Bit 63 : la valeur est un nombre a virgule. Les bits 32 a 62 : l'indice.
    // Sans ce bit, `SET_..._MULTIPLIER(ped, 2.0)` recevrait l'entier 2, que le
    // jeu lirait comme le flottant 2.8e-45 — un appel qui « marche » et ne
    // fait rien, le pire des deux mondes.
    let virgule = arg & (1 << 63) != 0;
    let i = ((arg >> 32) & 0x7FFF_FFFF) as usize;
    let brut = arg as u32;
    let Some(p) = POUVOIRS.get(i) else {
        return false;
    };
    // Meme verrou que pour les essais : la table est engendree, et une
    // regeneration pourrait y faire entrer une adresse qui fait planter le
    // jeu. Le test l'interdit deja, mais le test ne tourne pas chez Billy.
    if let Some(nom) = ui::essais::interdite(p.rva) {
        tracing::error!(nom, rva = p.rva, "pouvoir refuse : liste noire");
        return false;
    }
    let n = brut as i32;
    // Une fonction de vehicule attend la VOITURE. A pied, il n'y a rien a
    // regler : on ne tranche pas sur un appel qui n'a pas eu lieu.
    let cible = if p.page.vise_la_voiture() {
        match ma_voiture(base) {
            Some(voiture) => voiture,
            None => return false,
        }
    } else {
        ped
    };
    let mut c = Call::new();
    if matches!(
        p.forme,
        Forme::Entite
            | Forme::EntiteV1
            | Forme::EntiteV2
            | Forme::EntiteV3
            | Forme::EntiteV4
            | Forme::EntiteV5
    ) {
        c.entity(cible);
    }
    // Combien de cellules de valeur, apres l'entite s'il y en a une.
    let valeurs = match p.forme {
        Forme::Rien | Forme::Entite => 0,
        Forme::EntiteV1 | Forme::Valeur1 => 1,
        Forme::EntiteV2 | Forme::Valeur2 => 2,
        Forme::EntiteV3 | Forme::Valeur3 => 3,
        Forme::EntiteV4 | Forme::Valeur4 => 4,
        Forme::EntiteV5 => 5,
    };
    for k in 0..valeurs {
        // Seule la premiere valeur vient de Billy ; les suivantes partent a
        // zero, ce que la fiche suggere presque partout.
        if k == 0 {
            if virgule {
                c.float(f32::from_bits(brut));
            } else {
                c.int(n);
            }
        } else {
            c.int(0);
        }
    }
    // SAFETY: fil de script elu, adresse relevee dans la table des natives
    // de la 1.0.2.1 et croisee avec la liste noire juste au-dessus.
    let ok = unsafe { c.run(base, p.rva as usize) };
    tracing::info!(nom = p.nom, rva = p.rva, valeur = n, virgule, ok, "pouvoir appele");
    ok
}

fn essai(base: usize, ped: [u64; 2], i: usize) -> bool {
    use ui::essais::Forme;
    let Some(e) = ui::essais::ESSAIS.get(i) else {
        return false;
    };
    // Dernier verrou avant l'appel. Le test de la table interdit déjà ces
    // adresses, mais le test ne tourne pas chez Billy : si une table
    // regenerée en faisait entrer une, c'est ici qu'on l'arrête.
    if let Some(nom) = ui::essais::interdite(e.rva) {
        tracing::error!(nom, rva = e.rva, "essai refuse : liste noire, cette fonction fait planter le jeu");
        return false;
    }
    let v = f32::from_bits(ui::MODMENU_ESSAI_VAL.load(Relaxed) as u32);
    // Une fonction de véhicule attend la VOITURE, pas le joueur : lui passer
    // le personnage ne ferait rien, et on croirait à tort qu'elle est morte.
    let cible = if e.cat == ui::essais::Cat::Vehicule {
        match ma_voiture(base) {
            Some(v) => v,
            // À pied, il n'y a rien à régler : on ne tranche pas sur un essai
            // qui n'a jamais eu lieu.
            None => return false,
        }
    } else {
        ped
    };
    let mut c = Call::new();
    match e.forme {
        Forme::Rien => {}
        Forme::Joueur => {
            c.entity(cible);
        }
        Forme::JoueurOui => {
            c.entity(cible).flag(v > 0.0);
        }
        Forme::JoueurNombre => {
            c.entity(cible).float(v);
        }
        Forme::JoueurEntier => {
            c.entity(cible).int(v as i32);
        }
        Forme::Oui => {
            c.flag(v > 0.0);
        }
        Forme::Nombre => {
            c.float(v);
        }
        Forme::Entier => {
            c.int(v as i32);
        }
    }
    // SAFETY: fil de script élu ; l'adresse vient de la table engendrée depuis
    // l'exe, et `run` refuse tout ce qui ne ressemble pas à du code.
    unsafe { c.run(base, e.rva as usize) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn une_position_tient_en_deux_cellules() {
        let mut c = Call::new();
        c.vector(1.5, -2.5, 3.5);
        assert_eq!(c.argc, 2, "x,y dans une cellule et z dans la suivante");
        let xy = c.args[0];
        assert_eq!(f32::from_bits(xy as u32), 1.5);
        assert_eq!(f32::from_bits((xy >> 32) as u32), -2.5);
        assert_eq!(f32::from_bits(c.args[1] as u32), 3.5);
    }

    #[test]
    fn un_personnage_tient_en_deux_cellules() {
        let mut c = Call::new();
        c.entity([0xAAAA, 0xBBBB]);
        assert_eq!(c.argc, 2, "une entité est une référence de 16 octets");
        assert_eq!(c.args[0], 0xAAAA);
        assert_eq!(c.args[1], 0xBBBB);
    }

    #[test]
    fn le_nombre_de_cellules_correspond_a_la_table() {
        // Les valeurs attendues viennent de natives-1794606036.json.
        let mut c = Call::new();
        c.entity([1, 2])
            .vector(0.0, 0.0, 0.0)
            .flag(false)
            .flag(false)
            .flag(false)
            .flag(true)
            .float(0.0);
        assert_eq!(c.argc, 9, "SET_ENTITY_COORDS compte 9 cellules");

        let mut c = Call::new();
        c.entity([1, 2]).vector(0.0, 0.0, 0.0).flag(false).flag(false).flag(true).float(0.0);
        assert_eq!(c.argc, 8, "SET_ENTITY_COORDS_NO_OFFSET en compte 8");

        let mut c = Call::new();
        c.entity([1, 2]).flag(true);
        assert_eq!(c.argc, 3, "SET_ENTITY_INVINCIBLE en compte 3");

        // Le téléport propre. Un Vector3 vaut DEUX cellules, donc deux
        // Vector3 en valent quatre : c'est ce que la table annonce.
        let mut c = Call::new();
        c.vector(1.0, 2.0, 3.0).vector(0.0, 0.0, 0.0);
        assert_eq!(c.argc, 4, "SET_FOCUS_POS_AND_VEL en compte 4");

        let mut c = Call::new();
        c.vector(1.0, 2.0, 3.0);
        assert_eq!(c.argc, 2, "REQUEST_ADDITIONAL_COLLISION_AT_COORD en compte 2");

        let mut c = Call::new();
        c.vector(1.0, 2.0, 1000.0).cell(0).cell(0);
        assert_eq!(c.argc, 4, "GET_GROUND_Z_AND_NORMAL_FOR_3D_COORD en compte 4");

        let mut c = Call::new();
        c.entity([1, 2]);
        assert_eq!(c.argc, 2, "GET_ENTITY_HEALTH en compte 2");

        // Le troisième argument est l'entité qui a frappé : deux cellules.
        let mut c = Call::new();
        c.entity([1, 2]).int(100).entity([0, 0]).flag(false).flag(false);
        assert_eq!(c.argc, 7, "SET_ENTITY_HEALTH en compte 7");

        let mut c = Call::new();
        c.int(12).int(0).int(0).flag(true);
        assert_eq!(c.argc, 4, "SET_CLOCK_TIME en compte 4");
    }

    #[test]
    fn les_nouvelles_natives_ont_le_bon_nombre_de_cellules() {
        let mut c = Call::new();
        c.entity([1, 2]).int(255).flag(true);
        assert_eq!(c.argc, 4, "SET_ENTITY_PROOFS");

        let mut c = Call::new();
        c.vector(0.0, 0.0, 0.0).int(0).float(1.0).flag(true).flag(false).float(0.0);
        assert_eq!(c.argc, 7, "ADD_EXPLOSION");

        let mut c = Call::new();
        c.cell(0).flag(true).flag(false).flag(false).float(0.0).flag(false).flag(false);
        assert_eq!(c.argc, 7, "SET_WEATHER_TYPE");

        let mut c = Call::new();
        c.entity([1, 2]).float(10.0).int(0).int(0);
        assert_eq!(c.argc, 5, "START_ENTITY_FIRE");

        let mut c = Call::new();
        c.entity([1, 2]).flag(true).int(0).flag(true);
        assert_eq!(c.argc, 5, "SET_VEHICLE_ON_GROUND_PROPERLY");

        let mut c = Call::new();
        c.entity([1, 2]).float(40.0).flag(true);
        assert_eq!(c.argc, 4, "SET_VEHICLE_FORWARD_SPEED");

        let mut c = Call::new();
        c.entity([1, 2]).vector(0.0, 0.0, 20.0);
        assert_eq!(c.argc, 4, "SET_ENTITY_VELOCITY");

        // CHANGE_PLAYER_PED, signature `iebbb` : l'index du joueur, le ped
        // VISE (une entite, donc DEUX cellules) et trois drapeaux. Comptee
        // comme un simple entier, l'appel n'en enverrait que cinq et le jeu
        // l'ignorerait EN SILENCE, exactement comme SET_ENTITY_HEALTH avant
        // qu'on trouve la panne. D'ou ce garde-fou.
        let mut c = Call::new();
        c.int(0).entity([1, 2]).flag(false).flag(false).flag(false);
        assert_eq!(c.argc, 6, "CHANGE_PLAYER_PED en compte 6, pas 5");
    }

    /// L'empreinte d'un nom, sur un cas connu du moteur de Rockstar.
    #[test]
    fn l_empreinte_des_noms_est_la_bonne() {
        assert_eq!(joaat("EXTRASUNNY"), 0x97AA0A79);
        assert_eq!(joaat("extrasunny"), joaat("EXTRASUNNY"), "la casse ne compte pas");
    }

    #[test]
    fn un_resultat_de_position_se_relit() {
        let mut c = Call::new();
        c.ret[0] = u64::from(7.5f32.to_bits()) | (u64::from((-8.5f32).to_bits()) << 32);
        c.ret[1] = u64::from(9.5f32.to_bits());
        assert_eq!(c.as_vector(), (7.5, -8.5, 9.5));
    }

    #[test]
    fn le_contexte_a_la_disposition_que_le_jeu_attend() {
        // Les natives commencent par `cmp dword [rcx+0x10], 0` : `argc` doit
        // tomber à l'offset 0x10 de la structure.
        assert_eq!(std::mem::offset_of!(Context, args), 0x00);
        assert_eq!(std::mem::offset_of!(Context, ret), 0x08);
        assert_eq!(std::mem::offset_of!(Context, argc), 0x10);
        assert_eq!(std::mem::offset_of!(Context, retc), 0x14);
    }

    /// Chaque forme d'essai remplit le nombre de cellules que sa signature
    /// annonce : c'est ce qui évite d'appeler une fonction de travers.
    #[test]
    fn chaque_forme_d_essai_remplit_ce_qu_il_faut() {
        use ui::essais::Forme;
        for (forme, attendu) in [
            (Forme::Rien, 0),
            (Forme::Joueur, 2),
            (Forme::JoueurOui, 3),
            (Forme::JoueurNombre, 3),
            (Forme::JoueurEntier, 3),
            (Forme::Oui, 1),
            (Forme::Nombre, 1),
            (Forme::Entier, 1),
        ] {
            let mut c = Call::new();
            match forme {
                Forme::Rien => {}
                Forme::Joueur => {
                    c.entity([1, 2]);
                }
                Forme::JoueurOui => {
                    c.entity([1, 2]).flag(true);
                }
                Forme::JoueurNombre => {
                    c.entity([1, 2]).float(1.0);
                }
                Forme::JoueurEntier => {
                    c.entity([1, 2]).int(1);
                }
                Forme::Oui => {
                    c.flag(true);
                }
                Forme::Nombre => {
                    c.float(1.0);
                }
                Forme::Entier => {
                    c.int(1);
                }
            }
            assert_eq!(c.argc, attendu, "{forme:?}");
        }
    }

    /// Les adresses de la chaîne d'apparence sont dans l'image du jeu et
    /// toutes différentes : une seule copiée de travers ferait planter le jeu
    /// au moment où Billy change de personnage.
    #[test]
    fn les_adresses_de_l_apparence_sont_distinctes() {
        let adresses = [
            GET_PLAYER_INDEX,
            IS_MODEL_VALID,
            REQUEST_MODEL,
            HAS_MODEL_LOADED,
            SET_PLAYER_MODEL,
            SET_MODEL_AS_NO_LONGER_NEEDED,
        ];
        for a in adresses {
            assert!(a > 0x1000 && a < 0x0B00_0000, "{a:#X} hors image");
        }
        let mut triees = adresses;
        triees.sort_unstable();
        let avant = triees.len();
        let mut v = triees.to_vec();
        v.dedup();
        assert_eq!(v.len(), avant, "deux fonctions partagent une adresse");
    }

    #[test]
    fn le_prologue_est_assez_long_pour_un_saut() {
        assert!(PLAYER_PED_ID_PROLOGUE.len() >= 5, "il faut 5 octets pour un saut");
    }

    #[test]
    fn les_adresses_douteuses_sont_refusees() {
        assert!(!code_ok(0));
        assert!(!code_ok(0xffff_8000_0000_0000));
        assert!(code_ok(0x1_4000_0000));
        assert!(!read_ok(0x1_4000_0001), "une lecture de 4 octets doit être alignée");
    }

    /// Chaque nom de météo donne bien l'empreinte relevée à côté de lui : si
    /// quelqu'un retouche un nom sans retoucher l'empreinte, ou l'inverse,
    /// le test le dit tout de suite.
    #[test]
    fn chaque_meteo_porte_son_empreinte() {
        for (nom, empreinte) in METEOS {
            assert_eq!(joaat(nom), empreinte, "{nom}");
        }
    }

    /// Aucune météo n'est là deux fois, et aucune empreinte nulle.
    #[test]
    fn les_meteos_sont_distinctes() {
        for (i, (nom, h)) in METEOS.iter().enumerate() {
            assert_ne!(*h, 0, "{nom}");
            for (autre, h2) in METEOS.iter().skip(i + 1) {
                assert_ne!(h, h2, "{nom} et {autre} ont la même empreinte");
            }
        }
    }
}

// ===========================================================================
//  LES FANTÔMES : le corps des autres joueurs
// ===========================================================================
//
// Billy, le 07/12/2026, après avoir vu le multijoueur du mod menu PS5 :
// « donc là en jeu on se voit ? » — non, pas encore : le panneau donnait la
// liste des connectés et le nom au-dessus de SA tête, mais aucun corps
// n'existait pour l'autre.
//
// Le principe est simple, et c'est celui de tous les multijoueurs faits
// par-dessus un jeu solo : on fabrique **un PNJ par joueur distant** et on
// le repose à sa place plusieurs fois par seconde. Le PNJ ne décide de
// rien ; il est muet, invincible, il ignore le monde, et il n'est là que
// pour qu'on ait quelqu'un à regarder.
//
// Les positions arrivent par le pont toutes les 100 ms ; `multiplayer.rs`
// les lisse entre deux, donc ce qu'on repose ici bouge déjà en continu.
//
// **Pour l'instant : un seul joueur distant.** Le pont renvoie bien tout le
// monde, mais `exchange()` ne lit que le premier. À deux, c'est déjà le cas
// d'usage de Billy ; au-delà il faudra un fantôme par nom.

/// Où en est le fantôme : 0 = personne, 1 = création lancée, 2 = il vit.
static FANTOME_ETAPE: AtomicU64 = AtomicU64::new(0);
static FANTOME_PED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static FANTOME_POIGNEE: AtomicU64 = AtomicU64::new(0);
static FANTOME_PORTEUR: [AtomicU64; 4] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];
static FANTOME_IMAGE0: AtomicI64 = AtomicI64::new(0);
/// La dernière image où on a eu des nouvelles du joueur distant.
static FANTOME_VU: AtomicI64 = AtomicI64::new(0);
static FANTOME_BLIP: AtomicI64 = AtomicI64::new(0);
static FANTOME_BLIP_ESSAI: AtomicI64 = AtomicI64::new(0);
static FANTOME_PROCHAIN_ESSAI: AtomicI64 = AtomicI64::new(0);

/// **Le combat entre joueurs.** Est-ce que le corps distant est deja arme
/// et fache ? Sert a ne basculer ses reglages qu'une fois.
static PVP_PRET: AtomicBool = AtomicBool::new(false);
/// A partir de quelle image redonner la consigne de combat.
static PVP_PROCHAINE: AtomicI64 = AtomicI64::new(0);
/// L'arme qu'on lui met dans les mains : le pistolet militaire.
/// (`weapon_pistol_military`, cle relevee dans `ui/armes.rs`.)
const PVP_ARME: u64 = 0x5782_72D0_E411_D025;
static FANTOME_CIBLE_X: AtomicU64 = AtomicU64::new(0);
static FANTOME_CIBLE_Y: AtomicU64 = AtomicU64::new(0);
static FANTOME_CIBLE_CONNUE: AtomicBool = AtomicBool::new(false);
static FANTOME_DERNIER_MOUVEMENT: AtomicI64 = AtomicI64::new(0);
static FANTOME_MARCHE: AtomicBool = AtomicBool::new(false);
static FANTOME_TACHE_IMAGE: AtomicI64 = AtomicI64::new(0);
/// Sa sante a la derniere image, et le moment ou on l'a vue baisser.
/// Billy, le 08/12/2026 : « j'arrive a le frapper mais il se re-teleporte ».
/// On le repositionnait 30 fois par seconde : chaque coup qui le repoussait
/// etait annule dans la foulee. Apres un coup on le laisse encaisser.
static FANTOME_SANTE: AtomicI64 = AtomicI64::new(0);
static FANTOME_FRAPPE_MS: AtomicI64 = AtomicI64::new(0);
/// Combien de temps on le laisse tranquille apres un coup, en millisecondes.
const FANTOME_ENCAISSE_MS: i64 = 2_500;
/// Au-dela de cette distance on le repose quand meme : sinon un joueur
/// qui le frappe sans arret pourrait le laisser a l'autre bout de la rue.
const FANTOME_ENCAISSE_MAX: f32 = 18.0;
/// La vitesse du joueur distant, lissee, en metres par seconde.
static FANTOME_VITESSE: AtomicU64 = AtomicU64::new(0);
/// La voiture du fantome : son entite, son modele, et ou en est sa
/// fabrication (0 = pas de voiture, 1 = lancee, 2 = elle roule).
static FANTOME_V_PED: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];
static FANTOME_V_MODELE: AtomicU64 = AtomicU64::new(0);
static FANTOME_V_ETAPE: AtomicU64 = AtomicU64::new(0);
/// Sa voiture est-elle sortie de la portee du jeu ?
///
/// Billy, le 07/12/2026 : « elle disparait quand je m'eloigne ». Le jeu
/// decharge une entite trop lointaine, mais sa poignee continue de
/// repondre « j'existe » : notre garde-fou ne voyait rien et ne la
/// refaisait jamais. Kerosene ne pose aucun drapeau de persistance sur
/// ses vehicules non plus (vehicles.cpp:56-73), donc il n'y a rien a
/// copier de ce cote.
///
/// Alors on ne demande plus au jeu, on regarde la distance : c'est la
/// seule chose dont on soit sur, puisqu'on vient nous-memes de poser la
/// voiture a cet endroit. Lire l'entite, lui, a fait planter le jeu.
static FANTOME_V_LOIN: AtomicBool = AtomicBool::new(false);
static FANTOME_V_POIGNEE: AtomicU64 = AtomicU64::new(0);
static FANTOME_V_PORTEUR: [AtomicU64; 4] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];
static FANTOME_V_IMAGE0: AtomicI64 = AtomicI64::new(0);
/// Est-ce que le jeu a seulement accepte notre consigne de marche ?
static FANTOME_TACHE_PARTIE: AtomicBool = AtomicBool::new(false);
/// Au-dela de cette distance entre le corps et sa vraie place, on ne
/// le fait plus marcher : on le repose d'un coup.
const FANTOME_RATTRAPAGE: f32 = 6.0;

/// Le modèle du fantôme.
///
/// Modèle féminin dont l'apparition et le suivi réseau ont été vus en jeu.
const FANTOME_MODELE: u64 = 0xFAAFCB17DB4446FE; // ag_beu_player02_f_00

/// Combien d'images on attend la création avant d'abandonner.
const FANTOME_IMAGES_MAX: i64 = 600;

/// Appelé à chaque image, avec la position lissée du joueur distant.
fn fantome_tick(
    base: usize,
    moi: [u64; 2],
    ma_position: [f32; 3],
    remote: Option<multiplayer::Peer>,
) {
    let image = LAST_FRAME.load(Relaxed);
    let etape = FANTOME_ETAPE.load(Relaxed);

    match remote {
        Some(_) => FANTOME_VU.store(image, Relaxed),
        None => {
            // Plus personne depuis trois secondes : on range le corps.
            if etape != 0 && image - FANTOME_VU.load(Relaxed) > 180 {
                fantome_ranger(base);
            }
            return;
        }
    }
    let Some(ou) = remote else { return };

    match etape {
        0 => fantome_creer(base, moi, ou),
        1 => fantome_attendre(base, image),
        _ => {
            let corps = [FANTOME_PED[0].load(Relaxed), FANTOME_PED[1].load(Relaxed)];
            if corps == [0, 0] || !entite_existe(base, corps) {
                // Le jeu l'a déchargé : on repart de zéro.
                FANTOME_ETAPE.store(0, Relaxed);
                PVP_PRET.store(false, Relaxed);
    FANTOME_SANTE.store(0, Relaxed);
    FANTOME_FRAPPE_MS.store(0, Relaxed);
                return;
            }
            let [x, y, z] = ou.position;

            // **Pourquoi il glissait.** On reposait le corps a chaque image
            // avec SET_ENTITY_COORDS_NO_OFFSET. Or Kerosene l'a mesure en
            // jeu le 02/12 et l'ecrit noir sur blanc dans `player.cpp:44` :
            // en GTA VI la vitesse a pied vient de l'ANIMATION (root
            // motion), et « warping the ped every frame stops it dead ».
            // Autrement dit, chaque repositionnement annulait la foulee
            // commencee : le corps avancait, mais ses jambes repartaient de
            // zero soixante fois par seconde. Aucun reglage d'animation ne
            // pouvait gagner contre ca.
            //
            // Donc on arrete de le pousser : on lui DEMANDE de marcher vers
            // la position du joueur distant, et c'est le moteur du jeu qui
            // l'anime, exactement comme un passant. On ne le repose que
            // s'il a vraiment decroche.

            // Est-ce que le joueur distant bouge, et a quelle allure ?
            let connue = FANTOME_CIBLE_CONNUE.swap(true, Relaxed);
            let px = f32::from_bits(FANTOME_CIBLE_X.swap(u64::from(x.to_bits()), Relaxed) as u32);
            let py = f32::from_bits(FANTOME_CIBLE_Y.swap(u64::from(y.to_bits()), Relaxed) as u32);
            let pas = if connue { (x - px).hypot(y - py) } else { 0.0 };
            if pas > 0.02 {
                FANTOME_DERNIER_MOUVEMENT.store(image, Relaxed);
            }
            // Vitesse lissee, en metres par seconde (60 images par seconde).
            // Sans lissage le moindre hoquet reseau le ferait sprinter.
            let brute = (pas * 60.0).min(12.0);
            let avant = f32::from_bits(FANTOME_VITESSE.load(Relaxed) as u32);
            let vitesse = if connue { avant * 0.85 + brute * 0.15 } else { 0.0 };
            FANTOME_VITESSE.store(u64::from(vitesse.to_bits()), Relaxed);

            let marche = image - FANTOME_DERNIER_MOUVEMENT.load(Relaxed) < 20;

            // De combien le corps a-t-il decroche de sa vraie place ?
            let ecart = match ou_suis_je(base, corps) {
                Some((ax, ay, az)) => {
                    ((x - ax).powi(2) + (y - ay).powi(2) + (z - az).powi(2)).sqrt()
                }
                None => f32::INFINITY,
            };

            // **S'il roule, c'est la voiture qu'on bouge, pas lui.**
            // Billy, le 07/12/2026 : « vien on synchronise les véhicules ».
            // Sans ca il verrait son collegue assis dans le vide, glissant
            // le long de la route.
            if ou.in_vehicle && ou.vehicle_model != 0 {
                fantome_voiture_tick(base, corps, ma_position, ou);
                return;
            }
            fantome_voiture_ranger(base);

            // Le combat entre joueurs, s'il est allume. Quand il se bat,
            // on ne lui donne plus de consigne de marche : elle ecraserait
            // le combat et il ne tirerait jamais. On continue en revanche
            // a le reposer s'il decroche vraiment.
            let pvp = fantome_pvp_tick(base, moi, corps, image);

            // Vient-il de prendre un coup ? Si sa sante a baisse, on note
            // l'instant et on le laisse reagir au lieu de le recoller.
            let maintenant = maintenant_ms() as i64;
            if let Some(v) = sante_entite(base, corps) {
                let avant = FANTOME_SANTE.swap(i64::from(v), Relaxed);
                if avant > 0 && i64::from(v) < avant {
                    FANTOME_FRAPPE_MS.store(maintenant, Relaxed);
                }
            }
            let frappe = FANTOME_FRAPPE_MS.load(Relaxed);
            let encaisse = frappe > 0
                && maintenant.saturating_sub(frappe) < FANTOME_ENCAISSE_MS
                && ecart < FANTOME_ENCAISSE_MAX;

            let methode = FANTOME_REGLAGES[0].load(Relaxed);
            if encaisse {
                // Il se fait taper : on ne touche plus a sa position ni a
                // ses consignes de marche tant qu'il encaisse.
            } else if ecart > reglage(1, FANTOME_RATTRAPAGE) || methode == 2 {
                // Trop loin : telportation du joueur distant, obstacle
                // infranchissable, ou on vient de le creer. On le repose
                // d'un coup, sinon il traverserait la ville a pied.
                let mut c = Call::new();
                c.entity(corps).vector(x, y, z)
                    .flag(false).flag(false).flag(false).float(0.0);
                // SAFETY: fil de script élu.
                unsafe { c.run(base, SET_ENTITY_COORDS_NO_OFFSET) };
                let mut c = Call::new();
                c.entity(corps).float(ou.heading);
                // SAFETY: fil de script élu.
                unsafe { c.run(base, SET_ENTITY_HEADING) };
                // La tache en cours visait l'ancien endroit : on la jette.
                FANTOME_TACHE_IMAGE.store(0, Relaxed);
                FANTOME_MARCHE.store(false, Relaxed);
            } else if marche && !pvp {
                // **Il marche.** On renouvelle la consigne trois fois par
                // seconde : assez souvent pour qu'il suive de pres, assez
                // rarement pour ne pas hacher l'animation (redonner une
                // tache a chaque image la casse tout autant qu'un
                // repositionnement).
                let periode = FANTOME_REGLAGES[2].load(Relaxed).max(1) as i64;
                if image - FANTOME_TACHE_IMAGE.load(Relaxed) >= periode {
                    FANTOME_TACHE_IMAGE.store(image, Relaxed);
                    FANTOME_MARCHE.store(true, Relaxed);
                    // 1 = marche, 2 = course, 3 = sprint (Kerosene,
                    // `engine.h:121`). Les seuils viennent des vitesses
                    // relevees dans `player.cpp:56` : marche 1,6 m/s,
                    // course 4,5 m/s, sprint 7,0 m/s.
                    let impose = reglage(4, 0.0);
                    let allure = if impose > 0.0 {
                        impose
                    } else if vitesse > reglage(6, 5.5) {
                        3.0
                    } else if vitesse > reglage(5, 2.6) {
                        2.0
                    } else {
                        1.0
                    };
                    // On vise deux metres AU-DELA de sa position, dans le
                    // sens de sa course : sinon il arrive, s'arrete, et on
                    // le voit piler a chaque consigne.
                    let (mut dx, mut dy) = (x - px, y - py);
                    let norme = dx.hypot(dy);
                    if norme > 0.001 {
                        dx /= norme;
                        dy /= norme;
                    } else {
                        dx = 0.0;
                        dy = 0.0;
                    }
                    let au_dela = reglage(3, 2.0);
                    let (cx, cy) = (x + dx * au_dela, y + dy * au_dela);

                    // TASK_GO_STRAIGHT_TO_COORD, 12 cellules : l'entite en
                    // vaut 2, puis les dix parametres. L'ordre est celui de
                    // l'appel de Kerosene, `lab.cpp:976`.
                    let mut c = Call::new();
                    c.entity(corps)
                        .float(cx)
                        .float(cy)
                        .float(z)
                        .float(allure)
                        .cell(20_000) // delai avant abandon, en ms
                        .int(0)
                        .cell(0)
                        .float(0.5) // distance a laquelle il se considere arrive
                        .float(0.0)
                        .int(0);
                    // SAFETY: fil de script élu ; 12 cellules, ce que la
                    // table annonce pour cette fonction.
                    let partie = unsafe { c.run(base, TASK_GO_STRAIGHT_TO_COORD) };
                    FANTOME_TACHE_PARTIE.store(partie, Relaxed);
                }
            } else if pvp {
                // **Il se bat.** Ne plus le recoller a sa place ni le
                // tourner : ca annulait chaque pas vers Billy et chaque
                // visee. Le grand rattrapage plus haut le ramene quand meme
                // s'il part vraiment trop loin.
            } else {
                // **Il est arrete.** On coupe la tache une seule fois, puis
                // on le pose pile a sa place et on le tourne comme lui.
                if FANTOME_MARCHE.swap(false, Relaxed) {
                    let mut c = Call::new();
                    c.entity(corps).flag(false).flag(false);
                    // SAFETY: fil de script élu.
                    unsafe { c.run(base, CLEAR_PED_TASKS) };
                    FANTOME_TACHE_IMAGE.store(0, Relaxed);
                }
                // **On ne le repose plus a chaque arret.** Billy voyait un
                // petit saut : il etait a un metre et demi, et on le collait
                // d'un coup a sa place exacte. Un metre et demi d'ecart ne
                // se voit pas ; le saut, si. Donc on ne corrige que s'il a
                // vraiment decroche.
                if ecart > 1.5 {
                    let mut c = Call::new();
                    c.entity(corps).vector(x, y, z)
                        .flag(false).flag(false).flag(false).float(0.0);
                    // SAFETY: fil de script élu.
                    unsafe { c.run(base, SET_ENTITY_COORDS_NO_OFFSET) };
                }
                let mut c = Call::new();
                c.entity(corps).float(ou.heading);
                // SAFETY: fil de script élu.
                unsafe { c.run(base, SET_ENTITY_HEADING) };
            }

            // Un point de controle toutes les deux secondes : le journal
            // dira si le moteur l'anime vraiment, et de combien il derive.
            if image % 120 == 0 {
                let mut c = Call::new();
                c.entity(corps);
                // SAFETY: fil de script élu.
                let jambes = unsafe { c.run(base, IS_PED_WALKING) } && c.as_int() != 0;
                let ici = ou_suis_je(base, corps);
                tracing::info!(
                    jambes,
                    marche,
                    consigne_partie = FANTOME_TACHE_PARTIE.load(Relaxed),
                    vitesse = format_args!("{vitesse:.1} m/s"),
                    ecart = format_args!("{ecart:.1} m"),
                    cible = format_args!("{x:.0} {y:.0} {z:.0}"),
                    corps_en = match ici {
                        Some((ax, ay, az)) => format!("{ax:.0} {ay:.0} {az:.0}"),
                        None => "INCONNU".to_string(),
                    },
                    "fantome : est-ce qu'il marche vraiment ?"
                );
            }
            fantome_blip_tick(base, ou.position, image);
        }
    }
}

// ===========================================================================
//  LE BANC D'ESSAI : regler et essayer SANS fermer le jeu
// ===========================================================================
//
// Billy, le 07/12/2026, a 5 h du matin et apres une dizaine d'aller-retours :
// « tu peux pas faire en sorte que je ferme plus le jeu ? »
//
// On ne peut pas remplacer la DLL pendant que le jeu tourne : Windows la
// tient ouverte. Mais on n'en a pas besoin. Ce qui nous manque, ce n'est
// pas du code neuf, ce sont des VALEURS : quelle fonction appeler pour
// faire marcher le fantome, dans quel ordre, avec quels arguments.
//
// Alors on publie deux blocs de memoire, et BillyCheat y ecrit depuis le
// VPS (il sait deja le faire pour MODMENU_ACTION, voir `canal.rs`) :
//
//   REGLAGES — les boutons du fantome, relus a chaque image ;
//   ESSAI    — une fonction du jeu a appeler, avec ses cellules.
//
// A partir de la, je peux tout essayer en direct. Le jeu reste ouvert.

/// Les reglages du fantome, relus a chaque image. Une case a 0 veut dire
/// « laisse la valeur d'usine », sauf la case 0 qui est un numero.
///
/// - `[0]` methode : 0 = consigne de marche, 1 = autre consigne, 2 = pose seule
/// - `[1]` rattrapage, en metres (flottant)
/// - `[2]` periode de la consigne, en images
/// - `[3]` de combien viser au-dela, en metres (flottant)
/// - `[4]` allure imposee (flottant) ; 0 = choisie sur la vitesse
/// - `[5]` seuil de course, en m/s (flottant)
/// - `[6]` seuil de sprint, en m/s (flottant)
/// - `[7]` libre
pub static FANTOME_REGLAGES: [AtomicU64; 8] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
];

/// Lit un reglage flottant, ou rend la valeur d'usine si la case est vide.
fn reglage(i: usize, usine: f32) -> f32 {
    let brut = FANTOME_REGLAGES[i].load(Relaxed);
    if brut == 0 {
        return usine;
    }
    let v = f32::from_bits(brut as u32);
    if v.is_finite() { v } else { usine }
}

/// L'adresse de la fonction a essayer, relative a l'image du jeu. 0 = rien.
pub static ESSAI_RVA: AtomicU64 = AtomicU64::new(0);
/// Combien de cellules de `ESSAI_CELLULES` il faut pousser.
pub static ESSAI_NB: AtomicU64 = AtomicU64::new(0);
/// Les cellules de l'appel. Deux valeurs magiques sont remplacees a la
/// volee, parce qu'on ne peut pas les connaitre depuis le VPS :
///   `0xFFFF_0001` -> le fantome (2 cellules)
///   `0xFFFF_0002` -> le joueur, c'est-a-dire Billy (2 cellules)
pub static ESSAI_CELLULES: [AtomicU64; 14] = [
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0),
    AtomicU64::new(0), AtomicU64::new(0),
];
/// Ce que l'essai a donne : `1` si la fonction est partie, plus la premiere
/// cellule de retour decalee de 8 bits. Mis a jour apres chaque essai.
pub static ESSAI_RESULTAT: AtomicU64 = AtomicU64::new(0);

const ESSAI_LE_FANTOME: u64 = 0xFFFF_0001;
const ESSAI_LE_JOUEUR: u64 = 0xFFFF_0002;

/// Appelle la fonction demandee depuis le VPS, une fois, puis oublie.
// ======================================================================
// **LES TENUES** (10/12/2026). Mettre n'importe quel habit du catalogue,
// et que ça se VOIE (la garde-robe par l'inventaire ne rafraichit pas).
//
// Trouvé en jeu avec Billy, pas à pas (journal carte-victory du 10/12) :
//  1. B = OUTFIT_CREATE ; OUTFIT_CAPTURE_PED(joueur, B) : copie de ce qu'il porte.
//  2. Dans B : OUTFIT_REMOVE_ITEM(ancien) puis OUTFIT_ADD_ITEM(code | variante << 32).
//     La variante est joaat("base") = 0x44E21C90 pour presque tout ; une
//     mauvaise variante fait juste rendre 0 a ADD_ITEM (sans danger).
//  3. C = OUTFIT_CREATE ; 0xA490361132B4E30A(C, liste1 = [B], liste2 vide, 1, 0, 0)
//     construit C a partir de B et prepare son « ticket ».
//  4. Quelques images plus tard, le ticket (12 octets) est dans la table
//     des tenues ; PED_APPLY_OUTFIT_REQUEST(joueur, ticket, 1) l'enfile.
// PIEGES : une 2e liste de 0xA490 avec une variante 0 = PLANTAGE ;
// une tenue SANS bas (pantalon retiré, rien a la place) = PLANTAGE ;
// PED_STRIP_ITEM sur un pantalon = PLANTAGE. On remplace, on n'enleve pas.
// ======================================================================
const TENUE_CREER: usize = 0x3E8_F4A0;
const TENUE_CAPTURER: usize = 0x3E8_3710;
const TENUE_RETIRER: usize = 0x3E8_F0B0;
const TENUE_AJOUTER: usize = 0x3E8_2810;
const TENUE_PREPARER: usize = 0x3E8_41C0;
const TENUE_APPLIQUER: usize = 0x3E8_2A30;
const TENUE_LIBERER: usize = 0x3E8_EE50;
/// La table des tenues : compte (dword) a +4, entrees de 0x80 a +8.
const TENUE_TABLE: usize = 0x78A_34D0;
const VARIANTE_BASE: u64 = 0x44E2_1C90;

/// Ce que le perso porte, pour BillyCheat : `[0]` le nombre, puis
/// `code | variante << 32` par article. Mis a jour apres chaque changement.
pub static TENUE_PORTEE: [AtomicU64; 161] = {
    const Z: AtomicU64 = AtomicU64::new(0);
    [Z; 161]
};
static TENUE_B: AtomicU64 = AtomicU64::new(0);
static TENUE_C: AtomicU64 = AtomicU64::new(0);
static TENUE_IMAGES: AtomicU64 = AtomicU64::new(0);
/// 0 rien, 1 attend le ticket, 2 applique : attend pour relire et liberer.
static TENUE_PHASE: AtomicU64 = AtomicU64::new(0);
/// 10/12 : habits à retirer EN PLUS au prochain changement (pièces que la
/// nouvelle recouvre). Remis à vide après chaque changement.
static TENUE_AUSSI: [AtomicU32; 12] = [const { AtomicU32::new(0) }; 12];
/// 10/12 : images vues par tenue_tick depuis le chargement du mod. Un
/// changement d'habit pendant le chargement du jeu l'a fait planter.
static TENUE_VU: AtomicU64 = AtomicU64::new(0);
/// 10/12 : le dernier changement a été refusé par le jeu (ok=false) : on ne
/// relance pas par-dessus un état douteux (un 2e essai a planté le jeu).
static TENUE_REFUS: AtomicBool = AtomicBool::new(false);

fn tenue_aussi(arg: u64) -> bool {
    for x in [arg as u32, (arg >> 32) as u32] {
        if x == 0 {
            continue;
        }
        if let Some(c) = TENUE_AUSSI.iter().find(|c| c.load(Relaxed) == 0 || c.load(Relaxed) == x) {
            c.store(x, Relaxed);
        }
    }
    true
}
static TENUE_LISTE1: [AtomicU64; 8] = {
    const Z: AtomicU64 = AtomicU64::new(0);
    [Z; 8]
};
static TENUE_LISTE2: [AtomicU64; 8] = {
    const Z: AtomicU64 = AtomicU64::new(0);
    [Z; 8]
};

/// L'entrée de la table des tenues pour cet id, si elle est vivante.
fn tenue_entree(base: usize, id: u32) -> Option<usize> {
    let idx = (id & 0xFFFF) as usize;
    let table = base.wrapping_add(TENUE_TABLE);
    // SAFETY: table globale de l'exe, lue sur le fil de script.
    let n = unsafe { std::ptr::read_volatile((table + 4) as *const u32) } as usize;
    if idx >= n {
        return None;
    }
    let e = table + 8 + idx * 0x80;
    let generation = unsafe { std::ptr::read_volatile((e + 0x78) as *const u16) };
    (u32::from(generation) == id >> 16).then_some(e)
}

/// Les articles d'une tenue : `(code, variante)`.
fn tenue_articles(base: usize, id: u32) -> Vec<(u32, u32)> {
    let Some(e) = tenue_entree(base, id) else { return Vec::new() };
    // SAFETY: champs relevés dans le code du jeu (ajout 0x141d8e120).
    let n = unsafe { std::ptr::read_volatile((e + 0x4c) as *const u32) } as usize;
    let p = unsafe { std::ptr::read_volatile((e + 0x50) as *const usize) };
    if n == 0 || n > 400 || p < 0x10000 {
        return Vec::new();
    }
    (0..n)
        .map(|i| unsafe {
            (
                std::ptr::read_volatile((p + i * 8) as *const u32),
                std::ptr::read_volatile((p + i * 8 + 4) as *const u32),
            )
        })
        .collect()
}

fn tenue_publier(articles: &[(u32, u32)]) {
    let n = articles.len().min(TENUE_PORTEE.len() - 1);
    for (i, (c, v)) in articles.iter().take(n).enumerate() {
        TENUE_PORTEE[1 + i].store(u64::from(*c) | (u64::from(*v) << 32), Relaxed);
    }
    TENUE_PORTEE[0].store(n as u64, Relaxed);
}

fn tenue_creer(base: usize) -> Option<u32> {
    let mut c = Call::new();
    // SAFETY: fil de script ; OUTFIT_CREATE ne prend rien.
    let ok = unsafe { c.run(base, TENUE_CREER) };
    let id = c.as_cell() as u32;
    (ok && id != 0 && id & 0xFFFF != 0xFFFF).then_some(id)
}

fn tenue_liberer(base: usize, id: u64) {
    if id == 0 {
        return;
    }
    let mut c = Call::new();
    c.cell(id);
    // SAFETY: fil de script ; un id de tenue a nous.
    unsafe { c.run(base, TENUE_LIBERER) };
}

/// Une copie de ce que porte le joueur.
fn tenue_capturer(base: usize, ped: [u64; 2]) -> Option<u32> {
    let b = tenue_creer(base)?;
    let mut c = Call::new();
    c.entity(ped).cell(u64::from(b));
    // SAFETY: fil de script ; [ped (2 cellules), tenue].
    let ok = unsafe { c.run(base, TENUE_CAPTURER) } && c.as_int() != 0;
    if !ok {
        tenue_liberer(base, u64::from(b));
        return None;
    }
    Some(b)
}

fn tenue_lire(base: usize, ped: [u64; 2]) -> bool {
    let Some(b) = tenue_capturer(base, ped) else { return false };
    let a = tenue_articles(base, b);
    tenue_publier(&a);
    tenue_liberer(base, u64::from(b));
    tracing::info!(articles = a.len(), "tenue : lue");
    true
}

/// Remplacer `ancien` par `code` (ancien 0 : ajouter), ou enlever `code`.
fn tenue_changer(base: usize, ped: [u64; 2], ancien: u32, code: u32, enlever: bool) -> bool {
    if TENUE_PHASE.load(Relaxed) != 0 {
        tracing::warn!("tenue : un changement est deja en cours");
        return false;
    }
    let aussi: Vec<u32> = TENUE_AUSSI.iter().map(|c| c.swap(0, Relaxed)).filter(|&x| x != 0).collect();
    if TENUE_VU.load(Relaxed) < 1800 {
        tracing::warn!("tenue : le jeu vient de charger, j'attends 30 s avant de changer d'habit");
        return false;
    }
    if TENUE_REFUS.swap(false, Relaxed) {
        tracing::warn!("tenue : le dernier changement a ete refuse, je recharge d'abord ce qui est porte");
        return tenue_lire(base, ped);
    }
    let Some(b) = tenue_capturer(base, ped) else {
        tracing::warn!("tenue : copie impossible");
        return false;
    };
    let fini = |raison: &str| {
        tenue_liberer(base, u64::from(b));
        tracing::warn!(code = format_args!("{code:#x}"), raison, "tenue : abandon");
        false
    };
    let retirer = |x: u32| {
        let mut c = Call::new();
        c.cell(u64::from(b)).cell(u64::from(x));
        // SAFETY: fil de script ; [tenue, code].
        unsafe { c.run(base, TENUE_RETIRER) && c.as_int() != 0 }
    };
    if enlever {
        if !retirer(code) {
            return fini("pas porte");
        }
    } else {
        if ancien != 0 && ancien != code {
            retirer(ancien);
        }
        for &x in &aussi {
            if x != code {
                retirer(x);
            }
        }
        retirer(code);
        let mut c = Call::new();
        c.cell(u64::from(b)).cell(u64::from(code) | (VARIANTE_BASE << 32));
        // SAFETY: fil de script ; [tenue, code | variante << 32].
        let ok = unsafe { c.run(base, TENUE_AJOUTER) } && c.as_int() != 0;
        if !ok {
            return fini("le jeu refuse l'article (variante ?)");
        }
    }
    let Some(cc) = tenue_creer(base) else { return fini("pas de 2e tenue") };
    // Liste 1 = [B] : compte a +8, pas a +0x10, ids a +0x28. Liste 2 vide.
    for x in TENUE_LISTE1.iter().chain(TENUE_LISTE2.iter()) {
        x.store(0, Relaxed);
    }
    TENUE_LISTE1[1].store(1, Relaxed);
    TENUE_LISTE1[2].store(4, Relaxed);
    TENUE_LISTE1[5].store(u64::from(b), Relaxed);
    let mut c = Call::new();
    c.cell(u64::from(cc))
        .cell(TENUE_LISTE1.as_ptr() as u64)
        .cell(TENUE_LISTE2.as_ptr() as u64)
        .flag(true)
        .cell(0)
        .cell(0);
    // SAFETY: fil de script ; signature lue dans le handler 0x3E841C0.
    unsafe { c.run(base, TENUE_PREPARER) };
    TENUE_B.store(u64::from(b), Relaxed);
    TENUE_C.store(u64::from(cc), Relaxed);
    TENUE_IMAGES.store(0, Relaxed);
    TENUE_PHASE.store(1, Relaxed);
    tracing::info!(code = format_args!("{code:#x}"), ancien = format_args!("{ancien:#x}"), enlever, "tenue : preparee");
    true
}

fn tenue_tick(base: usize, ped: [u64; 2]) {
    TENUE_VU.fetch_add(1, Relaxed);
    let phase = TENUE_PHASE.load(Relaxed);
    if phase == 0 {
        return;
    }
    let n = TENUE_IMAGES.fetch_add(1, Relaxed) + 1;
    let cc = TENUE_C.load(Relaxed) as u32;
    if phase == 1 {
        // 10/12 : appliquer des l'image suivante a rendu ok=false puis le jeu
        // a plante (T-shirt). A la main, on attendait 1 a 2 s : on attend 1 s.
        if n < 60 {
            return;
        }
        let Some(e) = tenue_entree(base, cc) else {
            TENUE_PHASE.store(2, Relaxed);
            return;
        };
        // SAFETY: entree vivante de la table des tenues.
        let (f1, f2, q, d) = unsafe {
            (
                std::ptr::read_volatile((e + 0x7c) as *const u8),
                std::ptr::read_volatile((e + 0x7d) as *const u8),
                std::ptr::read_volatile(e as *const u64),
                std::ptr::read_volatile((e + 8) as *const u32),
            )
        };
        if f1 != 0 && f2 != 0 && q != 0 {
            let mut c = Call::new();
            c.entity(ped).cell(q).cell(u64::from(d)).flag(true);
            // SAFETY: fil de script ; [ped (2), ticket qword, ticket dword, bool].
            let ok = unsafe { c.run(base, TENUE_APPLIQUER) } && c.as_int() != 0;
            tracing::info!(ok, images = n, q = format_args!("{q:#x}"), d = format_args!("{d:#x}"), "tenue : appliquee");
            TENUE_REFUS.store(!ok, Relaxed);
            TENUE_IMAGES.store(0, Relaxed);
            TENUE_PHASE.store(2, Relaxed);
        } else if n > 300 {
            tracing::warn!("tenue : pas de ticket apres 300 images, abandon");
            TENUE_IMAGES.store(0, Relaxed);
            TENUE_PHASE.store(2, Relaxed);
        }
        return;
    }
    // Phase 2 : laisser le jeu habiller, puis relire et liberer nos copies.
    if n >= 90 {
        tenue_liberer(base, TENUE_B.swap(0, Relaxed));
        tenue_liberer(base, TENUE_C.swap(0, Relaxed));
        TENUE_PHASE.store(0, Relaxed);
        tenue_lire(base, ped);
    }
}

fn essai_tick(base: usize, moi: [u64; 2]) {
    let rva = ESSAI_RVA.swap(0, Relaxed);
    if rva == 0 {
        return;
    }
    let nb = (ESSAI_NB.load(Relaxed) as usize).min(ESSAI_CELLULES.len());
    let fantome = [FANTOME_PED[0].load(Relaxed), FANTOME_PED[1].load(Relaxed)];

    let mut c = Call::new();
    let mut lues = Vec::with_capacity(nb);
    for cellule in ESSAI_CELLULES.iter().take(nb) {
        let v = cellule.load(Relaxed);
        match v {
            ESSAI_LE_FANTOME => {
                c.entity(fantome);
                lues.push("<fantome>".to_string());
            }
            ESSAI_LE_JOUEUR => {
                c.entity(moi);
                lues.push("<joueur>".to_string());
            }
            _ => {
                c.cell(v);
                lues.push(format!("{v:#x}"));
            }
        }
    }
    // SAFETY: l'adresse vient de Billy, par le canal de BillyCheat ; on est
    // sur le fil de script elu, le seul endroit ou appeler le jeu.
    let partie = unsafe { c.run(base, rva as usize) };
    let retour = c.as_cell();
    ESSAI_RESULTAT.store(u64::from(partie) | (retour << 8), Relaxed);
    tracing::info!(
        rva = format_args!("{rva:#x}"),
        partie,
        retour = format_args!("{retour:#x}"),
        cellules = lues.join(" "),
        "essai : fonction appelee depuis le VPS"
    );
}

/// Lance la fabrication du corps, de la même façon que la page PERSOS.
/// **Le combat entre joueurs.** Billy, le 08/12/2026 : « pour l'instant on
/// se voit mais on ne peut pas s'affronter ».
///
/// On ne calcule aucun degat et on n'ajoute rien au reseau. Le corps du
/// joueur distant est un VRAI PNJ du jeu : il suffit de le rendre
/// vulnerable, de l'armer et de le facher. A partir de la c'est le moteur
/// qui tire les balles, place les impacts et enleve la vie, exactement
/// comme pour un passant hostile. C'est gratuit, et c'est juste : on
/// encaisse ce que le jeu decide, pas ce qu'un calcul maison invente.
///
/// La recette de l'hostilite est celle, deja verifiee en jeu, du coup de
/// poing du compagnon : drapeau 33 puis groupe de relation.
///
/// Rend `true` quand le combat est en cours. L'appelant arrete alors de
/// lui donner une consigne de marche : elle ecraserait le combat trois
/// fois par seconde, et il ne tirerait jamais.
fn fantome_pvp_tick(base: usize, moi: [u64; 2], corps: [u64; 2], image: i64) -> bool {
    let veut = ui::MODMENU_FLAGS.load(Relaxed) & ui::FLAG_PVP != 0;
    if !veut {
        if PVP_PRET.load(Relaxed) { fantome_pvp_arreter(base, corps); }
        return false;
    }
    if moi == [0, 0] { return false; }

    if !PVP_PRET.load(Relaxed) {
        // Sans ca les balles le traversent sans rien faire : a sa creation
        // on l'avait rendu invincible et aveugle au monde, exactement pour
        // qu'il ne se batte pas.
        for (rva, valeur) in [
            (SET_ENTITY_INVINCIBLE, false),
            (SET_ENTITY_CAN_BE_DAMAGED, true),
            (SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, false),
        ] {
            let mut c = Call::new();
            c.entity(corps).flag(valeur);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, rva) };
        }
        // On lui DONNE l'arme. Avant on faisait seulement « prends-la en
        // main » : il ne l'avait pas, donc il restait les mains vides.
        // Meme appel que pour equiper le compagnon (un PNJ cree, pas un
        // personnage histoire : la native marche sur lui).
        let mut c = Call::new();
        c.entity(corps).cell(PVP_ARME).int(250);
        // SAFETY: fil de script élu.
        let donnee = unsafe { c.run(base, GIVE_WEAPON_COLLECTION_TO_PED) };
        let mut c = Call::new();
        c.entity(corps).cell(PVP_ARME).int(0).flag(false);
        // SAFETY: idem.
        let possede = unsafe { c.run(base, HAS_PED_GOT_WEAPON) } && c.as_int() != 0;
        tracing::info!(donnee, possede, "pvp : arme donnee au joueur distant");
        let mut c = Call::new();
        c.entity(corps).cell(PVP_ARME).flag(true).cell(0).flag(false).flag(false).cell(0);
        // SAFETY: idem ; meme forme d'appel que le coup du compagnon.
        unsafe { c.run(base, SET_CURRENT_PED_WEAPON) };
        // Un ennemi correct, pas un tireur d'elite : a 100 le combat
        // durerait trois secondes.
        let mut c = Call::new();
        c.entity(corps).int(45);
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_ACCURACY) };
        let mut c = Call::new();
        c.entity(corps).int(33).flag(true);
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_CONFIG_FLAG) };
        let mut c = Call::new();
        c.entity(corps).cell(u64::from(HATES_PLAYER_GROUP));
        // SAFETY: idem.
        unsafe { c.run(base, SET_PED_RELATIONSHIP_GROUP_HASH) };
        PVP_PRET.store(true, Relaxed);
        PVP_PROCHAINE.store(0, Relaxed);
        tracing::info!("pvp : le joueur distant est arme et hostile");
    }

    // La consigne de combat s'epuise. On la renouvelle toutes les deux
    // secondes : assez pour qu'il reste accroche, assez rarement pour ne
    // pas hacher son animation de tir.
    if image >= PVP_PROCHAINE.load(Relaxed) {
        PVP_PROCHAINE.store(image + 120, Relaxed);
        let mut c = Call::new();
        c.entity(corps).entity(moi).cell(0).int(0).int(0).int(0);
        // SAFETY: fil de script élu ; meme appel que le compagnon.
        let ok = unsafe { c.run(base, TASK_COMBAT_PED) };
        tracing::debug!(ok, "pvp : consigne de combat donnee");
    }
    true
}

/// Rend au corps distant son etat paisible : invincible, aveugle au monde,
/// sans tache. Appele quand Billy eteint l'option, et quand le corps part.
fn fantome_pvp_arreter(base: usize, corps: [u64; 2]) {
    PVP_PRET.store(false, Relaxed);
    FANTOME_SANTE.store(0, Relaxed);
    FANTOME_FRAPPE_MS.store(0, Relaxed);
    PVP_PROCHAINE.store(0, Relaxed);
    if corps == [0, 0] { return; }
    let mut c = Call::new();
    c.entity(corps).flag(false).flag(false);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, CLEAR_PED_TASKS) };
    for (rva, valeur) in [
        (SET_ENTITY_INVINCIBLE, true),
        (SET_ENTITY_CAN_BE_DAMAGED, false),
        (SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, true),
    ] {
        let mut c = Call::new();
        c.entity(corps).flag(valeur);
        // SAFETY: idem.
        unsafe { c.run(base, rva) };
    }
    let mut c = Call::new();
    c.entity(corps).int(33).flag(false);
    // SAFETY: idem.
    unsafe { c.run(base, SET_PED_CONFIG_FLAG) };
    tracing::info!("pvp : le joueur distant redevient paisible");
}

fn fantome_creer(base: usize, moi: [u64; 2], ou: multiplayer::Peer) {
    if moi == [0, 0] {
        return;
    }
    let image = LAST_FRAME.load(Relaxed);
    if image < FANTOME_PROCHAIN_ESSAI.load(Relaxed) { return; }
    FANTOME_PROCHAIN_ESSAI.store(image + 10, Relaxed);
    let prog = vspawn::programme_courant(base);
    if prog == 0 {
        return;
    }
    let jeton = vspawn::jeton_pour(prog, vspawn::TYPE_PED);
    if jeton == 0 {
        return;
    }

    let mut c = Call::new();
    c.cell(FANTOME_MODELE).flag(false);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, REQUEST_MODEL) };
    let mut c = Call::new();
    c.cell(FANTOME_MODELE);
    let charge = unsafe { c.run(base, HAS_MODEL_LOADED_VICEHOOK) } && c.as_int() != 0;
    if !charge { return; }
    let mut c = Call::new();
    c.cell(FANTOME_MODELE);
    let est_ped = unsafe { c.run(base, IS_MODEL_A_PED) } && c.as_int() != 0;
    if !est_ped {
        FANTOME_PROCHAIN_ESSAI.store(image + 180, Relaxed);
        tracing::warn!(modele = format_args!("{FANTOME_MODELE:#018X}"),
            "fantome : le modele charge n'est pas un ped");
        return;
    }

    let [x, y, z] = ou.position;
    let mut c = Call::new();
    for cellule in vspawn::bloc_ped(FANTOME_MODELE, x, y, z + 0.5, ou.heading, jeton) {
        c.cell(cellule);
    }
    // SAFETY: fil de script élu ; 14 cellules, ce que la table annonce.
    let parti = unsafe { c.run(base, vspawn::CREATE_PED_ASYNC) };
    let tache = if parti { c.as_cell() } else { 0 };
    if tache == 0 {
        FANTOME_PROCHAIN_ESSAI.store(image + 180, Relaxed);
        return;
    }
    // SAFETY: adresse relevée par Kerosene sur ce build.
    let (porteur, poignee) = unsafe { vspawn::epingler(base, tache) };
    if poignee == 0 {
        FANTOME_PROCHAIN_ESSAI.store(image + 180, Relaxed);
        return;
    }
    for (slot, v) in FANTOME_PORTEUR.iter().zip(porteur) {
        slot.store(v, Relaxed);
    }
    FANTOME_POIGNEE.store(u64::from(poignee), Relaxed);
    FANTOME_IMAGE0.store(LAST_FRAME.load(Relaxed), Relaxed);
    FANTOME_ETAPE.store(1, Relaxed);
    tracing::info!("fantome : creation du corps du joueur distant lancee");
}

/// Attend que le jeu ait fini de fabriquer le corps, puis le prépare.
fn fantome_attendre(base: usize, image: i64) {
    if image - FANTOME_IMAGE0.load(Relaxed) > FANTOME_IMAGES_MAX {
        FANTOME_ETAPE.store(0, Relaxed);
        tracing::warn!("fantome : creation trop longue, on abandonne");
        return;
    }
    let Some(etat) = vspawn::etat_tache(FANTOME_POIGNEE.load(Relaxed) as u32) else { return };
    if etat.statut < 5 {
        return;
    }
    let mut porteur = [0u64; 4];
    for (v, slot) in porteur.iter_mut().zip(FANTOME_PORTEUR.iter()) {
        *v = slot.load(Relaxed);
    }
    // SAFETY: la tâche est terminée (statut >= 5), seul cas sûr.
    unsafe { vspawn::desepingler(base, &mut porteur) };

    let corps = etat.entite;
    if corps == [0, 0] || etat.erreur != 0 {
        FANTOME_ETAPE.store(0, Relaxed);
        FANTOME_PROCHAIN_ESSAI.store(image + 180, Relaxed);
        tracing::warn!(
            erreur = format_args!("{:#x}", etat.erreur),
            "fantome : le corps n'a pas ete cree"
        );
        return;
    }

    // **Il ne doit rien décider, ni rien subir.** Sans ça il panique, il
    // tombe, il se fait tirer dessus, et il part en courant.
    let reglages: [(usize, bool); 6] = [
        (SET_ENTITY_AS_MISSION_ENTITY, true),   // que le jeu ne le décharge pas
        (SET_ENTITY_INVINCIBLE, true),
        (SET_ENTITY_CAN_BE_DAMAGED, false),
        (SET_PED_CAN_RAGDOLL, false),           // il ne s'écroule pas
        (SET_BLOCKING_OF_NON_TEMPORARY_EVENTS, true), // il ignore le monde
        (SET_PED_KEEP_TASK, true),
    ];
    for (rva, valeur) in reglages {
        let mut c = Call::new();
        c.entity(corps).flag(valeur);
        if rva == SET_ENTITY_AS_MISSION_ENTITY {
            c.flag(true);
        }
        // SAFETY: fil de script élu.
        unsafe { c.run(base, rva) };
    }
    let mut c = Call::new();
    c.entity(corps).flag(false);
    // SAFETY: fil de script élu ; ne pas laisser la physique bloquée.
    unsafe { c.run(base, FREEZE_ENTITY_POSITION) };
    montrer(base, corps);

    FANTOME_PED[0].store(corps[0], Relaxed);
    FANTOME_PED[1].store(corps[1], Relaxed);
    FANTOME_ETAPE.store(2, Relaxed);
    tracing::info!("fantome : le joueur distant a un corps, on le suit");
}


/// La voiture du joueur distant : on la fabrique une fois, on l'assoit
/// dedans, puis c'est elle qu'on repose a chaque image.
///
/// Une voiture n'a pas le probleme des jambes : ses roues tournent a partir
/// de sa vitesse, pas d'une animation. On peut donc la poser directement,
/// a condition de lui donner aussi sa vitesse — sinon elle glisse, roues
/// immobiles, comme un jouet pousse sur un tapis.
fn fantome_voiture_tick(
    base: usize,
    corps: [u64; 2],
    ma_position: [f32; 3],
    ou: multiplayer::Peer,
) {
    let image = LAST_FRAME.load(Relaxed);
    let [x, y, z] = ou.position;

    // Il a change de voiture : on jette l'ancienne.
    if FANTOME_V_MODELE.load(Relaxed) != ou.vehicle_model {
        fantome_voiture_ranger(base);
        FANTOME_V_MODELE.store(ou.vehicle_model, Relaxed);
    }

    match FANTOME_V_ETAPE.load(Relaxed) {
        0 => {
            let prog = vspawn::programme_courant(base);
            if prog == 0 {
                return;
            }
            let jeton = vspawn::jeton_pour(prog, vspawn::TYPE_VEHICULE);
            if jeton == 0 {
                return;
            }
            let mut c = Call::new();
            c.cell(ou.vehicle_model).flag(false);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, REQUEST_MODEL) };

            let mut c = Call::new();
            for cellule in vspawn::bloc_vehicule(ou.vehicle_model, x, y, z + 1.0, ou.heading, jeton) {
                c.cell(cellule);
            }
            // SAFETY: fil de script élu ; 14 cellules, comme pour un ped.
            let partie = unsafe { c.run(base, vspawn::CREATE_VEHICLE_ASYNC) };
            let tache = if partie { c.as_cell() } else { 0 };
            if tache == 0 {
                return;
            }
            // SAFETY: adresse relevée par Kerosene sur ce build.
            let (porteur, poignee) = unsafe { vspawn::epingler(base, tache) };
            if poignee == 0 {
                return;
            }
            for (slot, v) in FANTOME_V_PORTEUR.iter().zip(porteur) {
                slot.store(v, Relaxed);
            }
            FANTOME_V_POIGNEE.store(u64::from(poignee), Relaxed);
            FANTOME_V_IMAGE0.store(image, Relaxed);
            FANTOME_V_ETAPE.store(1, Relaxed);
            tracing::info!(
                modele = format_args!("{:#x}", ou.vehicle_model),
                "fantome : fabrication de sa voiture lancee"
            );
        }
        1 => {
            if image - FANTOME_V_IMAGE0.load(Relaxed) > FANTOME_IMAGES_MAX {
                FANTOME_V_ETAPE.store(0, Relaxed);
                return;
            }
            let Some(etat) = vspawn::etat_tache(FANTOME_V_POIGNEE.load(Relaxed) as u32) else {
                return;
            };
            if etat.statut < 5 {
                return;
            }
            let mut porteur = [0u64; 4];
            for (v, slot) in porteur.iter_mut().zip(FANTOME_V_PORTEUR.iter()) {
                *v = slot.load(Relaxed);
            }
            // SAFETY: la tâche est terminée (statut >= 5).
            unsafe { vspawn::desepingler(base, &mut porteur) };
            let voiture = etat.entite;
            if voiture == [0, 0] || etat.erreur != 0 {
                FANTOME_V_ETAPE.store(0, Relaxed);
                tracing::warn!("fantome : sa voiture n'a pas pu etre creee");
                return;
            }
            // Qu'elle ne disparaisse pas, et qu'on ne puisse pas la casser.
            let mut c = Call::new();
            c.entity(voiture).flag(true).flag(true);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, SET_ENTITY_AS_MISSION_ENTITY) };
            let mut c = Call::new();
            c.entity(voiture).flag(true);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, SET_ENTITY_INVINCIBLE) };
            // Moteur allume, sinon elle roule phares eteints et muette.
            let mut c = Call::new();
            c.entity(voiture).flag(true).flag(true).flag(false);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, SET_VEHICLE_ENGINE_ON) };
            montrer(base, voiture);

            // On l'assoit au volant. -1 = la place du conducteur.
            let mut c = Call::new();
            c.entity(corps).entity(voiture).int(-1);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, SET_PED_INTO_VEHICLE) };

            FANTOME_V_PED[0].store(voiture[0], Relaxed);
            FANTOME_V_PED[1].store(voiture[1], Relaxed);
            FANTOME_V_ETAPE.store(2, Relaxed);
            tracing::info!("fantome : il est au volant, on suit sa voiture");
        }
        _ => {
            let voiture = [FANTOME_V_PED[0].load(Relaxed), FANTOME_V_PED[1].load(Relaxed)];
            if voiture == [0, 0] || !entite_existe(base, voiture) {
                FANTOME_V_ETAPE.store(0, Relaxed);
                return;
            }

            // **Trop loin ?** On compare MA position a celle ou on vient de
            // poser sa voiture. Au-dela de 250 m le jeu l'a tres
            // probablement dechargee : on arrete de la pousser, ca ne
            // servirait qu'a tripoter une entite fantome. Des que Billy
            // revient a moins de 200 m, on la refait de zero.
            let [mx, my, mz] = ma_position;
            let distance = ((x - mx).powi(2) + (y - my).powi(2) + (z - mz).powi(2)).sqrt();
            if distance > 250.0 {
                if !FANTOME_V_LOIN.swap(true, Relaxed) {
                    tracing::info!(
                        distance = format_args!("{distance:.0} m"),
                        "fantome : sa voiture est hors de portee, on la laisse"
                    );
                }
                return;
            }
            if FANTOME_V_LOIN.swap(false, Relaxed) {
                tracing::info!(
                    distance = format_args!("{distance:.0} m"),
                    "fantome : il revient, on refait sa voiture"
                );
                fantome_voiture_ranger(base);
                FANTOME_V_MODELE.store(ou.vehicle_model, Relaxed);
                FANTOME_V_ETAPE.store(0, Relaxed);
                return;
            }
            // **Pourquoi elle cabrait.** Billy, le 07/12 : « elle roule pas,
            // carrément elle cabre ». On la reposait soixante fois par
            // seconde ET on lui poussait une vitesse inventee : sa
            // suspension se battait contre nous, l'avant se levait, et
            // comme le cap seul etait impose, le tangage restait libre.
            //
            // Donc : on lui impose son orientation ENTIERE, bien a plat,
            // et on lui donne sa vitesse dans l'axe de la caisse au lieu
            // d'une poussee dans le vide. Les roues tournent, elle reste
            // posee sur ses quatre pneus.
            let connue = FANTOME_CIBLE_CONNUE.swap(true, Relaxed);
            let px = f32::from_bits(FANTOME_CIBLE_X.swap(u64::from(x.to_bits()), Relaxed) as u32);
            let py = f32::from_bits(FANTOME_CIBLE_Y.swap(u64::from(y.to_bits()), Relaxed) as u32);

            let mut c = Call::new();
            c.entity(voiture).vector(x, y, z)
                .flag(false).flag(false).flag(false).float(0.0);
            // SAFETY: fil de script élu.
            unsafe { c.run(base, SET_ENTITY_COORDS_NO_OFFSET) };

            // Tangage et roulis a zero : c'est ce qui l'empeche de se
            // cabrer. Le 2 est l'ordre des axes, celui qu'emploie le jeu.
            let mut c = Call::new();
            c.entity(voiture).float(0.0).float(0.0).float(ou.heading).int(2);
            // SAFETY: fil de script élu ; 6 cellules, ce qu'annonce la table.
            unsafe { c.run(base, SET_ENTITY_ROTATION) };

            if connue {
                // Le pas vient d'une image : a ~35 images par seconde, le
                // multiplier par 35 donne des metres par seconde.
                let vitesse = ((x - px).hypot(y - py) * 35.0).clamp(0.0, 90.0);
                let mut c = Call::new();
                c.entity(voiture).float(vitesse);
                // SAFETY: fil de script élu.
                unsafe { c.run(base, SET_VEHICLE_FORWARD_SPEED) };
            }
        }
    }
}

/// Fait disparaitre sa voiture quand il en descend, ou en change.
fn fantome_voiture_ranger(base: usize) {
    if FANTOME_V_ETAPE.swap(0, Relaxed) == 0 {
        return;
    }
    let voiture = [FANTOME_V_PED[0].swap(0, Relaxed), FANTOME_V_PED[1].swap(0, Relaxed)];
    FANTOME_V_MODELE.store(0, Relaxed);
    if voiture == [0, 0] {
        return;
    }
    let mut c = Call::new();
    c.entity(voiture).flag(true).flag(true);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_ENTITY_AS_MISSION_ENTITY) };
    let mut c = Call::new();
    c.entity(voiture);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, DELETE_VEHICLE) };
    FANTOME_V_LOIN.store(false, Relaxed);
    tracing::info!("fantome : il est descendu, sa voiture est rangee");
}

/// Range le corps quand son joueur n'est plus là.
fn fantome_ranger(base: usize) {
    fantome_retirer_blip(base);
    let mut corps = [FANTOME_PED[0].load(Relaxed), FANTOME_PED[1].load(Relaxed)];
    FANTOME_ETAPE.store(0, Relaxed);
    FANTOME_PED[0].store(0, Relaxed);
    FANTOME_PED[1].store(0, Relaxed);
    FANTOME_CIBLE_CONNUE.store(false, Relaxed);
    FANTOME_MARCHE.store(false, Relaxed);
    FANTOME_DERNIER_MOUVEMENT.store(0, Relaxed);
    FANTOME_VITESSE.store(0, Relaxed);
    // Le corps part : l'etat du combat ne vaut plus rien. Sans ca, le
    // prochain corps serait cru deja arme, et resterait invincible.
    PVP_PRET.store(false, Relaxed);
    FANTOME_SANTE.store(0, Relaxed);
    FANTOME_FRAPPE_MS.store(0, Relaxed);
    PVP_PROCHAINE.store(0, Relaxed);
    if corps == [0, 0] {
        return;
    }
    let mut c = Call::new();
    c.entity(corps).flag(true).flag(true);
    // SAFETY: fil de script élu.
    unsafe { c.run(base, SET_ENTITY_AS_MISSION_ENTITY) };
    // DELETE_PED attend l'adresse de l'identifiant et peut le remettre à zéro.
    // Lui passer directement les deux cellules provoque une lecture à une
    // adresse invalide lors de la déconnexion du joueur distant.
    let mut c = Call::new();
    c.cell((&mut corps as *mut [u64; 2]) as u64);
    // SAFETY: fil de script élu ; `corps` reste valide pendant l'appel.
    unsafe { c.run(base, DELETE_PED) };
    tracing::info!("fantome : le joueur distant est parti, son corps est range");
}

/// Repère du joueur distant sur la vraie minimap du jeu. Le repère par entité
/// rendait 0 sur ce build ; Kerosene utilise ADD_FOR_COORDS puis SET_BLIP_COORDS.
fn fantome_blip_tick(base: usize, position: [f32; 3], image: i64) {
    let blip = FANTOME_BLIP.load(Relaxed) as i32;
    if blip != 0 {
        if image % 6 == 0 {
            let mut c = Call::new();
            c.int(blip).vector(position[0], position[1], position[2]);
            // SAFETY: fil de script élu ; signature int + vector3.
            unsafe { c.run(base, SET_BLIP_COORDS) };
        }
        return;
    }
    if image - FANTOME_BLIP_ESSAI.load(Relaxed) < 180 { return; }
    FANTOME_BLIP_ESSAI.store(image, Relaxed);
    let mut c = Call::new();
    c.cell(joaat_const("blip_style_friendly"))
        .vector(position[0], position[1], position[2]);
    // SAFETY: fil de script élu ; signature uint + vector3.
    let parti = unsafe { c.run(base, BLIP_ADD_FOR_COORDS) };
    let blip = if parti { c.as_int() } else { 0 };
    let mut verif = Call::new();
    verif.int(blip);
    let existe = blip != 0 && unsafe { verif.run(base, DOES_BLIP_EXIST) } && verif.as_int() != 0;
    if !existe {
        tracing::warn!(parti, blip, "fantome : repere de carte non cree");
        return;
    }
    let mut icone = Call::new();
    icone.int(blip).cell(joaat_const("blip_npc")).flag(false);
    // SAFETY: fil de script élu ; signature int + uint + bool.
    unsafe { icone.run(base, SET_BLIP_SPRITE) };
    FANTOME_BLIP.store(i64::from(blip), Relaxed);
    tracing::info!(blip, "fantome : repere de carte pose");
}

fn fantome_retirer_blip(base: usize) {
    let mut blip = FANTOME_BLIP.swap(0, Relaxed) as i32;
    if blip == 0 { return; }
    let mut c = Call::new();
    c.cell((&mut blip as *mut i32) as u64);
    // SAFETY: fil de script élu ; pointeur local valide.
    unsafe { c.run(base, REMOVE_BLIP) };
}

// ===========================================================================
// 11/12 HABITS PAR METAPED — la méthode de Kerosene (MIT, (c) ACDevkit et
// contributeurs), portée en Rust. Plan : /var/lib/gta6-savoir/10-communaute/plan-metaped.md
//
// Avant, on fabriquait une « tenue complète » (OUTFIT_*) et on la posait d'un
// coup : le jeu AJOUTAIT les pièces à côté de l'existant (deux bas, une
// combinaison par-dessus une veste) sans que rien soit chargé => plantages.
// Maintenant, pour UNE pièce : clé du jeu -> on attend qu'elle soit chargée ->
// on retire les catégories qu'elle remplace (jamais le corps) -> on la pose ->
// on attend que le look se calme -> on retire ce qui reste en double.
// ===========================================================================

const MP_RESOLVE: usize = 0x0526_E340;
const MP_GETMETA: usize = 0x00FE_83B0;
const MP_REMCATS: usize = 0x027A_B720;
const MP_CLE: usize = 0x01A6_7930;
const MP_RESIDENT: usize = 0x019E_4DD0;
const MP_DEMANDER: usize = 0x007A_0E80;
const MP_RETIRER_ITEM: usize = 0x019E_50C0;
/// `_0x33E80177B03DA5B6` : poser une pièce [ped(2), clé lo, clé hi, bool].
const MP_POSER: usize = 0x3E8_2A30;

const MP_SIGS: [(usize, &[u8]); 7] = [
    (MP_RESOLVE, &[0x56, 0x48, 0x83, 0xEC, 0x20, 0xE8]),
    (MP_GETMETA, &[0x89, 0xC8, 0x25, 0x00, 0x00, 0x3E, 0x00, 0x3D, 0x00, 0x00, 0x06, 0x00]),
    (MP_REMCATS, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x30, 0x48, 0x85, 0xC9, 0x74, 0x48, 0x83, 0x7A, 0x08, 0x00, 0x48, 0x89, 0xD7, 0x74, 0x3F, 0x8B, 0xA9, 0x9C, 0x00, 0x00, 0x00]),
    (MP_CLE, &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x44, 0x89, 0xC0, 0x44, 0x89, 0xC5, 0x89, 0x11, 0x44, 0x89, 0x49, 0x04, 0x66, 0xC7, 0x41, 0x09]),
    (MP_RESIDENT, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x28, 0x48, 0x89, 0xCE, 0x48, 0x8D, 0x7C, 0x24, 0x20, 0x48, 0x89, 0xF9, 0x48, 0x89, 0xF2, 0xE8]),
    (MP_DEMANDER, &[0x56, 0x57, 0x48, 0x83, 0xEC, 0x78, 0x4C, 0x89, 0xC8, 0x4C, 0x8B, 0x8C, 0x24, 0xB8, 0x00, 0x00, 0x00, 0x48, 0x89, 0xCF, 0x48, 0x8B, 0x8C, 0x24, 0xB0, 0x00, 0x00, 0x00]),
    (MP_RETIRER_ITEM, &[0x56, 0x57, 0x55, 0x53, 0x48, 0x83, 0xEC, 0x28, 0x44, 0x89, 0xC3, 0x89, 0xD6, 0x89, 0xCD, 0xE8]),
];

/// 0 = pas vérifié, 1 = bon, 2 = mauvais (module coupé pour la session).
static MP_OK: AtomicU32 = AtomicU32::new(0);

/// Une adresse lisible, vérifiée par VirtualQuery (pas seulement « plausible ») :
/// un défaut de page dans le jeu n'est PAS attrapé par catch_unwind.
fn mp_lisible(at: usize, n: usize) -> bool {
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery};
    if at < 0x1_0000 || (at >> 47) != 0 {
        return false;
    }
    // SAFETY: VirtualQuery ne lit pas l'adresse, il interroge le système.
    let mut m: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
    let r = unsafe { VirtualQuery(at as *const _, &mut m, std::mem::size_of::<MEMORY_BASIC_INFORMATION>()) };
    if r == 0 || m.State != MEM_COMMIT || (m.Protect & (PAGE_GUARD | PAGE_NOACCESS)) != 0 || m.Protect == 0 {
        return false;
    }
    at + n <= m.BaseAddress as usize + m.RegionSize
}
fn mp_u32(at: usize) -> Option<u32> {
    // SAFETY: lisible d'après VirtualQuery.
    mp_lisible(at, 4).then(|| unsafe { (at as *const u32).read_unaligned() })
}
fn mp_u64(at: usize) -> Option<u64> {
    // SAFETY: lisible d'après VirtualQuery.
    mp_lisible(at, 8).then(|| unsafe { (at as *const u64).read_unaligned() })
}

/// Le build exact (horodatage + taille) et les 7 routines, octet par octet.
fn mp_pret(base: usize) -> bool {
    match MP_OK.load(Relaxed) {
        1 => return true,
        2 => return false,
        _ => {}
    }
    let pe = mp_u32(base + 0x3C).map(|o| base + o as usize);
    let ok_pe = pe.is_some_and(|pe| mp_u32(pe + 8) == Some(1_794_606_036) && mp_u32(pe + 0x18 + 0x38) == Some(0x0B06_D000));
    let ok_sig = MP_SIGS.iter().all(|(rva, sig)| {
        let at = base + rva;
        // SAFETY: lisible d'après VirtualQuery.
        mp_lisible(at, sig.len()) && unsafe { std::slice::from_raw_parts(at as *const u8, sig.len()) } == *sig
    });
    let ok = ok_pe && ok_sig;
    MP_OK.store(if ok { 1 } else { 2 }, Relaxed);
    tracing::info!(ok, ok_pe, ok_sig, "habits metaped : verification du build");
    ok
}

#[repr(C, align(16))]
struct Mp16([u8; 16]);
#[repr(C, align(16))]
#[derive(Default)]
struct MpDelegue {
    ctx: u64,
    invoke: u64,
    copy: u64,
    destroy: u64,
}
#[repr(C)]
struct MpTranche {
    cats: *const u32,
    n: u32,
    reserve: u32,
}

/// CPed*, poignée ECS et MetaPed du ped, relus à chaque fois.
fn mp_ped(base: usize, ped: [u64; 2]) -> Option<(usize, u32, usize)> {
    #[repr(C, align(16))]
    struct Ref([u64; 2]);
    let r = Ref(ped);
    // SAFETY: fil de script ; signature vérifiée (mp_pret).
    let cped = unsafe {
        let f: extern "system" fn(*const u64) -> u64 = std::mem::transmute(base + MP_RESOLVE);
        f(r.0.as_ptr())
    } as usize;
    let ecs = mp_u32(cped.checked_add(0x9C)?)?;
    if ecs == 0 {
        return None;
    }
    // SAFETY: idem.
    let meta = unsafe {
        let f: extern "system" fn(u32) -> u64 = std::mem::transmute(base + MP_GETMETA);
        f(ecs)
    } as usize;
    (meta != 0 && mp_lisible(meta, 0x170)).then_some((cped, ecs, meta))
}

/// Au moins une pièce de look lisible (s'arrête à la première).
fn mp_a_un_look(meta: usize) -> bool {
    let Some(n) = mp_u32(meta + 0x160) else { return false };
    if n == 0 || n > 512 { return false; }
    for i in 0..n as usize {
        let Some(bloc) = mp_u64(meta + 0x168 + (i / 3) * 8) else { return false };
        let Some(def) = mp_u64(bloc as usize + (i % 3) * 0x28) else { return false };
        if def != 0 { return mp_u32(def as usize + 0x50).is_some(); }
    }
    false
}

/// Les pièces du look : (catégorie, item).
fn mp_pieces(meta: usize) -> Option<Vec<(u32, u32)>> {
    let n = mp_u32(meta + 0x160)?;
    if n > 512 {
        return None;
    }
    let mut v = Vec::with_capacity(n as usize);
    for i in 0..n as usize {
        let bloc = mp_u64(meta + 0x168 + (i / 3) * 8)? as usize;
        let entree = bloc + (i % 3) * 0x28;
        let def = mp_u64(entree)? as usize;
        if def == 0 {
            continue;
        }
        v.push((mp_u32(def + 0x54)?, mp_u32(def + 0x50)?));
    }
    Some(v)
}

fn mp_genre(cped: usize) -> Option<u32> {
    let mi = mp_u64(cped + 0x20)? as usize;
    let h = mp_u32(mi + 0x264)?;
    Some(u32::from(h != 0 && h != 0xF6A7_0676))
}

/// Corps, tête, cheveux, peau, maquillage : on n'y touche JAMAIS.
const MP_CORPS: [u32; 27] = [
    0x34596CE1, 0x4E347DC1, 0xB094E700, 0x6EDE472E, 0x05DCC7A8, 0x121D2B2B, 0x3817131D, 0x44925BFD, 0xAC82AD6B,
    0x378AD10C, 0xEA24B45E, 0x96EDAE5C, 0xDE72533B, 0xF87BA513, 0xB7F3ECA1, 0x38B84C7D, 0x864B03AE, 0x44D2709F,
    0x2B7F9BC8, 0x7C50AD43, 0xBC5D1108, 0x83A664E7, 0xBB5A1E47, 0x83BC550A, 0x9F7CE58F, 0x8CBFFD53, 0x424F80A0,
];
/// Les objets « corps » du catalogue (Male / Female).
const MP_ITEMS_CORPS: [u32; 2] = [0x28B9_713F, 0xF318_83A7];

const MP_HAUTS: [u32; 15] = [
    0xB7174333, 0x2530336D, 0x1D36A415, 0x3F50F104, 0xCDC8E407, 0xC18815D6, 0x1B3E549C, 0xD0C4E8D3, 0xC4F25EB5,
    0x690FFEE0, 0x2CAA4535, 0x332E92D8, 0x70D4BE6A, 0x0818A780, 0x7C3C43E7,
];
const MP_BAS: [u32; 12] = [
    0x1D4C528A, 0xC9A23663, 0xAED56539, 0x917311A8, 0x49C12CE0, 0xF5D208E9, 0xA0E3AB7F, 0xDAB87ACE, 0xFC364CF7,
    0xF6D4976D, 0xF9DC7A39, 0xC97D976A,
];
const MP_VESTES: [u32; 12] = [
    0xB82D0DBA, 0xAD664D61, 0x53D302D9, 0xE06D30CE, 0xECE2D351, 0x9DEBFCC2, 0x485EE834, 0x52B16A2E, 0x995B4F19,
    0xAC641C9A, 0x69BE105F, 0x58FED40C,
];
const MP_UNE_PIECE: [u32; 12] = [
    0x1FA32872, 0x12E116B2, 0xDBF778A1, 0xB26E035D, 0x156C4292, 0x8BE5B104, 0xE067789F, 0xF6DA9DB6, 0x98647411,
    0x596DBAB8, 0x9C8E8332, 0xA5314752,
];

/// Catégories à retirer AVANT de poser une pièce de cette famille (familles 0-30
/// du catalogue = kCats de Kerosene). Les pièces uniques (body, robe,
/// combinaison, tenue) retirent aussi hauts et bas : c'était notre crash.
/// 11/12 : TOUT ENLEVER (famille 9) doit aussi prendre les maillots (6 = haut de
/// bikini, 13 = bas) et les vestes : sur Mandy, le haut de bikini restait.
/// Pour une autre famille (clic sur un habit porté), seulement sa famille.
fn mp_cats_tout_enlever(f: u32) -> Vec<u32> {
    if f != 9 {
        return mp_cats_famille(f);
    }
    let mut v = mp_cats_famille(29);
    for g in [6, 13] {
        for c in mp_cats_famille(g) {
            if !v.contains(&c) {
                v.push(c);
            }
        }
    }
    v
}

fn mp_cats_famille(f: u32) -> Vec<u32> {
    let c: &[&[u32]] = match f {
        0 => &[&MP_HAUTS[0..6]],
        1 => &[&MP_HAUTS[6..9]],
        2 => &[&MP_HAUTS[9..12]],
        3 => &[&MP_HAUTS[9..15]],
        4 => &[&MP_VESTES[0..6]],
        5 => &[&MP_VESTES[6..12]],
        6 => &[&[0xA997270C, 0x05028601, 0xF8B760F6]],
        7 | 8 | 9 => &[&MP_HAUTS, &MP_BAS, &MP_UNE_PIECE],
        29 => &[&MP_HAUTS, &MP_BAS, &MP_UNE_PIECE, &MP_VESTES],
        10 | 14 => &[&MP_BAS[0..3], &MP_BAS[9..12]],
        11 => &[&MP_BAS[3..6], &MP_BAS[9..12]],
        12 => &[&MP_BAS[6..9]],
        13 => &[&[0x768BC00A, 0x3E3E663E, 0xC78A7E1B]],
        15 => &[&[0xD7C6BADD, 0xC694E875, 0xF861E7CA, 0x777EC6EF, 0x2393DFC8, 0xABDEF141]],
        16 => &[&[0x7B420F92, 0x0F8C1911, 0x6034E61E]],
        17 => &[&[0x9925C067, 0x1D79B81C, 0xF9C3EB12]],
        18 => &[&[0x119F1244, 0xFC12C26E, 0x6AA98185]],
        19 => &[&[0x7505EF42, 0xAD29236E, 0xD06BD5B2, 0xB8F8D0AE, 0x2406AF37, 0x5519B61A]],
        20 => &[&[0xD49A5421, 0xBE054C73, 0x1C1DD8CE, 0x7A4CDFC3, 0xBD36AE49, 0x3599A872]],
        21 => &[&[0xBCC9A791, 0xC721C2AB, 0x29972BF5]],
        22 => &[&[0x284F1925, 0xC9789984, 0x357638EA, 0x5FC29285, 0xFE75E818, 0xE55253E8]],
        23 => &[&[0x7FE84E9E, 0xFA35111F, 0x5B72184A]],
        24 => &[&[0xE42FA6F7, 0xA268ACAA, 0x0CA89E78]],
        25 => &[&[0x7939AA29, 0x804BC50D, 0x7B434C9A]],
        26 => &[&[0xEABE0032, 0xBF41715D, 0x8947A41C]],
        28 => &[&[0xF8BB65BE, 0xD61925EE, 0x67C09EC8, 0x23858DCE, 0xDF42DDF8, 0x12805080, 0x8E88BCDE, 0xF31023B4, 0xD8814344]],
        _ => &[],
    };
    c.iter().flat_map(|s| s.iter().copied()).filter(|x| !MP_CORPS.contains(x)).collect()
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum MpEtape {
    Charge,
    Retire,
    Pose,
    Calme,
    Nettoie,
    CalmeFin,
}

struct MpTache {
    enlever: bool,
    item: u32,
    ped: [u64; 2],
    cle: Mp16,
    cats: Vec<u32>,
    etape: MpEtape,
    debut: std::time::Instant,
    depuis: std::time::Instant,
    demande: Option<std::time::Instant>,
    attente: u32,
    avant: Vec<(u32, u32)>,
    dernier: Vec<(u32, u32)>,
    change: bool,
}

/// Ordre 53 avec cet « habit » = tout retirer (hauts, bas, une-pièces) sans rien poser.
const MP_TOUT_ENLEVER: u32 = 0xFFFF_FFFF;

static MP_TACHE: std::sync::Mutex<Option<MpTache>> = std::sync::Mutex::new(None);
static MP_EN_JEU_DEPUIS: std::sync::Mutex<Option<std::time::Instant>> = std::sync::Mutex::new(None);

fn mp_publier(pieces: &[(u32, u32)]) {
    let v: Vec<(u32, u32)> = pieces.iter().filter(|(c, i)| *i != 0 && !MP_CORPS.contains(c)).map(|(_, i)| (*i, VARIANTE_BASE as u32)).collect();
    tenue_publier(&v);
}

/// Relire ce que porte le joueur (ordre 55) par la liste MetaPed.
fn mp_lire(base: usize, ped: [u64; 2]) -> bool {
    if !mp_pret(base) {
        return false;
    }
    let Some((_, _, meta)) = mp_ped(base, ped) else { return false };
    let Some(p) = mp_pieces(meta) else { return false };
    mp_publier(&p);
    tracing::info!(pieces = p.len(), "habits metaped : lus");
    true
}

/// Ordre 53 (mettre : arg = item | (famille+1) << 32) ou 54 (enlever : arg = item).
fn mp_changer(base: usize, ped: [u64; 2], arg: u64, enlever: bool) -> bool {
    if !mp_pret(base) {
        tracing::warn!("habits metaped : build inconnu, je ne touche a rien");
        return false;
    }
    let item = arg as u32;
    let famille = ((arg >> 32) as u32).checked_sub(1).filter(|&f| f <= 30);
    let mut t = MP_TACHE.lock().unwrap_or_else(|e| e.into_inner());
    if t.is_some() {
        tracing::warn!("habits metaped : un changement est deja en cours");
        return false;
    }
    let en_jeu = MP_EN_JEU_DEPUIS.lock().unwrap_or_else(|e| e.into_inner()).map(|d| d.elapsed().as_secs()).unwrap_or(0);
    if en_jeu < 30 {
        tracing::warn!(en_jeu, "habits metaped : le jeu vient de charger, j'attends 30 s");
        return false;
    }
    if item == 0 || (enlever && MP_ITEMS_CORPS.contains(&item)) {
        return false;
    }
    let Some((cped, _, meta)) = mp_ped(base, ped) else {
        tracing::warn!("habits metaped : pas de look pour ce perso");
        return false;
    };
    let Some(avant) = mp_pieces(meta) else { return false };
    let mut cle = Mp16([0; 16]);
    // 11/12 : TOUT ENLEVER sans rien poser. Sur Jason, poser la combinaison
    // après le retrait ne s'affichait pas (d'où le « tout enlever ») ; sur
    // Lucia elle s'affiche. On retire donc seulement, sans pose.
    let seul_retirer = !enlever && item == MP_TOUT_ENLEVER;
    if !enlever && !seul_retirer {
        let Some(g) = mp_genre(cped) else { return false };
        // SAFETY: fil de script ; tampon 16 aligné ; signature vérifiée.
        unsafe {
            let f: extern "system" fn(*mut u8, u32, u32, u32) -> *mut u8 = std::mem::transmute(base + MP_CLE);
            f(cle.0.as_mut_ptr(), item, g, 0);
        }
        if u32::from_le_bytes([cle.0[0], cle.0[1], cle.0[2], cle.0[3]]) != item {
            tracing::warn!(item = format_args!("{item:#x}"), genre = g, "habits metaped : pas de version de cet habit pour ce corps");
            return false;
        }
        cle.0[10] = 0x0F;
    }
    let maintenant = std::time::Instant::now();
    tracing::info!(item = format_args!("{item:#x}"), ?famille, enlever, pieces = avant.len(), "habits metaped : debut");
    *t = Some(MpTache {
        enlever,
        item,
        ped,
        cle,
        cats: if seul_retirer { mp_cats_tout_enlever(famille.unwrap_or(9)) } else { famille.map(mp_cats_famille).unwrap_or_default() },
        etape: if enlever { MpEtape::Pose } else if seul_retirer { MpEtape::Retire } else { MpEtape::Charge },
        debut: maintenant,
        depuis: maintenant,
        demande: None,
        attente: 0,
        dernier: avant.clone(),
        avant,
        change: false,
    });
    true
}

/// Appelé à chaque image du fil de script : avance d'un pas, sans jamais attendre.
fn mp_tick(base: usize, ped: [u64; 2]) {
    if !mp_pret(base) {
        return;
    }
    // « En jeu » = le perso a un look lisible (pendant un chargement il n'en a pas).
    // 11/12 : c'était 750 ms PAR SECONDE (≈40 ms par image, 27 → 15 FPS) :
    // jusqu'à 512 pièces × 4 VirtualQuery à chaque image. Maintenant : une
    // fois par seconde au plus quand aucun changement d'habit n'est en cours,
    // et on s'arrête à la première pièce trouvée.
    static MP_VU_CYC: AtomicU64 = AtomicU64::new(0);
    static MP_VU_EN_JEU: AtomicBool = AtomicBool::new(false);
    let tache = MP_TACHE.lock().map(|g| g.is_some()).unwrap_or(true);
    let par_us = CYC_PAR_US.load(Relaxed).max(1);
    let maintenant = cycles();
    let en_jeu = if tache || maintenant.wrapping_sub(MP_VU_CYC.load(Relaxed)) / par_us >= 1_000_000 {
        let e = mp_ped(base, ped).is_some_and(|(_, _, m)| mp_a_un_look(m));
        MP_VU_CYC.store(maintenant, Relaxed);
        MP_VU_EN_JEU.store(e, Relaxed);
        e
    } else {
        MP_VU_EN_JEU.load(Relaxed)
    };
    {
        let mut d = MP_EN_JEU_DEPUIS.lock().unwrap_or_else(|e| e.into_inner());
        if !en_jeu {
            *d = None;
        } else if d.is_none() {
            *d = Some(std::time::Instant::now());
        }
    }
    let mut g = MP_TACHE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(t) = g.as_mut() else { return };
    let fin = |g: &mut Option<MpTache>, raison: &str| {
        tracing::info!(raison, "habits metaped : fin");
        *g = None;
    };
    if !en_jeu || t.ped != ped || t.debut.elapsed().as_secs() > 20 {
        return fin(&mut g, "perso change, chargement ou trop long");
    }
    let Some((cped, ecs, meta)) = mp_ped(base, ped) else { return fin(&mut g, "plus de look") };
    match t.etape {
        MpEtape::Charge => {
            // SAFETY: fil de script ; clé construite par le jeu ; signature vérifiée.
            let pret = unsafe {
                let f: extern "system" fn(*const u8) -> u8 = std::mem::transmute(base + MP_RESIDENT);
                f(t.cle.0.as_ptr()) != 0
            };
            if pret {
                tracing::info!(ms = t.depuis.elapsed().as_millis() as u64, "habits metaped : charge");
                t.etape = MpEtape::Retire;
                t.attente = 0;
                return;
            }
            if t.depuis.elapsed().as_secs_f32() > 6.0 {
                return fin(&mut g, "habit pas charge en 6 s : rien retire");
            }
            if t.demande.is_none_or(|d| d.elapsed().as_secs_f32() >= 1.0) {
                let mut out = Mp16([0; 16]);
                #[repr(C, align(16))]
                struct Pos([f32; 4]);
                let pos = Pos([0.0; 4]);
                let vide = [MpDelegue::default(), MpDelegue::default()];
                // SAFETY: fil de script ; tampons alignés 16 vivants pendant l'appel.
                unsafe {
                    let f: extern "system" fn(*mut u8, *const u8, u32, *const f32, *const MpDelegue, *const MpDelegue) -> *mut u8 =
                        std::mem::transmute(base + MP_DEMANDER);
                    f(out.0.as_mut_ptr(), t.cle.0.as_ptr(), 0, pos.0.as_ptr(), &vide[0], &vide[1]);
                }
                if out.0[..12] != t.cle.0[..12] {
                    return fin(&mut g, "le jeu refuse de charger cet habit");
                }
                t.demande = Some(std::time::Instant::now());
            }
        }
        MpEtape::Retire => {
            if t.attente == 0 && !t.cats.is_empty() {
                let s = MpTranche { cats: t.cats.as_ptr(), n: t.cats.len() as u32, reserve: 0 };
                tracing::info!(n = t.cats.len(), "habits metaped : retrait des categories remplacees");
                // SAFETY: fil de script ; CPed vivant (relu) ; tranche valide pendant l'appel.
                unsafe {
                    let f: extern "system" fn(u64, *const MpTranche, *mut u8, u8) = std::mem::transmute(base + MP_REMCATS);
                    f(cped as u64, &s, std::ptr::null_mut(), 0x1D);
                }
            }
            t.attente += 1;
            if t.cats.is_empty() || t.attente > 3 {
                t.etape = MpEtape::Pose;
            }
        }
        MpEtape::Pose => {
            t.avant = mp_pieces(meta).unwrap_or_default();
            if !t.enlever && t.item == MP_TOUT_ENLEVER {
                tracing::info!("habits metaped : tout enleve, rien a poser");
                t.dernier = t.avant.clone();
                t.change = false;
                t.attente = 0;
                t.depuis = std::time::Instant::now();
                t.etape = MpEtape::CalmeFin;
                return;
            }
            if t.enlever {
                tracing::info!(item = format_args!("{:#x}", t.item), "habits metaped : retrait");
                // SAFETY: fil de script ; poignée ECS relue ; signature vérifiée.
                unsafe {
                    let f: extern "system" fn(u32, u32, u32) = std::mem::transmute(base + MP_RETIRER_ITEM);
                    f(ecs, t.item, 0);
                }
            } else {
                let lo = u64::from_le_bytes(t.cle.0[0..8].try_into().unwrap_or_default());
                let hi = u32::from_le_bytes(t.cle.0[8..12].try_into().unwrap_or_default());
                let mut c = Call::new();
                c.entity(ped).cell(lo).cell(u64::from(hi)).flag(true);
                // SAFETY: fil de script ; [ped (2), clé lo, clé hi, bool].
                let ok = unsafe { c.run(base, MP_POSER) } && (c.as_cell() & 0xFF) != 0;
                tracing::info!(ok, lo = format_args!("{lo:#x}"), hi = format_args!("{hi:#x}"), "habits metaped : pose");
                if !ok {
                    mp_publier(&t.avant);
                    return fin(&mut g, "le jeu refuse la piece (on ne repose rien par-dessus)");
                }
            }
            t.dernier = t.avant.clone();
            t.change = false;
            t.attente = 0;
            t.depuis = std::time::Instant::now();
            t.etape = MpEtape::Calme;
        }
        MpEtape::Calme | MpEtape::CalmeFin => {
            if t.depuis.elapsed().as_millis() < 200 {
                return;
            }
            t.depuis = std::time::Instant::now();
            t.attente += 1;
            let p = mp_pieces(meta).unwrap_or_default();
            if p != t.avant {
                t.change = true;
            }
            let stable = p == t.dernier;
            t.dernier = p;
            if (t.change && stable) || t.attente >= 15 {
                if t.etape == MpEtape::Calme && !t.enlever {
                    t.etape = MpEtape::Nettoie;
                } else {
                    mp_publier(&t.dernier);
                    let r = if t.change { "termine" } else { "le jeu n'a rien change" };
                    return fin(&mut g, r);
                }
            }
        }
        MpEtape::Nettoie => {
            // Le jeu AJOUTE la pièce à côté : on retire ce qui reste dans ses catégories.
            let p = mp_pieces(meta).unwrap_or_default();
            let dans: Vec<u32> = p.iter().filter(|(_, i)| *i == t.item).map(|(c, _)| *c).collect();
            let mut vus = Vec::new();
            for &(c, i) in &p {
                if i != 0 && i != t.item && dans.contains(&c) && !MP_CORPS.contains(&c) && !MP_ITEMS_CORPS.contains(&i) && !vus.contains(&i) {
                    vus.push(i);
                    tracing::info!(item = format_args!("{i:#x}"), cat = format_args!("{c:#x}"), "habits metaped : retrait du doublon");
                    // SAFETY: fil de script ; poignée ECS relue.
                    unsafe {
                        let f: extern "system" fn(u32, u32, u32) = std::mem::transmute(base + MP_RETIRER_ITEM);
                        f(ecs, i, 0);
                    }
                }
            }
            t.avant = p.clone();
            t.dernier = p;
            t.change = vus.is_empty();
            t.attente = 0;
            t.depuis = std::time::Instant::now();
            t.etape = MpEtape::CalmeFin;
        }
    }
}


// 11/12/2026 : fonctions de Kerosene et VISE Menu (voir recettes.rs).
include!("recettes.rs");
