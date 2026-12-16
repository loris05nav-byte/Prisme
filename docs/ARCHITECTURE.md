# Architecture technique

## Principes

1. **Rien ne tourne quand rien ne change.** Le thread d'interface dort dans une seule attente
   bloquante (`MsgWaitForMultipleObjectsEx`) qui couvre les messages Windows *et* la surveillance
   du dossier de configuration. Une image n'est dessinée qu'après un événement (souris, fenêtre
   ouverte/fermée/activée, minute de l'horloge) ou pendant une animation ; la minuterie
   d'animation s'arrête dès que toutes les valeurs ont atteint leur cible.
2. **Pas de capture d'écran.** Le flou du verre est fourni par le compositeur Windows (DWM) via
   l'« accent » acrylique de la fenêtre de fond. DWM compose déjà le bureau sur le GPU : le flou
   ne coûte rien à Prisme au repos. C'est la différence principale avec Lucent Obsidian, qui
   recapture l'écran 15 à 30 fois par seconde.
3. **Rien de lourd chargé d'office.** Pas de runtime asynchrone, pas de client HTTP, pas de base
   SQLite dans le dock. La configuration est un fichier TOML lisible.
4. **Sécurité de la barre Windows d'abord.** Voir [RECUPERATION.md](RECUPERATION.md).
5. **Aucune intrusion.** Pas d'injection, pas de hook global dans d'autres processus, pas de lecture
   de mémoire d'autres programmes, pas de droits administrateur. Win+A passe par un crochet clavier
   bas niveau qui s'exécute dans Prisme : il ne retient que cette combinaison et se désactive
   (`quick_panel`).

## Découpage

```
prisme-core    (pur Rust, testé sous Linux)
 ├─ config     modèle complet + valeurs par défaut + bornes (sanitize) + paramètres effectifs par écran
 ├─ theme      thèmes intégrés, import/export
 ├─ store      écriture atomique, copie de secours, profils, thèmes personnels
 ├─ layout     placement des icônes et agrandissement au survol
 └─ anim       lissage exponentiel indépendant de la fréquence d'image

prisme-win     (Win32)
 ├─ taskbar    masquage réversible de la barre Windows (état d'origine écrit sur disque avant toute modification)
 ├─ appbar     réservation d'espace, notification plein écran
 ├─ windows_list  fenêtres « de la barre des tâches », activation, fermeture, icône de fenêtre
 ├─ icons      icônes Shell → pixels BGRA prémultipliés
 ├─ accent     flou acrylique / flou / teinte fournis par DWM
 ├─ monitors   écrans, DPI, zone de travail
 ├─ fullscreen détection d'application plein écran
 ├─ shell      lancement, raccourcis .lnk, touches système
 ├─ autostart  clé Run de l'utilisateur
 ├─ process    RAM / CPU / threads, instance unique, batterie
 └─ paths      emplacements, mode portable, journal borné

prisme-render
 ├─ gpu        D3D11 (WARP si pas de GPU), D2D, DWrite, DComp partagés ; cache d'icônes borné (LRU)
 ├─ surface    swapchain de composition 2 tampons par fenêtre
 └─ paint      verre : ombre en anneaux, voile, reflet spéculaire, caustique d'accent, contour, liseré

prisme-dock
 ├─ main       arguments, instance unique, hook de panique, boucle d'attente
 ├─ app        état global, fenêtre hôte (événements système), actions, menus
 ├─ dock       un dock par écran : 2 fenêtres (fond DWM + contenu DirectComposition)
 ├─ items      Démarrer + épinglés + ouverts + horloge + paramètres
 ├─ geom       repère (u le long du bord, v vers l'intérieur) → les 4 bords avec le même code
 └─ guardian   processus gardien (même exécutable, `--guardian <pid>`)
```

Les moteurs demandés dans le cahier des charges se répartissent ainsi :

| Moteur | Où |
|---|---|
| Core Engine | `prisme-dock::app` (événements), `prisme-core` |
| Windows Integration | `prisme-win` |
| Rendering Engine | `prisme-render` |
| Widget Engine | à venir (`prisme-widgets`, chargé à la demande) |
| Settings Engine | `prisme-core::config` + application `prisme-settings` (à venir) |
| Storage Engine | `prisme-core::store` |
| Update Engine | à venir (`prisme-update`, vérification SHA-256) |

## Pourquoi pas wgpu ?

wgpu + DX12 aurait été pertinent pour des shaders de réfraction sur une capture d'écran. Comme
le flou vient de DWM, il ne reste que du dessin 2D (formes, dégradés, icônes, texte) : Direct2D
le fait sur le GPU, est déjà chargé par Windows, et évite ~15–30 Mo de RAM et plusieurs Mo
d'exécutable. Les shaders WGSL restent envisageables plus tard pour un effet optionnel « Ultra+ ».

## Communication entre composants

- Paramètres → dock : écriture de `config.toml` ; le dock surveille le dossier et recharge
  (anti-rebond 150 ms). Un message `WM_APP+1` à la fenêtre `Prisme.DockHost` force la relecture.
- Gardien → dock : `WM_APP+3` après le raccourci d'urgence (le dock repasse en mode « garder »).
