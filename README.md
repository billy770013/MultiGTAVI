# Billy MP — multijoueur maison pour GTA VI sur PC (Vodka)

Deux joueurs dans la même partie : on se voit, on se parle, à pied comme en voiture.
Fait maison, tout le code est ici.

![Deux joueurs à pied](images/deux-joueurs.jpg)

## Ce qui marche aujourd'hui

- **On se voit vraiment** : l'autre joueur apparaît dans ta partie, avec son nom au-dessus de la tête
- **Les animations suivent** : il marche, il court, il ne glisse pas au sol
- **Les véhicules sont synchronisés** : on roule chacun dans sa caisse, on se voit conduire
- **Le vocal** : micro en direct, touche `N` pour couper
- **Un seul lanceur** : le jeu, le salon, le vocal — tout part de la même fenêtre
- **Marche avec Vodka 0.5.5** (et toujours avec l'ancien portage GIMZZY) : le lanceur reconnaît `vodka.exe` tout seul
- **Vue à la 1re personne** et lanceur pilotable depuis une tablette

![Deux voitures](images/deux-voitures.jpg)

## Ce qui n'est pas fini

- Testé seulement **à deux**, et par une seule personne pour l'instant. C'est pour ça que je cherche quelqu'un.
- Pas de tirs ni de dégâts entre joueurs
- Le salon est hébergé sur mon serveur, l'entrée se fait par code d'invitation

![Le lanceur](images/lanceur.jpg)

## Comment c'est fait

| Dossier | Quoi |
|---|---|
| `lanceur/` | L'application Windows (Rust) : salon, vocal, lancement du jeu |
| `mod-jeu/` | La DLL chargée dans le jeu (Rust) : dessine les autres joueurs |
| `serveur/` | Le salon (Python) : positions et voix entre les joueurs |

Le lanceur parle au mod par un pont local. Chaque joueur envoie sa position
et sa voix au salon, qui les renvoie aux autres. Rien ne passe par un service tiers.

## Je cherche un deuxième joueur

Si tu as **Vodka** (ou le portage GIMZZY), écris-moi : **Discord `@normall2`**

Tout ce qu'il y a à installer est dans ce dépôt, tu peux lire le code avant de lancer
quoi que ce soit. Je parle français, mais on se débrouillera.

---

Ce dépôt ne contient **aucun fichier du jeu** : seulement mon propre code.
