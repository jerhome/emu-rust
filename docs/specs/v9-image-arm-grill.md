# Version 9 (image Raspberry Pi) — grill

Ticket #40, grill fait le 2026-12-27 avec l'utilisateur, en trois tours. ADR à écrire à la conception : affichage sans
bureau et OpenGL ES, mode console, image et mises à jour. Suite : to-spec, puis conception, après la 8.6.

## Décisions

| # | Sujet | Décision |
|---|---|---|
| T1 | Appareils | Pi 4, puis GPi Case avec Zero 2 W, puis Compute Module 5 (achat prévu). Un Raspberry Pi 64 bits dans tous les cas |
| T1 | Modèle du GPi Case | L'utilisateur a répondu « 2W » (640 × 480, batterie), puis dit ne pas être sûr d'avoir un bouton Home : **à confirmer**. Trois piles AA : modèle d'origine |
| T1 | Interface | Un **mode console** : plein écran, tout à la manette. Disponible aussi sur Mac et PC |
| T1 | Base | Raspberry Pi OS Lite |
| T1 | Machines | Tout ce qui tourne, ordinateurs compris (clavier virtuel). Avertissement sur les machines trop lentes |
| T1 | Extinction en pleine partie | Sauvegarde automatique, et proposition de reprendre au même endroit au démarrage suivant |
| T1 | Public | L'utilisateur d'abord ; publication sur GitHub quand l'image est solide |
| T2 | Accueil | Les machines, une par écran |
| T2 | Réglages | L'essentiel : Wi-Fi, volume, luminosité, manette, image, extinction |
| T2 | Jeux | Par la carte SD, lisible sur Mac et PC, et par une page Wi-Fi |
| T2 | Page Wi-Fi | Fermée au départ ; ouverte depuis le menu, avec une adresse et un code affichés |
| T2 | Contenu de la page | Gestion complète : envoyer jeux et BIOS, récupérer les sauvegardes, supprimer, renommer, jaquettes, réglages |
| T2 | Cores | Les deux : ceux dont la licence le permet dans l'image, les autres par Wi-Fi au premier besoin |
| T2 | Mises à jour | Les deux : « Mettre à jour » dans le menu, jeux et sauvegardes gardés ; ou réécrire la carte |
| T2 | Sauvegardes entre appareils | À la main, par la carte SD ou la page. Pas de synchronisation automatique |
| T2 | Bouton du menu en jeu | Start + Select, partout. Home ne sert pas |
| T3 | Étapes | 9.0 Pi 4, mode console et carte SD ; 9.1 GPi Case ; 9.2 page Wi-Fi ; 9.3 Compute Module 5 |
| T3 | Écran d'une machine | Une mosaïque des jaquettes de ses propres jeux. L'icône d'emu-rust (`packaging/icon/`) sert de logo au démarrage : c'est la seule icône existante, il n'y en a pas par machine. Pas de logo de marque |
| T3 | Liste des jeux | Au choix : liste et jaquette sur le GPi Case, grille sur une télé, modifiable |
| T3 | Essais réels | Un jeu Mega Drive, un Super Nintendo, un Game Boy Advance, et GTA (PlayStation) pour voir la limite du Zero 2 W |

## Faits relevés le 2026-12-27

- Buildbot Linux `aarch64` : les principaux cores 8 et 16 bits, Game Boy Advance, PlayStation et ordinateurs y sont.
- emu-rust demande OpenGL 3.3. La puce du Zero 2 W (VideoCore IV) sert OpenGL ES 2.0 : le rendu et l'interface sont à
  adapter. C'est le plus gros risque de la version.
- La fenêtre passe par X11 ou Wayland : il faut un petit serveur d'affichage, ou un affichage direct (KMS).
- GPi Case 2W : écran de 3 pouces, 640 × 480, batterie de 2800 mAh, boutons Turbo et Home (fiches de vendeurs).

## À trancher à la conception

- Une seule image pour les trois appareils, ou une par appareil. Préférence : une seule.
- Serveur d'affichage minimal ou affichage direct ; mémoire tenue dans 512 Mo.
- Partition des jeux lisible sur Mac et PC, et arrêt brutal sans perte de sauvegarde.
- Licence de chaque core mis dans l'image. Aucun jeu ni BIOS commercial.
- Sécurité de la page Wi-Fi : suppression confirmée, code à durée limitée, rien d'exposé hors du réseau local.
