# Version 8.6 : essai des six cores d'ordinateur sur le Mac de 2015 (#36)

Mesure faite le 2026-12-27, de 18:13 à 18:44 puis de 18:57 à 19:47, sur le Mac de 2015 (`MacBookPro12,1`, macOS 12.7.6).
Ce n'est pas la vérification complète du dépôt. Aucune fenêtre ni aucun son n'ont été ouverts.

## Résumé

- Les six cores se chargent. Version de macOS exigée : 10.15 pour `applewin`, 10.7 pour les cinq autres.
- `px68k` avec Final Fight : en temps réel, médiane de 1,5 à 1,8 ms pour un budget de 16,7 ms.
- `applewin` à l'écran de démarrage : en temps réel, médiane de 2,1 à 2,9 ms.
- **`px68k` sans `iplrom.dat` ou sans `cgrom.dat` fait planter le programme** (code 139, faute mémoire).
- **`minivmac` démarre le Finder, mais Sim City Classic 1.5 plante** : « coprocessor not installed ».
- `px68k` et `minivmac` écrivent dans l'image de disquette ou de disque qu'on leur donne.
- `applewin` fait tourner Prince of Persia (médiane 2,5 ms), à condition de mettre la disquette 3 dans le lecteur 2.
- `minivmac` lance Shanghai II et Brickles sous System 6.0.8 ; la disquette System 7.0.1P essayée est refusée.

## Les six cores

| Core | Nom et version annoncés | macOS mini | `need_fullpath` | Sans contenu (annoncé / constaté) |
|---|---|---|---|---|
| `fuse` | Fuse 1.6.0 17dc553 | 10.7 | non | oui / écran Sinclair 48K |
| `atari800` | Atari800 7.3.0 6e9be66 | 10.7 | oui | oui / écran AltirraOS |
| `theodore` | theodore v3.2-20-gc9233ce | 10.7 | oui | oui / menu du TO8 |
| `applewin` | AppleWin 1.32.1.0 | 10.15 | oui | oui / écran « Apple //e » |
| `px68k` | PX68K 0.15+ d61c37b | 10.7 | oui | oui / message d'erreur du X68000 |
| `minivmac` | Mini vMac b36 | 10.7 | oui | oui / disquette qui attend un disque |

Aucune erreur de chargement. `block_extract` est vrai pour `px68k` seulement.

| Core | Extensions annoncées |
|---|---|
| `fuse` | tzx, tap, z80, rzx, scl, trd, dsk, dck, sna, szx, ipf, zip, m3u |
| `atari800` | xfd, atr, dcm, cas, bin, a52, zip, atx, car, rom, com, xex, m3u |
| `theodore` | fd, sap, k7, m7, m5, rom (**pas de m3u**) |
| `applewin` | bin, do, dsk, nib, po, gz, woz, zip, 2mg, 2img, iie, apl, hdv, yaml, m3u |
| `px68k` | dim, img, d88, 88d, hdm, dup, 2hd, xdf, hdf, cmd, m3u, zip |
| `minivmac` | dsk, img, zip, hvf, cmd (**pas de m3u**) |

Sur `px68k`, « sans contenu » affiche « エラーが発生しました。リセットしてください。 » (une erreur est survenue,
réinitialisez). Une disquette vierge donne le même écran.

## Clavier, ports et descripteurs sans jeu chargé

« Sans jeu » : juste après le chargement du core, avant `retro_load_game`. « Après » : après un démarrage réussi.

| Core | Rappel clavier sans jeu | Après | Ports sans jeu | Descripteurs sans jeu |
|---|---|---|---|---|
| `fuse` | non | non | 3 | 0 (77 après) |
| `atari800` | **non** | oui | 4 | 56 |
| `theodore` | **non** | oui | 2 | 16 |
| `applewin` | oui | oui | 1 | 10 |
| `px68k` | non | non | 2 | 32 |
| `minivmac` | oui | oui | 2 | 18 |

Périphériques annoncés (identifiant entre parenthèses) :

- `fuse`, ports 1 à 3 : Core defined Input (1), Cursor (257), Kempston (513), Sinclair 1 (769), Sinclair 2 (1025),
  Timex 1 (1281), Timex 2 (1537), Fuller (1793), Kempston Mouse (258), Sinclair Keyboard (259).
- `atari800`, ports 1 à 4 : Joystick (513), 5200 Joystick (769), Keyboard (259), Light Gun XG-1 (260).
- `theodore`, ports 1 et 2 : RetroPad (1), Keyboard (3).
- `applewin`, port 1 : Standard Joypad (1), Analog Joypad (5), Mouse (2).
- `px68k`, ports 1 et 2 : 2-button joystick (1), CPSF-MD (513), CPSF-SFC (769), Cyberstick numérique (1025),
  Joy2Key Remap (1537), RetroKeyboard (3), None (0) ; port 1 en plus : Cyberstick analogique (1281).
- `minivmac`, ports 1 et 2 : Minivmac Joystick (513), Minivmac Keyboard (259). Option `minivmac_kbdtype` :
  `Callback` par défaut, ou `Poll`.

Pendant l'exécution, `fuse` interroge le clavier sur le 3e port, `atari800`, `px68k` et `minivmac` sur le 1er.

## Vitesse

### Ce qui est mesuré

Durée de chaque appel à `retro_run`, par `emu-libretro` en `release`, sur 3600 images, après 600 images de démarrage
(9600 pour Final Fight). « À la suite » : sans attente. « Cadencé » : au rythme demandé par le core.
Les deux cores demandent **60 images par seconde** (son à 44100 Hz), soit un budget de 16,7 ms.
Non compris : envoi de l'image à la carte graphique, filtres, interface, conversion et sortie du son.

### `applewin`, écran de démarrage, sans disquette (560×384)

| Série | Mode | Médiane (ms) | p95 (ms) | Maximum (ms) | Images hors budget | Charge du Mac (1 min) |
|---|---|---|---|---|---|---|
| 1 | à la suite | 2,06 | 3,22 | 8,93 | 0 | 4,7 à 4,8 |
| 1 | cadencé | 2,82 | 8,40 | 156 | 33 | 3,7 à 5,7 |
| 2 | à la suite | 2,89 | 6,28 | 40 | 6 | 5,7 à 6,0 |
| 2 | cadencé | 2,69 | 8,32 | 89 | 37 | 4,5 à 6,7 |
| 3 | à la suite | 2,54 | 6,73 | 158 | 49 | 30 à 33 |
| 3 | cadencé | 2,68 | 10,53 | 134 | 81 | 12 à 28 |

Marge en temps réel : environ 6 fois sur la médiane ; de 1,6 à 5 fois sur le p95.

### `px68k`, Final Fight, combat du premier niveau (384×224)

Réglages du core par défaut (10 MHz, 2 Mo). Les deux disquettes sont chargées par un `.m3u`. Des appuis simulés
passent le titre et le choix du personnage, puis le personnage marche et frappe. Des images extraites du core
montrent le combat au début et à la fin de la mesure, avec du son.

| Série | Mode | Médiane (ms) | p95 (ms) | Maximum (ms) | Images hors budget | Charge du Mac (1 min) |
|---|---|---|---|---|---|---|
| 1 | à la suite | 1,65 | 5,22 | 17 | 1 | 5,5 |
| 1 | cadencé | 1,80 | 4,76 | 95 | 12 | 3,5 à 5,5 |
| 2 | à la suite | 1,82 | 7,35 | 271 | 49 | 3,5 à 4,2 |
| 3 | à la suite | 1,47 | 5,41 | 82 | 18 | 28 à 33 |
| 3 | cadencé | 1,67 | 2,82 | 42 | 4 | 5,5 à 12 |

Marge en temps réel : de 9 à 11 fois sur la médiane ; de 2,3 à 6 fois sur le p95.
La charge est représentative d'un vrai jeu pour cette scène, pas des scènes plus chargées ni des autres jeux.
Une première série est écartée en partie : un appui sur Start y avait mis le jeu en pause.

### `px68k`, écran d'erreur, sans disquette (768×512)

Deux séries : médiane 0,48 à 0,91 ms, p95 0,95 à 3,17 ms, maximum 5 à 51 ms. Ce n'est **pas** la charge d'un jeu.

### `minivmac` (640×480, 60 images par seconde, son à 22255 Hz)

| Écran | Mode | Médiane (ms) | p95 (ms) | Maximum (ms) |
|---|---|---|---|---|
| Finder, disque avec SimCity | à la suite | 1,39 | 2,35 | 31 |
| Finder, disque avec SimCity | cadencé | 2,03 | 3,56 | 55 |
| Finder, disque System 6.0.8 seul | à la suite | 1,31 | 1,59 | 5 |
| Finder, disque System 6.0.8 seul | cadencé | 1,61 | 2,57 | 7 |
| Disquette au point d'interrogation (Mac chargé) | à la suite | 1,76 | 4,76 | 254 |
| Disquette au point d'interrogation (Mac chargé) | cadencé | 2,53 | 10,60 | 139 |

### Température, bridage et charge

- La température en degrés n'est pas lisible sans droits administrateur.
- `machdep.xcpm.cpu_thermal_level` a varié de 10 à 130 pendant les mesures.
- `pmset -g therm` : `CPU_Speed_Limit` à 100, sauf un relevé à 96 (`px68k` sans disquette) ; aucun avertissement.
- L'utilisateur travaillait sur le Mac (Safari, Docker, autres compilations) : les p95 et les maximums varient
  beaucoup avec la charge. Les grands maximums sont à lire comme des interruptions par le reste du Mac ; ce n'est
  pas prouvé image par image.
- Un passage sur batterie a été relevé à 18:37:34 (début d'une série `applewin`).

## Constats par core

### `px68k`

- **Plantage** sans ROM système : essayé sans aucune ROM, avec `iplrom.dat` seul et avec `cgrom.dat` seul, avec et
  sans disquette. Le démarrage réussit, puis le processus meurt (139) pendant l'exécution. L'application doit
  refuser le lancement si l'un des deux fichiers manque : le core ne le fera pas.
- **Deux lecteurs** : un `.m3u` de deux lignes et un `.cmd` (`px68k "disque1" "disque2"`) mettent tous les deux le
  premier disque dans FDD0 et le second dans FDD1. Vérifié avec un programme d'amorçage écrit pour l'essai, qui lit
  le lecteur 1 et recopie ce qu'il a lu sur le lecteur 0.
- **Écriture sur l'image** : confirmée par ce même programme (empreinte changée, texte du second disque retrouvé
  dans le premier). Les disquettes de Final Fight n'ont pas changé : le jeu n'a rien écrit pendant l'essai.
- Le core écrit `config` et `sram.dat` dans `system/keropi/` ; `config` garde les chemins des disquettes
  (`FDD0=`, `FDD1=`).

### `minivmac`

- La ROM `MacII.ROM` fournie (262144 octets, md5 `66223be1497460f1e60885eeb35e03cc`) est acceptée.
- **Sans ROM** : le démarrage est déclaré réussi et l'écran reste noir. L'erreur (« Unable to locate ROM image »)
  n'est écrite que sur la sortie d'erreur ; le frontend ne reçoit aucun message.
- L'image de 250 Mo est acceptée. System 6.0.8, Finder 6.1.8, **8192 Ko** de mémoire (lu dans « About the Finder »).
- **Souris** : `RETRO_DEVICE_MOUSE` simulée déplace le pointeur ; clic, double-clic, glisser et menus fonctionnent.
- **Le même disque apparaît deux fois** sur le bureau (deux icônes « System6 »), et le fichier est ouvert deux fois
  par le processus (`lsof`). La cause n'est pas cherchée. Risque d'abîmer le disque : à traiter avant d'essayer
  l'écriture.
- **Écriture sur l'image** : confirmée (empreinte changée après un simple démarrage du Finder).
- **Son** : le core n'appelle le son que quand le Mac en produit. Au démarrage, un son bref (images 17 à 38), par
  paquets qui ne tombent pas à chaque image ; ensuite plus rien. Le frontend ne doit pas compter sur le son pour
  cadencer. L'absence de trous à l'oreille n'est pas jugée.
- **SimCity** : la souris a permis d'ouvrir le disque, le dossier « SimCity » puis « Sim City Classic » (version 1.5).
  Résultat, obtenu deux fois : « Sorry, a system error occurred. coprocessor not installed », avec le seul bouton
  « Restart ». La mémoire n'est pas en cause d'après ce message ; il manque un coprocesseur arithmétique. Ce jeu ne
  peut donc pas servir à l'essai tel quel. D'autres versions de SimCity n'ont pas été essayées.
- `state_size` vaut 0 : pas d'états sauvegardés, comme prévu.

## Essais complémentaires (18:57 à 19:06)

### System 7 sur `minivmac`

La disquette « Utilities » (System 7.0.1P, version des Performa, 1,4 Mo) ne démarre pas sur le Mac II du core.
Texte affiché, avec le seul bouton « Restart » :

> This startup disk was created with “Minimal” software and will not work on this computer model. Use the Installer
> to update this disk for this model.

La restauration des cinq disquettes « Hard disk copy » n'a donc pas été tentée. System 7 en général n'est pas jugé :
seule cette disquette a été essayée.

### Jeux Macintosh du disque `simcity/disk.dsk`

| Jeu | Se lance | Réagit à la souris | Remarque |
|---|---|---|---|
| Shanghai II | oui, écran titre puis plateau de 144 tuiles | oui, la tuile cliquée change d'aspect | à la suite, sur le plateau : médiane 1,37 ms, p95 1,84, maximum 18 |
| Brickles 7.0 (dossier « Games ») | oui | oui, la raquette suit le pointeur | partie jouée jusqu'à « GAME OVER » |

Le reste du dossier « Games » n'est pas essayé. Le son n'est pas jugé.

### `applewin` avec Prince of Persia

Archive fournie par l'utilisateur, trois disquettes `.dsk` d'une version déplombée (« Byte Bastards »), essayée sur
des copies, avec un `.m3u` de trois lignes.

- Le démarrage s'arrête sur l'écran du déplombeur : « Stick Disk 3 in Drive 2 », « Requires 2 Drives ».
- Le core annonce les trois images au frontend (interface de disques étendue). Avec l'option
  `applewin_disk_control_drive` réglée sur « Drive 2 », puis éjection, choix de la 3e image et insertion, une touche
  lance le jeu : titre Broderbund, puis premier tableau.
- `applewin_floppy_multidrive` à `enabled` met la **deuxième** ligne du `.m3u` dans le lecteur 2 : avec l'ordre
  1, 2, 3 l'écran reste noir ; avec un `.m3u` « disque 1, disque 3 » le jeu démarre sans manipulation. Ce besoin
  vient de cette version du jeu.
- Les touches espace et entrée passent par le rappel clavier. Déplacer le personnage au clavier n'a pas été obtenu.
- **Écriture** : les trois copies sont inchangées (`applewin_floppy_write_protect` est à `enabled` par défaut). Le jeu
  n'a rien eu à écrire : la protection elle-même n'est pas vérifiée.

Temps par image sur le premier tableau, personnage immobile, torches animées, 3600 images (charge 6 à 7) :

| Mode | Médiane (ms) | p95 (ms) | Maximum (ms) | Images hors budget |
|---|---|---|---|---|
| à la suite | 2,55 | 5,74 | 67 | 17 |
| cadencé | 2,54 | 4,55 | 68 | 21 |

Marge en temps réel : environ 6 fois sur la médiane, 3 fois sur le p95. Ce n'est pas une scène chargée.

Empreintes inchangées après ces essais : archive `05b9e8da491515ec`, ROM `97f2a22bdb8972bf`, `simcity/disk.dsk`
`7aa3b5c488f27cd2`, `sys7/x/u.dsk` `e233909f139139cb`.

### Installation de Mac OS 7.5.3 français (19:07 à 19:09)

Sur une copie d'un disque System 6.0.8 portant l'installateur (préparé par la session à partir du CD de
l'utilisateur), « Installation » s'ouvre, affiche « Bienvenue sur Système 7.5 », puis refuse : bouton « Installer »
grisé, et ce texte :

> Pour installer ce logiciel, vous devez démarrer votre ordinateur avec le Système 7.0 ou ultérieure. Utilisez la
> disquette “Installation 1” ou bien le CD “Système 7.5 version 7.5.3” pour démarrer. Pour plus d’informations,
> consultez le manuel fourni.

Essai arrêté là, sans contournement. Démarrer sur la disquette d'installation ou sur le CD n'a pas été essayé : on ne
sait donc pas si Mac OS 7.5.3 s'installe ou démarre sur le Mac II du core. Aucun `system753.dsk` n'est produit.
Empreintes inchangées : `sys753/disk7.dsk` `1b5b5f9966ecf9a3`, ROM `97f2a22bdb8972bf`.

### SimCity 2000 version 1.2 (19:11 à 19:13)

Sur une copie d'un disque System 6.0.8 préparé par la session (installateur et fichier de données de la
disquette 2). « SimCity 2000® Install » s'ouvre puis refuse, obtenu deux fois :

> The software to be installed requires System 7.0.0 or newer, which is not on this computer.

Le seul bouton est « OK », qui quitte l'installateur. Essai arrêté, sans contournement : le jeu n'est ni installé ni
lancé. L'image de la ville, le temps par image, la souris et la mémoire dans le jeu ne sont pas mesurés, et aucun
`simcity2000.dsk` n'est produit. Avec ce core, il faudrait un System 7 qui démarre sur le Mac II ; aucun n'a encore
été obtenu (voir plus haut).

**Plusieurs disques (pour #39)** : l'installateur n'a réclamé aucune disquette. Essayé à part : un `.cmd` d'une ligne,
`minivmac <disque> <disquette 1> <disquette 2>`, avec et sans guillemets. Aucun disque n'est monté (disquette en
attente), et le core écrit « I could not open the disk image ». La syntaxe attendue n'a pas été cherchée davantage,
`.m3u` n'est pas annoncé, et le menu interne du core n'a pas été essayé.

Empreintes inchangées : `disk2k.dsk` `739afb1a86dbefbf`, `d1.dsk` `08c13e051deaee5c`, `d2.dsk` `f402601d8c0c0a99`,
ROM `97f2a22bdb8972bf`.

### Mac OS 7.5 et SimCity 2000 (19:17 à 19:29)

Sur une copie de `sys75.dsk`, préparé par la session à partir des disquettes Mac OS 7.5 (version non « P ») : secteurs
d'amorçage, System et Finder de « Disk Tools ».

- **Le disque démarre jusqu'au Finder 7.5** sur le Mac II du core. La disquette « Disk Tools » seule n'a donc pas été
  essayée.
- Le disque est monté deux fois, comme les autres. Le second volume a pu être retiré en glissant son icône à la
  corbeille (messages « cannot be found » puis « items that are in use », avec « OK ») : il reste ensuite une icône et
  un seul fichier ouvert.
- **SimCity 2000 passe le contrôle de version** et commence à s'installer, puis réclame :
  « Please insert the disk: SimCity 2000® Disk 2 », avec le seul bouton « Stop ».
- **La disquette 2 n'a pas pu être insérée.** L'installation n'est donc pas terminée, le jeu n'est pas lancé, et aucun
  `simcity2000.dsk` n'est produit. L'installation simple de Mac OS 7.5 n'a pas été faite.

Essais pour la disquette 2 (utiles pour #39) :

| Moyen | Résultat |
|---|---|
| Menu interne du core (touche **F10**, lue par interrogation), « DF9 » puis « DF8 », choix du fichier | Le chemin s'affiche, le fichier n'est jamais ouvert, ni après « Resume », ni après « Reset », ni après F10 |
| Contenu `.cmd` désignant deux images | Aucun disque monté |
| Contenu `.zip` contenant les deux images | Aucun disque monté |
| Déchargement puis chargement de la disquette en cours de route | Écran noir, la machine redémarre à vide |

**Le sélecteur de fichiers du menu interne s'ouvre sur le dossier personnel de l'utilisateur** (variable `HOME`) et
permet de parcourir tout le disque. Vu pendant l'essai, puis redirigé vers un dossier temporaire ; aucun fichier n'a
été ouvert. À prendre en compte dans la conception. La touche L de la manette ouvre aussi le clavier virtuel du core.

### Prince of Persia pour Macintosh (19:29 à 19:33)

Version 1.0 (1992), sur une copie du disque System 6.0.8 préparé par la session.

- Le jeu se lance directement, **en couleurs**, sans réglage dans Monitors.
- Le fichier « Persia(LC) », absent exprès, n'est pas réclamé.
- Aucune question de protection au lancement ni au début du premier niveau. **Après le premier niveau : non vérifié.**
- **Clavier** : avec `minivmac_kbdtype` à `Callback` (défaut), les flèches droite et gauche déplacent le prince. Avec
  `Poll`, ni les flèches interrogées ni le rappel ne l'ont fait bouger : la voie interrogée n'est pas obtenue.
- Une partie se lance par le menu « File » à la souris ; espace et entrée pendant l'introduction n'en lancent pas.
- **Son** : le core en a émis pendant l'introduction ; rien tant que le prince reste immobile. Non jugé à l'oreille.

Temps par image au début du premier niveau, personnage immobile, 3600 images :

| Mode | Médiane (ms) | p95 (ms) | Maximum (ms) | Images hors budget |
|---|---|---|---|---|
| à la suite | 1,31 | 1,95 | 4 | 0 |
| cadencé | 1,54 | 2,60 | 54 | 5 |

Empreintes inchangées : `pop68/disk.dsk` `a09b6430dda147d7`, `sys75/sys75.dsk` `cccad375c8a284fa`, `sc2k/d2.dsk`
`f402601d8c0c0a99`, ROM `97f2a22bdb8972bf`.

### SimCity 2000 installé sur le disque dur renommé (19:35 à 19:47)

Disque `sys75b.dsk` (100 Mo, préparé par la session principale) : le volume porte le nom « SimCity 2000® Disk 2 »,
les fichiers de l'installateur sont à sa racine. Essai sur une copie.

- Installation sur ce même disque : réussie (« The software was successfully installed. »), aucune disquette
  réclamée. Le blocage précédent venait donc seulement de la disquette 2 impossible à insérer.
- Premier lancement : le jeu demande un nom de propriétaire (saisi : « player »), puis la ville « Happyland »
  s'ouvre en couleurs. Aucun réglage de l'écran nécessaire.
- Après redémarrage : le jeu se relance jusqu'à son menu.
- Prince of Persia sous 7.5 : se lance en couleurs, sans message de mémoire, les flèches déplacent le prince.
- Extinction par Special > Shut Down ; le volume est marqué « démonté proprement ».
- Vitesse et mémoire non mesurées (à juger par l'utilisateur). Installation complète de Mac OS 7.5 et
  renommage du volume non faits : le système minimal suffit au jeu.
- Le core monte le disque deux fois : deux icônes identiques sur le bureau.

Résultat : `sys75/simcity2000.dsk` (dossier temporaire de la session), sha256
`41304ba48b6bb6f0754f34dba6b479ed7ac3fde847491b5997abdb2dd176b4c9`. Il contient le système minimal 7.5,
SimCity 2000 v1.2 et ses villes, Prince of Persia 1.0, l'installateur de SimCity 2000 et le dossier « Install 7.5 ».

## Écarts avec le grill (`docs/specs/v8.6-ordinateurs-grill.md`)

| Point du grill | Constat |
|---|---|
| `minivmac` ne démarre pas seul | Il annonce le démarrage sans contenu ; avec la ROM, disquette en attente |
| `theodore` : clavier « callback seulement » | Le rappel n'est annoncé qu'après le démarrage d'un contenu |
| `atari800` : clavier par les deux voies | Rappel annoncé après le démarrage seulement ; option par défaut `poll` |
| `.m3u` acceptés (T2-Q4) | `theodore` et `minivmac` ne les annoncent pas |
| `px68k` démarre seul si la disquette démarre | Conforme : sans disquette, écran d'erreur |
| `px68k` : ROM à fournir | Sans elles, plantage du processus et non un simple refus |
| Essai Macintosh avec SimCity | Sim City Classic 1.5 plante faute de coprocesseur |

Options par défaut utiles : `theodore_floppy_write_protect` et `applewin_floppy_write_protect` à `enabled`,
`theodore_autorun` à `disabled`, `fuse_auto_load` et `fuse_fast_load` à `enabled`, `fuse_machine` à « Spectrum 48K ».

## Non mesuré

- `applewin` : un seul jeu (Prince of Persia), personnage immobile ; ni combat ni déplacement, son non jugé.
- System 7 installé sur un disque dur (restauration non tentée).
- Vitesse de `fuse`, `atari800` et `theodore` : non demandée.
- Envoi du clavier aux cores, son à l'oreille, rendu dans la fenêtre, manette.
- Chargement dans l'application elle-même (`emu-runtime`, interface) : seul `emu-libretro` a été utilisé.
- Écriture sur l'image pour `fuse`, `atari800`, `theodore` et `applewin`.

## Commandes et fichiers

- Cores : `curl -sSfL https://buildbot.libretro.com/nightly/apple/osx/x86_64/latest/<id>_libretro.dylib.zip`,
  puis `unzip`. CRC32 des six bibliothèques identiques à `.index-extended` du 2026-12-27.
- Version de macOS : `otool -l <core>.dylib` (`LC_VERSION_MIN_MACOSX` ou `LC_BUILD_VERSION`).
- Mesure : petit programme hors dépôt dépendant de `crates/emu-libretro` par chemin,
  `cargo build --release -j 2`, `CARGO_TARGET_DIR` dans le dossier temporaire.
- Charge et bridage : `uptime`, `pmset -g therm`, `sysctl -n machdep.xcpm.cpu_thermal_level`.

Dans `/private/tmp/claude-502/s/272080718524/scratchpad/` (dossier temporaire) : `cores86/` (cores),
`measure86/src/main.rs` (programme), `captures86/` (images extraites). Les copies des ROM, des disquettes et des
disques faites pour l'essai sont supprimées, ainsi que le dossier de compilation.

| Fichier fourni par l'utilisateur (lu seulement) | Octets | SHA256 (16 premiers), identique avant et après |
|---|---|---|
| `iplrom.dat` | 131072 | `8ead1d0f4ebb9c59` |
| `cgrom.dat` | 786432 | `c4e47e1480af0b00` |
| `Final-Fight_Sharp-X68000_EN.zip` | 1665460 | `fd17becb9207e489` |
| `9779d2c4.rom` (ROM Macintosh II) | 262144 | `97f2a22bdb8972bf` |
| `System6.img__0.zip` | 48636136 | `0d5437269b89631b` |
| `simcity/disk.dsk` (préparé par la session) | 262144000 | `7aa3b5c488f27cd2` |

Pendant l'essai, les dossiers `keropi` et `macii` de Téléchargements ont disparu et les trois ROM se sont
retrouvées à la racine (déplacement fait hors de l'essai). Les empreintes des ROM n'ont pas changé ; les autres
fichiers de `keropi` n'ont pas pu être revérifiés.

## Trois machines de plus : PC-98, MSX2 et CD-i (19:53 à 19:59)

Même banc de mesure, sur ce Mac, sans fenêtre. Cores x86_64 du buildbot libretro, `.info` de `info.zip`.
Logiciels libres seulement, pris chez leurs auteurs ; aucun BIOS, ROM ou jeu commercial.

### Cores et logiciels utilisés

| Core | Version annoncée | sha256 du `.dylib` (début) |
|---|---|---|
| np2kai | rev.22 1f9d90c | 6d8c3d5ec922 |
| nekop2 | 0.86+ | 27a26dc9d2c4 |
| bluemsx | git 75de53a | 0bb943460d57 |
| fmsx | 6.0 5c468ef | b595abac90e2 |
| same_cdi | 0.287 | 9b2e7799bd2b |

| Logiciel | Licence | Source | sha256 (début) |
|---|---|---|---|
| C-BIOS 0.29a | BSD | sourceforge.net/projects/cbios | c585a2f4a10b |
| NOBORUNOCA 1.0.2 (MSX) | MIT | github.com/h1romas4/noborunoca | 57a3be2fe5c3 |
| Transball 1.3.2 (MSX) | GPL-3.0 | github.com/santiontanon/transballmsx | 35d1cd9b7f2c |
| FreeDOS(98), disquettes du 2022-01-23 | GPL | github.com/lpproj/fdkernel | ad12a889bae2 (zip) |
| ADV98 0.1 (PC-98) | MIT | github.com/yarufu/pc98 | fe8ddfa39a77 (zip) |

### Ce qui est annoncé

| Core | Sans jeu | need_fullpath | .m3u | Disques | États | Clavier | Souris |
|---|---|---|---|---|---|---|---|
| np2kai | oui | oui | non (`.cmd`) | 1, ou 2 par `.cmd` | non | interrogé | interrogée |
| nekop2 | non | oui | non | non essayé | non | interrogé | interrogée |
| bluemsx | oui | oui | oui | non prouvé | oui (4 Mio) | interrogé | non |
| fmsx | oui | oui | oui | 2 par `.m3u` | oui (5 Mio) | interrogé, port en « Keyboard » | non |
| same_cdi | non | oui (block_extract) | oui | non atteint | non atteint | non atteint | option |

Aucun n'utilise le rappel clavier : les touches doivent être fournies à l'interrogation.

### Quand la ROM ou le BIOS manque

- np2kai, nekop2 : aucune ROM nécessaire, ils démarrent avec leur BIOS interne.
- bluemsx sans dossiers `Machines`, fmsx sans `.ROM` : `load_game` échoue, aucun message du core, pas de plantage.
- same_cdi : `load_game` échoue avec un message clair (fichiers manquants), sans plantage.

### PC-98 : un logiciel démarre et répond au clavier

- np2kai démarre FreeDOS(98) sans aucune ROM ; `md test`, `dir` fonctionnent au clavier ; son émis (bip).
- Écriture : **directement dans l'image chargée** (sha256 `c2fd7815…` puis `551f298a…` après `md test`).
- ADV98 (copié sur une copie de la disquette 1,44 Mo) démarre : décor et personnage en couleurs.
- **Les caractères japonais ne s'affichent pas** sans `font.bmp` ou `FONT.ROM` dans `system/np2kai/` : messages de
  FreeDOS tronqués, boîte de dialogue d'ADV98 vide. La réaction d'ADV98 aux touches est prouvée plus bas.
- Vitesse (np2kai, 3600 images) : médiane 1,30 à 1,48 ms, p95 2,0 à 2,8 ms, pointe 47 ms. nekop2 : 1,62 et 2,92 ms.
- États sauvegardés : refusés (`SerializeUnsupported`), alors que le `.info` les annonce.
- Non prouvé : souris, image disque dur, changement de disquette, un vrai jeu jouable, police japonaise.

### MSX2 : un jeu démarre et répond

- blueMSX, machine « MSX2 - C-BIOS » (`system/Machines/MSX2 - C-BIOS/` : `config.ini` et trois ROM de C-BIOS ;
  option `bluemsx_msxtype`) : NOBORUNOCA et Transball démarrent, image et son ; Espace au clavier et le bouton A
  lancent la partie ; état sauvegardé et relu. Médiane 0,34 à 0,36 ms, p95 0,71 à 0,81 ms.
- fMSX : **écran noir en mode MSX2 ou MSX2+** avec les ROM de C-BIOS (cause non cherchée) ; en mode MSX1 les deux
  jeux démarrent. Espace ne passe que si le port est réglé sur « Keyboard » (3). Médiane 0,09 à 0,14 ms.
- Les jeux ne sont pas modifiés (sha256 identiques).
- Les deux jeux sont des cartouches MSX1 lancées sur une machine MSX2 : les modes vidéo propres au MSX2 ne sont
  pas prouvés. **C-BIOS ne gère ni disquette ni BASIC** : avec un `.dsk` ou un `.m3u`, blueMSX refuse le
  chargement et fMSX reste noir. Disquettes, cassettes, souris : non prouvés (BIOS propriétaires nécessaires).

### CD-i : le BIOS seul ne montrait rien, voir « CD-i : Astérix » plus bas

Essai de 19:53 sans BIOS : le core se chargeait seulement. Le reste est prouvé plus bas avec le BIOS de
l'utilisateur.

## Preuves complémentaires : MSX2 et PC-98 (20:00 à 20:03)

### MSX2 : modes vidéo propres au MSX2 et touches, prouvés

Cartouches d'exemple de la bibliothèque MSXgl (CC BY-SA 4.0, `projects/samples/emul/rom/` de
github.com/aoineko-fr/MSXgl). Ce sont des démonstrations, pas des jeux. blueMSX, C-BIOS en MSX2.

| Cartouche | sha256 (début) | Ce qui est vu |
|---|---|---|
| `s_draw.rom` | 74e6f79bcebe | SCREEN 5, puis 6 et 7 au fil des flèches droite |
| `s_swsprt.rom` | 30391095a87a | SCREEN 8 ; les flèches déplacent le personnage ; Espace passe en SCREEN 5 |
| `s_vdpcmd.rom` | 41059d3a8667 | SCREEN 8 puis 6 ; commandes du processeur vidéo (V9938) |

Images `captures86/bluemsx-msx2-*.png`. Médiane 0,27 à 0,37 ms. Restent non prouvés : disquettes, cassettes,
souris, et un jeu propre au MSX2. C-BIOS ne permet que les cartouches.

### PC-98 : réaction au clavier d'un programme de jeu, prouvée

ADV98 (MIT), copié sur une copie de la disquette FreeDOS(98) 1,44 Mo, lancé par `adv98` au clavier :

1. menu de titre : la flèche bas déplace la barre de sélection ;
2. Entrée : la scène s'ouvre (décor et personnage) ;
3. Échap : le menu système apparaît dans la boîte de dialogue ; la flèche bas y déplace la barre.

Images `captures86/np2kai-adv98-menu-*.png` et `-scene.png`. **Aucun texte n'est visible** (menus et dialogues en
japonais, sans police installée), même avec un scénario remplacé par du texte ASCII.

## Atari 800 : Star Raiders (20:02 à 20:03)

Fichier fourni par l'utilisateur, `Star Raiders (1979)(Atari)(US)[k-file].zip` (sha256 `6246cf8fecbf`), lu seulement ;
essai sur une copie de l'image `.atr` qu'il contient (`caaf163f206f`). Core atari800 7.3.0 6e9be66, sans aucun BIOS.

- **Réglage obligatoire : `atari800_system` = `400/800 (OS B)`.** En `auto` ou `800XL (64K)`, écran noir et
  `CPU CIM (illegal opcode $32) at $A184 - warm resetting`.
- **Aucun BIOS Atari nécessaire** : le système intégré au core (AltirraOS) suffit.
- Démarrage : écran « COPYRIGHT ATARI 1979 », puis START (bouton Start de la manette) lance la partie.
- Clavier : `g` ouvre la carte galactique, `f` revient à la vue avant.
- Joystick : déplace le curseur sur la carte (énergie de saut de 100 à 160) ; le bouton de tir envoie une torpille.
- Son émis. Le fichier n'est pas modifié (sha256 identique avant et après). État sauvegardé et relu.
- Vitesse : médiane 0,32 ms, p95 0,55 ms, pointe 12 ms (3600 images).
- `need_fullpath=true` ; le rappel clavier existe après chargement, l'essai a utilisé l'option par défaut `poll`.
- Non prouvé : le son à l'oreille, une partie complète, une manette réelle.

Images `captures86/atari800-starraiders-*.png`.

## Jeux à cassette avant l'essai de l'utilisateur (à partir de 20:04)

### Thomson : L'Aigle d'or (theodore) : jouable en TO7/70

Fichier `Aigle d'Or, L' (1985)(Loriciels)[b].zip` (sha256 `9fd8350be30d`), copie de son `.k7` (`72cc6241f817`). La
marque `[b]` n'a pas gêné : le jeu se charge et se joue.

1. Ouvrir le `.k7` avec theodore, réglage `theodore_rom` = `TO7/70` (`Auto` choisit un TO8 qui reste bloqué
   sur le dessin du château).
2. Appuyer sur **Start** à la manette : le core lance la cassette.
3. À « Laissez le magneto en position lecture », attendre une dizaine de secondes puis appuyer sur **Espace** (un
   appui trop tôt est perdu : recommencer).
4. Le titre arrive en quelques secondes. Espace pour passer le titre, l'histoire puis l'écran des commandes.
5. Après « Chargement en cours », choisir **1** (entrer dans le château). Compter environ une minute en tout.
6. Jouer au clavier, en **maintenant** les touches : flèches pour marcher, Espace pour s'arrêter, I pour
   l'inventaire, A s'accroupir, S et D sauter, O ouvrir, P prendre. Des appuis très brefs (0,16 s) sont ignorés.
   La manette n'agit pas sur le personnage.

Vu : personnage qui marche à droite puis à gauche, inventaire affiché, mort et écran « Veux-tu rejouer ? ».
Son émis. Fichier non modifié (protection en écriture de cassette active par défaut). États sauvegardés.
Vitesse : médiane 0,32 ms, p95 0,53 ms. Images `captures86/theodore-aigle-*.png`.

### ZX Spectrum : Saboteur (fuse) : jouable en 48K

Fichier `Saboteur.tzx.zip` (sha256 `9da9c4c34e13`), copie de la face 1 (`87fa5d6dd6aa`). Réglages par défaut :
Spectrum 48K, chargement automatique et rapide (aucun `LOAD ""` à taper).

1. Ouvrir la face 1 avec fuse et attendre quelques secondes : écran « £100 REWARD ».
2. **Espace** : tableau des scores, puis menu (J, K, P, R, S).
3. Taper **P** (manette « Protek », touches curseur), puis **S** (commencer).
4. Niveau de difficulté : taper **1**.
5. Le bateau arrive, puis le ninja nage. Au clavier : **5** gauche, **8** droite, **7** haut, **6** bas,
   **0** tir. Maintenir les touches.
6. Manette : elle n'agit que si le type de manette du port 1 est « Cursor Joystick » (257). Sans ce choix, le core
   n'associe aucune touche à la manette. Que l'interface d'emu-rust propose ce choix pour fuse n'a pas été vérifié.

Vu : le ninja nage vers la droite, grimpe, lance son étoile et perd de l'énergie. Son émis, fichier non modifié,
états sauvegardés. Vitesse : médiane 0,17 à 0,20 ms, p95 0,27 à 0,34 ms. La face 2 n'a pas été essayée.
Images `captures86/fuse-saboteur-*.png`.

### CD-i : Astérix, Le Défi de César (same_cdi) : joue avec le BIOS `cdimono1`

BIOS `cdimono1.zip` (sha256 `315306e1cbb2`) dans `system/same_cdi/bios/`, disque en copie (`.bin` `01459434a547`,
`.cue` `8f5d87ee80ae`). Aucun réglage changé (ni région ni modèle demandés ; `same_cdi_video_standard` : pal).

- Sans contenu : refusé (`supports_no_game=false`). Le `.zip` du jeu est refusé : il faut le `.cue` extrait.
- Le BIOS affiche le lecteur Philips. Le jeu ne part pas seul : appuyer sur le bouton de la manette (B du
  libretro) sur « PLAY CD-I ». Croix : pointeur déplacé (vu avant et après).
- Logos, longue introduction (environ 2 min 30 sans la passer), puis menu JOUER / REJOUER / RÈGLE / FIN ;
  la surbrillance de JOUER disparaît quand on pousse la croix.
- Image 768 x 280, 50 images/s annoncées (jeu européen), son 48 kHz émis.
- Vitesse, machine chargée (charge 8 à 11) : libre médiane 7,96 ms, p95 13,76, p99 28, pire 211, 74 images sur
  3600 au-delà de 20 ms ; cadencé médiane 9,57, p95 26,27, p99 55, 320 au-delà. À remesurer machine au repos.
- États : sérialisation et relecture acceptées (5,6 Mo), reprise en jeu non vérifiée à l'image.
- Fichiers du jeu inchangés (SHA-256). Écritures dans `save/same_cdi/` (`cfg/`, `nvram/<jeu>/`).
- Non prouvé : une partie jouée (le bouton B sur JOUER n'a rien lancé à l'essai), la souris (`same_cdi_mouse_enable`, désactivée par défaut).

Étiquette : justifiée pour « BIOS et un disque en `.cue` », avec la réserve de vitesse.

### ZX81 : trois jeux de la collection fournie (81) : jouables, clavier à brancher

Copies de trois `.p` : 3D Monster Maze (`706210ad45c5`), Mazogs (`3cd6c08cf203`), Galaxians (`1e7b4dd16008`).
Fichiers inchangés après essai. Aucun BIOS, aucune option changée (16 Ko d'office, `81_highres` auto).

- **Réglage nécessaire** : le clavier n'est lu que si le **port 2** reçoit le périphérique « Sinclair Keyboard »
  (259). Sans ce choix le core ne lit que les manettes. Un jeu s'arrête alors sur `0/0` (Monster Maze,
  Galaxians) : taper **R** puis **Entrée** (RUN).
- Monster Maze : une lettre (pas Espace, qui interrompt), attendre, **C** (CONT), patienter environ une minute
  (labyrinthe) ; vue 3D, **7** avancer, **5** et **8** tourner.
- Galaxians : **6** gauche, **7** droite, **0** tir. Vaisseau vu déplacé.
- Mazogs : attendre le titre, une lettre, **1** (essai), attendre le plan, **L** ou **R**.
- Son : `81_sound` vaut `none` par défaut. Vitesse (Galaxians) : médiane 1,03 ms, p95 1,77. États acceptés.

Point pour l'agent de développement : emu-rust ne règle un périphérique de port que par le mode de manette
(`crates/emu-ui/src/pad_mode.rs:44-52`, même identifiant sur les deux ports, numérique ou DualShock). Rien ne
permet de mettre 259 sur le seul port 2 ; le ZX81 sans clavier n'est pas jouable au clavier.

### NEC PC-88 (quasi88) : BASIC jouable, Zeliard bloqué faute de ROM d'un modèle plus récent

ROM de `pc8801.zip` en copie dans `system/quasi88/`. La source du core confirme deux autres noms acceptés :
`n80.rom` = `n88n.rom`, `kanji1.rom` = `n88knj1.rom` (et `disk.rom`, `n88_0.rom` tels quels).

| Mode (`q88_basic_mode`) | Sans contenu | Zeliard disque 1 |
|---|---|---|
| `N` | N-BASIC 1.2, `print 5` répond 5 | écran noir, « SET V2 MODE ! » non affiché |
| `N88 V1S`, `N88 V1H` | N-88 BASIC 1.0 (1981), clavier répond | « SET V2 MODE ! » |
| `N88 V2` (défaut) | écran noir | écran noir (deux versions du disque 1) |

- Cause : les ROM fournies sont celles du premier PC-8801 (BASIC 1.0 de 1981). Zeliard exige le mode V2,
  c'est-à-dire un PC-8801mkII SR ou plus récent. Ni la copie ni l'option du core ne sont en cause à ce stade.
- **Il manque** : un jeu de ROM SR ou ultérieur (`n88.rom`, `n88_0.rom`, `n88_1.rom`, `n88_2.rom`, `n88_3.rom`,
  avec `disk.rom` et `n88n.rom`) ; le `.info` ne publie pas d'empreintes. Et la **disquette 4** du jeu.
- Le mode par défaut du core (V2) donne un écran noir avec ce jeu de ROM : pour le BASIC, choisir V1S ou V1H.
- Disquettes inchangées. Non prouvé : tout jeu, la souris, les états, la vitesse, l'écriture sur disquette
  (`q88_save_to_disk_image` désactivée par défaut). Images `captures86/quasi88-*.png`.

Étiquette : non justifiée pour des jeux ; justifiée au mieux pour « BASIC en V1 ».

### Sharp X1 (x1) : la machine démarre, la cassette est impossible

`iplrom.x1` et `iplrom.x1t` du pack, empreintes identiques au `.info`, dans `system/xmil/IPLROM.X1` et
`IPLROM.X1T`. Jeu fourni : `Super Mario Bros. Special.tap` (copie, `52237be69110`, inchangée).

- L'écran de démarrage s'affiche ; le clavier répond (**F** donne « Drive No? »). **C** (CMT) reste sans effet,
  même après 24 000 images.
- **Cause : le core n'émule pas la cassette.** Dans la source `libretro/xmil-libretro`, `io/cmt.c` a
  `cmt_read` qui rend toujours 0, les appels sont en commentaire dans `io/ppi.c`, et `libretro.c:365` n'annonce
  pas `.tap`. Le `.info` annonce `tap` à tort. Ni la copie, ni la conversion « auto converted », ni un réglage.
- Sans contenu : refusé (`supports_no_game=false`).
- Non prouvé : disquette, jeu, son, manette. Étiquette : non justifiée. Il faudrait un jeu en `.2d` ou `.d88`.

### FM Towns (geartowns) : 4D Sports Boxing : jouable

`fmtowns.zip` de l'utilisateur tel quel dans `system/geartowns/` (quatre MD5 identiques au `.info`). Disque en
copie (`.bin` `caa63b1b86f9`, `.cue` `463d3e214277`), inchangé après essai.

- **Il faut la VFS libretro.** Sans elle le core répond « No FM Towns firmware found » même avec les bons
  fichiers. Dans emu-rust, la définition du core doit porter `vfs = true` (`CorePreferences::provides_vfs`).
- Sans contenu : écran « FM TOWNS », « insérer le système ». Avec le `.cue` : démarre seul, aucun réglage.
- **Le `.zip` du disque est refusé** par le core (« zipped CD-ROM images are not supported »). Il annonce
  `zip` et `block_extract`, donc emu-rust le lui passerait tel quel (`emu-runtime/src/content.rs:92`) : à
  extraire à la main ou à convertir en CHD.
- Le `.cue` nomme `.BIN` pour un fichier `.bin` : sans effet ici ; la source du core cherche aussi sans tenir
  compte de la casse (`FindPathIgnoringCase`). Non essayé sous Linux ni côté bibliothèque d'emu-rust.
- Souris : nécessaire. Au lancement, « CREATE USER DISK? » : **NO!**, puis « SELECT DRIVE » : l'icône **Q**
  (le CD). Titre, menu (EXHIBITION, THE GYM, DEMO...), combat affiché.
- Manette : Start agit sur la boîte de dialogue. Clavier : aucune réaction prouvée.
- **Musique du CD prouvée** : son avec `geartowns_cdda_volume` à 100, presque rien à 0.
- Vitesse : libre médiane 2,34 ms, p95 3,52, rien au-delà ; cadencé médiane 2,88, p95 6,95, 41 images sur 3600
  au-delà (machine chargée). États acceptés (2,9 Mo). Écriture : `save/model1_2.geartowns.cmos`.
- Images `captures86/geartowns-*.png`.

Étiquette : justifiée (CD en `.cue`, souris), sous réserve de `vfs = true`. Non prouvé : disquette, disquette et
CD ensemble, clavier, un combat joué.

### PC-88, suite : Hydlide (1984) : jouable avec les mêmes ROM

Copie de `Hydlide (1984)(T&E Soft).d88` (`67cfeb40d547`), inchangée. Cinq variantes non essayées (inutile).

1. Régler d'avance `q88_basic_mode` sur **N88 V1S** (ou V1H). Le défaut V2 n'est pas à garder avec ces ROM.
2. Le jeu démarre seul (quelques secondes d'écran noir), puis histoire, puis aide des touches.
3. **Entrée** deux fois (ou à la manette Start puis A).
4. Bouger : pavé numérique **8 4 6 2** ou la croix de la manette, les deux vus. **Espace** : attaque.

Son émis. États acceptés. Vitesse : médiane 0,64 ms, p95 1,98, p99 5,27, 3 images sur 3600 au-delà. Un
`save/<nom>.srm` est écrit, la disquette n'est pas modifiée. Sans action, le personnage resté dehors finit par
revenir à l'écran d'histoire (vu avec et sans reprise d'état).

Étiquette : justifiée pour les jeux V1 en `.d88`, avec le réglage `N88 V1S` à poser d'avance ; non justifiée pour
les jeux V2 (Zeliard). Ceci remplace le « non justifiée pour des jeux » ci-dessus.

### BBC Micro (b2) : Elite : jouable en Master 128

Copies des deux `.ssd` (`268da840da7c` = h4, `92a86bca8906` = h5). Le core contient ses ROM : rien à ajouter.

- **h5 avec `b2_model` = `Master 128 (MOS 3.20)`** : démarre seul (`b2_autoboot` vrai, pas de SHIFT+BREAK).
  En modèle B, h5 répond « Master 128 hardware not present ».
- h4 : écran noir en modèle B, « Disc fault 0C » en Master : copie inutilisable ici.
- « Load New Commander (Y/N)? » : **N**, puis **F10** (le f0 du BBC, lancement). Vol : **S** piquer, virgule
  roulis, Espace accélérer, **A** tirer. Image en deux modes bien affichée.
- Le clavier passe par le rappel clavier libretro. Manette : interrogée, non prouvée. Son émis.
- `savestate = false` au `.info` ; vitesse non mesurée. Sauvegarde du commandant sur disquette non prouvée.
- Ajout dans emu-rust : pas de champ `database` au `.info` et absent de `libretro_ids.toml` ; que l'ajout le
  propose n'a pas été vérifié dans le code.

Étiquette : justifiée en Master 128 ; réserve sur l'ajout du core. Images `captures86/b2-elite-*.png`.

### VIC-20 (vice_xvic) : Radar Rat Race : jouable

Fichier de cartouche brute (chargement `$A000`, sha256 `e4bb8a28a60d`), copie. **Aucun renommage nécessaire** :
`.crt` tel quel, `.prg` et `.a0` donnent le même démarrage. Aucune ROM ajoutée, aucune extension mémoire à régler
(`vice_vic20_memory_expansions` : none).

- Écran d'instructions, puis **F1** (clavier, rappel libretro) : la partie démarre. Croix de la manette : le rat
  se déplace (le décor défile). Son émis.
- États acceptés (1,1 Mo). Vitesse : médiane 0,75 ms, p95 1,84, 2 images sur 3600 au-delà. Fichier inchangé.
- Non prouvé : démarrer la partie sans clavier.

Étiquette : justifiée.

### Commodore 128 (vice_x128) : Kickstart 128 : jouable, un réglage de clavier à changer

Copie du `.d64` (`bde321e31f4a`), inchangée. Aucune ROM ajoutée (seules des ROM JiffyDOS facultatives).

- **Mode 128 prouvé** sans contenu : « COMMODORE BASIC V7.0 122365 BYTES FREE », `print 7` répond. En 40 colonnes
  par défaut ; en 80 colonnes avec `vice_c128_video_output` = VDC (image 856 x 288). Mode C64 : option
  `vice_c128_go64` (non essayée).
- Le jeu se charge seul (`vice_autostart`), image d'accueil puis menu.
- **Réglage : `vice_keyboard_keymap` = `symbolic`.** Avec le défaut (positional), la touche F7, qui lance la
  course, bascule l'affichage sur la sortie 80 colonnes (écran noir). En symbolic : F7, puis une lettre et Entrée.
- Course : manette (port 2 d'office), droite accélère, haut lève la roue ; deux motos vues avancer. Son émis.
- États acceptés (427 Ko). Vitesse : médiane 3,12 ms, p95 7,34, 26 images sur 3600 au-delà (machine chargée).
- Non prouvé : écriture sur disquette, passage 40/80 en cours de partie.

Étiquette : justifiée, avec le réglage de clavier à poser d'avance.

### PC-98, complément avec la police et le BIOS du pack

Fichiers de `pc-9800-series/` en copie dans `system/np2kai/`. Le texte japonais d'ADV98 s'affiche (menu, dialogue,
menu système) et les **états sauvegardés fonctionnent** (sérialisés, relus, le jeu répond encore à Échap) ; le
refus noté plus haut valait sans ces fichiers. Fichier fautif non isolé (BIOS ou police). Image
`captures86/np2kai-adv98-police.png`.

### MSX2, complément avec les BIOS du pack : fMSX et la disquette

`MSX2.ROM`, `MSX2EXT.ROM`, `DISK.ROM` (MD5 identiques au `.info`), `fmsx_mode` = MSX2.

- MSX BASIC 2.1 et Disk BASIC 1.0 ; la cartouche NOBORUNOCA tourne aussi (l'écran noir venait de C-BIOS).
- Disquette vierge de 720 Ko faite par l'essai : `save"qa.bas"`, `files`, `load`, `run` réussissent.
- **Piège** : avec le défaut `fmsx_flush_disk` = `Never`, rien n'est écrit dans le fichier, et la sauvegarde est
  perdue à la fermeture (« File not found » au lancement suivant). Avec `Immediate`, le `.dsk` est modifié et
  le fichier est relu au lancement suivant. **À poser d'avance** pour que l'utilisateur garde ses sauvegardes.
- Non refait : disquette sous blueMSX.

## Retour en 8.5.0 (22:12, OVH)

- Code du tag `v8.5.0` ; définition et export écrits par la 8.6 (`7abd8a1`), dossiers temporaires, écrans sans fenêtre.
- Format 4 posé dans le dossier de la 8.5 : « Systèmes en erreur », `zzcomp.toml : format 4 is newer than this version`.
- L'autre machine ajoutée est chargée ; dossier des définitions identique à l'octet près après deux ouvertures.
- Import de l'export (enveloppe 2) : « Ce fichier vient d'une version plus récente d'emu-rust. Mettez emu-rust à
  jour, puis réessayez. » ; rien d'écrit dans le dossier de données.

## Essais du #37 avec les vrais cores (27 au 28 décembre, fini à 00:22)

Commit essayé : `c16b4a7` pour les essais à la main, `cfa65c7` pour les tests automatiques (la branche est depuis à `9689e3a`, non réessayé). Cores du buildbot libretro
du jour (Linux x86_64 sur OVH, macOS x86_64 sur le Mac quand il faut une ROM de l'utilisateur, sans fenêtre ni son).
Tous les programmes d'OVH sont libres ou fabriqués pour l'essai. Les ROM de l'utilisateur sont restées sur le Mac.

Tests : `crates/emu-runtime/tests/added_machines_real.rs` (`#[ignore]`), 15 réussis et 2 en échec (défauts 1 et 2).
`minivmac_real.rs` : 2 réussis. Le core `applewin` du buildbot demande GLIBCXX 3.4.32 : sur OVH, le binaire de test
est lancé avec le chargeur de `/snap/core24`.

### Résultat par machine

| Machine (core) | Touche tapée reçue | Port, souris | Options des données | Sans jeu |
|---|---|---|---|---|
| ZX Spectrum (`fuse`) | OK | manette Cursor port 1, clavier gardé : OK | annoncées | OK |
| Atari 8 bits (`atari800`) | OK, Shift droit seul | souris annoncée | annoncées | OK (écran AltirraOS) |
| Thomson (`theodore`) | OK | sans objet | annoncées | OK |
| Apple II (`applewin`) | OK | sans objet | annoncées | OK (« Apple //e ») |
| ZX81 (`81`) | OK par le port 2, rien sans lui | port 2 = 259 : OK | annoncées | refusé par le core |
| PC-88 (`quasi88`) | OK (N88 V1S) | sans objet | annoncées | OK (ROM de l'utilisateur) |
| MSX2 et MSX (`fmsx`) | OK avec le port 1 sur « Keyboard », rien sans | port 1 = 3 : OK | annoncées | non proposé |
| MSX2 (`bluemsx`) | non vérifié (dossiers `Machines` absents) | non vérifié | annoncées | non vérifié |
| Spectravideo (`bluemsx`) | non vérifié (ROM SVI absentes) | non vérifié | annoncées | non vérifié |
| PC-98 (`np2kai`) | OK (N88-BASIC(86), `bios.rom` de l'utilisateur) | souris annoncée | aucune | non proposé |
| FM Towns (`geartowns`) | non vérifié (rien ne s'affiche sans système) | souris annoncée, pointeur non vérifié | aucune | écran TOWNS |
| VIC-20 (`vice_xvic`) | OK | sans objet | aucune | OK |
| Commodore 128 (`vice_x128`) | OK, ponctuation juste en `symbolic` | sans objet | annoncées | OK |
| BBC Micro (`b2`) | OK | sans objet | annoncées | OK |
| CD-i (`same_cdi`) | pas de clavier | non vérifié | aucune | refusé par le core |
| X68000 (`px68k`) | non refait | non refait (souris prouvée au #36) | annoncées | écran d'erreur |
| Macintosh (`minivmac`) | non essayé ici | non essayé ici | aucune | non essayé ici |

### Sauvegardes et cassettes

| Essai | Résultat |
|---|---|
| Thomson : `SAVE` sur la copie, relu au lancement suivant ; original intact ; sans la levée, rien n'est écrit | OK |
| PC-88 : écriture avec `q88_save_to_disk_image` ; sans l'option, copie inchangée | OK |
| MSX2 (`fmsx`) : `save"qa"`, `files`, relu au lancement suivant sur la copie | OK |
| Apple II : secteur écrit, retrouvé au lancement suivant, original intact | OK, mais défaut 1 |
| Cassette ZX Spectrum (`.tap` fabriqué) démarre sans rien taper | OK |
| Cassette Thomson (Mabool, CC0) : démarre seule avec `theodore_rom = MO5` ; reste au menu en Auto et TO7/70 | partiel |
| Cassette Atari (`.cas` fabriqué) avec la ROM `ATARIXL.ROM` de l'utilisateur | OK |
| Cassette Atari sans ROM, réglages des données | KO (défaut 2) |

### ZX81

- Le clavier agit par le port 2 (`ports = [{ port = 1, device = 259 }]`) ; sans ce réglage, la touche est ignorée.
- `81_sound = auto` vaut la carte **Quicksilva** : un programme Quicksilva fait du son, un programme Zon X-81 reste
  muet (il faut « Zon X-81 »). `none` est muet. Ce n'est pas une détection automatique pour un programme inconnu.
- Avis : la machine mérite « Pré-testé automatiquement » (clavier par le port 2 vert dans les tests). Les données
  n'ont pas encore `pretested` sur cette entrée.

### Défauts

1. **`applewin` écrit dans sa propre copie, hors de la copie de travail** (majeur). Avec
   `applewin_floppy_write_protect = disabled`, le core recopie la disquette en
   `saves/applewin/<nom>-<empreinte>.dsk` et n'écrit que là ; il la réutilise ensuite. La copie de `<nom>.disks/` ne
   change jamais. « Supprimer la copie de travail… » et la remise à zéro des disquettes ne suppriment donc pas la
   sauvegarde : au lancement suivant, l'ancienne revient (vu : secteur d'amorçage modifié à la main dans la copie du
   core, `.disks` supprimé, c'est la version modifiée qui démarre). Source : AppleWin `27fb3fb`,
   `source/frontends/libretro/diskcontrol.cpp`, `copyToSaveFolder`. Code concerné :
   `crates/emu-runtime/src/media/copies.rs`, `reset_work_dir` et `delete_work_folder` (agent runtime).
   Test : `deleting_the_working_copy_removes_the_apple_ii_save`.
2. **Cassette Atari sans ROM système** (mineur). Avec l'AltirraOS intégré et `atari800_sioaccel = enabled` (défaut),
   une cassette à amorce finit sur l'écran du BASIC ; avec `disabled`, ou avec `ATARIXL.ROM`, elle démarre.
   Le commentaire de `crates/emu-assets/data/cores.toml` (« nothing to set ») est faux dans ce cas
   (agent library-assets). Essayé avec une cassette fabriquée seulement.
   Test : `an_atari_cassette_starts_without_typing_with_the_settings_of_the_data`.

### Non prouvé

- `bluemsx` (les deux machines), disquette sous `np2kai`, clavier et pointeur de la FM Towns, capture de la souris à
  l'écran (interface), son entendu, états du CD-i, clavier virtuel à l'écran.

## Essais du #38 (X68000) et du #39 (Macintosh), fini le 28 décembre à 01:52

Commit essayé : `c41b676` (la branche est depuis à `36bb4fb`, non réessayé). Sur le Mac de 2015 : cores `px68k` et
`minivmac` du buildbot (macOS x86_64), compilation `release`, sans fenêtre, avec les fichiers de l'utilisateur en
copie. Les originaux ont la même empreinte avant et après. Sur OVH (`ovh-other`) : tests automatiques seulement, sans
fichier de l'utilisateur. Les empreintes MD5 de `iplrom.dat`, `cgrom.dat` et `MacII.ROM` sont celles attendues.

Tests à vrais cores sur OVH : `added_machines_real` 18 réussis (défauts 1 et 2 du #37 compris, corrigés), `minivmac_real`
2 réussis, `two_drives` 15 réussis, 114 tests d'interface choisis réussis. Aucun nouveau défaut.

### X68000 (`px68k`)

| Essai | Résultat |
|---|---|
| Final Fight : les deux disquettes dans les deux lecteurs au démarrage | OK |
| Final Fight : image, son, manette (titre, choix du joueur, début du niveau) | OK ; titre après environ 2 min de machine |
| Touche tapée reçue (disquette fabriquée) | OK |
| Disquette suivante dans le second lecteur ; celle de l'autre lecteur refusée | OK (trois disquettes fabriquées) |
| Écriture sur les deux copies, relue et augmentée au lancement suivant ; originaux intacts | OK |
| Un autre jeu lancé ensuite ne reprend pas les disquettes du premier | OK |
| Disque dur `.hdf` (fabriqué) : démarre, écrit sur la copie, gardé au lancement suivant, original intact | OK |
| État sauvegardé | pris en charge |
| Vitesse : médiane par image 0,5 à 1,1 ms, 95e centile 1,3 ms (budget d'environ 16 à 18 ms) | OK |

Les disquettes et le disque dur fabriqués ont un secteur d'amorçage écrit pour l'essai : il appelle l'IOCS de la
machine (lecture, écriture, clavier, manette).

### Macintosh (`minivmac`)

| Essai | Résultat |
|---|---|
| Un seul disque sur le bureau (Prince of Persia 6.0.8 et SimCity 2000 Mac OS 7.5) | OK |
| Souris : mouvement, clic, double-clic, glisser, menu tenu ouvert | OK |
| Touche tapée (nom d'un dossier) et ⌘ (⌘O, ⌘N, ⌘S) | OK |
| Dossier créé, retrouvé au lancement suivant | OK |
| SimCity 2000 : ville neuve sauvegardée, retrouvée dans son dossier au lancement suivant | OK (non rouverte) |
| Prince of Persia : démarre, images et son | OK (partie non jouée) |
| Image d'origine jamais modifiée | OK |
| Aucun accès au dossier personnel avec les limites (`strace`, ROM fabriquée, Linux) | OK |
| État sauvegardé refusé (« core does not support save states ») | OK |
| Vitesse : médiane par image 1,6 à 2,2 ms, 95e centile 2,6 ms | OK |

Pour le dossier personnel : avec les limites, le core n'ouvre que le disque donné, lu pour faire la copie ; sans les
limites, il liste le dossier. La mesure n'est pas refaite sous macOS (`dtrace` impossible sans droits).

### blueMSX : la sauvegarde `.sav`

Sans aucun fichier fourni : un programme Z80 écrit pour l'essai tient lieu de BIOS et écrit un secteur de la disquette.
Le `.sav` est créé, repris au lancement suivant, l'original et la copie de travail restent intacts, et « Supprimer la
copie de travail… » (`delete_work_folder`) l'efface. Test : `deleting_the_working_copy_removes_the_bluemsx_save`.

### À voir dans la vraie fenêtre (guide de l'utilisateur)

Capture de la souris au premier clic et sa libération ; ⌘ du vrai clavier (macOS peut garder ⌘Q, ⌘H, ⌘W) ; claviers
virtuels ; F12, F10, Select et L non transmis ; fiche d'ajout et import des ROM ; refus sans `iplrom.dat` ou
`cgrom.dat` ; avertissement sans `MacII.ROM` ; « États non pris en charge » ; son entendu et fluidité réelle.
