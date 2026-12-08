//! Une page a nous, assez pres d'une adresse pour qu'un saut relatif de
//! 32 bits l'atteigne.
//!
//! VIctory avait ca dans son chargeur (`victory_loader::tls::near`), qui
//! n'existe pas ici : la DLL doit se debrouiller seule. Le besoin est
//! simple : `hook_entry` remplace le debut d'une fonction du jeu par un
//! `jmp rel32`, et un `rel32` ne porte qu'a ±2 Go. Il faut donc que notre
//! code d'accueil soit alloue dans cette fenetre, pas n'importe ou.

use anyhow::{Result, bail};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_FREE, MEM_RESERVE, MEMORY_BASIC_INFORMATION, PAGE_READWRITE, VirtualAlloc,
    VirtualQuery,
};

/// Windows ne reserve qu'a des adresses multiples de 64 Ko.
const PAS: usize = 0x1_0000;
/// On reste un peu en deca de 2 Go, pour garder de la marge au saut.
const PORTEE: i64 = 0x7000_0000;

/// Reserve 4096 octets a nous, a moins de 2 Go de `pres_de`.
///
/// Le deuxieme parametre existe pour garder la meme signature que la
/// fonction de VIctory, d'ou le code d'accueil est copie tel quel.
pub fn near(pres_de: usize, _inutilise: usize) -> Result<*mut u8> {
    // On s'eloigne par paliers de 64 Ko, d'abord au-dessus puis au-dessous.
    // Les premieres adresses essayees sont les plus proches : si elles sont
    // libres, le saut est court et sur.
    for sens in [1i64, -1] {
        let mut ecart = PAS as i64;
        while ecart < PORTEE {
            let vise = pres_de as i64 + sens * ecart;
            ecart += PAS as i64;
            if vise <= 0 {
                break; // on est descendu sous le debut de la memoire
            }
            let vise = (vise as usize) & !(PAS - 1);

            let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: VirtualQuery ne fait que LIRE l'etat d'une adresse ;
            // une adresse invalide rend 0, elle ne plante pas.
            let lu = unsafe {
                VirtualQuery(
                    vise as _,
                    &mut info,
                    std::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
                )
            };
            if lu == 0 || info.State != MEM_FREE {
                continue;
            }
            // SAFETY: la zone est libre d'apres VirtualQuery. Si une autre
            // allocation nous grille la place entre-temps, VirtualAlloc rend
            // simplement un pointeur nul et on essaie plus loin.
            let page = unsafe {
                VirtualAlloc(vise as _, 4096, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE)
            };
            if !page.is_null() {
                return Ok(page as *mut u8);
            }
        }
    }
    bail!("aucune page libre a portee de saut de {pres_de:#x}")
}
