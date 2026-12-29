# Manuel d'emu-rust

emu-rust est un lecteur de jeux rétro. Il range vos jeux dans une bibliothèque, télécharge ce qui est libre et
lance chaque jeu avec le bon « core » (le programme qui imite la console). Ce manuel décrit l'usage courant.

<!-- section: getting-started -->
## 1. Premiers pas

<!-- section: launch -->
### Lancer l'application

Ouvrez emu-rust : la bibliothèque s'affiche. Au début, elle est vide.

<!-- section: rom-folder -->
### Le dossier des ROMs

1. Copiez vos jeux dans le dossier `roms/`, un sous-dossier par système (par exemple `roms/snes/`).
2. Vous pouvez aussi ajouter un autre dossier : **Réglages > Jeux**, rubrique **Dossiers de ROMs**, puis **Ajouter**.
3. Cliquez sur **Scanner**. Les jeux apparaissent.

<!-- section: organize-roms -->
### Ranger les ROMs

Si vos jeux sont en vrac dans `roms/`, emu-rust peut les ranger pour vous, un sous-dossier par système.

- **Réglages > Jeux** : **Créer les dossiers des systèmes** crée les sous-dossiers vides
  (rien n'est déplacé) ; **Ranger les ROMs…** analyse le dossier `roms/` d'emu-rust (pas les dossiers ajoutés).
- **Aperçu** : rien n'est encore déplacé. Les jeux sûrs sont cochés ; les suggestions ne le sont pas, avec leur
  raison. Décochez ce que vous voulez garder en place, puis cliquez sur **Ranger**. Les fichiers sont déplacés,
  jamais renommés, écrasés ni supprimés ; favoris, sauvegardes, historique et jaquettes suivent les jeux.
- **Archives `.7z`** : elles sont déplacées telles quelles, comme les `.zip`, sans être décompressées. Une archive
  chiffrée ou illisible reste en place (« système inconnu »).
- **CD dans un `.zip` ou un `.7z`** : il est rangé comme les autres jeux. Il est « sûr » quand sa première
  piste est reconnue par la base d'identification (DAT), sans autre fichier qui la contredise, ou quand le nom exact
  de l'archive et une de ses pistes désignent le même jeu. Si seul le nom exact est reconnu, il est « suggéré,
  décoché ». Sinon, vous choisissez (« plusieurs systèmes possibles »).
- **Cartouche Mega Drive `.bin` dans un `.7z`**, absente de la base d'identification : « plusieurs systèmes
  possibles », à vous de choisir. La même en `.zip` est « sûre », car le rangement peut y lire son en-tête.
- **Choix du système** : quand une extension sert à plusieurs systèmes (`.bin`, `.iso`…), choisissez le système
  sur la ligne du jeu, ou pour toute l'extension d'un coup. **Autre système…** corrige un jeu mal reconnu. Un BIOS
  trouvé dans `roms/` est signalé : utilisez **Importer ce BIOS…** plutôt que le rangement.
- **Annulation** : **Annuler le dernier rangement…** remet les jeux à leur place d'origine, après confirmation.
  Une annulation n'est jamais arrêtée en route.
- **Reprise** : si l'ordinateur s'éteint pendant un rangement, emu-rust le termine au démarrage suivant, grâce au
  journal du rangement (dossier `rangement/` des données). Les problèmes sont notés dans le **Journal**.
- **Conseil** : faites une copie de votre dossier `roms/` avant le premier rangement, et fermez toute autre fenêtre
  d'emu-rust. Le rangement est refusé pendant un scan, un téléchargement, une partie ou pendant qu'un jeu est tiré
  de son archive.

<!-- section: cores -->
### Les cores

Un core est nécessaire pour chaque système. Ouvrez l'écran **Cores** : il propose d'installer les cores
recommandés. Si un core manque au lancement d'un jeu, l'application propose de l'installer.

L'écran **Cores** a trois onglets : **Cores** (affiché à la première ouverture), **Core par système** et **BIOS**.
Les boutons du haut de l'écran restent les mêmes dans les trois.

Un onglet peut porter un signal, le symbole ⚠ suivi d'un nombre :

- **BIOS ⚠ 2** : il manque deux fichiers BIOS obligatoires pour des cores installés. Un fichier facultatif ne compte
  pas. Le haut de l'onglet liste chaque fichier manquant, les cores qui le demandent et un bouton **Importer…** ;
- **Core par système** avec un ⚠ : un core plus adapté à cet ordinateur est conseillé.

Dans l'onglet **Core par système**, tous les systèmes sont listés ; ceux qui n'ont qu'un seul core l'affichent sans
choix. L'onglet **BIOS** permet aussi d'installer les BIOS libres et la SoundFont libre.

Dans l'onglet **Cores** :

- le champ de recherche trouve un core par son nom **ou par le système** qu'il fait tourner (tapez « 3DO » ou
  « PlayStation ») ;
- sous un core installé, **Peut être amélioré par un fichier d'origine** liste les fichiers facultatifs (par
  exemple `gba_bios.bin`, ou les ROM MT-32 pour le PC DOS) : absent, présent et vérifié, empreinte inattendue, ou non
  vérifiable ; le bouton **Importer** range le vôtre ;
- **BIOS PlayStation** : un BIOS importé est reconnu par son empreinte, avec sa région. Si les cores le
  cherchent sous un autre nom (par exemple `scph5501.bin` pour un BIOS SCPH-7001 américain), l'import en fait une
  copie sous ce nom et l'écran l'indique (« copie de SCPH-7001 »). Un BIOS d'une autre région est signalé.

<!-- section: custom-systems -->
### Systèmes non testés

Libretro propose des cores pour beaucoup de machines qu'emu-rust n'a pas testées. Vous pouvez les ajouter vous-même ;
rien n'est garanti pour eux.

- **Ajouter** : sur l'écran **Cores**, après **Vérifier les mises à jour**, cliquez
  **Ajouter un système non testé…**. La liste montre les émulateurs non expérimentaux (**Tout afficher** ajoute les
  moteurs de jeu et les cores expérimentaux) et se filtre par machine. Les cores grisés disent pourquoi : rendu
  matériel (prévu en 11.0), formats de CD non pris en charge. Une machine déjà prise en charge par emu-rust n'est
  proposée nulle part, ni dans la liste, ni dans la fiche, ni par la recherche. Les machines à CD sont décrites dans
  « Machines à CD », les jeux d'arcade dans « Arcade ».
- **Pré-testé** : dans la liste et sur la fiche, certaines machines portent **Pré-testé manuellement** (en vert : une
  personne y a joué) ou **Pré-testé automatiquement** (en jaune : des essais sans joueur ont fait tourner au moins un
  jeu ou un disque). Cela ne veut pas dire que tout marche. La liste propose aussi le BBC Micro, le Commodore 128 et
  le Macintosh.
- **La fiche** d'un core liste ses machines (une case chacune), sa licence, les fichiers système qu'il annonce
  (jamais téléchargés : **Importer un BIOS…** range les vôtres) et ses avertissements (expérimental,
  pas d'états sauvegardés). Un core qu'emu-rust n'a pas examiné demande d'abord une acceptation, une seule fois par
  core : il peut contenir des fichiers système d'origine dont le statut n'est pas vérifié. Usage personnel seulement.
- **Ensuite** emu-rust installe le core, lit ses réglages dans un processus à part (un core qui plante n'emporte pas
  l'application), crée le dossier `roms/<identifiant>/`, scanne et vous dit où déposer vos jeux.
- **Premier lancement de chaque jeu** : un avertissement « système non testé » ; **Essayer puis lancer** fait un essai
  de quelques secondes dans un processus à part. Une cartouche est essayée sur une copie : un jeu en plusieurs
  fichiers, dans une archive ou de plus de 256 Mio n'est pas essayé, et seul l'avertissement s'affiche, à chaque
  lancement. Un CD est essayé aussi (voir « Machines à CD »), et un jeu d'arcade aussi (voir « Arcade »). Les
  ordinateurs sont décrits dans « Ordinateurs ajoutés » : leur essai suit d'autres règles. Un moteur de jeu n'est pas
  essayé.
  **Ça marche chez moi** supprime l'avertissement et l'essai pour ce système et ce core (pas l'acceptation du core).
- **Réglages > Systèmes non testés** : nom, extensions, cores (l'ordre compte), numéros ScreenScraper et IGDB,
  **Ne plus avertir pour ces fichiers système**, **Recalculer depuis le core** (relit les extensions du core),
  **Chercher la base d'identification** (au plus trois requêtes, une seule pour une machine à CD, par le nom libretro
  de la machine ; sans nom libretro, aucune base ni jaquette n'est cherchée) et **Supprimer**.
- **Supprimer** retire la définition (jamais effacée : dossier `systems/.retired/`) ; les fichiers, les sauvegardes et
  le dossier `roms/<identifiant>/` ne sont pas touchés, et les jeux restent dans la bibliothèque, masqués.
  **Systèmes retirés** : **Restaurer** les fait revenir ; **Oublier ses jeux** les retire pour de bon de la
  bibliothèque (jamais les fichiers). Un système retiré par une bascule vers un système officiel est listé « remplacé
  par… » sans bouton **Restaurer** (seule l'annulation de la bascule le rend), mais **Oublier ses jeux** y est
  proposé. Si l'identifiant du système est celui d'un système officiel, le retrait compte comme un conflit : les jeux
  propres à la définition restent masqués jusqu'à **Oublier ses jeux** ou **Restaurer**, et **Oublier ses jeux**
  n'oublie alors que ces jeux-là (ceux que le système actif ne reconnaît pas) : les jeux du système officiel ne sont
  jamais touchés. La suppression avec oubli est refusée tant qu'un de ces jeux reste dans `roms/<identifiant>/` :
  déplacez-les. Une archive qui ne peut pas être lue est comptée comme un jeu.
- **Bascule vers un système officiel** : quand une version d'emu-rust prend en charge officiellement un système que
  vous aviez ajouté, un bandeau en bas de la bibliothèque (et un bouton **Basculer…** dans
  **Réglages > Systèmes non testés**) le propose.
  Jamais de bascule automatique. L'aperçu dit ce qui change avant toute action. Trois cas : **même dossier** (aucun
  fichier déplacé, définitive), **autre dossier** (les jeux sont rangés dans le dossier du système officiel par le
  rangement ; annulable tant que vous ne rangez rien d'autre avec **Annuler la bascule…**) et **incertain** (un
  système officiel porte le même nom de dossier : « est-ce la même machine ? » ; sans réponse positive rien
  ne change). Vos touches (si celles du système officiel diffèrent, vous choisissez lesquelles garder) et le core que
  vous utilisiez (il reste le premier choix) sont repris. Les jeux que le système officiel ne reconnaît pas sont
  gardés, masqués, jusqu'à **Oublier ses jeux**. Si la fenêtre se ferme ou le courant s'arrête en cours de route, la
  fin de la bascule se fait au démarrage suivant, sans question ; si elle ne peut pas se faire, le bandeau dit
  pourquoi (par exemple : **Retirer ce système et terminer la bascule**).
- **Noms des boutons** : le core d'un système non testé annonce parfois le nom de ses boutons (« Tir », « Saut ») ;
  l'écran des touches les affiche à côté de A, B, X, Y une fois le core essayé ou joué une fois.
- **Systèmes en erreur** : une définition illisible est listée avec la raison et ses jeux restent intacts. Au-delà de
  256 définitions, les suivantes sont ignorées : une seule ligne le dit, la liste est repliée.
- **Limite** : un core qui demande le rendu matériel est refusé (« prévu en 11.0 »), même s'il ne l'exigeait qu'en
  option et que le jeu s'est mal chargé pour une autre raison.

<!-- section: custom-cd -->
### Machines à CD

Parmi les systèmes non testés, certaines machines lisent des CD : par exemple la PC Engine CD, l'Amiga CD32 ou la
Neo Geo CD. Elles s'ajoutent comme les autres, depuis **Ajouter un système non testé…**. Si une machine lit des
cartouches et une autre des CD avec le même core (PC Engine et PC Engine CD), ce sont deux systèmes, chacun avec son
dossier.

**FM Towns.** C'est une machine à CD qui se joue au clavier et à la souris : la souris est capturée au premier clic.
Elle ne lit pas les disquettes.

**Formats.** `.cue` avec ses pistes, `.chd`, et `.iso` si le core l'accepte. Les formats `.ccd`, `.toc`, `.nrg` et
`.mds` ne sont pas pris en charge : convertissez le CD en `.chd`. Ils sont signalés dans les fichiers non lus.

**Où ranger les CD.** Dans le dossier de la machine, `roms/<identifiant>/`. Un CD rangé ailleurs n'est pas reconnu
pour elle. Gardez les pistes à côté de leur `.cue` : une piste seule n'est pas un jeu.

**CD dans un `.zip` ou un `.7z`.** C'est permis, dans le dossier de la machine, avec les règles de « CD dans une archive
» : un seul CD par archive, 2 Gio au plus, extrait dans le cache. Pour un jeu en plusieurs CD, décompressez-les : chacun
dans son archive, ils forment des jeux séparés, avec des sauvegardes séparées, et une playlist `.m3u` qui les liste ne
marche pas.

**Reconnaissance.** La base d'identification est cherchée dès que vous ajoutez la machine. Hors ligne, ou si rien n'est
trouvé, relancez la recherche dans **Réglages > Systèmes non testés**. Un `.cue` est reconnu par le contenu de sa piste
de données, puis par son nom. Un `.chd` est reconnu par son nom seulement, comme le plus souvent un `.iso` ; une piste
de plus de 512 Mio aussi. Un CD non reconnu reste jouable, sous son nom de fichier.

**Plusieurs disques.** Un jeu en plusieurs CD (noms avec « (Disc 1) », « (Disc 2) »…) n'a qu'une vignette, et ses
disques partagent les mêmes sauvegardes, y compris les états. Selon le core, vous changez de disque en cours de partie
(menu **CD…**), ou vous choisissez le disque au lancement (« Quel disque lancer ? »). Gardez tous les disques ensemble
dès le début : si vous ajoutez le premier après avoir joué au deuxième, le jeu repart avec une nouvelle sauvegarde, et
l'ancienne reste sur votre disque dur. Quelques cores écrivent aussi leurs propres fichiers, au nom du disque lancé.

**BIOS absent.** Si emu-rust ne trouve aucun des fichiers système que le core annonce, il prévient avant le lancement et
les liste, même ceux que le core dit facultatifs : « Aucun BIOS trouvé. Selon le core, le jeu peut ne pas démarrer ou
marcher moins bien. » Importez les vôtres depuis l'écran **Cores**, choisissez **Lancer quand même**, ou
**Ne plus avertir**.

**Amiga CD32 et CDTV.** Le modèle d'Amiga (CD32 ou CDTV) est imposé au lancement, même si vous en avez réglé un autre
pour tout le core, sauf réglage fait pour ce jeu. Vos jeux Amiga sur disquettes ne changent pas. Le CD32 demande ses
deux fichiers Kickstart, `kick40060.CD32` et `kick40060.CD32.ext`, ou le fichier qui combine les deux, sous le nom
`kick40060.CD32`. **Avec un seul des deux fichiers, emu-rust n'avertit pas**, et le jeu peut rester sur un écran noir.
Le CDTV demande `kick34005.CDTV` et `kick34005.A500`. **Avec le seul fichier `kick34005.CDTV`, emu-rust n'avertit pas**
non plus. Les Kickstart des autres Amiga ne comptent pas pour l'avertissement.

**Essai avant le lancement.** Il lit le CD à sa place, sans le copier. Un CD archivé est d'abord extrait. Pour un jeu en
plusieurs disques, seul le premier, ou celui que vous avez choisi, est essayé.

<!-- section: custom-computers -->
### Ordinateurs ajoutés

Parmi les systèmes non testés, une machine peut être un ordinateur. Rien n'est garanti pour ces machines.

**Ajouter un ordinateur.** Ajoutez la machine comme les autres, puis cochez
**C'est un ordinateur (clavier, souris, disquettes)**. emu-rust coche souvent la case lui-même. Quand il ne sait pas, il
demande « Est-ce un ordinateur ou une console ? ». Il n'y a pas de case pour les CD, l'arcade et les moteurs de jeu
(Doom, Quake…).

Vous pouvez changer la case dans **Réglages > Systèmes non testés**. emu-rust dit ce qui va changer avant d'enregistrer.
Les vignettes se regroupent, ou se séparent, au scan suivant. Une version 8.5 ne lit plus une machine cochée comme
ordinateur.

**Clavier et souris.** Vos touches vont à la machine. La souris est capturée au premier clic dans la fenêtre, si la
machine s'en sert. La touche hôte ouvre le menu et libère la souris (voir « La touche hôte »). **Touche hôte + M**
capture ou libère la souris, **Touche hôte + K** ouvre le clavier virtuel, **Touche hôte + J** passe de clavier à
joystick.

Dans le menu, **Clavier et souris…** règle **Mode du clavier (ce jeu)**, **Capturer la souris au clic (ce jeu)** et
**Sensibilité de la souris (tous les jeux)**.

**Mode de départ.** Le ZX Spectrum, l'Atari 800 et le X68000 démarrent en joystick. Les autres ordinateurs démarrent
en clavier. Votre choix pour un jeu est retenu. Le **Mode par défaut** de **Réglages > Ordinateurs** passe aussi avant
le réglage de la machine. Sans jeu, la machine démarre toujours en clavier. Sur le ZX Spectrum, la manette imite un
joystick « Cursor » : choisissez ce joystick dans le jeu.

**Clavier virtuel.** Le ZX Spectrum, l'Atari 800, le Thomson, l'Apple II, le X68000 et le Macintosh ont chacun le
leur. Le VIC-20 et le Commodore 128 montrent celui du Commodore 64. Les autres machines montrent un clavier de PC.

**Touches spéciales.** Les touches que votre clavier n'a pas sont à ces endroits. La page d'aide du clavier les
reprend, sous **Touches spéciales des ordinateurs ajoutés**.

| Machine | Touche de la machine = votre touche |
|---|---|
| ZX Spectrum | Caps Shift = Maj gauche, Symbol Shift = Ctrl gauche |
| Atari 800 | Option = F2, Select = F3, Start = F4, Reset = F5, Help = F6, Break = Pause, Atari = touche sous Échap, Clear = Début, Insert = Inser |
| Thomson | STOP = Tab, CNT = Ctrl gauche, RAZ = Alt, ACC = Retour arrière, INS = Inser, EFF = Suppr |
| Apple II | Pomme ouverte = Alt, Pomme fermée = Alt Gr, Control = Ctrl gauche, Delete = Suppr, Reset = Fin |
| Sharp X68000 | OPT.1 = Alt, OPT.2 = Alt Gr, HELP = F11, BREAK = Pause, UNDO = Fin, ROLL UP = Page suiv., ROLL DOWN = Page préc., KIGOU = Impr. écran, TOUROKU = Arrêt défil |
| Macintosh | ⌘ = Alt, Control = Ctrl gauche |

Le Commodore 128 a des touches à lui (Esc, Alt, Help, pavé numérique) : tapez-les au clavier réel. Sur le BBC Micro,
F10 est la touche f0.

**Réglages du modèle.** Dans **Options du core**, le choix du modèle est en tête, pour le ZX Spectrum, l'Atari 800, le
Thomson, l'Apple II et le PC-88. Il se règle pour un jeu ou pour tous. Votre réglage passe toujours avant celui
d'emu-rust. Exemples : Star Raiders (Atari 800) demande `400/800 (OS B)`, L'Aigle d'or (Thomson) demande `TO7/70`.
Dans L'Aigle d'or, maintenez la touche un instant.

**Démarrage et cassettes.** Le jeu démarre seul quand le core le permet. Sur le ZX Spectrum, les cassettes se chargent
seules et en accéléré. Sur le Thomson, si une cassette ne démarre pas, appuyez sur Start à la manette ; elle se charge
à vitesse normale. Pour une cassette MO5, choisissez d'abord le modèle MO5 dans les **Options du core**. Sur l'Atari
800, sans votre ROM `ATARIXL.ROM`, une cassette ne démarre que si vous réglez « SIO Acceleration » sur `disabled` dans
les **Options du core** ; elle se charge alors à la vitesse réelle.

**Sauvegarder sur Thomson et Apple II.** La protection en écriture est levée sur la copie de travail seulement. Vous
n'avez rien à régler.

**Démarrer sans jeu.** Le menu **Ordinateurs** de la bibliothèque propose aussi le ZX Spectrum, l'Atari 800, le
Thomson, l'Apple II, le VIC-20, le Commodore 128, le BBC Micro et le PC-88. Une machine n'y figure que si vous l'avez
ajoutée et si son core est installé.

**Fichiers système.** Certaines machines en demandent, à fournir vous-même. La fiche du core les nomme.

- CD-i : le BIOS `cdimono1.zip`, dans `system/same_cdi/bios/`. Le jeu ne part pas seul : choisissez « PLAY CD-I » avec
  la manette.
- MSX et MSX2 : blueMSX demande son dossier `Machines`, fMSX ses fichiers ROM, dans le dossier `system`.
- PC-88 : des ROM dans `system/quasi88/`. Sans elles, l'écran reste presque vide.
- FM Towns : les fichiers système du FM Towns.
- PC-98 : aucun. Les caractères japonais demandent un fichier de police dans `system/np2kai/`.
- ZX Spectrum, Atari 800, Thomson, Apple II, VIC-20, Commodore 128 et BBC Micro : aucun n'est à fournir.

**Où va ce que le jeu écrit.** Votre fichier n'est jamais modifié. Au lancement, emu-rust en fait une copie de travail,
dans le dossier des sauvegardes. Le jeu écrit sur cette copie. Vous la retrouvez à la partie suivante. Chaque core a sa
propre copie : ce qui est écrit avec l'un n'existe pas avec l'autre.

**Et une machine qui n'est pas un ordinateur ?** Le jeu joue aussi sur une copie. S'il n'y a rien écrit, elle est
retirée à la fin de la partie et ne prend pas de place. Sinon, elle est gardée et reprise. Les CD, les jeux d'arcade et
les moteurs de jeu sont lus à leur place. Avant le premier lancement, emu-rust prévient : « Ce moteur de jeu lit vos
fichiers directement et pourrait les modifier. » **Ça marche chez moi** supprime cet avertissement.

**Place libre.** Avant de copier, emu-rust vérifie la place. S'il n'y en a pas assez, il le dit et n'écrit rien. Pour
une copie de plus de 16 Mo environ, il veut garder environ 200 Mo libres en plus. La première copie d'un gros disque dur
peut figer la fenêtre un moment.

**Plusieurs disquettes.** Les jeux nommés « (Disk 1) », « (Disk 2) »… dans le dossier de la machine n'ont qu'une
vignette. Un fichier `.m3u` et une archive avec plusieurs images de disquettes marchent aussi. Selon le core, vous
changez de disquette en jeu (menu **Disquettes…**, ou touche hôte + **D**), ou vous la choisissez au lancement (« Quel
disque lancer ? »). Un jeu a 32 disquettes au plus.

**Essai avant le lancement.** Toutes les disquettes sont copiées dans un dossier d'essai. Ni votre fichier ni votre
copie de travail ne sont touchés. Au-delà de 64 Mo, le jeu n'est pas essayé.

**Réinitialiser.** Pour repartir de votre fichier : menu (**Échap**), **Réinitialiser les disquettes…** (directement, ou
dans l'écran **Disquettes**). Le jeu redémarre. Sur une machine qui n'est pas un ordinateur, l'entrée s'appelle
**Repartir du fichier d'origine…**. Elle apparaît seulement si une copie existait déjà au lancement.

**Supprimer la copie de travail.** Jeu fermé, ouvrez la fenêtre **Infos** du jeu. Il y a un bouton
**Supprimer la copie de travail de … (taille)…** par core qui a une copie.

Dans les deux cas, emu-rust demande confirmation. Ce que le jeu a écrit est perdu. Votre fichier d'origine n'est pas
touché, et les autres sauvegardes du jeu sont gardées. Pour un ordinateur, les états sauvegardés avec cette copie ne se
chargent plus. Si votre fichier d'origine est introuvable, rien n'est supprimé.

Sur un partage réseau qui ne gère pas les verrous, **Supprimer la copie de travail de …** est refusé : emu-rust ne peut
pas vérifier que le jeu est fermé. **Réinitialiser les disquettes…** reste possible en jeu.

Si la copie contient une disquette remise dans la liste par **Reprendre** et dont l'original n'est pas connu, emu-rust
demande une confirmation de plus avant de la supprimer, en jeu comme dans la fenêtre **Infos**.

**Limites connues.**

- Les CD d'un ordinateur ajouté ne sont pas pris en charge. Le FM Towns est une machine à CD (voir « Machines à CD »).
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
- Aucune machine, officielle ou ajoutée, n'accepte les fichiers `.cmd`, `.vfl`, `.yaml` et `.rvvm`, lancés seuls ou
  nommés dans une liste. Ce sont des textes qui nomment d'autres disques : le core les ouvrirait où ils sont et
  pourrait modifier vos originaux. Lancez l'image, ou une liste `.m3u` d'images.
- Les images copiées d'un jeu ne peuvent pas dépasser 2 Gio au total (512 Mio par image dans une archive).
- Une cartouche ajoutée de plus de 2 Gio est refusée.
- Dans une archive sans image de disquette ni de disque dur, seul le premier jeu est pris.
- Une archive avec un disque dur et des disquettes est prise pour un jeu à plusieurs disquettes.
- Un core de cartouches qui cherche un fichier à côté du jeu ne le trouve plus.
- Un CD, un jeu d'arcade ou un moteur de jeu est lu en place : un core qui écrirait dedans le modifierait.
- Un moteur de jeu dont le core n'a pas de fiche n'est pas reconnu comme tel.

<!-- section: custom-x68000 -->
### Sharp X68000

**Fichiers système.** Il en faut deux, à vous : `keropi/iplrom.dat` et `keropi/cgrom.dat`, dans le dossier `system`.
**Importer un BIOS…** les range au bon endroit. Sans eux, le jeu n'est pas lancé, car le core planterait. Le message
nomme les fichiers qui manquent.

**Disquettes.** Les deux premières disquettes d'un jeu sont déjà dans les deux lecteurs. Le menu **Disquettes…**
change celle du second lecteur. Pour changer celle du premier, réglez d'abord l'option **Swap Disks on Drive** du core
sur `FDD0`. Si un jeu a plus de dix disquettes, le core ne voit que les dix premières.

**Disque dur.** Une image `.hdf` est copiée comme les disquettes : le jeu écrit sur la copie. Elle n'a pas encore été
essayée.

**Clavier et manette.** Le jeu démarre en joystick. Le clavier virtuel est celui du X68000. Seule la touche F12 n'est
pas transmise au core. Les boutons L2 et R2 de la manette ne font rien par défaut et se règlent dans les
**Options du core**. Le menu et le clavier internes du core ne sont pas proposés.

**Réglages.** La vitesse du processeur, la mémoire et le lecteur changé par le menu sont en tête des
**Options du core**.

Il n'y a pas de démarrage sans jeu.

<!-- section: custom-macintosh -->
### Macintosh

**Ajouter.** Le core est Mini vMac, la machine **Apple - Macintosh**.

**La ROM.** Il faut votre fichier `MacII.ROM` (**Importer un BIOS…**). Sans lui, emu-rust prévient avant le lancement,
avec **Lancer quand même** ; l'écran reste alors noir.

**Disques.** Choisissez l'image, ou une liste (`.m3u`), avant de lancer le jeu. Pour un jeu en plusieurs disquettes ou
une liste, emu-rust demande quelle disquette lancer et ne donne que celle-là au core. On n'en change pas pendant la
partie : le menu du core ne charge rien. Un programme qui réclame une deuxième disquette en cours de route ne peut
donc pas continuer.

**Vos fichiers.** Votre image n'est jamais modifiée : le Mac écrit sur la copie de travail, et le core ne peut lire et
écrire que là. Il n'y a pas d'essai avant le lancement : emu-rust dit « l'essai n'a pas pu être préparé ». Il n'y a
pas d'états sauvegardés : sauvegardez dans le jeu.

**Souris et clavier.** Votre souris pilote le pointeur, après un clic dans la fenêtre. Le jeu démarre en clavier, avec
un clavier virtuel de Macintosh. ⌘ est sur la touche Alt. La touche Option n'existe pas dans ce core. F10, Select et L
ne sont pas transmis : ils couperaient la souris ou ouvriraient le menu et le clavier du core.

**Limites.** SimCity 1.5 plante (il demande un coprocesseur). Il n'y a pas de démarrage sans jeu.

<!-- section: custom-transfer -->
### Exporter et importer une machine

Dans **Réglages > Systèmes non testés**, vous pouvez passer une machine ajoutée d'un ordinateur à un autre.

- **Exporter…**, à côté d'une machine, écrit un fichier `<identifiant>.emu-rust.toml` dans le dossier choisi. Il
  contient la définition de la machine, les touches (clavier et manette) et les options de ses cores. Il ne contient ni
  jeu, ni core, ni BIOS, ni les réglages faits pour un seul jeu, ni les manettes apprises. Une option qui contient un
  dossier de votre ordinateur est laissée de côté, et l'écran le dit ; relisez tout de même le fichier avant de le
  donner.
- Le fichier d'un ordinateur ajouté ne peut pas être lu par une version 8.5 : elle dit qu'il vient d'une version plus
  récente. **Remplacer** prend la case « ordinateur » du fichier.
- **Importer…**, en haut de l'onglet, lit un tel fichier. Rien n'est écrit avant vos réponses aux questions ci-dessous.
- Si la machine existe déjà : **Remplacer** ou **Annuler**. Les jeux et les sauvegardes ne sont pas touchés : la machine
  garde ses extensions et ses cores, en premier, et ceux du fichier s'y ajoutent. Remplacer une machine à cartouches par
  une machine à CD, ou l'inverse, est refusé.
- Si vous avez réglé autrement ses touches ou les options d'un de ses cores : **Garder les miens** ou
  **Prendre ceux du fichier**. Les options d'un core valent aussi pour les autres machines qui l'utilisent.
- Si aucun core de la machine n'est installé : **Installer et importer**, **Importer sans installer** ou **Annuler**,
  avec une nouvelle acceptation du « contenu non vérifié » si emu-rust n'a pas examiné ce core. Pour une machine
  remplacée, seuls ses cores déjà en place comptent : avec un autre core, ses jeux démarrent sans leurs sauvegardes tant
  que l'ancien n'est pas réinstallé. **Installer et importer** n'est pas proposé si aucun n'existe pour votre système.
- Un fichier abîmé ou avec une valeur inconnue est refusé en entier. Il est aussi refusé si la machine est prise en
  charge par emu-rust, ou si elle fait double emploi avec une autre machine ajoutée.

<!-- section: arcade -->
### Arcade

Les jeux d'arcade ont leur propre machine non testée, **Arcade**, avec un seul dossier.

**Ajouter la machine.** Sur l'écran **Cores**, **Ajouter un système non testé…**, choisissez **FinalBurn Neo** ou
**MAME 2003-Plus**, cochez **Arcade**, puis **Ajouter**. L'autre core s'ajoute de la même façon : il rejoint la même
machine. Ce sont les deux seuls cores dont emu-rust connaît les jeux. Dès l'ajout, il télécharge leurs deux listes
d'arcade (environ 34 Mo), même avec un seul core. Sans connexion, reprenez plus tard avec **Mettre à jour les listes**,
dans la fiche de la machine (**Réglages > Systèmes non testés**). D'autres cores d'arcade peuvent être ajoutés : leurs
fichiers ne sont pas contrôlés.

**Où mettre les jeux.** Dans `roms/arcade/`. Gardez les archives telles quelles : ni décompressées, ni renommées. Si un
jeu demande un BIOS (par exemple `neogeo.zip` pour la Neo Geo) ou les fichiers d'un jeu parent (la version de référence
d'un jeu dont le vôtre est une variante), mettez leurs archives à côté, dans le même dossier. Des sous-dossiers sont
permis, pour garder deux versions d'un même fichier : chacun contient ses BIOS et ses jeux parents. L'application ne
télécharge jamais ces fichiers.

**Les listes.** Chaque core a la sienne : pour chaque nom d'archive, le titre du jeu et les fichiers attendus. Elle
donne le titre affiché. Un jeu absent des listes garde son nom de fichier et peut démarrer quand même. Les BIOS n'ont pas
de vignette. La jaquette est demandée comme pour les autres jeux (à activer) ; à défaut, l'écran-titre.

**Les marques.** Au scan, emu-rust compare l'archive à la liste du core qui lancera le jeu, et marque la vignette :

| Marque | Ce que cela veut dire |
|---|---|
| **BIOS absent** | Le BIOS du jeu n'est pas trouvé, ou il est incomplet pour ce core |
| **jeu parent absent** | Il manque l'archive du jeu parent |
| **autre version** | Des fichiers manquent ou diffèrent de ceux que ce core attend |
| **non pris en charge** | Le jeu demande l'image d'un disque dur (CHD) |
| **nom à corriger** | Le nom du fichier n'est pas en minuscules, et ce core ne le trouvera pas : renommez-le vous-même |

Sans marque, soit tout est là, soit emu-rust ne sait pas. La fenêtre **Infos** dit si le jeu est absent de la liste ou
si ses fichiers n'ont pas pu être contrôlés ; pour un core sans liste, elle ne dit rien des fichiers. Au lancement d'un
jeu marqué, « Ce jeu risque de ne pas démarrer » nomme ce qui manque, avec **Lancer quand même** ou **Annuler**. Une
marque « autre version » peut être en trop avec FinalBurn Neo : le jeu peut marcher quand même.

**Choisir le core.** emu-rust prend de lui-même celui qui trouve tous les fichiers du jeu. Si les deux conviennent, il
prend celui qui est installé, puis votre core préféré pour cette machine, sinon FinalBurn Neo. Il peut proposer
d'installer l'autre core ou de l'ajouter à la machine. Pour choisir vous-même : **Lancer avec…**, au clic droit sur la
vignette, avec la touche `C`, ou dans la fenêtre **Infos** (à la manette : Triangle, puis **Lancer avec…**). Cochez
**Retenir pour ce jeu** avant de cliquer sur un core pour garder ce choix ; **Choix automatique** l'oublie. Chaque core
a ses propres sauvegardes : celles faites avec l'un ne sont pas reprises par l'autre.

**Lancement.** Le core lit l'archive à sa place, sans extraction ni copie, essai avant le premier lancement compris. Un
`.7z` convient à FinalBurn Neo, pas à MAME 2003-Plus (« Ce core ne lit pas les .7z. Refaites un .zip du même nom. »).

**Pièce, départ, partie gratuite.** **Select** met une pièce, **Start** démarre : par défaut Maj droite et Entrée au
clavier ; Share et Options sur la DualShock 4. L'écran des touches rappelle les vôtres. Avec FinalBurn Neo, la partie
gratuite est activée d'office quand emu-rust reconnaît ce réglage du jeu ; votre réglage dans **Options du core** reste
prioritaire. Avec MAME 2003-Plus, mettez une pièce, ou réglez la partie gratuite dans son propre menu.

**Sons à part.** Quelques jeux lisent des sons dans une deuxième archive, que vous fournissez. La fenêtre **Infos** dit
s'ils sont présents. **Ajouter les sons…** copie votre fichier, sans le modifier, là où le core le lit. Il doit porter
le nom demandé, être un `.zip` lisible et ne pas dépasser 256 Mio. Sans eux, le jeu démarre quand même.

**Rangement.** **Ranger les ROMs…** propose de déplacer vers `roms/arcade/` les archives dont le nom et le contenu
correspondent à une liste, BIOS et jeux parents compris, sans jamais les renommer ni écraser un fichier. **Limite** :
un jeu déjà rangé dans le dossier d'une autre machine n'est pas proposé ; déplacez-le vous-même.

**Écran vertical.** Les jeux d'arcade à écran vertical s'affichent droits, avec des bandes noires sur les côtés. Il n'y
a pas de mode pour un écran tourné.

Les jeux qui demandent un pistolet, une boule, une molette ou un volant se lancent, sans garantie d'être jouables.

<!-- section: downloads -->
### Ce que l'application télécharge, et ce que vous fournissez

L'application télécharge seulement :

- les **cores** (depuis le site officiel de libretro) ;
- les **BIOS libres** (par exemple EmuTOS pour l'Atari ST) ;
- les **bases d'identification** (DAT de libretro-database) : quand vous les mettez à jour ou les cherchez, et
  automatiquement quand vous ajoutez une machine à CD ;
- les **listes d'arcade** (libretro-database) : à l'ajout de la machine **Arcade** ou d'un de ses cores, puis avec la
  mise à jour des bases ;
- les **jaquettes** et les informations sur les jeux (si vous les activez) ;
- la SoundFont libre pour le PC DOS, **seulement si vous le demandez**.

Elle ne télécharge **jamais** de jeu ni de BIOS commercial. Les jeux et les BIOS d'origine (PlayStation,
Mega CD, Kickstart de l'Amiga, 3DO...) sont à vous : procurez-vous-les vous-même. L'application reconnaît un
fichier par son empreinte et le range au bon endroit grâce au bouton **Importer**.

<!-- section: library -->
## 2. La bibliothèque

- **Barre du haut** : la recherche, les vues **Tous les jeux**, **Favoris** et **Récents**, le tri (par titre ou
  **Tri : récents**), **Scanner**, **Dossier des ROMs**, le menu **Ordinateurs**, **Cores**, **Aide**, **Réglages**
  et **Quitter**.
- **Menu Ordinateurs** : il démarre une machine sans jeu (bureau Atari ST, Workbench / AROS de l'Amiga, BASIC de
  l'Amstrad CPC ou du Commodore 64). Il liste ensuite les machines que vous avez ajoutées et qui démarrent sans jeu
  (voir « Ordinateurs ajoutés »). Flèches Haut et Bas pour choisir, Entrée pour lancer, Échap pour fermer.
- **Scan** : le bouton **Scanner** parcourt vos dossiers. Vous pouvez aussi scanner à chaque ouverture
  (**Réglages > Jeux**). Les jeux sont reconnus par leur contenu, pas seulement par leur nom.
- **Jaquettes** : elles sont désactivées au départ. Activez-les dans **Réglages > Jaquettes**.
  Pour réessayer celles qui manquent : **Rechercher à nouveau les jaquettes absentes**.
- **Chercher** : tapez `/` (ou Ctrl+F) puis le nom du jeu.
- **Favoris** : sélectionnez un jeu et appuyez sur `F` (ou cliquez l'étoile). La vue **Favoris** les regroupe.
  La vue **Récents** garde les derniers jeux lancés.
- **Fichiers non lus** : après un scan, **Voir les fichiers non lus** donne la raison pour chaque fichier que le
  scan n'a pas pu lire ou dans lequel il n'a reconnu aucun jeu. Le **Journal** les liste tous.
- **Jeux à plusieurs disquettes** : un jeu en plusieurs disquettes (fichier `.m3u`) n'apparaît qu'une fois.
  Des disquettes numérotées par leur dernier chiffre (`MANIACD0.D64`, `MANIACD1.D64`) sont aussi regroupées.
  Vous changerez de disquette en cours de partie (voir plus bas).
- **Clic droit sur une vignette** : un seul menu, **Infos** (touche `I`), pour un jeu d'arcade **Lancer avec…**
  (touche `C`), **Réinitialiser la jaquette** (touche `R`) et, pour un jeu Mega CD, **Ce jeu est un CD 32X** ou
  **Ce n'est pas un CD 32X** (touche `X`).
- **Navigation** : flèches pour choisir, Entrée pour jouer, Échap pour effacer la recherche. Pour atteindre la barre
  du haut : Tab, ou flèche Haut depuis la première rangée de jeux. Dans la barre, Gauche et Droite passent d'un bouton
  à l'autre et Bas revient au même jeu. Depuis la dernière rangée, Bas mène au bouton **Replier** ou **Déplier** du
  volet, et Haut en revient.

<!-- section: bottom-pane -->
### Le volet du bas

La zone du bas de la bibliothèque montre les actions attendues, ce qui est en cours, des notes sur le jeu choisi et
l'aide des touches. Vous pouvez la réduire à une ligne avec le bouton **Replier**, la touche `V` ou le bouton Carré
de la manette, et la rouvrir avec **Déplier**. Elle est dépliée au premier lancement, puis votre choix est gardé.

Replié, le volet montre ce qui est en cours (mise à jour des bases, scan, jaquettes) et, si besoin, un signal :

| Signal | Ce qui attend |
|---|---|
| ⚠ Erreur | Une erreur à lire |
| ⚠ BIOS manquant | Un fichier obligatoire manque pour le jeu choisi |
| ⚠ Bascule en attente | Une bascule vers un système officiel est à faire ou à terminer |
| ⚠ Fichiers non lus | Le scan n'a pas pu lire des fichiers |
| ⚠ Manette non reconnue | Une manette branchée est à configurer |

S'il y en a plusieurs, le plus urgent est affiché, suivi de « +1 », « +2 »… Cliquez sur le signal pour déplier le
volet. Il ne se déplie jamais tout seul.

<!-- section: game-info -->
### Infos sur un jeu

Choisissez un jeu, puis appuyez sur `I` ou sur le bouton Triangle de la manette, ou faites un clic droit puis
**Infos**. Sans Triangle, utilisez le bouton **Infos** en haut du volet déplié.

La fenêtre donne le titre, le système, le core utilisé (et s'il n'est pas installé), la façon dont le jeu a été
reconnu, sa région, la marque **CD 32X** le cas échéant, et ses fichiers. Les chemins partent du dossier des ROMs ;
pour un fichier rangé ailleurs, seul son nom est montré.

- **Copier** copie le texte de la fenêtre.
- **Ouvrir le dossier** ouvre le dossier du jeu (bouton absent sous Docker).
- Pour un jeu d'arcade, la fenêtre ajoute le contrôle des fichiers et les boutons **Lancer avec…** et, si le jeu a des
  sons à part, **Ajouter les sons…** (voir « Arcade »).
- **Fermer**, Échap ou le bouton Rond de la manette revient à la bibliothèque, sur le même jeu.

<!-- section: archived-cd -->
### CD dans une archive

Un CD de Mega CD, de PlayStation, de 3DO ou d'une machine à CD que vous avez ajoutée peut rester dans son `.zip` ou
son `.7z`. L'archive contient **un seul CD** : un fichier `.cue` et ses pistes, ou un seul fichier `.iso`, `.chd` ou,
pour la PlayStation seulement, `.pbp`.
Au premier lancement, emu-rust demande à l'**extraire** dans son cache et indique la place nécessaire ; cela peut être
long. Ensuite, le CD est réutilisé sans question. Votre archive n'est jamais modifiée. Les sauvegardes et les états
portent le nom de l'archive.

- **Ranger l'archive** : dans `roms/megacd/`, `roms/psx/` ou `roms/3do/`. Ailleurs, un CD absent de la base
  d'identification reste dans les fichiers non classés. Pour une machine ajoutée, l'archive doit être dans son dossier
  `roms/<identifiant>/`.
- **Changement de disque** : il n'est pas possible pendant la partie. Pour un jeu à plusieurs CD, décompressez-les,
  ou convertissez chacun en `.chd`.
- **Place** : 2 Gio au plus par CD, archive comme contenu extrait. Un CD plus gros que le cache est refusé : augmentez
  le cache (voir « Cache d'extraction »). **Réglages > Stockage**, **Supprimer les CD extraits** libère la place,
  après confirmation ; ils seront extraits de nouveau au besoin, et vos sauvegardes sont gardées.
- **En ligne de commande** (`--core` et `--rom`), le CD est extrait sans question : la place nécessaire puis la
  progression s'affichent. Ctrl+C arrête l'extraction.

<!-- section: 7z-archives -->
### Archives `.7z`

Un jeu peut rester dans son archive `.7z`, comme dans un `.zip` : cartouches, disquettes, jeux DOS et systèmes non
testés. Votre archive n'est jamais modifiée. Pour les CD, voir « CD dans une archive ». Les jeux d'arcade ne sont
jamais sortis de leur archive (voir « Arcade »).

- **Lancement** : quand emu-rust doit sortir le jeu de l'archive, une fenêtre « Préparation du jeu… » montre la
  progression. **Annuler** (ou Échap) arrête tout. Une cartouche est sortie à chaque lancement, dans un dossier
  temporaire.
- **Disquettes** : comme avec un `.zip`, ce que le jeu y écrit est gardé. Votre archive, elle, ne change pas.
- **Jeux DOS** : si le core ne lit pas les `.7z`, emu-rust convertit l'archive au premier lancement, puis réutilise
  cette copie. Votre progression est rangée à part.
- **Copie non protégée** (rare) : si emu-rust ne peut pas protéger la copie de travail, il demande
  **Jouer quand même** ou **Annuler**. Avec **Jouer quand même**, ce que le jeu écrit sur ses disquettes est perdu
  en quittant, et il n'y a pas de sauvegarde d'état pendant la partie, ni à enregistrer ni à charger. Les disquettes
  déjà enregistrées sont gardées, mais cette partie ne les utilise pas.
- **Même jeu en `.zip` puis en `.7z`** : ce sont deux fichiers différents. Avec le même core, le `.7z` lancé après le
  `.zip` range ses sauvegardes sous « Jeu (2) » et repart de zéro. Celles du `.zip` restent intactes.

Limites :

- Une archive chiffrée (avec mot de passe) est refusée.
- Les compressions zstd, lz4 et brotli, proposées par certains logiciels, ne sont pas lues. Recréez l'archive avec la
  compression habituelle de 7-Zip (LZMA2).
- Les fichiers `.rar` et les archives en plusieurs morceaux (`.7z.001`, `.7z.002`…) ne sont pas lus. Une archive
  rangée dans une autre archive n'est pas ouverte.
- Sont aussi refusés : un fichier `.7z` de plus de 1 Gio (2 Gio pour un CD), une archive de plus de 4 096 fichiers,
  une liste de fichiers qui prend plus de 10 secondes à lire, et une archive qui demande plus de 256 Mio de mémoire.
- Un jeu DOS converti prend la place du jeu décompressé.
- Si un core DOS ne lit pas les `.7z`, il n'en accepte ni dans un `.m3u`, ni ajouté depuis le menu **Disquettes**.
- **Retour à la version 8.0** : n'y revenez pas avec la même bibliothèque. Son scan ne voit pas les `.7z` et retire
  leurs jeux de la liste (favoris, historique et jaquettes perdus). Les sauvegardes et les réglages par jeu
  restent sur le disque.

<!-- section: sega-cd-32x -->
### Jeux Sega CD 32X

Quelques jeux Mega CD demandent aussi la 32X (par exemple Night Trap en version 32X). Ils ne tournent qu'avec
le core **picodrive** : l'application ne les lance jamais avec genesis_plus_gx, et propose d'installer picodrive
s'il manque. Un tel jeu porte la pastille **32X**. Il est reconnu par son disque ou par son nom (« (Sega CD
32X) », « (Mega CD 32X) », « (CD 32X) »…). Sinon, marquez-le vous-même : sélectionnez-le, puis clic droit
**Ce jeu est un CD 32X**, ou la touche `X`. La marque est gardée dans `config.toml` (`[library] cd32x`) ; les
sauvegardes faites avec l'autre core ne sont pas reprises. La même touche retire la marque.

<!-- section: original-files -->
### Fichiers d'origine du jeu sélectionné

Quand le core qui lancera le jeu sélectionné exige ou gagne à avoir un fichier que vous devez fournir (BIOS,
Kickstart, ROM MT-32…), un bandeau s'affiche dans le volet, en bas de la bibliothèque (volet replié : signal
**⚠ BIOS manquant** si un fichier obligatoire manque). Il dit, pour chaque fichier, s'il est
**absent**, présent avec une **empreinte inattendue** (une autre version) ou **non vérifié**, et ce qu'il apporte.
Le bouton **Importer…** ouvre l'import ; un fichier inconnu peut être importé quand même, comme « non vérifié ».

<!-- section: footer-log -->
### Pied de page et journal

En bas de chaque écran (bibliothèque, Réglages, Cores, Aide, assistant, et le menu en jeu) : la version
d'emu-rust, puis le bouton **Journal**. Le bouton affiche le nombre d'erreurs et d'avertissements non lus.
Le **Journal** liste les messages techniques de l'application et des cores, avec un filtre (**Erreurs**,
**Avertissements**, **Tout**), **Copier le journal** et **Ouvrir le dossier des journaux**. PgUp / PgDn font
défiler, Échap revient à l'écran précédent. Le journal est aussi écrit dans `logs/emu-rust.log` (dans le
dossier de données) ; le fichier de la séance précédente est gardé sous `emu-rust.log.1`.

<!-- section: in-game -->
## 3. En jeu

<!-- section: menu -->
### Le menu

Appuyez sur **Échap** : le menu s'ouvre et le jeu s'arrête. Vous pouvez y reprendre la partie, sauvegarder,
charger, changer de disquette, régler la manette ou quitter.

En bas du menu, **Derniers messages** reprend les messages affichés pendant la partie (avec l'heure) ; **Copier**
les copie tous. Le bouton **Journal** du pied de page ouvre le journal sans quitter le jeu ; Échap revient au menu.

<!-- section: host-key -->
### La touche hôte (systèmes « ordinateur »)

Sur les ordinateurs (Atari ST, Amiga, PC DOS, Amstrad CPC, Commodore 64 et les ordinateurs que vous avez
ajoutés), le clavier sert au jeu. Un raccourci utilise donc une touche à part, la **touche hôte** : **Ctrl droit** par
défaut.

- Touche hôte seule : ouvre le menu.
- Touche hôte + une lettre : un raccourci (voir le tableau du §4).

Si votre clavier n'a pas de Ctrl droit, une autre touche peut être choisie dans la configuration.
Sur un Mac, la touche ⌘ de droite est possible.

<!-- section: saves -->
### Sauvegardes

Il y a deux sortes de sauvegarde.

- **Sauvegarde d'état** : une photo complète du jeu à un instant donné. Il y a plusieurs emplacements.
  **F2** sauvegarde, **F4** charge, **F6** / **F7** changent d'emplacement.
  Attention : sur les jeux à disquettes, l'état ne contient pas les disquettes.
- **Image d'un état** : le menu montre une petite image du jeu, prise au moment de la sauvegarde, pour l'emplacement
  choisi, et dans la question « Charger cet état ? ».
  Les états faits avant la version 8.6.1 se chargent comme avant, avec « pas d'image » à côté de la date. Un état
  sauvegardé juste après un chargement ou une réinitialisation, sans que le jeu ait repris, n'a pas d'image non plus.
  « Illisible » veut dire que le fichier de cet emplacement ne peut pas être lu.
- **Remplacer un état** : « Sauvegarder l'état », dans le menu, demande avant de remplacer un état et montre son image.
  La réponse proposée est **Non**. **F2** et le raccourci de la manette remplacent tout de suite, sans question.
- **État refusé (disquettes Amiga, Atari ST, Commodore 64 et DOS)** : un état se souvient de la copie de travail avec
  laquelle il a été fait. Il est refusé après **Réinitialiser les disquettes…**, après un déplacement du dossier des
  sauvegardes, ou si ce dossier est ouvert par un autre chemin (un lien, par exemple).
  La règle vaut aussi pour les ordinateurs que vous avez ajoutés.
- **État d'avant la version 8.1 (Amiga, Atari ST)** : emu-rust demande confirmation avant de le charger, car le jeu
  pourrait écrire sur d'autres disquettes, même celles d'un autre jeu. La réponse proposée est **Non**.
- **Sauvegarde en jeu** : celle du jeu lui-même (cartouche avec pile, carte mémoire, fichier de sauvegarde).
  Elle se fait par les menus du jeu et est conservée automatiquement.

<!-- section: change-disk -->
### Changer de disquette

Pour un jeu à plusieurs disquettes : menu **Disquettes**, ou touche hôte + **D** (disquette suivante).
Vos jeux d'origine ne sont jamais modifiés : le jeu écrit sur une copie de travail.
Pour les machines que vous avez ajoutées, voir « Ordinateurs ajoutés ».

<!-- section: keyboard -->
## 4. Clavier

Raccourcis par défaut en jeu (sans touche hôte) :

| Touche | Action |
|---|---|
| Échap | Menu |
| P | Pause |
| F5 | Redémarrer le jeu |
| F2 / F4 | Sauvegarder / charger l'état |
| F6 / F7 | Emplacement précédent / suivant |
| Espace (maintenu) | Avance rapide |
| F11 | Plein écran |
| F3 | Afficher les statistiques |

Sur un portable où les touches F demandent la touche Fn, utilisez **Ctrl + lettre** : S sauvegarde,
L charge, `,` et `.` changent d'emplacement, R redémarre, F plein écran, I statistiques.

Sur les ordinateurs, avec la touche hôte maintenue :

| Touche hôte + | Action |
|---|---|
| S / L | Sauvegarder / charger l'état |
| `,` / `.` | Emplacement précédent / suivant |
| R | Redémarrer |
| P | Pause |
| Espace (maintenu) | Avance rapide |
| F / I | Plein écran / statistiques |
| K | Clavier virtuel à l'écran |
| M | Capturer ou libérer la souris |
| J | Passer de clavier à joystick |
| D | Disquette suivante |

La souris est capturée au premier clic dans la fenêtre ; la touche hôte la libère.

Pour les consoles, le clavier imite la manette. Par défaut : flèches (ou ZQSD) pour la croix, Entrée pour
Start, Maj droite pour Select. Pour changer les touches, ouvrez le menu puis la configuration des touches.

Hors d'une partie :

| Touche | Action |
|---|---|
| Ctrl + Tab | Onglet suivant (Réglages, Cores) |
| Ctrl + Maj + Tab | Onglet précédent (Réglages, Cores) |
| I | Infos du jeu choisi (bibliothèque) |
| C | Lancer avec…, pour un jeu d'arcade (bibliothèque) |
| V | Replier ou déplier le volet (bibliothèque) |

Ces touches ne font rien pendant une saisie ou quand une fenêtre ou un menu est ouvert. Vous pouvez aussi atteindre
les onglets avec Tab, puis passer de l'un à l'autre avec les flèches Gauche et Droite ; Bas entre dans l'onglet.

<!-- section: controllers -->
## 5. Manettes

Hors d'une partie, la croix, Croix et Rond servent à vous déplacer, valider et revenir. S'y ajoutent :

| Bouton | Action |
|---|---|
| L1 / R1 | Onglet précédent / suivant (Réglages, Cores) |
| Triangle | Infos du jeu choisi (bibliothèque) |
| Carré | Replier ou déplier le volet (bibliothèque) |

Sans ces boutons, la croix mène aux onglets, au volet et à son bouton « Infos ». En partie, menu compris, rien de cela
ne s'applique.

<!-- section: dualshock-4 -->
### DualShock 4 (manette PlayStation 4)

Branchez-la en USB, ou en Bluetooth, avant ou pendant l'usage. Une notification indique le joueur attribué.
Le premier branché est le joueur 1. Le clavier reste utilisable en même temps.

Le bouton **PS** (ou **Share** si votre système garde PS pour lui) sert de touche de raccourci. Maintenez-le,
puis :

| PS + | Action |
|---|---|
| Options | Menu |
| Share | Pause |
| R1 / L1 | Sauvegarder / charger l'état |
| Droite / Gauche | Emplacement suivant / précédent |
| R2 (maintenu) | Avance rapide |
| Triangle | Plein écran |
| Carré | Redémarrer |
| Croix | Statistiques |

Un appui bref sur PS ne fait rien : pas de menu par accident.

<!-- section: unknown-controller -->
### Manette non reconnue (à partir de la version 7.2)

Les manettes USB bon marché (type SNES) ne sont parfois pas reconnues, ou ont des boutons mal placés.
Vous pouvez les apprendre une fois ; l'application s'en souvient pour ce modèle.

1. Branchez la manette. Si elle est inconnue, une notification dit : « Manette non reconnue ».
2. Ouvrez **Réglages > Manettes**. La liste indique pour chaque manette : reconnue, apprise ou non reconnue.
3. Cliquez sur **Configurer** (aussi possible pour une manette reconnue dont les boutons sont faux).
4. Choisissez la forme de votre manette : SNES, NES, Mega Drive 3 boutons ou 6 boutons.
5. Suivez les invites, une touche à la fois (« Appuyez sur A... »). Commencez par la croix.
   **Passer** saute une touche, **Retour** revient en arrière, **Annuler** (ou Échap) abandonne.
   Un bouton déjà utilisé est refusé avec un message.
6. À la fin, cliquez sur **Enregistrer**.

La manette apprise se rattache seule à chaque branchement. **Oublier** efface l'apprentissage.
Pendant l'apprentissage, la manette ne commande pas les menus : utilisez la souris ou le clavier.

Sur une manette apprise, **Select** sert de touche de raccourci (comme PS sur la DualShock) :
Select + Start ouvre le menu, Select + R1 sauvegarde l'état, Select + L1 le charge.
Appuyé **seul**, Select reste transmis au jeu (beaucoup de jeux en ont besoin) ; pendant une combinaison, le jeu
peut le voir une fraction de seconde avant que le second bouton soit pressé.

<!-- section: settings -->
## 6. Réglages

Ouvrez **Réglages** depuis la bibliothèque. Les réglages sont répartis en sept onglets, qui défilent chacun de leur
côté. L'application retient le dernier onglet utilisé jusqu'à sa fermeture.

Onglet **Jeux** :

- **Dossiers de ROMs** et scan à l'ouverture ; **Créer les dossiers des systèmes** et **Ranger les ROMs…**
  (voir « Ranger les ROMs ») ;
- **Bases d'identification** (DAT) : elles aident à reconnaître et nommer les jeux ; bouton de mise à jour.

Onglet **Jaquettes** :

- **Jaquettes** : activation et réessai des jaquettes absentes ;
- **Identifiants** pour les services de jaquettes facultatifs (les mots de passe ne s'affichent jamais).

Onglet **Manettes** : liste et apprentissage (à partir de la 7.2).

Onglet **Ordinateurs** : le **Mode par défaut** du clavier (automatique, clavier ou joystick) et le
**Chargement accéléré automatique**.

Onglet **Stockage** :

- **Archives** : la taille du cache d'extraction (voir « Cache d'extraction ») et **Supprimer les CD extraits** ;
- **Jeux DOS** : **Vider le cache DOS** supprime les copies des jeux en dossier et des jeux tirés d'un `.7z`,
  refaites au besoin (celles d'un jeu en cours dans une autre fenêtre sont gardées). Vos sauvegardes ne sont pas
  touchées.

Onglet **Systèmes non testés** : modifier, supprimer et restaurer les systèmes ajoutés (voir « Systèmes non
testés »).

Onglet **Application** :

- **Afficher le terminal** (après redémarrage) : sous Windows, la fenêtre noire est cachée par défaut ;
  cochez la case pour la voir (emu-rust se relance alors avec `emu-rust-cli.exe`, placé à côté). Sur Mac,
  l'application se rouvre dans le Terminal. Utile surtout pour dépanner ;
- **Langue / Language** : français ou anglais. L'interface change tout de suite et le choix est gardé. On peut aussi
  la choisir dans l'assistant de démarrage, ou avec le bouton **FR / EN** du pied de page, même en jeu (dans le
  menu). Le **Journal**, lui, est toujours en anglais ;
- **Relancer l'assistant de premier lancement**.

En haut de la page, **Ouvrir le journal** mène à la page **Journal** (voir « Pied de page et journal »).

Sous Windows, les commandes en ligne (`--help`, `--install-core`…) passent par `emu-rust-cli.exe` :
`emu-rust.exe` n'a pas de console.

N'oubliez pas **Enregistrer** après une modification : le bouton est visible dans tous les onglets, et changer
d'onglet ne perd rien.

<!-- section: extraction-cache -->
### Cache d'extraction

C'est la place maximale des copies de disquettes (celles d'un `.zip` comprises), des jeux DOS tirés d'un `.7z` et des
CD extraits.
Il est de 2 Go par défaut (2000 Mo dans **Réglages > Stockage**), et de 1 Go au minimum ; les boutons **-** et
**+** le changent.

Avant de sortir un nouveau jeu d'un `.7z`, emu-rust fait de la place si besoin, en supprimant les copies les moins
récemment utilisées, parmi celles qu'il peut refaire à l'identique : des disquettes tirées d'un `.7z` et jamais
modifiées, des jeux DOS convertis (votre progression DOS n'est pas touchée) et des CD extraits.

Ne sont jamais supprimés :

- des disquettes sur lesquelles le jeu a écrit, ou auxquelles vous en avez ajouté une depuis le menu ;
- la copie d'un jeu à disquettes qui a une sauvegarde d'état ;
- la copie d'un jeu en cours ;
- les copies de disquettes tirées d'un `.zip` et les copies faites par une version précédente ;
- un CD dont vous avez modifié le dossier en y ajoutant un fichier.

Un CD extrait peut être supprimé même s'il a une sauvegarde d'état : il revient au même endroit. Si les copies
gardées prennent déjà trop de place, les anciens CD sont quand même supprimés, le nouveau est extrait et emu-rust
vous prévient que le cache dépasse sa limite.

Le plafond peut donc être dépassé : ces copies comptent dans la place prise. Si supprimer le reste ne suffit pas,
rien n'est supprimé (sauf les anciens CD), le jeu se lance quand même et le **Journal** conseille d'augmenter le
cache. Seules exceptions : un jeu DOS ou un CD plus gros que tout le cache est refusé, augmentez alors le cache.

<!-- section: troubleshooting -->
## 7. Problèmes fréquents

**Copier un message d'erreur.**
Les messages d'erreur se sélectionnent à la souris, et un bouton **Copier** les accompagne. Joignez le texte, ou
le **Journal** entier (**Copier le journal**), quand vous signalez un problème.

**Un bandeau jaune parle d'un BIOS ou d'un fichier d'origine.**
Ce core marche mieux (ou exige) un fichier que vous devez fournir. Cliquez sur **Importer**, choisissez votre
fichier : il est reconnu et rangé. Si le bandeau dit que le fichier est facultatif, le jeu se lance quand même.
L'application ne télécharge jamais ces fichiers.

**« BIOS manquant » au lancement.**
Le système exige un BIOS (par exemple le Mega CD). Importez le vôtre depuis l'écran **Cores**, onglet **BIOS**, puis
relancez.

**Un jeu ne se lance pas : « Core manquant ».**
Cliquez sur **Installer**, ou ouvrez l'écran **Cores**.

**Pas de son.**
Vérifiez le volume du système et la sortie audio choisie. Le son est coupé en pause et pendant l'avance
rapide. Sous noVNC (navigateur), il n'y a pas de son. Si le problème reste, regardez le **Journal**.

**Un jeu en `.7z` n'apparaît pas.**
Lancez un scan, puis **Voir les fichiers non lus** : la raison y est donnée. Voir aussi les limites dans « Archives
`.7z` ».

**« Les CD ne se lisent pas dans une archive ».**
Ce système ne lit pas les CD archivés (voir « CD dans une archive »). Décompressez l'archive, ou convertissez le CD en
`.chd`.

**Un état de sauvegarde est refusé.**
Les disquettes ont été réinitialisées ou le dossier des sauvegardes a changé depuis (voir « Sauvegardes »). Reprenez
avec la sauvegarde du jeu lui-même.

**Une jaquette manque.**
Activez les jaquettes dans **Réglages > Jaquettes** puis lancez **Rechercher à nouveau les jaquettes absentes**.
Hors ligne, seul le cache est utilisé.

**Le jeu est lent sur un Mac modeste.**

- Gardez les réglages par défaut : ils sont légers.
- Pour l'Amiga, préférez le core plus léger (puae2021) dans l'écran **Cores**, onglet **Core par système**.
- Pour le Commodore 64, gardez le core par défaut (l'autre est environ cinq fois plus lent).
- Pour la PlayStation, gardez le core par défaut (rapide).
- Fermez les autres applications, et évitez l'avance rapide longtemps.
- F3 affiche les statistiques pour voir si l'image tient son rythme.

**La touche hôte ne répond pas (Mac).**
Certains petits claviers n'ont pas de Ctrl droit : choisissez une autre touche hôte dans la configuration.

**Un réglage ne s'enregistre pas.**
Si le fichier de configuration est invalide, l'application le dit : les réglages valent pour la séance seulement.
Corrigez ou supprimez `config.toml` dans le dossier de données.
