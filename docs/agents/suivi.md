## Suivi pendant un développement

À la fin de chaque lot, et quand l'utilisateur le demande, la session principale donne le suivi, sans minuterie (rétro du
2026-12-26). Elle exécute `scripts/status.sh` (+ `git status --short`) et affiche : tableau **Ressources** (CPU interprété, température /
bridage thermique, mémoire dispo, disque libre, `target/`, processus cargo/rustc ; alerte si mémoire < 1 Go,
disque > 95 %, CPU bridé ou ≥ 90 °C), tableau **Agents**
(agent | modèle | tâche | ✅ / ⏳ / ❌, + CI de la PR ouverte via `gh pr checks`), **Étape du plan** sur une ligne, **Prochaine action**.
