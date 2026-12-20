### Boucle d'échec (orchestrée par la session principale)

Un sous-agent ne peut pas en lancer un autre : c'est la session principale qui enchaîne les étapes.

1. `qa-systems` rend `VERDICT : À CORRIGER` (ou une commande échoue) → lancer `triage` avec la sortie d'erreur.
2. `triage` rend un rapport « → agent / → environnement » et un `ORDRE`.
3. Lancer les agents désignés dans cet ordre (en parallèle seulement si `triage` dit « indépendants »),
   en leur donnant uniquement leurs lignes du rapport.
4. Relancer `qa-systems`. Maximum **3 cycles** sur le même échec, puis s'arrêter et demander à l'utilisateur.
5. Les points « environnement / utilisateur » ne sont confiés à aucun agent : les remonter tels quels.
