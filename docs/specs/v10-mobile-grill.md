# Version 10 (mobile) — grill

Méthode mattpocock (décision de l'utilisateur du 2026-11-26) : grill-with-docs → to-spec → to-tickets → implement →
code-review → retro. Questionnaire du tour 1 : <https://claude.ai/artifact/W2HkvqkjgtxAUgQV92hFec>.

Convention de l'utilisateur : « plus tard » = 10.x, « bien plus tard » = 11.x ; rien n'est acté pour ces numéros.

## Tour 1 — décisions racines (2026-11-26)

| # | Question | Décision | Pour plus tard |
|---|---|---|---|
| 1 | Jeu local ou à distance | émulation locale sur l'appareil, hors ligne | 11.x : noVNC pour les jeux lourds |
| 2 | Forme de l'application | édition web (WASM) installable sur l'écran d'accueil | 10.x : iOS natif ; 11.x : Android natif |
| 3 | Appareil de test | iPhone 13 mini | — |
| 4 | Systèmes visés | cartouches 8/16 bits + Game Boy / GBA | 11.x : tout ce que fait le bureau |
| 5 | Contrôles | manette Bluetooth d'abord, boutons tactiles en secours | — |
| 6 | Calendrier | après la 9.0 ; grill et spec (to-spec) peuvent se faire en avance | — |

Mise à jour du 2026-12-27 : les versions ont été renumérotées depuis (9.x = Raspberry Pi, 11.x = rendu matériel). Les
« 10.x » et « 11.x » de la colonne « Pour plus tard » ne valent plus : voir le tour 3.

## Tour 2 — usage (2026-12-27)

| Question | Décision |
|---|---|
| D'où vient le site | Le serveur OVH de l'utilisateur |
| Jeux | Choisis une fois dans l'app Fichiers, puis gardés dans l'application, hors ligne |
| Protection des sauvegardes | Bouton « Sauvegarder mes parties » (fichier dans l'app Fichiers), et un rappel de temps en temps |
| Interface | Le mode console de la 9.0, adapté au doigt |
| Boutons tactiles | Debout (jeu en haut, boutons en bas) et couché (boutons sur les côtés) |
| Quitter ou recevoir un appel | Pause, partie gardée, reprise proposée au retour, comme sur le Raspberry Pi |
| Jaquettes | Oui : téléchargées une fois, puis gardées |
| Manette de l'utilisateur | PlayStation (DualShock 4 ou DualSense, à préciser) |

## Tour 3 — étapes (2026-12-27)

| Question | Décision |
|---|---|
| Adresse | Un sous-domaine de `jerhome.fr`, à part des sites en production |
| Accès | Ouvert, sans mot de passe : aucun jeu ni donnée personnelle sur le serveur |
| Étapes | 10.0 : Game Boy, Game Boy Color, Game Boy Advance, NES. 10.1 : Mega Drive, Super Nintendo, Master System, Game Gear |
| Autres appareils | iPhone d'abord ; ailleurs, le site s'ouvre avec la marque « non testé » |
| Parties entre appareils | Pas besoin pour le moment. Consigne générale : **rester léger sur la synchronisation entre appareils** |
| Application iPhone, application Android, jeu à distance | Idées sans version (#41) |
| Essais réels | Un jeu Game Boy, un GBA, un Mega Drive, un Super Nintendo, sur iPhone 13 mini |

## Faits relevés le 2026-12-27

- Un site ajouté à l'écran d'accueil garde mieux ses données que dans Safari (documentation WebKit et web.dev), mais
  elles peuvent être effacées si la place manque. Le cas du stockage de fichiers privé (OPFS) n'est pas confirmé.
- Manette : elle marche dans Safari ; des défauts sont signalés dans les sites installés (manette perdue à la
  réouverture). **À essayer en premier**, sur l'iPhone de l'utilisateur.
- Les fils d'exécution en WASM demandent des en-têtes HTTP particuliers, que le serveur OVH pourra envoyer.
- Licences (fiches libretro) : genesis_plus_gx et snes9x « non commerciale » ; fceumm, nestopia, gambatte (GPL-2.0),
  mgba (MPL-2.0) et bsnes (GPL-3.0) libres. Le site distribue les cores : contrôle par `reviewer` avant publication.
- Le buildbot libretro publie des cores pour navigateur (dossier `emscripten`).

## À trancher à la conception

- Part du code partagée avec l'application de bureau (bibliothèque SQLite, chargement des cores et fenêtre à remplacer).
- Taille maximale des jeux et place disponible sur l'iPhone.
- Mise à jour du site sans perdre jeux ni sauvegardes.
- Installation sur OVH : lire `agents-home/docs/ovh.md`, ne rien changer aux sites en production, accord de l'utilisateur.
