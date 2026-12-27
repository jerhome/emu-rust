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

### CD-i : le core se charge seulement

- `supports_no_game=false` ; un `.iso` ou `.cue` factice est refusé faute de BIOS.
- Fichier attendu : `system/same_cdi/bios/cdimono1.zip`, contenant `cdi200.rom`,
  `zx405037p__cdi_servo_2.1__b43t__llek9215.mc68hc705c8a_withtestrom.7201` et
  `zx405042p__cdi_slave_2.0__b43t__zzmk9213.mc68hc705c8a_withtestrom.7206` (`vmpega.rom` facultatif).
- Empreinte : le `.info` de same_cdi n'en publie pas. Ceux d'OpenCDI et de zcdi donnent pour `cdi200.rom` le MD5
  `2969341396aa61e0143dc2351aaa6ef6`.
- Autres cores : `opencdi` et `zcdi` ont un `.info` mais aucune version trouvée sur le buildbot pour macOS
  x86_64 ; `cdi2015` n'existe que pour Linux et Windows. Sur macOS il ne reste que same_cdi.
- Non prouvé : tout le reste (image, son, manette, sauvegardes).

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
