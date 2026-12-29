# Guide d'essai — version 8.6.1 (images des états sauvegardés)

Un seul jeu, **1942** (arcade), sur le Mac. Dix minutes environ.

**Vérifier le build** : le bas de la fenêtre affiche `emu-rust 8.6.1+<commit>`. Avant le premier lancement, dans un
terminal ouvert dans le dossier décompressé : `xattr -dr com.apple.quarantine emu-rust.app`.

**Avant de commencer** : fermez emu-rust et copiez ailleurs le dossier de données
(`~/Library/Application Support/emu-rust`, sauf si vous en avez choisi un autre).

Notez pour chaque étape « OK » ou ce qui s'est passé.

1. **Un ancien état.** Lancez 1942 et ouvrez le menu sur un emplacement déjà utilisé avant la 8.6.1, si vous en avez un.
   On doit voir : sa date et « pas d'image ». Chargez-le : la partie reprend comme avant.
2. **Une première image.** Jouez un peu, ouvrez le menu, choisissez un emplacement vide, puis « Sauvegarder l'état ». On
   doit voir : aucune question, puis l'image du jeu, dans le bon sens et pas écrasée.
3. **Une deuxième image.** Jouez encore, puis appuyez sur F7 et F2 en pleine partie. On doit voir et entendre : la partie
   continue sans à-coup et sans coupure de son.
4. **Changer d'emplacement.** Dans le menu, sur « Emplacement », passez d'un emplacement à l'autre au clavier, puis à la
   manette. On doit voir : l'image et la date changent ensemble.
5. **Remplacer, « Non ».** « Sauvegarder l'état » sur un emplacement pris. On doit voir : « Remplacer cet état ? », l'ancienne
   image, « Non » choisi d'avance. Validez « Non » : l'image et la date n'ont pas changé.
6. **Remplacer, « Oui ».** Recommencez avec « Oui, remplacer ». On doit voir : la nouvelle image tout de suite.
7. **Relancer.** Fermez emu-rust, relancez 1942, ouvrez le menu, puis chargez un état. On doit voir : les mêmes images,
   et la partie qui reprend au moment montré.
