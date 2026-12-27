# Version 11 (rendu matériel) — grill

Ticket #9, grill fait le 2026-12-27 avec l'utilisateur, en trois tours. Il complète les réponses de novembre 2026
(`docs/questions-ouvertes.md`, section 9.0) et prime sur elles. ADR concernée : 0026.

## Décisions

| # | Sujet | Décision |
|---|---|---|
| Q1 | Machine d'essai | Le PC actuel (Iris Xe). On n'attend pas une carte graphique ; elle servira aux hautes résolutions |
| Q2 | Premier essai (11.0) | PlayStation en haute résolution, sans nouvelle machine (inchangé) |
| Q3 | Première nouvelle machine | Dreamcast, puis Nintendo 64 (ordre inversé) |
| Q4 | Mac de 2015 | Visé dès la 11.0, avec le PC : essais automatiques sur le Mac, puis essai court de l'utilisateur. Ce qui est trop lent reste grisé |
| Q5 | Raspberry Pi | Pas en 11.0, mais la conception doit permettre OpenGL ES plus tard (Pi 4, Compute Module 5). Zero 2 W : machines 2D seulement |
| Q6 | DirectX et Vulkan | Plus d'étape prévue d'office : DirectX si OpenGL est trop lent sur le PC, Vulkan avec une carte graphique |
| Q7 | Géométrie stable (PGXP) | Case dans les réglages vidéo, cochée avec la haute résolution, modifiable par jeu (défaut de Q-H) |
| T2-Q1 | Étapes | 11.0 PlayStation HD et mesure de vitesse ; 11.1 Dreamcast ; 11.2 Nintendo 64 ; 11.3 PSP et Saturn. DirectX, s'il est nécessaire, passe avant la Dreamcast |
| T2-Q2 | Jeu trop lent | Un conseil discret propose de baisser la résolution ; aucun changement automatique |
| T2-Q3 | Résolution au départ | D'origine (×1) pour Dreamcast, Nintendo 64 et PSP, réglable par machine et par jeu. PlayStation : ×2 quand on active la haute résolution (inchangé) |
| T2-Q4 | Sauvegardes Dreamcast (VMU) | Une carte mémoire par jeu |
| T2-Q5 | Naomi, Atomiswave | Pas en 11.1. Idée qui intéresse l'utilisateur, à rediscuter ; sans numéro de version |
| Après le grill | Sega Chihiro | Idée de l'utilisateur, sans numéro de version, à côté de Naomi. Core `xemu` : rendu matériel, Windows seulement (pas de macOS Intel), BIOS à fournir |
| T3 | Jeux de l'utilisateur | GTA (PlayStation, mesure de vitesse), Crazy Taxi (Dreamcast), GoldenEye (Nintendo 64), God of War (PSP), Sega Rally (Saturn, BIOS à fournir) |
| T3 | Essais automatiques | GoldenEye et God of War sont réputés lourds : ajouter un jeu libre plus léger par machine, pour distinguer « trop lent » de « ne marche pas » |
| Q-G, Q-I, Q-J | Questions techniques de la conception | Défauts retenus, annoncés à l'utilisateur, sans objection |

## Faits vérifiés le 2026-12-27

- Cores présents sur le buildbot pour Windows, macOS Intel et Linux `aarch64` : flycast, mupen64plus_next, parallel_n64,
  ppsspp, swanstation, mednafen_saturn.
- Fiches des cores : flycast, ppsspp et mupen64plus_next acceptent OpenGL ES 2.0 ; swanstation ne l'annonce pas.
- Saturn (mednafen_saturn) : pas de rendu matériel, BIOS obligatoire.

## À faire à la conception

- Amender l'ADR 0026 en détail : ordre des étapes, OpenGL ES possible plus tard, Mac visé dès la 11.0.
- Refaire les relevés de code contre `main`, après la 8.6, la 9.0 et la 10.0.
- Vérifier la vitesse de chaque core sur le Mac (Iris 6100, OpenGL 4.1) et sur le PC (Iris Xe).
