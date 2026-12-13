# Récupérer la barre des tâches Windows

Par défaut, Prisme **ne touche pas** à la barre Windows (mode « Garder »). Les modes
« Masquage automatique » et « Masquer » sont à activer volontairement dans `config.toml`
(`[general] taskbar_mode`).

## Mécanismes automatiques

| Situation | Ce qui se passe |
|---|---|
| Fermeture normale (menu « Quitter Prisme », fermeture de session) | La barre est restaurée avant la sortie. |
| Erreur interne (panique) | Le gestionnaire d'erreur restaure la barre avant l'arrêt. |
| Prisme tué / planté | Le **gardien** (2ᵉ processus `prisme-dock.exe --guardian`) détecte la fin et restaure. |
| Prisme figé plus de 10 s | Le gardien restaure la barre (sans fermer Prisme). |
| Coupure de courant | Au démarrage suivant, Prisme voit le fichier d'état et restaure d'abord. |
| Explorer redémarre | Prisme réapplique le mode choisi (ou rien en mode « Garder »). |

L'état d'origine est écrit dans `%LOCALAPPDATA%\Prisme\taskbar-original.txt` **avant** toute
modification. Si ce fichier ne peut pas être écrit, Prisme refuse de modifier la barre.

## Procédure manuelle (si la barre n'est pas revenue)

1. **Raccourci d'urgence** : `Ctrl + Alt + Maj + R`. Restaure immédiatement la barre et repasse
   Prisme en mode « Garder ».
2. **Menu du dock** : clic droit sur le dock → « Restaurer la barre des tâches Windows ».
3. **Ligne de commande** : `Win + R`, tapez la commande suivante (adaptez le chemin), Entrée :
   ```
   "%LOCALAPPDATA%\Programs\Prisme\prisme-dock.exe" --restore-taskbar
   ```
4. **Sans Prisme** : `Ctrl + Maj + Échap` → Gestionnaire des tâches → « Exécuter une nouvelle tâche »
   → `explorer.exe`. Puis Paramètres Windows → Personnalisation → Barre des tâches →
   Comportements → décocher « Masquer automatiquement la barre des tâches ».

Le journal `%LOCALAPPDATA%\Prisme\prisme.log` indique chaque modification et restauration.
