# Changelog

Format : [Keep a Changelog](https://keepachangelog.com/fr/1.1.0/). Versionnage : [SemVer](https://semver.org/lang/fr/).

## [8.6.1] - non publiée

### Ajouté

- **Images des états sauvegardés** (#42), pour toutes les machines : le menu en jeu montre une petite image du jeu pour
  l'emplacement choisi, à côté de sa date. Elle est aussi dans la question « Charger cet état ? ».
- **« Remplacer cet état ? »** : « Sauvegarder l'état », dans le menu, demande avant de remplacer un état, avec son image
  et « Non » par défaut. F2 et la manette sauvegardent toujours sans question.

### Modifié

- **Menu en jeu** : il défile quand la fenêtre est petite.

### À savoir en venant de la 8.6.0

- Les anciens états se chargent comme avant, sans image. Un état fait par la 8.6.1 se charge aussi en 8.6.0.

### Corrigé

- **Menu en jeu et ses pages** (options du core, touches, disquettes) : dans une petite fenêtre, la ligne choisie avec les
  flèches ou la manette pouvait sortir de l'écran. La page la suit maintenant.
- **« Ajouter un système non testé… »** : la page d'un core ne s'ouvre plus déjà défilée après celle d'un autre.

- **Docker, jeu dans le navigateur (noVNC) : clavier muet** : la souris marchait, mais aucune touche n'arrivait à
  emu-rust, ni dans la bibliothèque ni en jeu.
- **Docker, jeu dans le navigateur : redémarrage impossible** : après `docker stop` puis `docker start`, emu-rust
  s'arrêtait aussitôt. Les données n'étaient pas touchées.
- **Détails d'un core, longue liste de BIOS** (FinalBurn Neo par exemple) : la page défile enfin, à la souris, au
  clavier ou à la manette. « Ajouter un système non testé… » aussi, et les flèches répondent encore après l'import d'un
  BIOS.

## [8.6.0] - 2026-12-28

Le contenu des versions d'essai rc.1 et rc.2, avec une correction.

### Corrigé

- **Apple II sous Windows, jeu en plusieurs disquettes** : le jeu ne se lançait pas (« Le core n'a pas pu charger le
  jeu »). Le core ne comprend que les chemins écrits avec des « / » ; il les reçoit maintenant ainsi. Une sauvegarde
  faite sur la disquette avec une version d'essai est reprise au lancement.

### Modifié

- **Macintosh, Sharp X68000, Thomson et Apple II** portent le label « Pré-testé manuellement », après les essais sur Mac
  et sous Windows.

### À savoir en venant de la 8.6.0-rc.2

- Apple II sous Windows : un état sauvegardé avec une version d'essai est refusé. Les sauvegardes faites par le jeu
  sur sa disquette sont gardées.

### Limites connues

- Apple II sous Windows : pas vérifié avec un accent dans le nom du jeu ou du dossier.

## [8.6.0-rc.2] - 2026-12-28

Deux corrections après l'essai de la 8.6.0-rc.1 sur Mac (neuf étapes OK ; Windows pas encore essayé). Le reste ne change
pas.

### Corrigé

- **Core supprimé d'une machine ajoutée** : dans « Ajouter un système non testé… », « Choisir » restait grisé sans rien
  proposer. La ligne dit maintenant « déjà ajouté, core absent », avec un bouton « Installer le core ». La machine, ses
  jeux et ses réglages ne changent pas.
- **Icône de l'application sur Mac** : en petite taille, le Finder affichait des pixels au hasard sur un écran non Retina.

## [8.6.0-rc.1] - 2026-12-28

Ordinateurs ajoutés (#36, premier lot de la 8.6) : parmi les systèmes non testés, une machine peut être un ordinateur.
Clavier, souris et machines préréglées (#37), Sharp X68000 (#38) et Macintosh (#39). Pas encore essayée en vrai
(guide d'essai : `docs/guide-essai-8.6.md`).

### Ajouté

- **Ordinateurs ajoutés** : case « C'est un ordinateur (clavier, souris, disquettes) » à l'ajout d'un système et dans
  les Réglages. Quand emu-rust ne sait pas, il demande « Est-ce un ordinateur ou une console ? ». Le clavier sert au
  jeu, avec la touche hôte pour les raccourcis.
- **Clavier et souris** des ordinateurs ajoutés : toutes les touches vont à la machine, souris capturée au premier
  clic si le core s'en sert, mode de départ (joystick pour le ZX Spectrum, l'Atari 800 et le X68000, clavier pour les
  autres).
- **Claviers virtuels** du ZX Spectrum, de l'Atari 800, du Thomson et de l'Apple II ; leurs touches spéciales sont
  nommées dans l'aide.
- **Machines préréglées** : réglages posés sous les vôtres, choix du modèle en tête des options, protection en
  écriture levée sur la copie de travail (Thomson, Apple II).
- **Démarrage sans jeu** depuis le menu « Ordinateurs » : ZX Spectrum, Atari 800, Thomson, Apple II, VIC-20, Commodore
  128, BBC Micro et PC-88, s'ils sont ajoutés avec leur core installé.
- **Labels** « Pré-testé manuellement » et « Pré-testé automatiquement » dans la liste d'ajout et la fiche du core.
- **BBC Micro et Commodore 128** ajoutables. Le FM Towns devient une machine à CD.
- **Sharp X68000** : refus de lancer sans `keropi/iplrom.dat` et `keropi/cgrom.dat` (import vérifié), deux disquettes
  dans les deux lecteurs, clavier virtuel, démarrage en joystick ; F12 n'est pas transmise au core, dont le menu et le
  clavier internes ne sont pas proposés.
- **Macintosh** (Mini vMac) : souris, clavier virtuel (⌘, sans Option), disque choisi avant de lancer ; le core
  n'écrit que dans la copie de travail ; F10, Select et L ne sont pas transmis.
- **Copie de travail** : un jeu d'un ordinateur ajouté écrit sur une copie, reprise à la partie suivante.
- **Plusieurs disquettes** : une seule vignette, `.m3u` et archives compris ; changement par le menu « Disquettes… », ou
  choix au lancement (« Quel disque lancer ? ») si le core ne sait pas changer.
- **Réinitialiser ou supprimer la copie de travail** : « Réinitialiser les disquettes… » ou « Repartir du fichier
  d'origine… » en jeu, « Supprimer la copie de travail… » dans la fenêtre **Infos** du jeu.
- **Sauvegardes de l'Apple II et de blueMSX** : ces cores notent ce que le jeu écrit dans un fichier à eux. Celui de
  l'Apple II est repris dans la copie de travail, celui de blueMSX reste à part ; réinitialiser ou supprimer la copie
  de travail les efface aussi.
- **Disques Macintosh protégés** : le core ne lit et n'écrit que dans la copie de travail, ne parcourt plus votre
  dossier personnel, et les liens, les fichiers déjà ouverts et les chemins sont contrôlés.
- **Place libre contrôlée** avant de copier un jeu d'une machine ajoutée : s'il n'y en a pas assez, rien n'est écrit.

### Modifié

- **Un jeu d'une machine ajoutée ne modifie plus votre fichier.** Exceptions, lues à leur place : les CD, l'arcade et
  les moteurs de jeu (un avertissement le dit avant de lancer un moteur de jeu). Une cartouche joue sur une copie,
  retirée si le jeu n'y a rien écrit.
- Il en va de même pour un core non examiné choisi pour une machine officielle, et pour la ligne de commande.
- La définition d'un ordinateur a un format à part : une 8.5 la refuse et ne perd rien. Les autres machines gardent
  leur format.
- **Toutes les machines**, officielles comprises, refusent désormais les fichiers `.cmd`, `.vfl`, `.yaml` et `.rvvm`,
  lancés seuls ou nommés dans une liste : ils désignent d'autres disques, que le core modifierait à leur place
  d'origine.
- Export et import d'un ordinateur. Une 8.5 dit que le fichier vient d'une version plus récente.
- Sur les ordinateurs officiels aussi, « Réinitialiser les disquettes… » est refusé si l'original d'une disquette
  ajoutée est introuvable (clé USB débranchée, par exemple).

### Corrigé

- Une machine ajoutée qui prenait la même extension qu'une machine officielle (`.dsk` par exemple) cassait le
  regroupement des disquettes officielles.

### À savoir en venant de la 8.5

- Un état fait en 8.5 avec une disquette d'une machine officielle, sous un core non examiné, ne se charge plus.
- Une cartouche ajoutée de plus de 2 Gio est refusée.
- Une machine à moteur de jeu déjà marquée « Ça marche chez moi » n'affiche pas le nouvel avertissement.

### Limites connues

- Un CD, un jeu d'arcade ou un moteur de jeu ajouté est lu en place : un core qui écrirait dedans le modifierait.
- Un jeu joué avec deux cores a deux copies, qui ne se voient pas.
- Les CD d'un ordinateur ajouté ne sont pas pris en charge (le FM Towns, lui, est une machine à CD).
- MSX et MSX2 : la manette n'est pas garantie, le clavier occupe sa place. Sans les fichiers système d'origine, seules
  les cartouches peuvent marcher.
- Thomson : le clavier virtuel est celui des TO. Avec un MO5 ou un MO6, certaines touches sont fausses.
- Apple II : avec Prince of Persia, l'écran et les touches Espace et Entrée marchent, mais nous n'avons pas réussi à
  déplacer le personnage.
- PC-88 : le réglage de départ convient aux ROM du premier modèle. Avec des ROM plus récentes, changez le modèle pour
  les jeux qui le demandent.
- BBC Micro : pas d'états sauvegardés.
- BBC Micro et Commodore 128 : les jaquettes peuvent manquer.
- FM Towns : seulement les jeux sur CD, pas de disquettes.
- Macintosh : pas de changement de disquette pendant la partie, pas d'essai avant le lancement, pas d'états
  sauvegardés, pas de touche Option ; SimCity 1.5 plante.
- X68000 : le menu « Disquettes » change le second lecteur (le premier après réglage d'une option du core) ; le core
  ne voit que les dix premières disquettes ; disque dur pas essayé.
- Apple II sous Windows, jeu en plusieurs disquettes : ce qui est écrit pourrait ne pas être retrouvé (lu dans le code
  du core, pas essayé).
- Atari 800 sans `ATARIXL.ROM` : une cassette ne démarre que si l'option « SIO Acceleration » est sur `disabled` ;
  elle se charge alors à la vitesse réelle.
- X68000 : Final Fight n'affiche son titre qu'après environ 2 minutes.
- Pas vérifié : MSX2 et Spectravideo avec blueMSX (hors sauvegarde), disquettes du PC-98, clavier et souris du FM
  Towns (détail : `docs/essais-ordinateurs-8.6.md`).
- Une archive avec un disque dur et des disquettes est prise pour un jeu à plusieurs disquettes.
- Les images copiées d'un jeu, disque dur compris, ne peuvent pas dépasser 2 Gio au total (512 Mio par image dans
  une archive).
- Sur un partage réseau sans verrous, « Supprimer la copie de travail… » est refusé, car emu-rust ne peut pas vérifier
  que le jeu est fermé. « Réinitialiser les disquettes… » reste possible en jeu.
- La première copie d'une grosse image peut figer la fenêtre un moment.
- Un core de cartouches qui cherche un fichier à côté du jeu ne le trouve plus.
- Un moteur de jeu dont le core n'a pas de fiche n'est pas reconnu comme tel.

## [8.5.0] - 2026-12-27

Arcade (#26, #33 à #35) : une machine « Arcade » parmi les systèmes non testés, avec FinalBurn Neo et MAME 2003-Plus.
Essayée sur Mac en 8.5.0-rc.1 avec Metal Slug 3, Street Fighter Alpha 2, OutRun et 1942 ; le code n'a pas changé depuis.
La base de la bibliothèque reste au schéma v8 (deux tables annexes, aucun accord à donner).

### Ajouté

- **Machine « Arcade »** : un seul dossier, `roms/arcade/`, sous-dossiers compris, archives `.zip` et `.7z` gardées
  telles quelles et lues à leur place. D'autres cores d'arcade peuvent la rejoindre, sans contrôle des fichiers.
- **Listes d'arcade** de FinalBurn Neo et MAME 2003-Plus, téléchargées dès l'ajout : titre des jeux, BIOS sans
  vignette, jaquette ou à défaut écran-titre.
- **Contrôle des fichiers** au scan, avec une marque sur la vignette : « BIOS absent », « jeu parent absent »,
  « autre version », « non pris en charge » (disque dur), « nom à corriger ». Le détail est donné avant le lancement,
  avec « Lancer quand même ».
- **Choix du core** d'après les fichiers, **Lancer avec…** (clic droit, touche `C`, fenêtre Infos) et
  « Retenir pour ce jeu ». Chaque core a ses sauvegardes.
- **Pièce et partie gratuite** : Select met une pièce, rappelé dans l'aide et sur l'écran des touches ; partie gratuite
  activée avec FinalBurn Neo quand emu-rust reconnaît ce réglage du jeu.
- **Sons à part** : « Ajouter les sons… » dans la fenêtre Infos.
- **Rangement** des jeux d'arcade vers `roms/arcade/`, BIOS et jeux parents compris, sans renommage ni écrasement.
- **Export et import** de la machine d'arcade.

### Modifié

- **Fenêtre d'un jeu** : elle ne dépasse plus l'écran au démarrage, sur toutes les machines. Un jeu qui y tenait garde
  sa taille.
- **Rotation demandée par un core** : appliquée, pour tous les cores. Les jeux à écran vertical s'affichent droits.
- Le manuel décrit l'arcade ; la liste des cores à ajouter ne les grise plus.
- La définition de la machine d'arcade a un format à part : une 8.4 la signale en erreur et laisse le fichier intact.

### Corrigé

- Après l'ajout d'une machine (à CD comprise), le scan attendu pouvait ne pas partir si un autre finissait au même
  instant.

### Limites connues

- **Pas essayé en vrai** : l'arcade sous Linux et Windows, l'ajout de sons, le rangement, l'export et l'import de la machine,
  les scores Neo Geo après une partie gratuite. Couvert par les tests automatiques, avec un core factice.
- **BIOS incomplet** ou trop ancien non signalé avec FinalBurn Neo.
- FinalBurn Neo se passe de certains fichiers, que sa liste ne distingue pas : la marque « autre version » est parfois
  en trop.
- **Partie gratuite** : quelques jeux écrivent ce réglage d'une façon ambiguë ; emu-rust n'y touche pas. D'autres, comme
  Street Fighter Alpha 2, ne l'ont pas : mettez une pièce.
- **Variantes rangées dans l'archive du jeu parent** : pas de vignette pour elles.
- Jeu déplacé à la main dont la date change : revu comme un nouveau jeu, favori et historique perdus.
- Rangement, puis scan, puis annulation : les fichiers reviennent, mais un jeu venu d'une autre machine reste classé
  « Arcade » (favori et historique gardés).
- Un jeu déjà rangé dans le dossier d'une autre machine n'est pas proposé au rangement vers l'arcade.
- **Jeux à disque dur** (CHD) : non pris en charge.
- **`.7z`** : ni contrôlé ni lu par MAME 2003-Plus.
- Bibliothèque ouverte par une 8.4 : les jeux d'arcade y sont masqués, rien n'est perdu.
- Pistolet, boule, molette et volant : ces jeux se lancent, sans garantie d'être jouables.
- **Accélérateur et frein sur R2 et L2** (OutRun avec FinalBurn Neo) : une manette sans ces boutons, comme celles de forme
  Super Nintendo, ne peut pas accélérer. « Remappage des boutons » ne propose pas l'arcade. Au clavier : `R` et `E`.

## [8.4.0] - 2026-12-26

Machines à CD ajoutées (#25) : les systèmes non testés peuvent être des machines à CD. Essayée sur Mac en 8.4.0-rc.1
avec un jeu PC Engine CD, un jeu Amiga CD32 et un jeu Neo Geo CD (guide d'essai : `docs/guide-essai-8.4.md`) ; les
corrections ci-dessous viennent de cet essai. La base de la bibliothèque reste au schéma v8 (aucune migration).

### Ajouté

- **Machines à CD** : « Ajouter un système non testé » propose les machines à CD dont le core tourne en rendu logiciel
  (PC Engine CD, Amiga CD32, Neo Geo CD…), au format `.cue`, `.chd` ou `.iso`, y compris dans un `.zip` ou un `.7z`.
- **Reconnaissance** par la base Redump, cherchée dès l'ajout : contenu de la piste de données d'un `.cue`, sinon le
  nom.
- **Plusieurs disques** : une seule vignette et des sauvegardes communes ; changement par le menu en jeu, ou choix du
  disque au lancement si le core ne sait pas changer.
- **BIOS absent** : avertissement avant le lancement, avec « Lancer quand même » et « Ne plus avertir ».
- **Amiga CD32 et CDTV** : le modèle est imposé au lancement, sauf réglage fait pour le jeu.
- **Export et import** d'une machine ajoutée (définition, touches, options des cores).

### Modifié

- Les machines déjà prises en charge ne sont plus proposées à l'ajout (liste, fiche et recherche).
- Une définition de machine à CD a un format à part : une 8.3 la signale en erreur et laisse le fichier intact.

### Corrigé depuis la 8.4.0-rc.1

- **Ajouter un système non testé** : la recherche trouve une machine d'après chaque mot tapé, dans n'importe quel ordre
  (« Amiga CD32 » ne donnait rien).
- **BIOS Neo Geo CD** : reconnus et vérifiés à l'import. Ceux qui ont été importés « non vérifiés » le deviennent sans nouvel
  import ; un mauvais fichier importé de cette façon est maintenant signalé avec une « empreinte inattendue ».
- **Journal** : il n'annonce plus le BIOS libre AROS pour un jeu CD32 lancé avec son vrai Kickstart.

### Limites connues

- **Export et import jamais essayés en vrai** : couverts par les tests automatiques seulement.
- **Pas essayés non plus** : un jeu en plusieurs CD, un `.chd`, et les sauvegardes faites dans les jeux des trois machines.
- **Neo Geo CD** : le core range les sauvegardes faites dans les jeux dans un seul fichier pour tous les jeux,
  `system/neocd/neocd.srm`, hors du dossier des sauvegardes.
- Un `rom.db` du core BlastEm d'une autre version est signalé avec une empreinte inattendue ; le jeu se lance quand même.
- **Saturn, PC-FX, CD-i et CDTV non essayés.**
- Une machine dont un seul système prend à la fois cartouches et CD reste à cartouches : ses CD sont ignorés.
- Un `.chd`, le plus souvent un `.iso`, et une piste de plus de 512 Mio ne sont reconnus que par leur nom.
- BIOS : un seul des fichiers présent suffit à ne pas avertir. Avec un seul des deux Kickstart du CD32, le jeu peut
  rester sur un écran noir ; avec le seul BIOS japonais d'une Saturn et un jeu européen, pas d'avertissement non plus.
- Plusieurs CD, chacun dans son archive : des jeux séparés, sans sauvegarde commune. Un `.m3u` qui ne liste que des
  archives n'apparaît pas dans la bibliothèque, et ces archives non plus.
- Disque 2 joué seul, puis disque 1 ajouté : le jeu repart avec une nouvelle sauvegarde, l'ancienne reste sur le disque
  dur. Un état fait sur un disque se charge aussi avec un autre.
- Export : un dossier écrit de façon incomplète dans une option (`Users/nom/x`) n'est pas reconnu et peut y figurer. Une
  coupure pendant l'export peut laisser un fichier vide, refusé à l'import.
- Quelques cores 3D ne disent pas dans leur fiche qu'ils demandent le rendu matériel (`play`, PlayStation 2) : ils
  peuvent s'ajouter, puis sont refusés plus tard.
- Un CD d'un format non accepté dans une archive est signalé sans le conseil de le convertir en `.chd`.
- `--core`, en ligne de commande, ignore les machines à CD ajoutées.
- Un système ajouté qui reprend à la main l'identifiant d'un système officiel, avec un dossier parent de `roms` du même
  nom, n'est pas protégé comme les autres.

## [8.3.0] - 2026-12-26

Confort au quotidien (#24) : jaquettes (#29) et écrans (#30). Reprend la 8.3.0-rc.1 du même jour, sans changement de
l'application : essai réel fait, dix étapes OK, 8.2 comprise (guide d'essai : `docs/guide-essai-8.3.md`). La base de la
bibliothèque reste au schéma v8 (aucune migration).

### Ajouté

- **Jaquettes, noms de secours** : un jeu sans jaquette sous son nom complet est cherché sans les langues, puis sans la
  révision, jamais sous une autre région.
- **Jaquette témoin** : après 8 absences de suite, emu-rust demande une jaquette dont l'existence est connue, pour
  savoir si les absences sont vraies ou si la source est en panne.
- **Onglets** : sept dans les Réglages (Jeux, Jaquettes, Manettes, Ordinateurs, Stockage, Systèmes non testés,
  Application), trois dans l'écran Cores (Cores, Core par système, BIOS). Le dernier onglet utilisé est retenu jusqu'à
  la fermeture.
- **Signaux** : « BIOS ⚠ 2 » quand des BIOS obligatoires manquent à des cores installés (ils sont listés en haut de
  l'onglet, avec « Importer… ») ; « Core par système ⚠ 1 » quand un core plus adapté à l'ordinateur est conseillé.
- **Volet du bas repliable** : une seule ligne, avec ce qui est en cours et un signal cliquable s'il y a quelque chose
  à voir (erreur, BIOS manquant, bascule en attente, fichiers non lus, manette non reconnue).
- **Infos sur un jeu** : titre, système, core utilisé, façon dont il a été reconnu, région, marque CD 32X et fichiers ;
  le texte se copie, et le dossier s'ouvre (sauf sous Docker).
- **Clavier et manette** : Ctrl+Tab et Ctrl+Maj+Tab ou L1 et R1 changent d'onglet, I ou Triangle ouvre Infos, V ou
  Carré replie le volet. Depuis la première rangée de jeux, Haut mène à la barre du haut.

### Modifié

- **Barre du haut** sur une ligne à 1280 px : les quatre machines à démarrer sans jeu sont dans le menu
  « Ordinateurs », et des libellés sont plus courts (« Récents », « Tri : récents », « Dossier des ROMs »).
- Les messages qui renvoient aux Réglages ou à l'écran Cores nomment l'onglet.
- Les jaquettes notées « absentes » avant la mise à jour sont recherchées une fois de plus. La condition sur trois
  systèmes avant de juger une source en panne disparaît.

### Corrigé

- L'avertissement « disquettes » ne s'affiche plus pour un jeu sur CD.
- Réglages : un mot de passe des jaquettes tapé mais non validé est gardé par « Enregistrer ».
- Écran Cores : « Oui, remplacer » un BIOS est accessible sans souris.
- Ouvrir un dossier ouvre toujours un dossier, jamais un programme voisin qui porte le même nom (`DOOM.EXE` à côté de
  `DOOM`). Sous macOS, un dossier qui peut être un paquet (`DOOM.app`) n'est pas lancé : son dossier parent est ouvert.
- Bibliothèque : Entrée, Espace et Échap n'agissent qu'une fois par pression, même maintenus.

### Limites connues

- À la manette, la colonne des systèmes et les boutons du pied de page ne s'atteignent pas depuis la grille.
- Quitter les Réglages perd un apprentissage de manette non enregistré.
- Un jeu en plusieurs CD `.bin`, `.img` ou `.ccd` avertit encore pour les disquettes.
- Quelques lignes techniques du Journal (préparation d'un jeu, disquettes) contiennent encore un chemin complet : à relire
  avant de le partager.

## [8.2.0] - 2026-12-26

Interface en français et en anglais (États-Unis) (#23). Pas d'essai réel avant la publication (décision de
l'utilisateur). La base de la bibliothèque reste au schéma v8 (aucune migration) : revenir à une 8.1 ne perd rien, et
la 8.1 ignore simplement le réglage de la langue.

### Ajouté

- **Interface en anglais** : tous les écrans, le menu en jeu, les messages, les libellés des BIOS et des touches, les
  fenêtres d'erreur du système. Pas d'autre langue prévue pour le moment.
- **Choix de la langue** en haut de l'assistant de premier lancement, dans Réglages > Application et par le bouton
  FR / EN du pied de page, même en jeu. Le changement est immédiat, et gardé au lancement suivant.
- **Première installation** : la langue suit celle du système (français si elle est inconnue). **Une installation
  existante reste en français.**
- **Manuel intégré en anglais** : « Aide » ouvre la même section dans les deux langues. `README.en.md`, et `README.txt`
  des archives dans les deux langues.
- **Cache d'extraction trop petit** pour les copies à garder : le conseil est affiché à l'écran, une fois, au lieu
  d'être seulement dans le Journal.
- **`[cores.preferred]` invalide** dans `config.toml` : l'écran Cores le dit.

### Modifié

- **Journal et terminal toujours en anglais**, quelle que soit la langue. Dans un message d'erreur, les phrases
  d'emu-rust et ses conseils sont traduits ; la cause donnée par le système, un core ou une archive reste en anglais.
- La langue de l'interface ne change ni les parties, ni les options des cores, ni la langue d'EmuTOS et des claviers
  émulés, qui suivent toujours le système.
- **Feuille de route** : l'arcade passe en 8.5, le clavier complet et la souris en 8.6.

### Corrigé

- **Réglages perdus après une bascule** (jeux d'un système non testé passés au système officiel) : un réglage changé
  pendant la bascule, ou un `config.toml` momentanément illisible, pouvait effacer les touches et le core reportés.
  `config.toml` est maintenant relu avant tout enregistrement ; tant qu'il est illisible, un jeu n'est pas lancé et une
  fenêtre le dit.
- Une réassignation de manette terminée pendant une bascule n'est plus perdue.
- **Chemins complets** retirés de messages et de lignes du Journal (disque plein, sauvegarde impossible, dossier
  illisible, core donné en ligne de commande) : ils pouvaient contenir le nom de l'utilisateur.
- Textes français qui citaient un bouton sous un autre nom que le sien.

### Limites connues

- À la manette, la grille de la bibliothèque ne permet pas d'atteindre les Réglages ni le bouton FR / EN : la langue se
  change dans l'assistant ou dans le menu en jeu (corrigé en 8.3).
- Un message déjà affiché n'est pas retraduit quand la langue change.
- Quelques lignes techniques du Journal (préparation d'un jeu, disquettes) contiennent encore un chemin complet : à relire
  avant de le partager.

## [8.1.1] - 2026-12-25

CD de console archivés (#22). Guide d'essai : `docs/guide-essai-8.1.1.md`. La base de la bibliothèque reste au schéma v8
(aucune migration) ; un scan fait ensuite par une 8.1.0 ou plus ancienne retire les CD archivés de la bibliothèque, avec
leurs favoris, leur historique de jeu et leurs jaquettes, sans toucher aux fichiers ni aux sauvegardes.

### Ajouté

- **CD Mega CD, PlayStation et 3DO dans un `.zip` ou un `.7z`** (`.cue` et ses pistes, `.iso`, `.chd`, `.pbp` pour la
  PlayStation) : reconnus au scan sans être extraits, par leur dossier ou par leur première piste. Un seul CD par
  archive, 2 Gio au plus. Les archives déjà présentes apparaissent au premier scan.
- **Extraction proposée au lancement**, avec la taille exacte, une barre de progression et « Annuler ». Le CD extrait est
  réutilisé la fois suivante. Il va dans le cache d'extraction, jamais dans `roms/`. En ligne de commande : extraction
  directe.
- **CD 32X et région** lus sur le CD extrait : picodrive et le bon BIOS sont choisis dès la première partie.
- **Réglages > Archives > « Supprimer les CD extraits »**, avec la place occupée et une confirmation. Le CD d'une partie
  en cours est gardé, comme un CD dont le dossier contient un fichier ajouté à la main.

### Modifié

- **Cache d'extraction** : il compte aussi les CD extraits. Les moins récemment utilisés sont supprimés au besoin, même
  si le jeu a une sauvegarde d'état : elle se recharge une fois le CD réextrait. Les disquettes gardent leur protection.
- **Rangement** : une archive à plusieurs CD, ou des pistes sans leur `.cue`, reste en place, car elle n'est pas jouable.

### Corrigé

- « Annuler » répond de nouveau à Entrée et à la manette pendant la préparation d'un `.7z`.
- **Bandeau « Fichiers d'origine » de la bibliothèque** : il ne demande plus que le fichier utile au jeu sélectionné,
  au lieu de tous ceux que le core connaît. Pour l'Amiga, c'est le Kickstart du modèle avec lequel le jeu sera lancé
  (options du jeu, réglages, nom du fichier) : un jeu A500 dont le Kickstart est présent n'affiche plus rien. Même
  règle pour la PlayStation et la 3DO, selon la région du jeu ; si elle est inconnue, un seul BIOS présent suffit (#21).

### Limites connues

- Pas de changement de disque en jeu pour des CD archivés : un jeu en plusieurs CD donne un jeu par archive.
- La marque 32X n'est pas cherchée dans un `.chd` : la mettre à la main (clic droit).
- Des pistes aux noms japonais, archivées sur un Mac, peuvent être déclarées absentes.

## [8.1.0] - 2026-12-25

Archives `.7z` comme les `.zip` (#14). Guide d'essai : `docs/guide-essai-8.1.md`. La base de la bibliothèque reste au
schéma v8 (aucune migration), mais un scan fait ensuite par une 8.0 retire les jeux en `.7z` de la bibliothèque, avec
leurs favoris, leur historique de jeu et leurs jaquettes ; les fichiers et les sauvegardes ne sont pas touchés.

### Ajouté

- **Jeux en `.7z`** (cartouches, disquettes, jeux DOS, systèmes non testés) : reconnus au scan avec leur nom et leur
  jaquette, sans décompresser l'archive quand son en-tête suffit, et regroupés par disquettes comme en `.zip`. Les
  `.7z` déjà présents sont reconnus au premier scan.
- **Lancement d'un `.7z`** : le jeu est extrait avant le démarrage de l'émulateur, avec une barre de progression et
  « Annuler » (dans le terminal en ligne de commande). Les disquettes gardent d'une partie à l'autre ce que le jeu y
  écrit, et ne sont pas réextraites au lancement suivant.
- **Jeux DOS en `.7z`** : si le core ne lit pas le `.7z`, l'archive est convertie une fois en `.zip` dans le cache,
  refaite seulement si elle change. Les sauvegardes du jeu ne sont pas dans cette copie.
- **Réglages > Archives .7z > « Cache d'extraction »** : place maximale des copies de disquettes et des jeux DOS tirés
  d'un `.7z` (2 000 Mo par défaut, 1 000 au minimum). Au-delà, les moins récemment utilisées sont supprimées puis
  refaites au besoin. Ne sont jamais supprimées : les disquettes modifiées, celles d'un jeu qui a une sauvegarde
  d'état, les copies faites par une version précédente ou tirées d'un `.zip`, et les copies en cours d'utilisation.
- **Rangement** d'un `.7z` comme d'un `.zip` : déplacé tel quel, avec la même annulation ; un `.7z` chiffré ou
  illisible reste en place.
- **« Vider le cache DOS »** supprime aussi les copies des jeux DOS tirés d'un `.7z`, refaites au besoin.
- **« Jouer quand même » / « Annuler »** quand emu-rust ne peut pas protéger la copie de travail des disquettes : ce
  que le jeu écrit sera alors perdu en quittant. Les disquettes déjà enregistrées sont gardées, mais pas utilisées
  pour cette partie.

### Modifié

- **Sauvegardes d'état des jeux à disquettes** (`.zip` compris) : le chargement est refusé, avec une explication, si
  les copies de travail ne sont plus celles de l'état : après « Réinitialiser les disquettes… », après un déplacement
  du dossier des sauvegardes, ou si ce dossier est ouvert par un autre chemin (lien).
- **États faits avant la 8.1** sur Amiga et Atari ST : leur chargement demande une confirmation (« Non » par défaut),
  car il peut faire écrire le jeu sur d'autres disquettes.
- **Disquettes Amiga et C64 en `.7z` lancées en ligne de commande** : emu-rust les extrait lui-même au lieu de passer
  l'archive au core, qui perdait les écritures en quittant.
- **CD dans une archive** (`.zip` ou `.7z`) : il est maintenant rangé. « Sûre » si la première piste est reconnue,
  « Suggérée » (décochée) si seul le nom de l'archive l'est, sinon « ambiguë ». Il reste refusé au lancement.
- Un fichier `.bin` seul dans une archive, que ni la base d'identification ni son en-tête ne reconnaissent, est
  « ambigu » au rangement : ce peut être une piste de CD ou un BIOS.

### Corrigé

- Une préparation de disquettes annulée ou interrompue ne laisse plus un dossier incomplet qui masquait la
  progression d'une autre copie du même jeu (`.zip` compris).
- « Réinitialiser les disquettes… » ne devine plus le dossier à effacer d'après le nom du jeu.
- « Oublier ses jeux et supprimer » ne prend plus une archive illisible (`.zip` ou `.7z`) pour un dossier sans jeu.
- Le nettoyage des dossiers temporaires de plus de 24 h ne touche plus celui d'une partie en cours (limite connue de
  la 8.0.1).
- Les erreurs de lancement et d'état n'écrivent plus de chemin complet au Journal.

### Limites connues

- **CD archivés** (`.zip` et `.7z`) : toujours refusés au lancement (extraction prévue en 8.1.1) ; en attendant,
  extrayez-les ou convertissez-les en `.chd`.
- Refusés ou non reconnus : archives chiffrées (aucun mot de passe n'est demandé), compressions zstd, lz4 ou brotli,
  archives de plus de 1 Gio ou de 4 096 fichiers (jeux DOS compris), archives demandant plus de 256 Mio
  de mémoire, et celles dont la liste des fichiers prend plus de 10 s à lire. Les volumes `.7z.001`, les `.rar` et les
  archives dans une archive ne sont pas lus.
- Un jeu déjà joué en `.zip` puis lancé en `.7z` devient « Jeu (2) » et démarre sans les sauvegardes du `.zip`, qui
  restent intactes.
- Après « Jouer quand même » : ni sauvegarde d'état (à enregistrer ou à charger), ni réinitialisation des disquettes.
  En ligne de commande, le jeu est refusé avec un renvoi à la bibliothèque.
- Cartouche Mega Drive `.bin` en `.7z` absente de la base d'identification : « ambiguë » au rangement (« Sûre » en
  `.zip`, grâce à son en-tête, que le rangement ne lit pas dans un `.7z`).
- Jeu DOS en `.7z` : la copie convertie occupe la place du jeu décompressé ; un jeu plus gros que tout le cache est
  refusé (augmentez « Cache d'extraction ») ; un `.7z` cité dans un `.m3u` ou ajouté depuis le menu du jeu n'est
  accepté que si le core lit le `.7z`.
- Le « Cache d'extraction » peut être dépassé par les copies qu'emu-rust ne supprime pas ; le Journal conseille alors
  de l'augmenter. La place libre sur le disque n'est pas vérifiée avant l'extraction : un disque plein donne un message.
- Ajouter une disquette en `.7z` en cours de partie fige la fenêtre le temps de l'extraction.
- Une cartouche Amstrad CPC `.cpr` dans une archive est lancée sans le modèle 6128+.
- L'archive est extraite à chaque lancement pour une cartouche ; pas d'essai à blanc pour un système non testé.
- Jeu à plusieurs disquettes (comportement antérieur à la 8.1) : la dernière disquette insérée est remise au lancement
  suivant. Si le jeu ne démarre pas (« FILE NOT FOUND » sur C64), remettez la première depuis le menu « Disquettes… »,
  quittez et relancez.

## [8.0.2] - 2026-12-21

Écran des touches d'un système personnalisé (#7, #11, #12).

### Modifié

- Écran des touches d'un système personnalisé : chaque ligne s'affiche « bouton — nom donné par le core »
  (par exemple « L — Option 1 » ou « Start — Pause » avec `handy`). Quand ce nom est identique au nom
  générique du bouton (sans tenir compte de la casse ni des espaces autour), il n'est pas répété :
  « A » au lieu de « A — A ».
- Les boutons nommés par le core sont listés d'abord ; les autres sont regroupés sous « Non utilisés par le core »,
  en gris. Tous restent réattribuables.
- Ligne du Journal « noms des boutons reçus du core : N » (ou « aucun »).
- Les systèmes officiels et la page Manettes sont inchangés.

### Ajouté

- Test manuel (`#[ignore]`) avec le vrai core `handy` et la ROM homebrew TreeJumper (téléchargée par
  `scripts/fetch-test-assets.sh`).

## [8.0.1] - 2026-12-20

Corrections issues de l'essai réel de la 8.0.0 (reprend la 8.0.1-rc.1 du 2026-12-02, validée le 2026-12-20).

### Corrigé

- Atari Lynx (core `handy`) : l'application ne plante plus au lancement d'un jeu depuis une archive `.zip`
  (constaté avec Lemmings).
- Les messages d'erreur n'affichent plus les chemins complets des fichiers.
- Le filtre de plate-forme est appliqué dès le clic, sans attendre.

### Modifié

- Pour un jeu lancé depuis un `.zip`, l'entrée est maintenant écrite sur disque, dans un dossier temporaire privé.
  Un dossier temporaire plein peut donc faire échouer le lancement d'un `.zip`.
- Les noms d'entrée trop longs sont raccourcis à 120 octets en gardant l'extension, au lieu d'être refusés.
- Pour un `.zip`, les fichiers voisins (MSU-1…) sont cherchés dans le dossier temporaire.

### Limites connues

- Les dossiers temporaires de lancement inutilisés depuis plus de 24 h sont supprimés au démarrage. Une instance
  restée ouverte plus de 24 h sur le même jeu peut donc perdre le sien si une seconde instance démarre ; sans effet
  pour les cores qui lisent le jeu une seule fois (`handy`).

## [8.0.0] - 2026-12-01

Systèmes non testés (reprend la 8.0.0-rc.1 du 2026-11-27, essayée sous Windows le 2026-12-01 : neuf étapes OK,
deux défauts non bloquants, voir « Problèmes connus »). Guide d'essai : `docs/guide-essai-8.0.md`. **Avant de lancer
cette version, copiez le dossier des données** : le schéma de la base passe en v8 et une version 7.x refuse
ensuite de l'ouvrir.

### Ajouté

- **Systèmes non testés** : ajoutez vous-même une machine que libretro propose mais qu'emu-rust n'a pas testée
  (écran Cores, après « Vérifier les mises à jour », « Ajouter un système non testé… »). La liste montre les
  émulateurs non expérimentaux (« Tout afficher » pour le reste) et se filtre par machine ; une machine déjà prise
  en charge n'est pas proposée. Les cores qui demandent le rendu matériel (prévu en 9.0), les disques seuls (8.4) et
  l'arcade (8.6) sont grisés avec la raison. La fiche d'un core donne ses machines, sa licence, les fichiers système
  qu'il annonce et ses avertissements. Un core qu'emu-rust n'a pas examiné demande une acceptation, une fois par
  core. L'application installe le core, lit ses réglages dans un processus à part, crée `roms/<identifiant>/`,
  scanne et indique où déposer les jeux. Rien n'est garanti pour ces systèmes ; l'étiquette « non testé » reste
  affichée.
- **Atari Lynx** : premier système prévu à l'essai réel de cette fonction (cores `handy`, puis `mednafen_lynx` ;
  BIOS `lynxboot.img` à fournir).
- **Essai à blanc** : au premier lancement d'un jeu non testé, après l'avertissement, « Essayer puis lancer » le
  fait tourner dans un processus à part (30 secondes au plus, annulable), sur une copie du jeu, puis lance la
  partie. Un jeu déjà essayé avec succès avec le même core ne l'est plus. « Ça marche chez moi » supprime
  l'avertissement et l'essai pour ce système et ce core (jamais l'acceptation du core). Un core qui plante pendant
  l'essai n'emporte pas l'application : la raison est dite, et « Changer de core » ouvre l'écran Cores.
- **Témoin de lancement** : si emu-rust s'arrête en pleine partie (plantage du core, arrêt forcé, coupure), le
  démarrage suivant le dit, avec le jeu et le core ; pour un système non testé, il conseille d'essayer un autre
  core.
- **Réglages > Systèmes non testés** : nom, extensions, cores (l'ordre compte), numéros ScreenScraper et IGDB,
  fichiers système à ne plus signaler, « Recalculer depuis le core » (relit les extensions), « Chercher la base
  d'identification » (au plus trois requêtes, import pour ce seul système ; aucune sans nom libretro de la machine),
  « Supprimer ». La définition supprimée n'est jamais effacée (dossier `systems/.retired/`) et les fichiers ne sont
  pas touchés : les jeux sont masqués, « Restaurer » les fait revenir, « Oublier ses jeux » les retire de la
  bibliothèque (jamais les fichiers). Une définition illisible est listée sous « Systèmes en erreur », ses jeux
  intacts.
- **Bascule vers un système officiel** : quand un système officiel a le même
  identifiant ou la même machine libretro qu'un système que vous avez ajouté, votre système reste actif (rien ne
  change en silence) et un bandeau propose la bascule, jamais automatique. Trois cas : **même identifiant et même
  machine**, bascule recommandée, sans déplacement de fichier, définitive ; **même machine sous un autre
  identifiant**, les jeux sont déplacés de `roms/<votre identifiant>/` vers `roms/<identifiant officiel>/` par le
  rangement (aperçu, accord, journal ; proposée seulement si aucun jeu n'est bloqué), et suivis (favoris,
  historique, jaquettes, sauvegardes) ; **même identifiant, machine peut-être différente**, emu-rust demande
  « est-ce la même machine ? » (« Non » garde votre système). Vos touches et votre core sont gardés ; les jeux que
  le système officiel ne reconnaît pas restent masqués jusqu'à « Oublier ses jeux ». La bascule avec déplacement
  s'annule par « Annuler la bascule… » (page du rangement) tant que vous ne rangez rien d'autre ; une bascule
  interrompue se termine au démarrage suivant, sans question. Aucun système officiel n'arrive avec la 8.0 : la bascule sert
  surtout aux versions suivantes.
- **Noms des boutons** : l'écran des touches en jeu d'un système non testé affiche le nom que le core donne à
  chaque bouton (« A — Tir »), gardé après un essai à blanc réussi ou une partie.
- Importer un BIOS pour un système non testé, d'après les fichiers que le core annonce (jamais téléchargés).

### Modifié

- **Schéma de la base v8** : la marque d'un scan en cours est gardée en base (la 8.0 n'écrit plus le fichier
  `.scanning` ; celui laissé par une 7.6 est encore lu). Une version 7.x refuse la base v8. Pour y revenir : fermez
  emu-rust et restaurez la copie du dossier des données faite avant la 8.0 (après une bascule, mettez aussi de côté
  le journal de bascule du dossier `rangement/`).
- Un jeu déplacé ou renommé à la main entre deux scans garde son favori, son historique et sa jaquette : le scan
  les reporte sur le jeu retrouvé au lieu de les perdre, si le rapprochement est sans ambiguïté (rien après un scan
  annulé ou interrompu).
- Les systèmes viennent maintenant d'un catalogue qui peut contenir vos définitions (256 au plus ; les suivantes
  sont ignorées, une seule ligne le dit).

### Corrigé

- Jaquettes : réinitialiser une jaquette (ou toutes) supprime vraiment l'enregistrement et le fichier en cache ; une
  réponse de chargement d'une recherche dépassée (après réinitialisation ou nouveau scan) n'écrase plus l'état courant.

### Problèmes connus

Trouvés à l'essai réel :

- **Corrigé en 8.0.1** : Atari Lynx (core `handy`) : l'application plante au lancement d'un jeu depuis une
  archive `.zip` (constaté avec Lemmings). Contournement : extraire le jeu et lancer le fichier extrait.
- **Prévu en 8.0.2** (pas encore corrigé) : les noms de boutons annoncés par le core ne sont pas affichés dans le
  menu des touches de `handy` : l'écran montre A, B, X, Y au lieu de B, A, Option 1 (L), Option 2 (R),
  Pause (Start) et Rotate screen (Select).

### Limites connues

- Un core qui demande le rendu matériel, même seulement en option, est refusé (« prévu en 9.0 ») ; si son jeu se
  charge mal pour une autre raison, le message est le même.
- Un jeu en plusieurs fichiers, dans un dossier, dans une archive (`.zip`, `.7z`) ou de plus de 256 Mio n'est pas
  essayé : seul l'avertissement s'affiche, à chaque lancement, jusqu'à « Ça marche chez moi ».
- Si la fenêtre se ferme pendant un essai à blanc, l'essai peut continuer jusqu'à 35 s en arrière-plan ; son dossier
  (`cache/dry-run/`) est supprimé au démarrage suivant.
- Supprimer un système ajouté dont l'identifiant est celui d'un système officiel : seul `roms/<identifiant>/` du
  dossier de jeux principal est vérifié avant d'oublier ses jeux ; les autres dossiers de jeux de la bibliothèque ne
  le sont pas.
- Dossier de données sur un volume FAT ou exFAT : à la fin d'une bascule, le fichier de définition est copié puis
  renommé ; un autre programme qui créerait au même instant un fichier du même nom dans `systems/` pourrait être
  écrasé (emu-rust lui-même ne le fait jamais).
- Une bascule ne s'annule que si c'est le dernier rangement. Après une annulation partielle, déplacez à la main les
  jeux restants vers `roms/<identifiant du système officiel>/`, puis scannez. Les jaquettes renommées par la
  bascule ne reviennent pas (elles se retéléchargent).
- L'annulation d'une bascule ne rend que le profil clavier du premier core du système : si vous aviez choisi
  « Garder vos touches », les attributions de la manette et les profils des autres cores du système officiel ne
  reviennent pas.
- Après « Oublier ses jeux » d'un système retiré par une bascule avec déplacement, l'annulation de la bascule
  restaure le système sans ses bases d'identification importées : relancez « Chercher la base d'identification ».
- « Effacer toutes les jaquettes » laisse sur le disque celles des jeux masqués (place perdue seulement).
- Rotation d'écran non gérée (jeux Lynx verticaux mal orientés) ; clavier complet des ordinateurs prévu en 8.5.
- Textes en français seulement ; l'anglais vient avec la 8.2.

## [7.6.0] - 2026-11-26

Rangement des ROMs (ADR 0023 §4, amendée pour la fusion). Guide d'essai : `docs/guide-essai-7.6.md`. Schéma de la
base inchangé (v7) ; aucune migration : le journal du rangement est un fichier (`rangement/` dans le dossier des
données).

### Ajouté

- **Réglages** : « Créer les dossiers des systèmes » (sous-dossiers vides de `roms/`, rien n'est déplacé) et
  « Ranger les ROMs… ».
- **Ranger les ROMs…** : analyse en tâche de fond du dossier `roms/` d'emu-rust, puis aperçu (jeux sûrs cochés,
  suggestions avec leur raison, système à choisir par jeu ou par extension, « Autre système… », jeux laissés en
  place avec la raison, BIOS connus signalés avec « Importer ce BIOS… ») ; rien n'est déplacé avant « Ranger ».
  Fichiers déplacés sans être renommés, écrasés ni supprimés ; favoris, sauvegardes, historique, jaquettes et marque
  CD 32X suivent les jeux.
- **Rapport** du rangement (jeux laissés en place, erreurs, sauvegardes non mises à jour), « Copier le rapport » ;
  les problèmes sont aussi écrits dans le Journal.
- **Annuler le dernier rangement…** avec confirmation ; une annulation n'est jamais arrêtée en route.
- **Reprise** au démarrage (et avant un lancement direct) d'un rangement interrompu par un arrêt brutal.
- Captures `--screen library-tidy`, `library-tidy-report` et `library-tidy-undo` ; section « Ranger les ROMs » du
  manuel.

### Modifié

- Le scan retrouve un jeu déplacé hors de l'application (même fichier) au lieu d'en créer un nouveau ; la marque
  CD 32X est conservée.
- Un scan annulé en cours ne fait perdre aucun favori, historique ni jaquette.
- **Marqueur « scan en cours »** : le scan écrit un marqueur au début et le retire à sa fin normale. S'il en trouve
  un (arrêt brutal pendant le scan précédent), il ne retire aucun jeu de la bibliothèque et l'interface l'indique :
  « Le scan précédent avait été interrompu : les jeux dont le fichier est absent sont conservés jusqu'au prochain
  scan. » Le scan d'après, sans marqueur, retire les jeux dont le fichier a vraiment disparu.


### Corrigé à l'essai réel (Windows)

- Rangement : la sauvegarde d'un jeu à plusieurs disquettes tirées d'une même archive (Maniac Mansion C64) suit le
  rangement et son annulation ; un fichier de suivi des disquettes abîmé par l'ancien défaut est réparé au rangement
  suivant.
- Rapport de rangement sous Windows : plus aucun chemin complet (`C:\…`, `\\?\…`, partages réseau) ; chemins
  relatifs en `roms/…` et `saves/…`.
### Limites connues

- **Deux scans après un arrêt brutal** : si l'application s'arrête brutalement (coupure, plantage) pendant un scan,
  un jeu supprimé du disque reste affiché dans la bibliothèque après le scan suivant (message d'avertissement) ; il
  n'est retiré qu'au scan d'après. Choix voulu : mieux vaut un jeu fantôme provisoire que la perte du favori, de
  l'historique et de la jaquette d'un jeu déplacé à la main. Le rangement par emu-rust a son propre journal et n'est
  pas concerné. Une marque en base (migration) est prévue en version 8.

## [7.5.0] - non publiée (tag à valider)

Finition PC : le travail de la ligne PC (7.1.0-rc.1 et 7.2, jamais publiés sur `main`) est réappliqué sur la 7.4
(contrat : `docs/design/v7.5-finition-pc.md`). Guide d'essai : `docs/guide-essai-7.5.md`. Schéma de la base
inchangé (v7) ; aucune migration.

### Ajouté

- **Journal** : page « Journal » ouverte depuis le pied de page (compteur des erreurs et avertissements non lus) ou
  par le lien des Réglages ; filtres, lignes des cores, copie de tout le journal ; fichier `logs/emu-rust.log`
  (session en cours et précédente, nettoyage des données sensibles, taille bornée, trace d'un plantage, verrou entre
  deux instances).
- **Pied de page** sur toutes les pages et dans le menu en jeu : « emu-rust 7.5.0 — dev by claude@jerhome », bouton
  « Journal » à droite.
- **Messages copiables** : texte sélectionnable et bouton « Copier » sur les messages d'erreur, le journal et les
  derniers messages du menu en jeu ; le presse-papiers est réellement actif (il ne l'était pas en 7.4).
- **Windows** : `emu-rust-cli.exe` (ligne de commande, livré à côté d'`emu-rust.exe`) remplace
  `emu-rust-console.exe` ; boîte de message Windows pour une erreur fatale.
- **Réglage « Afficher le terminal (après redémarrage) »** (`[app] show_terminal`) : sous Windows, relance par
  `emu-rust-cli.exe` ; sous macOS, relance dans Terminal.app (inchangé). L'ancienne clé `[interface] console` de la
  7.1.0-rc.1 est lue puis retirée du fichier.
- **Écran Cores** : fichiers d'origine facultatifs par core (BIOS GBA et Game Boy, ROM Roland MT-32 / CM-32L de
  dosbox_pure), états vérifiés par empreinte md5, systèmes à core unique sans menu de choix, recherche.
- **BIOS PlayStation** : les autres révisions (SCPH-1001, 1002, 7002…) sont reconnues à l'import et copiées sous le
  nom attendu pour leur région.
- **CD 32X** : « Ce jeu est un CD 32X » / « Ce n'est pas un CD 32X » au clic droit ou à la touche X (menu unique
  avec « Réinitialiser la jaquette »), mémorisé dans `[library] cd32x` ; invitation dans la ligne d'aide ; étiquettes
  `(Sega CD 32X)`, `(Mega CD 32X)`, `(32X CD)`, `(CD 32X)` reconnues, casse et tiret indifférents.
- Tests : `mkcd.py --variant 32x`, aller-retour de `config.toml` des deux lignes, relecture des étiquettes 32X sur
  une base 7.4 ou v6.

### Modifié

- Bandeau du jeu sélectionné : fichiers vérifiés par leur empreinte (« présent, non vérifié » quand elle est
  inconnue, import forcé possible) ; PlayStation et 3DO « fonctionnent mieux avec » le fichier, le Mega CD l'« exige ».
- Icône (dessin 7.4) produite par une chaîne de génération reproductible (`packaging/icon/`, empreinte du dessin).
- Notice de picodrive : il n'intègre aucun BIOS Sega (démarrage 32X assuré par le core).
- Une étiquette `(32X)` seule n'est plus reconnue comme CD 32X (marque manuelle).
- Un CD 32X ne se lance jamais avec `genesis_plus_gx` : le dialogue propose d'installer picodrive.

### Corrigé

- Message « buildbot en cours de mise à jour » au lieu d'une erreur de CRC quand le serveur des cores se met à jour.
- Disquettes numérotées par un chiffre final (`MANIACD0`, `MANIACD1`) regroupées en un seul jeu, pour tous les
  ordinateurs.

## [7.4.0] - non publiée (tag à valider)

### Ajouté

- **Sega CD 32X** : les CD Mega CD + 32X sont reconnus au scan (signature « 32X Initial Program » de la piste de
  données, ou nom Redump) et lancés avec picodrive ; badge 32X dans la bibliothèque.
- Installation de picodrive proposée si le core manque.

### Corrigé

- Les disques de Fahrenheit (Sega CD) et de Fahrenheit (32X CD) ne sont plus regroupés en un seul jeu ; ceux de
  Night Trap (Disc 1 / Disc 2) le restent quand ils sont dans le même dossier.

## [7.3.0] - non publiée (tag à valider)

Contient aussi les versions 7.1 et 7.2 (voir ci-dessous).

### Ajouté

- **Thème sombre** unique, accent bleu de l'icône (`#4aa3ff`), couleurs, typographie et espacements cohérents,
  contrastes vérifiés ; rien de lourd pour les petites machines (pas de flou ni d'animation coûteuse).
- **Bibliothèque en grille de jaquettes** : systèmes en colonne à gauche, jaquettes mises en valeur ; navigation au
  clavier ou à la manette inchangée.
- **Manuel intégré** à l'application : bouton « Aide » de la bibliothèque, touche F1, `?` ou Ctrl+H (pour les claviers
  sans touche F), entrée « Aide » du menu en jeu, et petits « ? » d'aide à côté des réglages.
- **Assistant de premier lancement** : dossier des ROMs avec premier scan, cores à installer, clavier ou manette.
- **États vides utiles** (bibliothèque sans jeu, sans jaquette, etc.) et **messages d'erreur** qui disent quoi faire.
- **Réinitialiser la jaquette d'un jeu** (touche R ou clic droit) et **toutes les jaquettes** (Réglages, avec
  confirmation).

### Corrigé

- Une jaquette restait affichée sur un autre jeu qui reprenait le même identifiant après un nouveau scan.
- Les compteurs de jaquettes sont désormais calculés par jeu : ils ne s'additionnent plus à chaque réinitialisation.

## [7.2.0] - non publiée (tag à valider)

### Ajouté

- **Manettes USB simples de type SNES / Super Famicom** absentes de la base de manettes connue : l'application
  les détecte et propose de les configurer (« Configurer » / « Ignorer »). Un écran d'apprentissage demande
  d'appuyer sur chaque bouton ; la configuration est mémorisée pour cette manette. Sous macOS, l'application essaie
  d'abord de deviner les boutons puis propose d'apprendre le reste (« Deviner + proposer »). Un message s'affiche
  aussi en jeu. Essayé sur deux manettes Super Famicom USB (`081f:e401`).

### Corrigé

- Apprentissage : une croix directionnelle rapportée sur des axes, dont la première valeur est -1, n'était plus
  prise pour une gâchette.
- Identifiant de manette insensible à la casse ; configuration de manette invalide ignorée au lieu de bloquer.

## [7.1.0] - non publiée (tag à valider)

### Ajouté

- **Pied de page** : version de l'application et « dev by claude@jerhome ».
- **Icône d'application** identique sous Windows, macOS et Linux.
- **Terminal caché par défaut** ; un réglage permet de le réafficher après redémarrage (sous macOS, l'application se
  relance alors dans Terminal).
- **Journal** consultable dans l'interface.
- **Bandeau d'avertissement firmware** : indique quand un core est amélioré par un fichier d'origine fourni par
  l'utilisateur (jamais téléchargé) et propose de l'importer.

## [7.0.2] - 2026-11-23

### Corrigé

- **Jaquettes** : aucune jaquette n'arrivait, car `thumbnails.libretro.com` répond désormais « introuvable » pour
  toutes les images. Les jaquettes libretro sont maintenant prises d'abord sur le dépôt GitHub
  `libretro-thumbnails` (`raw.githubusercontent.com`), le site libretro restant en secours ; HTTPS et ces deux hôtes
  seulement, sans redirection, au plus 2 requêtes simultanées.
- Une source en panne (réponses « introuvable » en série pour des jeux reconnus d'au moins 3 systèmes) ou une erreur
  réseau ne marque plus les jeux « sans jaquette » pendant 30 jours ; au premier démarrage de la 7.0.2, les marques
  « sans jaquette » déjà enregistrées sont effacées une fois pour que tout soit redemandé.
- Statut lisible : « Jaquettes : X trouvées, Y introuvables » (et « source injoignable » le cas échéant) ; chaque échec
  est écrit dans le journal.

## [7.0.1] - 2026-11-23

### Corrigé

- **Mega CD à plusieurs disques** (ex. Night Trap en deux `.chd`) : `genesis_plus_gx` refusait le jeu (« could not
  load … from M3U file list ») et `picodrive` répondait « invalid CD image ». La liste `.m3u` générée contenait des
  chemins absolus que ces deux cores préfixent toujours par le dossier de la liste. Pour eux, le disque 1 est
  désormais chargé directement et les disques suivants sont ajoutés par l'interface de changement de disque
  (`multi_disc = "disk_control"` dans `cores.toml`) ; aucune liste n'est plus générée. PlayStation inchangée.

## [7.0.0] - 2026-11-22

Version stable de la 7.0 : contenu de la 7.0.0-rc.1, **validé par l'utilisateur sous Windows** : PlayStation (GTA avec
le BIOS intégré et avec un BIOS d'origine, mode DualShock retenu, cores `pcsx_rearmed`, `swanstation` et
`mednafen_psx`), 3DO (Road Rash avec Opera Boot intégré et avec `panafz10.bin`), zip CPC (B.A.T.). Aucun changement
de code depuis la rc.

## [7.0.0-rc.1] - 2026-11-21

Première pré-release de la 7.0 : **PlayStation** et **3DO** (rendu logiciel). Guide d'essai :
`docs/guide-essai-7.0.md`. Contient aussi les correctifs des zips CPC et de l'ordre des disquettes (voir « Corrigé »).

### Ajouté

- PlayStation : core `pcsx_rearmed` par défaut ; `swanstation` (rendu logiciel seulement) et `mednafen_psx`
  (Beetle PSX, plus précis, plus lent) au choix.
- Jeux PlayStation : `.cue` + `.bin`, `.chd`, `.iso`, `.pbp`, `.m3u`, piste `.bin` seule ; exécutables PS-EXE
  (`--rom programme.exe`) ; jeux à plusieurs CD regroupés en un seul jeu (menu « CD… », PS + L3 à la manette) ;
  identification Redump par numéro de série et région ; fichier `.sbi` (LibCrypt) accepté à côté de l'image.
- BIOS PlayStation par région (`scph5500.bin`, `scph5501.bin`, `scph5502.bin`) : **facultatifs et jamais
  téléchargés** ; sans eux, le core utilise son remplaçant intégré (BIOS HLE, OpenBIOS sous licence MIT) et
  l'application le signale **une seule fois par jeu** (importer un BIOS ou continuer).
- Manette PlayStation : mode **numérique** (par défaut) ou **DualShock** (analogique), réglable globalement
  (Réglages → Manette, `--pad-device`), par jeu et à chaud depuis le menu ; clavier et DS4 mappés.
- Cartes mémoire PlayStation par jeu (`saves/<core>/<jeu>.srm`), communes aux disques d'un même jeu et
  **reprises d'un core PS1 à l'autre** (copie unique, message à l'écran).
- 3DO : core `opera`, jeux `.cue`, `.chd`, `.iso`, `.bin` ; **Opera Boot** intégré au core, `panafz10.bin` préféré
  s'il est présent (importable) ; NVRAM par jeu ; touches clavier et DS4 3DO.
- Bibliothèque : systèmes « PlayStation » et « 3DO » reconnus par le contenu des disques (descripteur, `SYSTEM.CNF`,
  en-tête Opera) ; un `.chd` ambigu reste non classé jusqu'à son rangement dans le bon dossier.
- `--check-bios` pour PlayStation (par région) et 3DO ; réglages de cores PlayStation / 3DO en tête des options.
- Écran Cores : ligne « BIOS HLE intégré — BIOS d'origine recommandé » (information, pas une erreur).
## [6.0.0] - 2026-11-21

Version stable de la 6.0 : contenu de la 6.0.0-rc.1, **validé par l'utilisateur sous Windows** sur les 15 plates-formes
(Mega Drive, Super Nintendo, NES, Master System, Game Gear, Game Boy, Game Boy Color, Game Boy Advance, 32X, Mega CD,
Atari ST, Amiga, PC-DOS, Amstrad CPC, Commodore 64 ; son, manette PS4, sauvegardes, changement de disquette).

### Corrigé

- Un jeu CPC en `.zip` passe par l'extraction : cap32 n'insérait aucune disquette depuis un zip (« disc missing »).
- Un zip de disquettes d'ordinateur devient un jeu multi-disquettes, dans l'ordre logique (« Disk N / Side X »,
  TOSEC « Disk N of M ») ; les disquettes extraites sont listées dans cet ordre dans le menu.
- `dosbox_pure` ne plante plus quand les options du core sont lues sans jeu chargé.
- Une piste audio `.bin` d'une base 6.0 est purgée au rescan ; un gros `.bin` sans en-tête n'est plus haché.

### Limites connues

- Rendu logiciel seulement : pas de haute résolution ni de PGXP (SwanStation compris).
- Pas de vibration de manette.
- 3DO : pas de changement de disque (un jeu par disque, jeux à plusieurs CD non regroupés).
- Compatibilité des BIOS de remplacement (HLE, OpenBIOS, Opera Boot) inférieure à celle des BIOS d'origine : certains
  jeux peuvent mal démarrer sans BIOS.
- `.chd` et `.pbp` reconnus par leur nom ; jamais de CD dans un zip.
- Cartes mémoire copiées une fois d'un core à l'autre, non synchronisées.
- Sega CD 32X (Mega CD + 32X) : prévu en 7.2.
  TOSEC « Disk N of M ») ; les disquettes extraites sont listées dans cet ordre.

## [6.0.0-rc.1] - 2026-11-21

Première pré-release de la 6.0 : **Game Boy Advance**, **32X** et **Mega CD** complété. Guide d'essai :
`docs/guide-essai-6.0.md`.

### Ajouté

- Game Boy Advance : core `mgba` (`gpsp` et `vbam` au choix), jeux `.gba` (zip accepté), BIOS facultatif
  (`gba_bios.bin`), réglages GBA en tête des options du core.
- Sauvegardes GBA (`saves/mgba/<jeu>.srm`) et états.
- Touches et manette GBA : croix, A / B, L / R, Start / Select (DS4 : Rond = A, Croix = B, L1 / R1 = L / R).
- 32X : core `picodrive`, BIOS intégrés au core (rien à fournir), jeux `.32x` (zip accepté).
- Mega CD complété :
  - BIOS par région (`bios_CD_E.bin`, `bios_CD_U.bin`, `bios_CD_J.bin`) : dialogue générique « BIOS manquant »
    (nom exact, région, chemin du dossier `system/`, importer, réessayer, lancer quand même) ; un BIOS dont le md5
    est différent est accepté avec un avertissement ;
  - jeux à plusieurs CD : `.m3u` ou `(Disc N)`, un seul jeu dans la bibliothèque, menu « CD… » pour changer de
    disque ;
  - identification Redump (numéro de série, région) ;
  - `.chd` conseillé (un fichier par disque) ;
  - RAM de sauvegarde par jeu (`saves/genesis_plus_gx/<jeu>.brm`).
- Le message d'erreur du core est affiché quand un jeu ne se charge pas (cause d'origine conservée).
- Ligne de commande : `--check-bios` par région ; un jeu Mega Drive ou 32X ne demande plus de BIOS CD.

### Modifié

- Bibliothèque : schéma v6 (région du disque), migration automatique sans perte.
- Les `.bin` 32X sont reclassés « 32X » par leur en-tête (ils étaient classés Mega Drive).

### Limites connues

- Le suffixe `(CD N)` n'est pas reconnu pour regrouper les disques (utiliser `(Disc N)` ou un `.m3u`).
- La région d'un `.chd` rangé hors de `roms/megacd/` n'est pas lue.
- Une bibliothèque ouverte par la 6.0 n'est plus lisible par une 5.x (base plus récente refusée, jamais modifiée).
## [5.0.0-rc.1] - 2026-11-21

Première pré-release de la 5.0 : **Amstrad CPC** (cap32) et **Commodore 64** (vice_x64, vice_x64sc). Guide d'essai :
`docs/guide-essai-5.0.md`.

### Ajouté

- Amstrad CPC (cap32) et Commodore 64 (vice_x64 par défaut, vice_x64sc en alternative plus exacte).
- ROM système intégrées aux cores (CPC : permission d'Amstrad ; C64 : ROM VICE) : l'écran Cores affiche « ROM intégrées
  au core » et la notice de licence ; rien à importer.
- Mode d'entrée **Joystick** par défaut pour le CPC et le C64 (ZQSD / flèches + J / K), Ctrl droit + J pour passer au
  clavier ; les entrées « BASIC » démarrent en Clavier.
- Chargement accéléré automatique, piloté par le core (OSD « Chargement accéléré », son coupé) ; désactivable.
- Menus **Cassette** (lecture, arrêt, rembobinage) et **Port joystick** (C64, retenu par jeu).
- Commande de démarrage : `RUN"…` (CPC), programme d'une disquette C64 (« Programme à lancer… »), mémorisée par jeu.
- Sauvegardes CPC par jeu (`saves/cap32/<jeu>/`) ; les disquettes d'origine ne sont jamais modifiées.
- Claviers virtuels CPC (AZERTY) et C64.
- JiffyDOS facultatif : importable par « Importer un BIOS… » et « Activer JiffyDOS pour tous les jeux C64 ».
- Ligne de commande : `--launch <commande>`, `--no-auto-fast-load`.

### Modifié

- Réglage `[computer] keyboard_mode` (Automatique / Clavier / Joystick) ; ancienne valeur migrée automatiquement.
- Un zip mélangeant des disquettes CPC et C64 est ignoré (compté dans le résumé du scan).

### Limites connues

- vice_x64sc est environ 5 fois plus lent que vice_x64 (peut manquer de fluidité sur un Mac Intel modeste).
- Un `.m3u` écrit par l'utilisateur au format VICE (`image:PRG`) n'est pas pris en charge.
- Aucune migration de bibliothèque : la 5.0 ajoute seulement deux systèmes.

## [4.0.0-rc.1] - 2026-11-21

Première pré-release de la 4.0 : **PC-DOS** (dosbox_pure). Guide d'essai : `docs/guide-essai-4.0.md`.

### Ajouté

- PC-DOS : jeux en **zip** (lus tels quels) ou en **dossier** (copie « instantané » préparée dans le cache, avec
  progression et annulation ; vos dossiers ne sont jamais modifiés), CD (`.iso`, `.cue`) et disquettes (`.img`).
- Menu DOS de dosbox_pure (programme mémorisé), « Changer de programme de démarrage », « Lancer un autre
  programme… » (touche P), « Réinitialiser les modifications du jeu… ».
- Réglages DOS en tête des options du core ; disposition du clavier DOS selon la langue (AZERTY en français) ;
  clavier virtuel PC 102 touches ; sticks analogiques de la manette pour les jeux DOS.
- Musique MIDI : SoundFont libre **GeneralUser GS** (32 Mo, téléchargée seulement à votre demande depuis l'écran
  Cores, empreinte vérifiée), applicable à tous les jeux DOS ; ROM MT-32 / CM-32L importables.
- « Vider le cache DOS » ; ligne de commande : `--rom <dossier>`, `--rom JEU/START.EXE`, `--clear-dos-cache`.

### Modifié

- Bibliothèque : schéma v5 (jeux-dossiers), migration automatique sans perte.
- Un core qui ne se décharge pas proprement (dosbox_pure) est rechargé depuis une copie privée : relancer ou changer
  de jeu DOS ne plante plus (ADR 0022).
- Un `.chd`, `.cue` ou `.iso` hors des dossiers `roms/dos/` et `roms/megacd/` est « non classé ».

### Limites connues

- Une bibliothèque ouverte par la 4.0 n'est plus lisible par une 3.x.
- Windows 3.x / 95 installés dans dosbox_pure : non testés.

## [3.0.0-rc.1] - 2026-11-21

Première pré-release de la 3.0 : **Amiga** (puae ; puae2021 recommandé sur Mac) et les règles communes des versions
suivantes. Guide d'essai : `docs/guide-essai-3.0.md`.

### Ajouté

- Amiga : disquettes ADF (copies de travail, jamais modifiées), IPF, disques durs HDF / WHDLoad (LHA), jeux à plusieurs
  disquettes (DF0 + DF1), modèle choisi automatiquement (A500 / A1200) ou forcé par jeu.
- Sans Kickstart : démarrage avec AROS (intégré au core) après un avertissement unique par jeu ; « Importer un
  Kickstart… » / « Importer un BIOS… » (fichier vérifié par son empreinte, copié sous le nom attendu, jamais
  d'écrasement d'un fichier existant sans confirmation ; fichier inconnu importable seulement « non vérifié »).
- Écran Cores : « Core utilisé par système » (puae2021 marqué « recommandé sur Mac »).
- Clavier Amiga : Alt gauche / Alt droit = Amiga gauche / droite (Alt + F4, Alt + Tab, Alt + Espace restent au
  système) ; clavier virtuel Amiga 500 ; correspondances réglables (`[computer.remap.amiga]`).
- Bibliothèque : bouton « Ouvrir le dossier des ROMs » (sous Docker : chemin affiché) ; fichiers non classés listés
  après un scan avec le dossier conseillé ; DAT téléchargés par source (TOSEC, WHDLoad…).
- « Réinitialiser » efface aussi les disquettes de sauvegarde créées par le core pour ce jeu.
- Ligne de commande : `--import-bios`, `--list-bios` par modèle.

### Modifié

- Bibliothèque : schéma v4 (plusieurs DAT par système), migration automatique sans perte depuis la 2.x.
- Atari ST : le DAT TOSEC est désormais bien utilisé (la 2.x téléchargeait le DAT No-Intro).

### Limites connues

- Une bibliothèque ouverte par la 3.0 n'est plus lisible par une 2.x (base plus récente refusée, jamais modifiée).
- Fichiers `.ipf` hors du dossier `amiga/` et hors DAT : « non classés ».

## [2.1.0-rc.2] - 2026-11-21

Deuxième pré-release de la 2.1 : **identité de jeu**, disquettes ajoutées mémorisées, réglages de la manette.

### Ajouté

- Identité de jeu : deux jeux homonymes (`disk1.st` dans deux dossiers, deux `Game.sfc`) ont des sauvegardes séparées,
  le second devient `Nom (2)`. Le choix est mémorisé dans le registre `.emu-rust-games` de `saves/<core>/`. Un
  bandeau l'annonce une fois. Aucun fichier existant n'est renommé ni supprimé.
- Héritage du `.srm` et des options par jeu : un homonyme déjà joué en 2.0 reçoit une copie (cible absente seulement) ;
  les états restent attachés au premier jeu, et le bandeau le dit.
- Confirmation avant de charger un état d'un autre fichier du même nom : la réponse par défaut est **Non**.
- Disquettes ajoutées (Atari ST) restaurées à chaque lancement, dans le même ordre, sans être insérées. Menu
  Disquettes : retrait de la liste (la copie est gardée) ou retrait avec suppression de la copie (confirmation),
  « Nettoyer les copies… » (rien n'est coché d'office), limite de 32 disquettes avec le message
  « Liste pleine : retirez d'abord une disquette ajoutée. ».
- Réglages de la manette (Réglages → Manette) : état, zone morte, seuil des gâchettes, raccourci, remappage des boutons
  par système (« appuyez sur un bouton »).
- Navigation de la bibliothèque à la manette, avec répétition quand la direction est maintenue.
- Mega CD en ligne de commande : le message de BIOS manquant s'affiche aussi sans l'interface.
- Core inconnu + `.zip` : un zip qui ne contient que des fichiers de console est lu directement (comportement 1.0) ;
  une disquette, une extension inconnue ou un zip illisible ⇒ copie de travail.

### Limites connues

- Pas de jeu Mega CD à plusieurs disques, pas d'import de BIOS par bouton, pas d'identification automatique des
  disques.
- Verrou en repli : si le système ne gère pas le verrou de fichier (certains partages réseau), deux instances lancées
  au même instant peuvent attribuer le même nom. Rien n'est supprimé. Message de journal à guetter :
  `lock not available (…); concurrent launches are not protected` (fichier `.emu-rust-games.lock`).

## [2.1.0-rc.1] - 2026-11-21

Pré-release de la 2.1 : **Mega CD**, **manette PS4** et arrêt propre.

### Ajouté

- Mega CD / Sega CD (core genesis_plus_gx, picodrive en alternative) : images `.cue`/`.bin`, `.chd` et `.iso` lues
  sans copie (les fichiers du jeu ne sont jamais modifiés), pistes du `.cue` masquées dans la bibliothèque, région lue
  dans l'en-tête du disque (étiquette du nom pour un `.chd`).
- BIOS Mega CD par région (`bios_CD_E.bin`, `bios_CD_U.bin`, `bios_CD_J.bin`) déposé à la main dans `system/` :
  jamais téléchargé. Dialogue « BIOS manquant » (nom attendu, dossier, « Copier le chemin », « Réessayer »),
  avertissement si la révision diffère de la référence.
- Sauvegarde interne du Mega CD par jeu (`saves/<core>/<jeu>.brm`).
- Manette PS4 (DualShock 4, USB et Bluetooth) via gilrs : mapping par système, navigation dans l'interface,
  plusieurs manettes (joueur 1, 2…), branchement et débranchement à chaud.
- Raccourcis PS + : R1 sauver l'état, L1 le charger, Options menu, R2 avance rapide ; Atari ST : R3 clavier virtuel,
  L3 disquette suivante.
- Section `[input.gamepad]` de `config.toml` (zone morte, seuil des gâchettes, surcharge de boutons par profil ou par
  manette) ; option `--no-gamepad`. Une configuration 2.0 reste valable.
- Docker : `libudev` dans l'image, montage de `/dev/input` et `GILRS_DISABLE_UDEV=1` documentés.

### Modifié

- Arrêt propre : Ctrl+C, SIGTERM, SIGHUP et ⌘Q (macOS) écrivent les sauvegardes avant de quitter, comme la fermeture
  de la fenêtre.

### Corrigé

- Retentative d'ouverture d'une manette, réveil de la boucle toutes les 100 ms sans manette, nom de manette échappé
  dans le journal.

### Limites connues

- Pas de jeu Mega CD à plusieurs disques, pas d'import de BIOS par bouton, pas d'identification automatique des
  disques.

## [2.0.0-rc.2] - 2026-11-21

Corrections issues de l'essai de la rc.1 (Windows) et de deux revues indépendantes.

### Corrigé

- Installation d'un core : un catalogue en cache plus vieux que le build nightly provoquait « CRC32 x au lieu de y ».
  Le catalogue de plus de 12 h est rafraîchi avant l'installation, et un écart de CRC déclenche un rafraîchissement
  puis, si besoin, un seul retéléchargement ; un fichier non conforme n'est jamais installé.
- Copies de travail des disquettes : chaque dossier retient l'identité de ses disquettes sources (taille + CRC32).
  Deux jeux homonymes (`disk1.st`) ou une image source remplacée obtiennent des copies séparées (`<jeu> (2).disks`),
  l'ancienne progression n'est jamais écrasée ; « Réinitialiser les disquettes » vise le dossier de la session ;
  les disquettes ajoutées par le menu sont retrouvées d'une session à l'autre.
- Un core inconnu (`--core`) ne travaille directement sur les fichiers que pour un contenu 100 % console.
- `.m3u` lus avec les mêmes règles par la bibliothèque et au lancement ; casse ignorée sous Windows et macOS.
- Touches tapées pendant la pause ignorées ; noms réservés Windows (CON, NUL…) dans les options par jeu ;
  lecture plus sûre des valeurs renvoyées par le core.

## [2.0.0-rc.1] - 2026-11-20

Première pré-release de la 2.0 : **Atari ST** et l'infrastructure « ordinateur » (ADR 0015).

### Ajouté

- Atari ST (core hatari, hatarib en alternative) : lancement depuis la bibliothèque (jeux sur plusieurs disquettes
  regroupés, `.m3u`, zip) ou sans jeu (« Bureau Atari ST »), et en ligne de commande (`--rom` répétable, `--no-game`).
- EmuTOS 1.4 (TOS libre, GPL) téléchargé et vérifié par hash (192 Ko, langue du système, français par défaut) ;
  un `tos.img` fourni par l'utilisateur n'est jamais écrasé sans confirmation (sauvegarde `.user-<date>`).
- Touche hôte **Ctrl droit** (tous systèmes) : menu et raccourcis (Hôte+K clavier virtuel, M souris, J joystick /
  clavier, D disquette suivante) ; clavier ST complet par position de touche ; clavier virtuel (F1-F10, Help, Undo,
  pavé numérique).
- Souris capturée au clic (repli sans capture sous noVNC/WSLg), menu Disquettes, options par jeu
  (`game-options/`), copies de travail : les disquettes de l'utilisateur ne sont jamais modifiées.
- Bibliothèque : système Atari ST, regroupement multi-disquettes (schéma de base v3, migration automatique).

## [1.0.0] - 2026-11-20

Première version stable. Contenu identique à la 1.0.0-rc.2, validé par l'utilisateur (`docs/essais-1.0.md`) :
Windows (SNES, Mega Drive, NES, Master System, Game Boy, Game Gear) et macOS Intel 12.7.6 (Mega Drive).

### Modifié

- Release : builds, licences et image Docker en parallèle ; image poussée seulement si les 3 archives sont prêtes ;
  label OCI de licence « MIT OR Apache-2.0 ».

## [1.0.0-rc.2] - 2026-11-20

Corrections issues du premier essai sous Windows (`docs/essais-1.0.md`).

### Modifié

- Disposition clavier par défaut sans flèches (claviers 60 %) : directions sur Z Q S D en AZERTY (W A S D en QWERTY),
  les flèches restant actives ; boutons sur J K L / U I O selon le système.
- Raccourcis utilisables sans touches F : Ctrl+S / Ctrl+L (état), Ctrl+, / Ctrl+. (emplacement), Ctrl+I (statistiques),
  Ctrl+F ou Alt+Entrée (plein écran), Ctrl+R (reset). Reset déplacé de H vers F5.
- Ctrl, Alt et la touche Windows ne peuvent plus être assignés à un bouton de jeu.

### Corrigé

- Le son reprend automatiquement après la perte du périphérique audio (session verrouillée, casque débranché,
  changement de sortie) au lieu de rester coupé jusqu'au redémarrage ; état de la sortie audio dans les statistiques.

## [1.0.0-rc.1] - 2026-11-20

Première version « complète » : petites consoles, bibliothèque de jeux, jaquettes et gestionnaire de cores.
Systèmes : Mega Drive, Super Nintendo, **Game Boy / Game Boy Color**, **NES**, **Master System** et **Game Gear**.

### Ajouté

- Gestionnaire de cores intégré (écran Cores ou `--install-core`, `--list-cores`, `--update-cores`) : installation
  vérifiée depuis le buildbot libretro (HTTPS, tailles bornées, SHA-256), mises à jour, retour arrière vers la version
  précédente. Les BIOS sont vérifiés par empreinte (md5) mais jamais téléchargés.
- Bibliothèque de jeux : scan des dossiers de ROMs, hash CRC32/SHA-1, identification par les DAT No-Intro, base
  SQLite, favoris et récemment joués. `emu-rust` sans argument ouvre la bibliothèque.
- Jaquettes : libretro-thumbnails, puis ScreenScraper, puis IGDB ; désactivées par défaut (réglage explicite,
  identifiants jamais loggés, fichier de configuration en `600`).
- Nouveaux systèmes : Game Boy / Color (gambatte), NES (mesen), Master System et Game Gear (genesis_plus_gx).
- Profils clavier par défaut pour chaque système (Master System / Game Gear, Game Boy / NES).
- Docker : volume `/data` étendu (`cores`, `covers`, `database`, `library.sqlite`).
- Données embarquées (empreintes de BIOS, libretro-database, CC-BY-SA-4.0) : `THIRD-PARTY-DATA.txt` dans les archives.

### Corrigé

- Lancement depuis la bibliothèque : taille de fenêtre selon le format d'image du jeu.
- Scan : les fichiers vides sont ignorés.
- Ouverture de la base SQLite sans récupération automatique ; échéance globale pour le téléchargement des jaquettes.
- Divers points relevés par les revues (réseau, extraction d'archives, écran Cores).

### Limites connues

- Pas de manette (clavier uniquement) ; la manette PS4 est prévue plus tard.
- Le retour d'un jeu vers la bibliothèque n'est pas testé automatiquement (essai manuel).
- Jaquettes JPEG de plus de ~2700 x 2700 pixels refusées.
- Game Gear : un savestate est restauré sans image avec la nightly actuelle de genesis_plus_gx (défaut du core).
- Aucune ROM ni BIOS commercial n'est fourni ni téléchargé.
- macOS : application non notarisée (validation manuelle de Gatekeeper requise).
- Windows : avertissement SmartScreen attendu (binaire non signé).
- Profil Docker `x11` non testé (pas d'hôte Linux disponible).

## [0.1.0] - 2026-11-20

Première pré-release. Systèmes cibles : **Mega Drive** (genesis_plus_gx) et **Super Nintendo** (snes9x).

### Ajouté

- Frontend libretro en Rust : chargement dynamique des cores (`.so` / `.dylib` / `.dll`), callbacks d'environnement
  complets, formats de pixels, rendu vidéo OpenGL.
- Sortie audio via cpal, synchronisation A/V, pause et avance rapide.
- Sauvegardes : SRAM persistante et savestates.
- Chargement des ROM depuis une archive zip (traitée comme non fiable).
- Interface egui : menu, configuration des touches, options des cores, prise en charge HiDPI.
- Profils clavier par défaut selon le système (Mega Drive, Super Nintendo, générique).
- Configuration au format TOML ; option `--version` ; lancement sans argument.
- Builds : image Docker (WSLg, X11, noVNC), binaire Linux x86_64, bundle `.app` macOS Intel, zip Windows (MSVC) ;
  CI sur Ubuntu, macOS Intel et Windows ; workflow de release.

### Corrigé

- Ordre d'initialisation libretro conforme à libretro.h et à RetroArch : les callbacks vidéo, audio et entrées
  sont posés après `retro_init` (certains cores plantaient sinon).

### Limites connues

- Pas de manette (clavier uniquement) ; la manette PS4 est prévue plus tard.
- Les cores libretro ne sont pas fournis : à placer par l'utilisateur (voir `packaging/README.txt`).
  Aucune ROM ni BIOS commercial n'est fourni ni téléchargé.
- macOS : application non notarisée (validation manuelle de Gatekeeper requise).
- Windows : avertissement SmartScreen attendu (binaire non signé).
- Profil Docker `x11` non testé (pas d'hôte Linux disponible) ; WSLg et noVNC sont les profils essayés.
