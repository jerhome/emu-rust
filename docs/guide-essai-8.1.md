# Guide d'essai — version 8.1 (archives `.7z`)

Version essayée : **8.1.0**.

Empreintes SHA-256 des fichiers téléchargés (à remplir avant l'essai) :

- Windows : `________________________________________________________________`
- Mac Intel : `________________________________________________________________`

**Vérifier le build** : le bas de la fenêtre affiche `emu-rust 8.1.0+<commit>`. Dans un terminal ouvert dans le
dossier décompressé, la même version s'obtient avec `.\emu-rust-cli.exe --version` (Windows) ou
`./emu-rust.app/Contents/MacOS/emu-rust --version` (Mac).

**Sur le Mac**, avant le premier lancement : `xattr -dr com.apple.quarantine emu-rust.app` dans ce même terminal.

Durée : environ 45 min. Notez pour chaque étape « OK » ou ce qui s'est passé (capture bienvenue). Les textes entre
guillemets sont ceux de l'application : si l'écran affiche autre chose, notez le texte réel.

## Avant de commencer

- Fermez emu-rust, puis **copiez le dossier de données et le dossier `roms/` ailleurs**.
- Avec 7-Zip, fabriquez des `.7z` à partir de vos propres jeux (clic droit → « 7-Zip » → « Ajouter à
  l'archive… », format 7z, sans mot de passe) :
  - un jeu Amiga ou C64 à plusieurs disquettes, toutes dans la même archive, qui enregistre sur ses disquettes ;
  - vos disquettes C64 `MANIACD0.D64` et `MANIACD1.D64`, ensemble dans une archive ;
  - une cartouche (Super Nintendo, Mega Drive `.md`…) et un jeu Lynx ;
  - un jeu DOS (son dossier entier) ;
  - pour l'étape 5, un **gros** jeu DOS (100 Mo ou plus) avec la méthode de compression **PPMd** et le niveau
    « Ultra » : elle est lente à ouvrir, c'est le but. Copiez ce `.7z` sur le Mac (clé USB, réseau…) ;
  - un jeu sur CD (le `.cue` et ses pistes) d'une console CD.
- Pendant l'essai, sortez de `roms/` les versions `.zip` ou décompressées des mêmes jeux, pour ne pas avoir deux
  fois le même jeu.
- Sur le Mac : écran Cores, installez le core DOS (`dosbox_pure`) s'il manque.

## Étapes

1. **Reconnaissance (Windows).** Placez les archives dans les dossiers de leurs systèmes (le Lynx dans le dossier du
   système Lynx ajouté par « Ajouter un système non testé… »), puis « Scanner ». Chaque jeu apparaît avec son nom et,
   si les jaquettes sont activées, sa jaquette, comme un `.zip`. MANIACD n'a qu'une seule vignette pour ses deux
   disquettes. Le CD archivé est traité à l'étape 7.
2. **Disquettes Amiga ou C64.** Lancez le jeu : une fenêtre « Préparation du jeu… » peut passer. Changez de
   disquette (menu « Disquettes… »), faites enregistrer quelque chose **par le jeu lui-même** (partie, meilleur
   score), quittez, puis relancez : ce que le jeu a écrit est toujours là.
3. **Cartouche avec sauvegarde d'état.** Lancez la cartouche, avancez un peu, sauvegardez l'état (F2), quittez.
   Relancez et chargez l'état (F4) : vous revenez au même endroit. Faites aussi une sauvegarde dans le jeu s'il en a.
4. **Jeu Lynx.** Lancez-le deux fois de suite : il démarre les deux fois sans plantage, avec le son.
5. **Archive lente, sur le Mac.** Placez le gros jeu DOS en PPMd dans `roms/dos/`, « Scanner », puis lancez-le : «
   Préparation du jeu… » avec une barre qui avance et le texte « L'archive n'est jamais modifiée ; les sauvegardes
   sont gardées comme pour un .zip. ». Appuyez sur « Annuler » au milieu : retour à la grille, « Préparation du jeu
   annulée. », et l'ordinateur reste utilisable. Relancez et annulez avec la manette si elle est branchée (sinon avec
   Échap ou Entrée). Relancez enfin et laissez finir : le jeu démarre.
6. **Jeu DOS lancé deux fois.** Lancez le jeu DOS : « … l'archive est convertie au premier lancement, puis
   réutilisée. », puis choisissez le programme dans le menu DOS. Enregistrez une partie dans le jeu, quittez,
   relancez : le second lancement est nettement plus rapide et la partie enregistrée est là. Dans les Réglages, la
   rubrique « Archives .7z » montre le « Cache d'extraction » (2000 Mo par défaut).
7. **CD archivé refusé.** Placez le CD en `.7z` dans le dossier de sa console et « Scanner » : il n'apparaît pas
   dans la grille, et « Voir les fichiers non lus » donne « Les CD ne se lisent pas dans une archive :
   décompressez-la ou convertissez le CD en CHD. ». Aucune extraction ne se lance.
8. **Rangement, aller.** Sortez de leurs sous-dossiers la cartouche, le jeu à disquettes et le CD (mettez les `.7z`
   directement dans `roms/`), puis « Scanner » une fois. Réglages → « Ranger les ROMs… ».
   Les jeux sont proposés vers leur système ; le CD porte « CD dans une archive : le ranger ne suffit pas, ce jeu
   reste refusé au lancement en 8.1. Décompressez-le pour y jouer. ». Cochez ces trois jeux seulement (choisissez
   la console du CD si elle est demandée), puis « Ranger 3 jeu(x) ». Le CD est maintenant dans le dossier de sa
   console, et toujours refusé comme à l'étape 7. Lancez les deux autres : les disquettes écrites (étape 2), la
   sauvegarde et l'état (étape 3) sont là.
9. **Rangement, retour.** « Annuler le dernier rangement… » → « Oui, annuler ce rangement ». Les trois fichiers
   reviennent directement dans `roms/`. Relancez la cartouche et le jeu à disquettes : écritures, sauvegardes et état
   sont toujours là.

## Limites connues

- Un CD dans une archive (`.zip` ou `.7z`) reste refusé : son extraction viendra en 8.1.1.
- Non lus : archives à mot de passe, compressions zstd, lz4 ou brotli, volumes `.7z.001`, archive dans une archive,
  `.7z` cité dans une liste de disques `.m3u` d'un jeu DOS.
- Un jeu DOS en `.7z` occupe aussi la place d'une copie décompressée. La place libre n'est pas vérifiée avant de
  sortir un jeu de son archive : si le disque se remplit, un message le dit.
- Un `.7z` dont la liste des fichiers met plus de 10 s à se lire est refusé.
- Un `.7z` lancé après le `.zip` du même nom (avec le même core) est un autre jeu : il devient « Jeu (2) » et ne
  reprend pas les sauvegardes du `.zip`, qui restent intactes.
- Les copies tirées des `.7z` sont plafonnées (« Cache d'extraction »). Un jeu à disquettes qui a une sauvegarde
  d'état garde toujours sa copie. La limite peut être dépassée par les copies à garder.
- Un état d'un jeu à disquettes est refusé après « Réinitialiser les disquettes… », après un déplacement du dossier
  des sauvegardes, ou si ce dossier est ouvert par un lien.
- Amiga et Atari ST : pour un état fait avant la 8.1, une question est posée (« Cet état a été fait avant la
  version 8.1… »), « Non » par défaut.
- Après « Jouer quand même » (copie de travail impossible à protéger) : pas de sauvegarde d'état.
- Une cartouche Mega Drive `.bin` en `.7z` absente de la base d'identification est classée « plusieurs systèmes
  possibles : choisissez » au rangement (le même fichier en `.zip` est reconnu par son en-tête).
- Une version 8.0 ne voit pas les `.7z` : un scan fait avec elle les retire de la bibliothèque (favoris,
  historique et jaquettes compris).

## Après l'essai

Pour revenir à l'état d'avant : fermez emu-rust et remettez les copies faites au début. Notez dans votre retour les
étapes en échec avec le texte exact et, si possible, le contenu du « Journal ».
