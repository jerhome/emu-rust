# Guide d'essai — 8.1.1 (CD archivés)

Essai court, sur le Mac, avec Dune (Mega CD) en `.7z`. Les autres cas sont couverts par les tests automatiques.

À préparer : l'archive dans `roms/megacd/`, la version décompressée hors de `roms/`, le BIOS Mega CD de la région du jeu,
et environ 2 Go libres.

1. Lancer un scan : Dune apparaît, avec son nom et sa jaquette.
2. Lancer Dune : la fenêtre annonce la taille à extraire. Choisir « Annuler » : rien ne démarre.
3. Relancer, choisir « Extraire » : la barre avance, puis le jeu démarre, avec l'image et le son.
4. Jouer un peu, enregistrer une sauvegarde d'état, quitter.
5. Relancer : le jeu démarre tout de suite, sans question.
6. Réglages, section « Archives » : un CD extrait est compté, avec sa taille.
7. « Supprimer les CD extraits » : une confirmation apparaît ; accepter. Le compte revient à zéro.
8. Relancer Dune : la question revient. Extraire, puis charger la sauvegarde d'état : la partie reprend au même endroit.

Si tu les as (facultatif) :

- Un CD 32X archivé en `.cue` et `.bin` : il démarre avec picodrive dès la première fois.
- Un jeu PlayStation archivé en `.zip` : il démarre, avec les touches de la PlayStation.
