# Guide d'essai — version 8.6.1 (images des états sauvegardés)

Un seul jeu, **1942** (arcade), sur le Mac. Cinq étapes courtes.

**Vérifier le build** : le bas de la fenêtre affiche `emu-rust 8.6.1+<commit>`. Avant le premier lancement, dans un
terminal ouvert dans le dossier décompressé : `xattr -dr com.apple.quarantine emu-rust.app`.

**Avant de commencer** : fermez emu-rust et copiez ailleurs le dossier de données
(`~/Library/Application Support/emu-rust`, sauf si vous en avez choisi un autre).

Notez pour chaque étape « OK » ou ce qui s'est passé.

1. **Un ancien état.** Lancez 1942 et ouvrez le menu sur un emplacement déjà utilisé avant la 8.6.1, si vous en avez un.
   On doit voir : sa date et « pas d'image ». Chargez-le : la partie reprend comme avant.
2. **Une première image.** Jouez un peu, ouvrez le menu, choisissez un emplacement vide, puis « Sauvegarder l'état ». On
   doit voir : l'image du jeu, nette, dans le bon sens et pas écrasée.
3. **En pleine partie.** Dans le menu, choisissez un autre emplacement **vide**, puis « Reprendre ». Jouez, et appuyez sur
   F2 (avec Fn si votre clavier le demande, ou Ctrl + S). On doit voir et entendre : la partie continue sans à-coup et
   sans coupure de son. Attention : F2 remplace sans question un état déjà présent.
4. **À la manette.** Dans le menu, sur « Emplacement », passez d'un emplacement à l'autre. On doit voir : l'image et la
   date changent ensemble. Descendez ensuite jusqu'en bas du menu : la ligne choisie reste visible.
5. **Relancer.** Fermez emu-rust, relancez 1942, ouvrez le menu, puis chargez un des nouveaux états. On doit voir : les
   mêmes images, et la partie qui reprend au moment montré.
