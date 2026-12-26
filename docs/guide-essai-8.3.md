# Guide d'essai — version 8.3 (interface en anglais, écrans, jaquettes)

Version essayée : **8.3.0-rc.1**. Cet essai couvre aussi la 8.2, publiée sans essai réel.

**Résultat (2026-12-26)** : dix étapes OK. À l'étape 8, le changement de disque est bien dans le menu, mais n'a pas été
essayé (le jeu ne l'a pas demandé). La **8.3.0** reprend ce code sans changement.

Empreintes SHA-256 des fichiers téléchargés :

- Windows : `2f26a0b4dc451d4c1b60c8b972bdbbf7bad69a5227f117181f1c8a67118af7a2`
- Mac Intel : `1ea3af430cb63e700cee2f225dfc061933355b16651f9c5923372ef94d40787d`

**Vérifier le build** : le bas de la fenêtre affiche `emu-rust 8.3.0-rc.1+<commit>`. Dans un terminal ouvert dans le
dossier décompressé : `.\emu-rust-cli.exe --version` (Windows) ou
`./emu-rust.app/Contents/MacOS/emu-rust --version` (Mac).

**Sur le Mac**, avant le premier lancement : `xattr -dr com.apple.quarantine emu-rust.app` dans ce même terminal.

Essai à faire de préférence sous Windows (l'étape 7 le demande), manette branchée. Notez pour chaque étape « OK » ou
ce qui s'est passé (capture bienvenue). Les textes entre guillemets sont ceux de l'application : si l'écran affiche
autre chose, notez le texte réel.

## Avant de commencer

- Fermez emu-rust, puis **copiez le dossier de données** ailleurs : `%APPDATA%\emu-rust\data` (Windows) ou
  `~/Library/Application Support/emu-rust` (Mac), sauf si vous en avez choisi un autre (`--data-dir`, `EMU_DATA_DIR`).
- Avec la version que vous utilisez aujourd'hui, notez deux ou trois jeux **sans jaquette** (surtout des noms avec une
  liste de langues, comme « (En,Fr,De) », ou une révision, comme « (Rev 1) »).

## Étapes

1. **Premier lancement de la 8.3.** Lancez l'application avec vos jeux habituels, fenêtre à votre taille habituelle.
   On doit voir : l'interface toujours en français, vos jeux et favoris, la barre du haut sur une seule ligne (dès
   1280 points de large) avec le menu « Ordinateurs ».
2. **Jaquettes.** Si elles sont désactivées : « Réglages », onglet « Jaquettes », « Télécharger les jaquettes »,
   « Enregistrer ». Attendez dans la bibliothèque. On doit voir : des jaquettes apparaître pour certains des jeux notés,
   toujours celles de la bonne région. Il est normal que d'autres restent sans image.
3. **Langue.** Cliquez sur « FR / EN » en bas de la fenêtre, parcourez la bibliothèque, les Réglages, les Cores et
   « Help ». Lancez un jeu, appuyez sur Échap, puis revenez à la bibliothèque. Fermez l'application et relancez-la.
   On doit voir : le changement immédiat, partout en anglais (menu en jeu compris), sans texte coupé ni qui déborde,
   et l'anglais gardé au relancement. Revenez au français par « Settings », onglet « Application », « Langue /
   Language ».
4. **Onglets à la souris.** Cliquez sur chacun des sept onglets des « Réglages », puis sur les trois onglets des
   « Cores ». On doit voir : « Jeux », « Jaquettes », « Manettes », « Ordinateurs », « Stockage », « Systèmes non
   testés », « Application », puis « Cores », « Core par système », « BIOS ». Les boutons du haut et « Enregistrer »
   restent visibles. Un « ⚠ » sur un onglet des Cores doit correspondre à ce que son contenu annonce.
5. **Onglets et barre à la manette.** Sans toucher à la souris : depuis la première rangée de jeux, Haut, puis Droite
   jusqu'à « Réglages », Croix pour ouvrir, puis R1 et L1 ; Rond pour revenir. Même chose avec « Cores ».
   On doit voir : l'onglet change à chaque appui, en boucle ; au retour dans « Réglages », le dernier onglet utilisé.
   Ouvrez aussi « Ordinateurs » avec Croix : Haut et Bas choisissent, Rond referme le menu.
6. **Volet du bas.** Appuyez sur Carré, puis sur V, puis cliquez sur « Replier » / « Déplier ». Laissez-le replié,
   fermez et relancez. On doit voir : le volet passe d'une ligne à sa forme complète à chaque action, il est toujours
   replié au relancement, et les vignettes profitent de la place. Si un signal « ⚠ » apparaît, un clic déplie le volet.
7. **Infos.** Sur un jeu, appuyez sur Triangle, fermez avec Rond ; rouvrez avec I ou par clic droit, « Infos ».
   « Copier », puis collez dans le Bloc-notes. Rouvrez et cliquez sur « Ouvrir le dossier » (Windows).
   On doit voir : le système, le core, la région et les fichiers corrects, aucun chemin complet (rien qui contienne
   votre nom d'utilisateur) ; le texte collé identique ; l'Explorateur ouvert sur le dossier du jeu.
8. **Jeu à plusieurs disques.** Choisissez un de vos jeux à plusieurs disquettes ou CD. Ouvrez « Infos », puis lancez-le,
   appuyez sur Échap (sur un ordinateur : Ctrl droit) et ouvrez « Disquettes… » ou « CD… ». Changez de disque quand le
   jeu le demande, ou dès qu'il le permet. On doit voir : tous les disques dans « Infos » et dans le menu, et le jeu qui
   continue avec le disque choisi, avec l'image et le son.
9. **Relancer après avoir quitté à la souris.** Sur un jeu de console, dans la grille, appuyez sur Entrée : il démarre.
   Appuyez sur Échap, puis **cliquez** sur « Retour à la bibliothèque ». Appuyez **une seule fois** sur Entrée.
   On doit voir : le même jeu redémarre dès cette première pression.
10. **Même chose après « Reprendre ».** Dans le jeu, appuyez sur Échap, validez « Reprendre » avec Entrée (le jeu
    repart). Appuyez de nouveau sur Échap, **cliquez** sur « Retour à la bibliothèque », puis appuyez une seule fois
    sur Entrée. On doit voir : le jeu redémarre dès cette première pression.

## Limites connues

- À la manette, la colonne des systèmes et les boutons du bas de la fenêtre (dont « FR / EN ») ne s'atteignent pas
  depuis la grille : la langue se change dans « Réglages », onglet « Application ».
- Un message déjà affiché n'est pas retraduit quand la langue change. Le « Journal » reste en anglais.
- Quitter les « Réglages » pendant qu'une manette apprise n'est pas enregistrée perd cet apprentissage.
- Un jeu en plusieurs CD `.bin`, `.img` ou `.ccd` avertit encore pour les disquettes lors d'une sauvegarde d'état.

## Après l'essai

Notez dans votre retour les étapes en échec avec le texte exact et, si possible, le contenu du « Journal » : relisez-le
avant de le partager, il peut contenir un chemin complet avec votre nom d'utilisateur. La 8.3 garde la même
bibliothèque : vous pouvez revenir à la 8.1.1 sans restaurer la copie.
