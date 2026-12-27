# Guide d'essai — version 8.5 (arcade)

Version à essayer : **8.5.0-rc.1**, sur le Mac.

Empreinte SHA-256 du fichier téléchargé (Mac Intel) :
`7594e1e44cb766f7e35806ed6a1287598eefea906f26e7d0607a16a9ce65c525`

**Vérifier le build** : le bas de la fenêtre affiche `emu-rust 8.5.0-rc.1+<commit>`. Dans un terminal ouvert dans le
dossier décompressé : `./emu-rust.app/Contents/MacOS/emu-rust --version`.

**Avant le premier lancement**, dans ce même terminal : `xattr -dr com.apple.quarantine emu-rust.app`.

Notez pour chaque étape « OK » ou ce qui s'est passé (capture bienvenue). Les textes entre guillemets sont ceux de
l'application : si l'écran affiche autre chose, notez le texte réel.

## Avant de commencer

- Fermez emu-rust, puis **copiez le dossier de données** ailleurs : `~/Library/Application Support/emu-rust`, sauf si
  vous en avez choisi un autre.
- Jeux choisis pour cet essai : Metal Slug (avec `neogeo.zip`), Street Fighter Alpha 2, OutRun, et 1942 ou Pac-Man.
  Gardez les archives telles quelles. Une connexion Internet est nécessaire.

## Étapes

1. **Vos jeux habituels.** Lancez la nouvelle version et ouvrez un jeu déjà commencé. On doit voir : vos jeux et
   favoris à leur place, votre sauvegarde dans le jeu, et une fenêtre de la même taille qu'avant.
2. **Ajouter la machine.** « Cores », « Vérifier les mises à jour », « Ajouter un système non testé… » : ajoutez
   FinalBurn Neo (case « Arcade »), puis MAME 2003-Plus. On doit voir : une seule machine « Arcade », et le dossier
   `roms/arcade/` annoncé.
3. **Les jeux.** Copiez les jeux et `neogeo.zip` dans `roms/arcade/`, puis « Scanner ». On doit voir : de vrais titres,
   pas de vignette pour `neogeo.zip`, des jaquettes si elles sont activées. Notez les marques affichées, et si le jeu
   marqué démarre quand même.
4. **Premier lancement.** Lancez chaque jeu (« Essayer puis lancer »). On doit voir : une image normale et des
   proportions justes. 1942 ou Pac-Man doit être droit, en hauteur, dans une fenêtre qui tient sur l'écran.
5. **Les deux cores.** Pour chaque jeu, « Lancer avec… » (clic droit ou touche `C`), avec « Retenir pour ce jeu »
   coché pour l'un d'eux. On doit voir : le jeu démarrer avec chaque core qui le reconnaît, droit et aux bonnes
   proportions ; au lancement suivant, le core retenu.
6. **Son et clavier.** Jouez quelques minutes. Sur OutRun, essayez les flèches. On doit avoir : une vitesse normale, un
   son sans craquement, **Select** (Maj droite) qui met une pièce et **Start** (Entrée) qui démarre.
7. **Manette.** Rejouez à la manette : pièce avec Share, départ avec Options. Puis Triangle sur la vignette, « Lancer
   avec… ». On doit pouvoir tout faire sans le clavier.
8. **Partie gratuite** (FinalBurn Neo). Sur Metal Slug, notez d'abord le tableau des scores. Lancez : on doit pouvoir
   démarrer sans mettre de pièce. Faites un score, « Sauvegarder l'état », quittez, relancez. On doit voir : l'état se
   charger, et les scores toujours là. Essayez aussi de démarrer sans pièce sur OutRun, et sur 1942 ou Pac-Man.
   Street Fighter Alpha 2 n'a pas ce réglage : il demande une pièce, c'est normal.
9. **Sauvegardes séparées.** Avec un jeu reconnu par les deux cores, sauvegardez un état avec l'un, puis lancez avec
   l'autre. On doit voir : pas d'état chez l'autre, et le premier toujours là au retour.
10. **Si vous en avez** : des sons à part pour un de ces jeux. Fenêtre « Infos », « Ajouter les sons… ». On doit voir :
    « Sons à part : présents », et les sons dans le jeu.

Le rangement, l'export et l'import ne font pas partie de cet essai.
