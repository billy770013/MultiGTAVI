//! Les variables que le mod menu partage avec l'exterieur.
//!
//! Extrait de victory-gpu/src/lib.rs (lignes 125-490) : memes noms,
//! memes types, memes valeurs, pour que le protocole du CANAL EXTERNAL
//! reste identique a celui de VIctory et que BillyCheat marche sans
//! la moindre modification.

pub mod armes;
pub mod essais;
pub mod peds;
pub mod pouvoirs;
pub mod vehicules;

/// Les positions voyagent en bits de flottant (`f32::to_bits`) : ce sont les
/// valeurs exactes rendues par le jeu, sans conversion qui perdrait de la
/// précision.

/// Le menu est affiché.
pub static MODMENU_OPEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Le menu de triche est pilote DE L'EXTERIEUR (BillyCheat.exe) : le menu
/// dessine dans le jeu ne s'ouvre plus, ni a F10 ni a la manette.
///
/// 04/12/2026, demande de Billy : « je veut qui s'ouvre avec ma touche insert
/// [...] mais ducoup desactive le cheat internal ». Les deux menus montraient
/// les memes options ; en garder un seul evite de regler deux fois la meme
/// chose et de ne plus savoir lequel dit vrai.
///
/// BillyCheat met ce drapeau a 1 en s'attachant, et le remet a 0 en se
/// fermant proprement. Si BillyCheat est tue sans se fermer, le drapeau reste
/// a 1 : F10 ne repondra plus jusqu'au prochain lancement du jeu. C'est le
/// prix d'un reglage porte par le jeu et non par un fichier, et c'est
/// reversible depuis la page REGLAGES de la fenetre.
pub static MODMENU_EXTERNE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Compagnon : 0 = aucun, 1 = recrute et verifie, 2 = cible absente,
/// 3 = appel refuse ou resultat non confirme. Lu par BillyCheat.
pub static COMPAGNON_ETAT: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

// ---------------------------------------------------------------------------
// Les boutons de la manette, reglables depuis le menu
// ---------------------------------------------------------------------------
//
// Un masque de bits par action. Les bits sont ceux que `victory-hle` lit de
// la manette ; un test de ce cote-la verifie qu'ils n'ont pas bouge.
//
// Plusieurs bits dans un masque veut dire « les deux ensemble » : c'est ce
// qui permet d'ouvrir le menu sur L1 + BAS sans gener le jeu.

/// Les boutons, dans l'ordre de `MODMENU_PAD_NOMS`.
pub const PAD_MENU: u32 = 0x1;
pub const PAD_VIEW: u32 = 0x2;
pub const PAD_A: u32 = 0x4;
pub const PAD_B: u32 = 0x8;
pub const PAD_X: u32 = 0x10;
pub const PAD_Y: u32 = 0x20;
pub const PAD_HAUT: u32 = 0x40;
pub const PAD_BAS: u32 = 0x80;
pub const PAD_GAUCHE: u32 = 0x100;
pub const PAD_DROITE: u32 = 0x200;
pub const PAD_L1: u32 = 0x400;
pub const PAD_R1: u32 = 0x800;
pub const PAD_L3: u32 = 0x1000;
pub const PAD_R3: u32 = 0x2000;

/// Le nom de chaque bouton, pour l'afficher. Du bit le plus faible au plus
/// fort, dans l'ordre des constantes ci-dessus.
pub const PAD_NOMS: [(u32, &str); 14] = [
    (PAD_MENU, "START"),
    (PAD_VIEW, "SELECT"),
    (PAD_A, "A"),
    (PAD_B, "B"),
    (PAD_X, "X"),
    (PAD_Y, "Y"),
    (PAD_HAUT, "HAUT"),
    (PAD_BAS, "BAS"),
    (PAD_GAUCHE, "GAUCHE"),
    (PAD_DROITE, "DROITE"),
    (PAD_L1, "L1"),
    (PAD_R1, "R1"),
    (PAD_L3, "L3"),
    (PAD_R3, "R3"),
];

/// Les actions reglables, dans l'ordre de `MODMENU_PAD_BINDS`.
pub const MODMENU_PAD_NOMS: [&str; 9] = [
    "OUVRIR ET FERMER",
    "MONTER",
    "DESCENDRE",
    "VERS LA GAUCHE",
    "VERS LA DROITE",
    "ENTRER, VALIDER",
    "RETOUR EN ARRIERE",
    "ELLE MARCHE",
    "ELLE NE FAIT RIEN",
];

/// Les boutons d'origine, auxquels « REMETTRE D ORIGINE » revient.
pub const MODMENU_PAD_DEFAUT: [u32; 9] = [
    PAD_L1 | PAD_R1,
    PAD_HAUT,
    PAD_BAS,
    PAD_GAUCHE,
    PAD_DROITE,
    PAD_A,
    PAD_B,
    PAD_X,
    PAD_Y,
];

/// Les boutons en vigueur, un masque par action.
pub static MODMENU_PAD_BINDS: [std::sync::atomic::AtomicU32; 9] = [
    std::sync::atomic::AtomicU32::new(PAD_L1 | PAD_R1),
    std::sync::atomic::AtomicU32::new(PAD_HAUT),
    std::sync::atomic::AtomicU32::new(PAD_BAS),
    std::sync::atomic::AtomicU32::new(PAD_GAUCHE),
    std::sync::atomic::AtomicU32::new(PAD_DROITE),
    std::sync::atomic::AtomicU32::new(PAD_A),
    std::sync::atomic::AtomicU32::new(PAD_B),
    std::sync::atomic::AtomicU32::new(PAD_X),
    std::sync::atomic::AtomicU32::new(PAD_Y),
];

/// Zero : rien a apprendre. Sinon le rang de l'action, plus un, dont on
/// attend les boutons.
pub static MODMENU_PAD_LEARN: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Ou les boutons sont gardes d'un lancement a l'autre.
fn fichier_boutons() -> Option<std::path::PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA")?;
    Some(std::path::PathBuf::from(base).join("VIctory").join("billycheat-manette.txt"))
}

/// Relit les boutons gardes. Appelee une fois, au premier besoin : un
/// fichier absent ou abime laisse simplement les boutons d'origine.
pub fn charger_boutons_manette() {
    static UNE_FOIS: std::sync::Once = std::sync::Once::new();
    UNE_FOIS.call_once(|| {
        let Some(chemin) = fichier_boutons() else { return };
        let Ok(texte) = std::fs::read_to_string(&chemin) else { return };
        for (ligne, rang) in texte.lines().zip(0..MODMENU_PAD_BINDS.len()) {
            if let Ok(masque) = ligne.trim().parse::<u32>() {
                MODMENU_PAD_BINDS[rang].store(masque, std::sync::atomic::Ordering::Relaxed);
            }
        }
    });
}

/// Garde les boutons. Un echec d'ecriture ne derange pas la partie : les
/// boutons valent pour cette session, ils seront simplement oublies.
pub fn garder_boutons_manette() {
    let Some(chemin) = fichier_boutons() else { return };
    if let Some(dossier) = chemin.parent() {
        let _ = std::fs::create_dir_all(dossier);
    }
    let texte = MODMENU_PAD_BINDS
        .iter()
        .map(|b| b.load(std::sync::atomic::Ordering::Relaxed).to_string())
        .collect::<Vec<_>>()
        .join("\n");
    let _ = std::fs::write(&chemin, texte);
}
/// La greffe sur `PLAYER_PED_ID` a pris. Sans elle, rien ne peut fonctionner.
pub static MODMENU_HOOKED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
/// Le fil de script élu, 0 tant que l'élection n'est pas finie.
pub static MODMENU_THREAD: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Le joueur a été trouvé.
pub static MODMENU_PED_OK: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Les options cochées, un bit chacune (voir les `FLAG_*`), et ce que le côté
/// jeu a déjà posé : leur différence dit ce qu'il reste à faire.
pub static MODMENU_FLAGS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static MODMENU_FLAGS_DONE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

pub const FLAG_INVINCIBLE: u64 = 1 << 0;
pub const FLAG_SOUFFLE: u64 = 1 << 1;
pub const FLAG_INVISIBLE: u64 = 1 << 2;
pub const FLAG_VITE: u64 = 1 << 3;
pub const FLAG_FIGE: u64 = 1 << 4;
pub const FLAG_POLICE: u64 = 1 << 5;
pub const FLAG_BALLES: u64 = 1 << 6;
pub const FLAG_PAS_CHUTE: u64 = 1 << 7;
pub const FLAG_MUNITIONS: u64 = 1 << 8;
pub const FLAG_VOITURE_SOLIDE: u64 = 1 << 9;
/// Le combat entre joueurs : le corps du joueur distant devient un ennemi
/// vulnerable et arme. Demande par Billy le 08/12/2026.
pub const FLAG_PVP: u64 = 1 << 10;
/// 10/12 super-pouvoirs et voiture de rêve (Billy) — testés à chaque image dans pouvoirs_suite.
pub const FLAG_SUPER_SAUT: u64 = 1 << 11;
pub const FLAG_BALLES_EXPLOSIVES: u64 = 1 << 12;
pub const FLAG_BALLES_FEU: u64 = 1 << 13;
pub const FLAG_ANTI_TONNEAU: u64 = 1 << 14;
/// 10/12 canon à voitures : la voiture sur laquelle on tire est projetée au loin.
pub const FLAG_CANON_VOITURES: u64 = 1 << 15;
/// 10/12 boost de la voiture en appuyant sur L3 (au lieu du bouton COUP DE BOOST).
pub const FLAG_BOOST_L3: u64 = 1 << 16;

/// L'ordre à exécuter une fois (voir les `ACT_*`), avec son argument. Le côté
/// jeu le remet à 0 dès qu'il l'a fait, et dit dans `MODMENU_LAST_OK` si la
/// native a répondu.
pub static MODMENU_ACTION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static MODMENU_ARG: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// **L'etat de la manette, ecrit par BillyCheat.**
///
/// BillyCheat lit deja la DualSense en HID (le jeu ne la voit pas par
/// XInput, il passe par SDL3). Il depose ici ce qu'il lit, et la DLL s'en
/// sert pour le vol libre.
///
/// Empaquetage, du bit 0 vers le haut :
/// - 0-15  : joystick gauche X, entier signe 16 bits (-32768..32767)
/// - 16-31 : joystick gauche Y
/// - 32-47 : gachettes, R2 moins L2, meme echelle
/// - 48-63 : les boutons, un bit chacun (voir `MANETTE_*` plus bas)
///
/// Vaut 0 quand BillyCheat n'ecrit pas : le vol libre retombe alors sur le
/// clavier, ce qui est exactement le comportement d'avant.
pub static MODMENU_MANETTE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// **Couper la manette AU JEU**, pendant que le menu de BillyCheat est ouvert.
///
/// Le probleme de Billy, le 06/12 : il navigue dans BillyCheat avec la
/// croix directionnelle, et le jeu recoit les memes appuis — son telephone
/// s'ouvre, son personnage change d'arme. BillyCheat lit la manette en
/// partage, il ne peut donc pas la retenir.
///
/// Mais NOUS sommes dans le jeu. larp lit sa manette par deux fonctions de
/// `SDL3.dll` (`SDL_GetGamepadButton` et `SDL_GetGamepadAxis` : ses chaines
/// le disent). Quand ce drapeau vaut 1, on remplace le debut de ces deux
/// fonctions par « rends zero », et le jeu croit simplement que personne ne
/// touche a rien. La manette, elle, continue d'arriver a BillyCheat.
pub static MODMENU_BLOQUE_MANETTE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Les bits des boutons dans [`MODMENU_MANETTE`], a partir du bit 48.
pub const MANETTE_CROIX: u64 = 1 << 48;
pub const MANETTE_ROND: u64 = 1 << 49;
pub const MANETTE_HAUT: u64 = 1 << 50;
pub const MANETTE_BAS: u64 = 1 << 51;
pub const MANETTE_L1: u64 = 1 << 52;
pub const MANETTE_R1: u64 = 1 << 53;
/// L3 de la DualSense (11/12, boost L3 : la PS5 ne passe pas par XInput).
pub const MANETTE_L3: u64 = 1 << 54;
pub static MODMENU_LAST_OK: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub const ACT_SOIGNER: u32 = 1;
pub const ACT_TP_REPERE: u32 = 2;
pub const ACT_TP_AVANT: u32 = 3;
pub const ACT_TP_HAUT: u32 = 4;
pub const ACT_TP_BAS: u32 = 5;
pub const ACT_SAUVER: u32 = 6;
pub const ACT_RAPPELER: u32 = 7;
pub const ACT_POLICE_OFF: u32 = 8;
pub const ACT_HEURE: u32 = 9;
pub const ACT_RALENTI: u32 = 10;
pub const ACT_GRAVITE: u32 = 11;
pub const ACT_NETTOYER: u32 = 12;
pub const ACT_SAUT: u32 = 13;
pub const ACT_FEU: u32 = 14;
pub const ACT_EXPLOSION: u32 = 15;
pub const ACT_PRECISION: u32 = 16;
pub const ACT_METEO: u32 = 17;
pub const ACT_HORLOGE: u32 = 18;
pub const ACT_VENT: u32 = 19;
pub const ACT_V_REPARER: u32 = 20;
pub const ACT_V_LAVER: u32 = 21;
pub const ACT_V_MOTEUR: u32 = 22;
pub const ACT_V_ROUES: u32 = 23;
pub const ACT_V_POUSSER: u32 = 24;
/// Essayer une fonction de `essais::ESSAIS` : `MODMENU_ARG` porte son numéro,
/// `MODMENU_ESSAI_VAL` la valeur à lui passer (bits d'un flottant, ou un
/// entier, ou 0/1).
pub const ACT_ESSAI: u32 = 25;
/// Devenir le personnage n° `MODMENU_ARG` de `peds::PEDS`. Le changement
/// prend plusieurs images : le modèle doit d'abord être chargé.
pub const ACT_APPARENCE: u32 = 26;

/// Donner une arme. L'argument est son rang dans [`armes::ARMES`].
pub const ACT_ARME: u32 = 27;

/// Enregistre tout de suite la bibliotheque de pipelines compiles.
///
/// 03/12 : sous pression memoire le jeu ne l'enregistre que toutes les dix
/// minutes (`SAVE_EVERY_PRESSURED`), volontairement : l'ecrire coute plus
/// d'un gigaoctet qui chasse les pages du jeu. Billy joue en permanence sous
/// pression, donc un crash emporte jusqu'a dix minutes de compilation. Cet
/// ordre lui laisse choisir le moment : a l'arret, apres un nouveau quartier.
/// Traite dans `host::modmenu` et jamais transmis a `victory-hle` : la
/// bibliotheque vit dans ce module-ci.
pub const ACT_PIPELINES: u32 = 28;

/// Releve, sans RIEN changer, ce que le jeu sait des deux heros.
///
/// 04/12 : le menu s'acharnait sur `SET_PLAYER_MODEL`, qui repond `ok=true`
/// sans que Jason change a l'ecran. L'etude de la table des natives
/// (`/var/lib/gta6-savoir/01-natives/2026-12-04-personnages-persistants.md`)
/// donne l'explication probable : dans RAGE, changer de heros ne se fait pas
/// en changeant de modele mais en donnant le controle a un ped qui EXISTE
/// deja. L'autre heros est deja dans le monde.
///
/// Cet ordre n'appelle que des fonctions de LECTURE, toutes verifiees a la
/// main : aucun risque. Il ecrit dans le journal les valeurs brutes, qui
/// trancheront les hypotheses restantes avant qu'on touche a quoi que ce soit.
pub const ACT_DIAG_HEROS: u32 = 29;

/// Donne le controle a l'autre heros (`CHANGE_PLAYER_PED`, RVA 0x44FCEA0).
///
/// Six CELLULES : l'index du joueur (entier), le ped vise (ENTITE, donc deux),
/// puis trois drapeaux dont le sens est inconnu. L'argument de l'ordre porte
/// ces trois drapeaux dans ses trois bits de poids faible, pour les essayer
/// un par un depuis le menu sans recompiler.
///
/// La fonction est nommee `CHANGE_PLAYER_PED` par quatre sources tierces
/// concordantes, mais PERSONNE ne l'a encore appelee sur ce build : confiance
/// PROBABLE, pas certaine. A n'appeler qu'a l'arret, hors mission, et jamais
/// en boucle.
pub const ACT_BASCULER: u32 = 30;

/// Téléport PROPRE vers le repère de la carte : il demande le décor, attend
/// que la collision soit chargée, cherche la hauteur du sol, puis pose le
/// joueur. Il dure plusieurs images, là où `ACT_TP_REPERE` agit d'un coup en
/// lâchant le joueur de 300 m.
///
/// L'ancien bouton reste : si celui-ci échoue, l'autre marche encore.
pub const ACT_TP_PROPRE: u32 = 31;

/// Relève les « vitales » du personnage, index 0 à 11. **Ne change rien :
/// que des lectures.**
///
/// Les quatre natives concernées sont vérifiées, donc sûres à appeler, mais
/// personne ne sait ce que l'index veut dire : oakboat y voit une armure par
/// partie du corps, vicehook y voit des jauges vitales mêlées à la santé.
/// Ce relevé est ce qui tranchera.
pub const ACT_DIAG_VITALES: u32 = 32;

/// Appeler une des 276 fonctions rangées dans les pages du menu
/// (`pouvoirs::POUVOIRS`).
///
/// L'argument porte DEUX choses : les 32 bits de poids fort sont l'indice
/// dans la table, les 32 bits de poids faible la valeur à passer (bits d'un
/// flottant, ou un entier). Un seul ordre plutôt que 276 : le canal ne
/// transporte qu'un `u64`, et une option de plus ne demande alors aucune
/// ligne de code nouvelle.
///
/// Demandé par Billy le 05/12/2026 : « je veut tout sa ».
pub const ACT_POUVOIR: u32 = 33;

/// Vol libre : traverser les murs et flotter.
///
/// Un seul appel ne suffit pas, et c'est ce que Billy a constaté le
/// 05/12/2026 : « quand j'active le noclip je reste figé sur place ». Figer
/// le joueur SANS couper sa collision, c'est juste le clouer au sol.
///
/// Le mode tient donc trois choses ensemble, réappliquées à chaque image :
/// la collision coupée, la position figée (sinon il tombe), et le droit de
/// se déplacer par les téléportations relatives (AVANT, HAUT, BAS), qui
/// deviennent le pilotage du vol.
///
/// L'argument : 0 éteint, tout le reste allume.
pub const ACT_NOCLIP: u32 = 34;

/// Se donner de l'argent liquide. L'argument est le montant voulu.
///
/// **Premier essai, et on ne sait pas s'il va marcher.** Deux voies existent
/// pour l'argent de GTA 6, et elles se contredisent :
///
/// 1. `SET_PED_MONEY` (0x4BDA140, 3 cellules, « corroborated ») — une native
///    toute simple. Mais dans GTA 5 la « ped money » est ce qu'un passant
///    LÂCHE quand on le braque, pas le portefeuille du joueur. Elle pourrait
///    donc marcher et ne rien changer à l'écran.
/// 2. L'inventaire : d'après oakboat (`player_progress.cpp`), l'argent de
///    GTA 6 n'est pas une variable mais un OBJET d'inventaire — solde en i64
///    via `0x00B1EF00(inventaire, 0x7C407083, 0x96F2DE61)`, ajout par une
///    demande de récompense. Jamais vérifié par personne chez nous.
///
/// On tente la voie 1 parce qu'elle coûte un appel, et surtout parce qu'elle
/// se vérifie toute seule : l'ordre lit le montant AVANT, écrit, puis relit
/// APRÈS. Le journal dira donc lequel des trois cas on a :
/// - avant ≠ après et le HUD bouge : gagné ;
/// - avant ≠ après mais le HUD ne bouge pas : c'est bien l'argent d'un ped,
///   pas celui du joueur → passer à la voie 2 ;
/// - avant == après : la native ne touche rien → voie 2 aussi.
pub const ACT_ARGENT: u32 = 35;

/// Recrute uniquement le PNJ que Billy vise. Aucune creation de modele.
pub const ACT_COMPAGNON_RECRUTER: u32 = 36;
/// Libere seulement le PNJ recrute par notre menu.
pub const ACT_COMPAGNON_LIBERER: u32 = 37;
pub const ACT_COMPAGNON_SUIVRE: u32 = 38;
pub const ACT_COMPAGNON_ATTENDRE: u32 = 39;
pub const ACT_COMPAGNON_RAPPELER: u32 = 40;
/// Essai bref de combat à mains nues contre le joueur ; arrêt dès un dégât ou après 2 s.
pub const ACT_COMPAGNON_UN_COUP: u32 = 41;
pub const ACT_COMPAGNON_EQUIPER: u32 = 42;
pub const ACT_COMPAGNON_PROTEGER: u32 = 43;
pub const ACT_COMPAGNON_ATTAQUER_CIBLE: u32 = 44;

/// **Poser le liquide en poche**, par l'inventaire du jeu (`portefeuille.rs`).
///
/// L'argument est le montant voulu, en dollars. Le jeu plafonne le liquide
/// a **20 000 $ par personnage** : au-dela, le code des magasins casse et
/// plus rien ne s'achete. L'ordre coupe donc tout seul a 20 000.
pub const ACT_LIQUIDE: u32 = 45;

/// **Poser le solde BuckMe**, le compte en banque. Jusqu'a 999 999 999 $.
///
/// C'est lui qui paie les gros achats, et c'est donc la qu'il faut mettre
/// le gros de l'argent plutot que dans la poche.
pub const ACT_BANQUE: u32 = 46;

/// **Lire les quatre compteurs d'argent du jeu**, sans rien changer :
/// liquide, banque, planque, total. Pour verifier avant de toucher.
pub const ACT_ARGENT_LIRE: u32 = 47;

/// **Faire apparaitre un vehicule** devant Billy. L'argument est l'indice
/// dans [`vehicules::VEHICULES`].
///
/// Passe par `VI_CREATE_VEHICLE_ASYNC` et le moteur de taches de
/// `vspawn.rs` — le meme qui a fait marcher les armes.
pub const ACT_VEHICULE: u32 = 48;

/// **Devenir un autre personnage.** L'argument est l'indice dans
/// [`peds::PEDS`].
///
/// Remplace `ACT_APPARENCE` (`SET_PLAYER_MODEL`), qui ne changeait rien et
/// precedait un crash. Ici on cree un ped du modele voulu et on lui donne
/// la commande du joueur, comme Kerosene.
pub const ACT_DEVENIR: u32 = 49;

/// **Lire la garde-robe** du personnage et la publier pour BillyCheat.
pub const ACT_GARDEROBE_LIRE: u32 = 50;
/// **Enfiler** une piece deja publiee (l'argument est son rang).
pub const ACT_GARDEROBE_PORTER: u32 = 51;
/// **Retirer** une piece deja publiee.
pub const ACT_GARDEROBE_RETIRER: u32 = 52;
/// **Changer un habit par la tenue** (10/12/2026, la methode qui a remis
/// les lunettes de Billy) : l'argument est `nouveau | ancien << 32`, ancien
/// 0 = on ajoute seulement. Voir `tenue_changer` dans modmenu.rs.
pub const ACT_HABIT_CHANGER: u32 = 53;
/// **Enlever un accessoire** (l'argument est son code). JAMAIS un bas :
/// une tenue sans pantalon fait planter le jeu (10/12).
pub const ACT_HABIT_ENLEVER: u32 = 54;
/// **Lire ce que le perso porte** et le publier dans `TENUE_PORTEE`.
pub const ACT_TENUE_LIRE: u32 = 55;
/// 10/12 : vitesse du vol libre, arg = 1..20 (Billy veut pouvoir la régler).
pub const ACT_NOCLIP_VITESSE: u32 = 56;
/// 10/12 : garder un perso à la place de Jason/Lucia. arg = indice PEDS + 1, 0 = arrêter.
pub const ACT_PERSO_PERMANENT: u32 = 57;
/// 10/12 : redevenir le vrai héros de l'histoire (Jason/Lucia gardé caché sous terre).
pub const ACT_REDEVENIR: u32 = 58;
/// 10/12 : faire apparaître un perso. arg = indice PEDS | mode << 16 (0 passant, 1 garde du corps, 2 ennemi).
pub const ACT_FAIRE_APPARAITRE: u32 = 59;
/// 10/12 : téléport à des coordonnées, AVEC la voiture si on est dedans. arg = x,y,z empaquetés
/// (21+21+22 bits, au centimètre, décalés de 10 000 / 10 000 / 1 000).
pub const ACT_TP_COORD: u32 = 60;
/// 10/12 : le garde du corps prend le volant et me conduit au repère (moi à la place passager).
pub const ACT_CHAUFFEUR: u32 = 61;
/// 10/12 : le pitbull de garde. arg 1 = l'appeler, 0 = le renvoyer.
pub const ACT_CHIEN: u32 = 62;
/// 10/12 : un code d'habit (32 bits bas, et un 2e dans les 32 bits hauts)
/// a RETIRER dans le même changement que le prochain ACT_HABIT_CHANGER.
/// Une combinaison posée par-dessus veste + t-shirt + pantalon faisait planter le jeu.
pub const ACT_HABIT_RETIRER_AUSSI: u32 = 63;
/// 11/12 : vue à la première personne du jeu (arg 1 = allumer, 0 = éteindre).
pub const ACT_PREMIERE: u32 = 65;
/// 0 absent, 1 suit, 2 attend. Ne concerne que le PNJ recrute.
pub static COMPAGNON_MODE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Laquelle des deux fonctions de téléportation employer : 0 pour
/// `SET_ENTITY_COORDS`, 1 pour `SET_ENTITY_COORDS_NO_OFFSET`. Les deux
/// existent dans ce build et les sources se contredisent ; le menu permet de
/// trancher en jeu.
pub static MODMENU_TP_MODE: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// Ce que le jeu a répondu : position (bits de flottant), vie, et le repère
/// posé sur la carte.
pub static MODMENU_X: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static MODMENU_Y: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static MODMENU_Z: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static MODMENU_HEALTH: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(0);
pub static MODMENU_HEALTH_MAX: std::sync::atomic::AtomicI32 =
    std::sync::atomic::AtomicI32::new(0);
pub static MODMENU_MAP_X: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
pub static MODMENU_MAP_Y: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// La valeur passée à la fonction essayée.
pub static MODMENU_ESSAI_VAL: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Où en est un changement d'apparence : 0 = rien en cours, sinon le nombre
/// d'images qu'on a passées à attendre le modèle.
pub static MODMENU_PEAU_ATTENTE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Le personnage demandé, pendant que son modèle charge.
/// 04/12 : passe en 64 bits. Une cle de modele est un murmur 64, pas un
/// joaat 32 : voir l'en-tete de `peds.rs`.
pub static MODMENU_PEAU: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// L'empreinte de la météo que le jeu applique en ce moment. Sert à savoir si
/// les noms de GTA 5 valent encore dans GTA 6 : si celle-ci ne correspond à
/// aucun des nôtres, c'est que les noms ont changé.
pub static MODMENU_METEO_VUE: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Lequel de nos noms correspond à cette empreinte, plus un ; 0 si aucun. Le
/// rapprochement se fait du côté jeu, qui sait calculer les empreintes.
pub static MODMENU_METEO_NOM: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// La clé du modèle que porte le joueur en ce moment, demandée au jeu.
/// C'est l'étalon : si notre table la contient, elle vaut pour ce build.
///
/// 04/12 : passée en 64 bits. Elle était lue puis **tronquée** par un
/// `as u32`, ce qui détruisait la moitié haute de la clé — d'où « HORS
/// TABLE » quoi que porte le joueur. Même cause que le bug d'apparence.
pub static MODMENU_MOI_MODELE: std::sync::atomic::AtomicU64 =
    std::sync::atomic::AtomicU64::new(0);

/// Le rang dans `peds::PEDS` du modèle du joueur, plus un ; 0 si absent.
pub static MODMENU_MOI_NOM: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(0);

/// Ce que `IS_MODEL_VALID` répond sur le modèle que le joueur porte déjà.
/// S'il le refuse, c'est que cette fonction n'est pas à l'adresse qu'on croit.
pub static MODMENU_VALIDE_SE_TROMPE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Les emplacements de position déjà remplis, un bit chacun.
pub static MODMENU_SLOTS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// De quoi voir si ça travaille : natives appelées, et celles qui ont fauté.
pub static MODMENU_CALLS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
pub static MODMENU_FAULTS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Counts the times F1's KEY BINDINGS wrote the mouse and keyboard bindings file: the input
/// module reads the file again when it changes.
pub static MNK_BINDINGS_CHANGED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
