# Guide d'essai — version 8.6 (ordinateurs)

Version à essayer : **8.6.0-rc.1**, sur le Mac puis sur le PC Windows.

Empreintes SHA-256 des archives (commit `e332bc0`) :

- Mac Intel : `9667eff2d08fa578f45f3163761517a45bce8ed02199837992ede8e9f19b2f03`
- Windows : `d7b03b289d367b4f8e27bf5654f9af189f82fff6f9758785a119929796fac855`

**Vérifier le build** : le bas de la fenêtre affiche `emu-rust 8.6.0-rc.1+<commit>`. Sur le Mac, avant le premier
lancement, dans un terminal ouvert dans le dossier décompressé : `xattr -dr com.apple.quarantine emu-rust.app`.

**Avant de commencer** : fermez emu-rust et copiez ailleurs le dossier de données
(`~/Library/Application Support/emu-rust`, sauf si vous en avez choisi un autre). Les jeux sont dans
`Téléchargements`. Ouvrez d'abord un de vos jeux habituels déjà commencé : sauvegarde et favoris doivent être à leur
place.

**Vos touches sur le Mac** : votre touche hôte est **⌘ gauche** (menu, et libère la souris). La touche ⌘ du Macintosh
émulé se fait avec **Option (alt)** ou **⌘ droite**.

Notez pour chaque étape « OK » ou ce qui s'est passé. Le Macintosh et le X68000 sont en premier. Si un libellé à
l'écran est différent, notez le texte réel.

1. **Ajouter la machine.** « Cores », « Vérifier les mises à jour », « Ajouter un système non testé… » : ajoutez
   **Apple - Macintosh** (Mini vMac). Puis « Importer un BIOS… » et choisissez `9779d2c4.rom` (si un nom est demandé :
   `MacII.ROM`). On doit voir : la ROM installée sous le nom `MacII.ROM`.
2. **Prince of Persia.** Copiez `Prince of Persia (System 6.0.8).dsk` dans le dossier annoncé à l'ajout, « Scanner »,
   lancez. Cliquez dans la fenêtre, ouvrez le jeu, lancez une partie par le menu « File ». On doit voir : la souris
   capturée puis libérée avec la touche hôte, les flèches qui font bouger le prince, du son, un mouvement fluide.
3. **SimCity 2000.** Même chose avec `SimCity 2000 (Mac OS 7.5).dsk`. Créez une ville, enregistrez-la, quittez SimCity
   puis emu-rust, relancez. On doit voir : votre ville, qui s'ouvre.
4. **Raccourcis ⌘.** Dans le Macintosh, essayez ⌘O et ⌘S avec Option puis avec ⌘ droite, et ensuite ⌘W, ⌘H et ⌘Q. On
   doit voir : le Macintosh réagir. macOS peut garder ⌘Q, ⌘H et ⌘W pour lui : notez avec quelle touche.

5. **Ajouter la machine.** Ajoutez **Sharp - X68000**, puis importez `iplrom.dat` et `cgrom.dat`. On doit voir : les
   deux fichiers installés.
6. **Final Fight.** Copiez `Final-Fight_Sharp-X68000_EN.zip` dans le dossier de la machine, « Scanner », lancez, et
   attendez environ 2 minutes. On doit voir : le titre, puis une partie jouable à la manette, avec du son et sans
   saccades.
7. **Clavier virtuel.** Pendant le jeu, touche hôte + **K**. On doit voir : le clavier du X68000, utilisable à la
   souris et à la manette.

8. **Labels et Apple II.** Dans la liste d'ajout, Atari Lynx doit porter « Pré-testé manuellement » en vert, Apple II
   et Thomson « Pré-testé automatiquement » en jaune. Ajoutez **Apple - II** et lancez
   `Prince of Persia (Apple II).zip`. Quand l'écran demande la disquette 3 dans le lecteur 2 : dans
   « Options du core », réglez le lecteur du menu des disquettes sur « Drive 2 », choisissez la 3e dans
   « Disquettes… », puis appuyez sur une touche. On doit voir : le jeu démarrer. Notez si le personnage se déplace.
9. **Thomson et démarrage sans jeu.** Ajoutez **Thomson - MOTO**, lancez L'Aigle d'or, avec le modèle `TO7/70` dans
   « Options du core » (pas TO8, qui reste bloqué). Si rien ne part, Start à la manette ; au message du magnétophone,
   attendez 10 secondes puis Espace. Ensuite, dans le menu « Ordinateurs », démarrez le Thomson ou l'Apple II sans
   jeu. On doit voir : le jeu jouable en maintenant les flèches, puis la machine seule, prête à recevoir du texte.

10. **Sur le PC Windows, un essai court.** Installez la version, ajoutez le Macintosh ou le X68000 (étape 1 ou 5) et jouez quelques
    minutes, puis Prince of Persia sur Apple II (étape 8). On doit voir : image, son, clavier et souris comme sur le
    Mac, avec la touche hôte **Ctrl droit**.
