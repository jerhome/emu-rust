# Guide d'essai — version 8.4 (machines à CD ajoutées)

Version à essayer : **8.4.0-rc.1**, sur le Mac.

Empreinte SHA-256 du fichier téléchargé (Mac Intel) :
`c6a196bd917238a42a0cce6f18bbc9cbe84d11d3f3de17a50374dc2239cd565d`.

**Vérifier le build** : le bas de la fenêtre affiche `emu-rust 8.4.0-rc.1+<commit>`. Dans un terminal ouvert dans le
dossier décompressé : `./emu-rust.app/Contents/MacOS/emu-rust --version`.

**Avant le premier lancement**, dans ce même terminal : `xattr -dr com.apple.quarantine emu-rust.app`.

Notez pour chaque étape « OK » ou ce qui s'est passé (capture bienvenue). Les textes entre guillemets sont ceux de
l'application : si l'écran affiche autre chose, notez le texte réel.

## Avant de commencer

- Fermez emu-rust, puis **copiez le dossier de données** ailleurs : `~/Library/Application Support/emu-rust`, sauf si
  vous en avez choisi un autre.
- Jeux choisis pour cet essai : Rondo of Blood (PC Engine CD), Akira (Amiga CD32) et Metal Slug (Neo Geo CD).
- Préparez chaque jeu et son BIOS, et une connexion Internet :

| Machine | BIOS, au nom attendu par le core |
| --- | --- |
| PC Engine CD | `syscard3.pce` |
| Amiga CD32 | `kick40060.CD32` et `kick40060.CD32.ext` (ou le fichier qui combine les deux, nommé `kick40060.CD32`) |
| Neo Geo CD | un des fichiers listés sur la fiche du core, par exemple `neocd_f.rom` ou `neocd.bin` |

## Étapes

1. **Vos jeux habituels.** Lancez la nouvelle version et ouvrez un jeu que vous avez déjà commencé. On doit voir : vos
   jeux et favoris à leur place, et votre sauvegarde dans le jeu.
2. **Ajouter les trois machines.** « Cores », « Vérifier les mises à jour », puis « Ajouter un système non testé… ».
   Cherchez PC Engine CD, puis « Ajouter » ; recommencez pour l'Amiga CD32 et la Neo Geo CD, sans attendre entre les
   trois. On doit voir : les trois machines ajoutées, et le dossier où déposer les jeux de chacune.
3. **BIOS absent.** Copiez le jeu PC Engine CD dans son dossier et lancez-le **avant** d'importer le BIOS. On doit
   voir : « Aucun BIOS trouvé », avec « Lancer quand même » et « Ne plus avertir ». Choisissez « Annuler ».
4. **Importer les BIOS.** « Cores », « Importer un BIOS… », pour chaque fichier. Si emu-rust ne le connaît pas,
   choisissez le nom du tableau, puis le bouton qui finit par « (non vérifié) ». On doit voir : le BIOS « présent »
   sur l'écran.
5. **Noms et jaquettes.** Copiez les deux autres jeux dans leur dossier. On doit voir : les trois jeux dans la
   bibliothèque, sous leur vrai nom pour un `.cue`, et leur jaquette si vous les avez activées et qu'elle existe.
6. **Premier lancement.** Lancez chaque jeu, puis « Essayer puis lancer ». On doit voir : un essai de quelques
   secondes, puis le jeu, avec une image normale. Revenez à la bibliothèque et relancez-le : l'avertissement ne
   revient pas.
7. **Jouer.** Quelques minutes sur chaque jeu, à la manette. On doit avoir : des boutons qui répondent, une vitesse
   normale, la musique du CD et les voix sans craquement. Le CD32 est le plus lourd : notez s'il ralentit.
8. **Sauvegardes.** Dans un jeu : Échap, « Sauvegarder l'état », jouez un peu, puis Échap, « Charger l'état ».
   Quittez, relancez, et essayez aussi la sauvegarde du jeu lui-même. On doit voir : la partie reprendre au bon
   endroit, avec la musique.
9. **Jeu Amiga sur disquettes.** Si vous en avez un, lancez-le. On doit voir : le jeu démarrer comme avant l'ajout de
   la CD32.
10. **Si vous en avez** : un jeu en `.chd`, en `.zip` ou en `.7z`, puis un jeu en plusieurs CD. On doit voir : le
    premier démarrer normalement ; le second avec une seule vignette, et soit « Quel disque lancer ? », soit le menu «
    CD… » pendant la partie.

L'export et l'import d'une machine ne font pas partie de cet essai.
