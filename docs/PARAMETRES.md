# Paramètres

Tous les réglages se font dans l'application **Prisme — Paramètres** (`prisme-settings.exe`,
bouton ⚙ du dock). Ils sont stockés dans `%APPDATA%\Prisme\config.toml`, modifiable aussi à la main :
**les changements s'appliquent dès l'enregistrement du fichier.**

Dans l'application : l'interrupteur « Appliquer immédiatement » (en haut) envoie chaque
modification au dock en direct ; désactivé, les boutons Appliquer / Annuler permettent d'essayer
dans l'aperçu avant d'appliquer. Les actions irréversibles (réinitialisations, suppressions,
chargement de profil) demandent une confirmation.

Pages : Accueil (état, RAM/CPU du dock, aperçu, accès rapide) · Apparence · Barre des tâches ·
Applications · Écrans · Performances (diagnostic en direct, historique 90 s, qualité, économie) ·
Gaming · Raccourcis · Général (démarrage, langue, profils, export/import, réinitialisations) ·
À propos (dossiers, récupération). Widgets, Musique, Audio, Fichiers et Extensions décrivent les
modules à venir, sans réglage factice.
Une valeur hors limites est ramenée dans sa plage ; un fichier illisible est mis de côté
(`config.corrompu.toml`) et la copie de secours `config.backup.toml` est utilisée.

## [general]

| Clé | Valeurs | Effet |
|---|---|---|
| `autostart` | `true` / `false` | Lance Prisme à l'ouverture de session (clé Run de l'utilisateur). |
| `language` | `"fr"` / `"en"` | Langue de la date de l'horloge (les menus seront traduits plus tard). |
| `taskbar_mode` | `"keep"` / `"auto-hide"` / `"hide"` | Garder la barre Windows / la passer en masquage automatique / la cacher pendant que Prisme tourne. |
| `auto_update` | booléen | Installe seul les nouvelles versions publiées sur GitHub (au démarrage, puis toutes les 6 h). Activé par défaut. |
| `notifications` | | Réservé : sans effet pour l'instant, non affiché dans l'application. |

## [appearance]

| Clé | Plage | Effet |
|---|---|---|
| `theme` | texte | Nom du thème d'origine (informatif). |
| `accent` | `"#RRGGBB"` ou `"#RRGGBBAA"` | Indicateurs, lueur de survol, caustique, logo. |
| `tint` | couleur | Teinte du verre. Une teinte claire passe le dock en style clair. |
| `text` | couleur | Horloge, étiquettes. |
| `opacity` | 0 – 1 | Opacité de la teinte du verre. |
| `blur` | booléen | Flou de l'arrière-plan (ignoré en qualité Faible/Économie). |
| `glass_intensity` | 0 – 1 | Force des reflets et du contour lumineux. |
| `border_width` | 0 – 4 | Épaisseur du contour. |
| `shadow` | 0 – 1 | Ombre portée. |
| `corner_radius` | 0 – 40 | Arrondi des coins. |
| `animations` | booléen | Animations (agrandissement, rebond, apparition). |
| `animation_speed` | 0,25 – 3 | Vitesse des animations. |

Thèmes intégrés : Nuit prismatique (défaut), Givre (clair), Aurore, Graphite, Lagon.

## [dock]

| Clé | Plage | Effet |
|---|---|---|
| `enabled` | booléen | Active le dock. |
| `edge` | `"bottom"` `"top"` `"left"` `"right"` | Bord de l'écran. |
| `visibility` | `"always"` / `"auto-hide"` | Toujours visible ou masqué jusqu'à ce que la souris touche le bord. |
| `hide_on_fullscreen` | booléen | Masque le dock devant une application plein écran. |
| `reserve_space` | booléen | Les fenêtres maximisées s'arrêtent au-dessus du dock (mode « toujours visible » uniquement). |
| `icon_size` | 16 – 128 | Taille des icônes. |
| `magnification` | 1 – 2,5 | Agrandissement au survol (1 = désactivé). |
| `spacing` / `padding` / `margin` | 0 – 40 / 0 – 40 / 0 – 200 | Espacement, marge intérieure, distance au bord. |
| `full_width` | booléen | Barre d'un bord à l'autre de l'écran, horloge au bord droit. |
| `align` | `left` · `center` · `right` | Alignement des icônes en pleine largeur. |
| `float_when` | `never` · `app-open` · `not-maximized` | Quand la barre devient flottante (détachée, arrondie, plus transparente, animée) : jamais, dès qu'une application est ouverte, ou sauf quand une application est agrandie. |
| `float_autohide` | booléen | En mode `app-open` (sans `reserve_space`), la barre flottante se cache et revient quand la souris touche le bord. |
| `float_width` | 0 – 1 | Largeur de la barre flottante (0 = juste les icônes, 1 = pleine largeur). |
| `float_margin` / `float_radius` / `float_opacity` | 0 – 60 / 0 – 40 / 0 – 1 | Écart au bord, arrondi et opacité en mode flottant. |
| `maximize_apps` | booléen | Chaque nouvelle fenêtre d'application s'ouvre agrandie. |
| `tray` | booléen | Bouton ⌃ dans la barre : les applis de la zone de notification dans un menu du thème ; un clic ouvre l'appli (pas de clic droit). |
| `status_icons` | booléen | Icônes réseau, volume et batterie dans la barre ; un clic ouvre le centre de contrôle (activé par défaut). |
| `quick_panel` | booléen | Win+A ouvre le centre de contrôle du thème (sinon, celui de Windows). Un crochet clavier, dans Prisme seulement, intercepte cette seule combinaison ; désactivé, il est retiré. |
| `wheel_volume` | booléen | Molette sur la barre : monte ou baisse le volume de l'appareil (activé par défaut). |
| `app_volume` | booléen | Molette sur l'icône d'une appli qui joue du son : seulement le volume de cette appli (activé par défaut). |
| `calendar` | booléen | Clic sur l'horloge : calendrier du thème (sinon, le panneau de Windows). |
| `audio_glow` | booléen | Le halo de la pochette bat au rythme du son pendant la lecture. |
| `appear` | booléen | Une nouvelle fenêtre d'appli est révélée par un faisceau lumineux qui la balaie depuis le dock. |
| `genie` | booléen | Réduire ou rouvrir une appli depuis le dock : la fenêtre est aspirée dans son icône, ou en jaillit. |
| `media_player` | booléen | Lecteur de musique dans la barre quand une appli joue un média : pochette, logo de l'appli, ⏮ ⏯ ⏭ et répétition. |
| `media_title` / `media_source` | booléens | Titre, artiste et progression ; petit logo de l'appli sous la pochette. |
| `media_width` | 60 – 320 | Largeur de la zone titre/artiste (px). |
| `media_tint` | 0 – 1 | La transparence de la barre prend la couleur dominante de la pochette (0 = désactivé). |
| `import_windows_pins` | booléen | Ajoute au dock les applications épinglées à la barre Windows (une fois chacune). |
| `show_start_button`, `show_running`, `show_clock`, `show_settings_button`, `clock_seconds` | booléens | Éléments affichés. |

## [performance]

| Clé | Valeurs | Effet |
|---|---|---|
| `quality` | `"ultra"` `"high"` `"medium"` `"low"` `"eco"` | Voir tableau ci-dessous. |
| `auto_quality` | booléen | Sur batterie, plafonne à « Moyen ». |
| `eco_mode` | booléen | Force la qualité Économie. |
| `max_fps` | 15 – 240 | Fréquence maximale des animations. |

| Qualité | Fond | Reflets | Ombre | Animations |
|---|---|---|---|---|
| Ultra | Acrylique (DWM) | oui + lueur de survol | 12 anneaux | oui |
| Élevé | Acrylique | oui + lueur de survol | 8 anneaux | oui |
| Moyen | Flou simple | non | 4 anneaux | oui |
| Faible | Teinte sans flou | non | non | non (30 i/s max) |
| Économie | Teinte sans flou | non | non | non (30 i/s max) |

## [[pinned]] — applications épinglées

```toml
[[pinned]]
name = "Bloc-notes"
path = "%WINDIR%\\System32\\notepad.exe"   # exe, raccourci .lnk ou .url
args = ""
icon = "C:\\chemin\\vers\\icone.ico"        # facultatif
```

Dans le dock : glisser une icône épinglée pour la déplacer ; déposer un `.exe`/`.lnk` sur le dock
pour l'épingler ; clic droit → « Épingler au dock » / « Retirer du dock ».

## [[monitors]] — réglages par écran

```toml
[[monitors]]
device = "\\\\.\\DISPLAY2"   # nom Windows de l'écran
enabled = true
edge = "left"               # facultatif
icon_size = 36.0            # facultatif
```
