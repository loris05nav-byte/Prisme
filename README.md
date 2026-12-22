# Prisme

Dock et barre des tâches de remplacement pour **Windows 10 et 11** (64 bits), écrit en Rust natif.
Verre rendu par le GPU, animations fluides, consommation minimale, et la barre Windows
d'origine toujours récupérable.

> Projet indépendant, inspiré du concept de Lucent Obsidian (MIT) sans en reprendre le code ni
> l'identité graphique.

## Installation : une seule commande

Ouvrez **PowerShell** ou **l'invite de commandes** (touche Windows, tapez `powershell` ou `cmd`,
Entrée), collez cette ligne, puis appuyez sur Entrée :

```
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/loris05nav-byte/prisme/main/install.ps1 | iex"
```

Aucun outil à installer avant, aucun droit administrateur nécessaire. La commande :

1. télécharge la dernière version publiée (onglet *Releases*) ;
2. vérifie les empreintes SHA-256 des exécutables ;
3. les installe dans `%LOCALAPPDATA%\Programs\Prisme` (pour votre compte seulement) ;
4. crée les réglages recommandés (sauf si vous avez déjà une configuration), le démarrage
   automatique et deux raccourcis dans le menu Démarrer : **Prisme** et **Paramètres de Prisme** ;
5. lance le dock.

Ensuite, Prisme **se met à jour tout seul** : il cherche une nouvelle version au démarrage puis toutes
les 6 heures et l'installe en conservant vos réglages. Pour l'empêcher : Paramètres → Général →
Mises à jour. La même commande permet aussi de mettre à jour à la main.

Configuration requise : Windows 10 version 1803 ou plus récente, ou Windows 11, en 64 bits. La
fenêtre des paramètres utilise OpenGL (présent sur tout PC avec un pilote graphique ; certaines
machines virtuelles sans accélération graphique ne peuvent pas l'ouvrir).

## Ce que vous obtenez

Avec les réglages installés par la commande :

- **Sur le bureau** (aucune application ouverte) : une barre plate, pleine largeur, collée en bas
  de l'écran. Les icônes sont à gauche, l'horloge et le bouton ⚙ à droite, comme la barre de
  Windows. La barre Windows d'origine est masquée.
- **Dès qu'une application est ouverte** : l'application garde sa taille habituelle et la barre se
  transforme, avec une animation, en petit dock flottant, arrondi et transparent, qui glisse
  sous le bord de l'écran. Descendez la souris tout en bas de l'écran pour le faire revenir : il
  reste là tant que la souris est dessus ou contre le bord.
- **Vos applications épinglées** dans la barre Windows sont ajoutées au dock automatiquement.
- **Réorganiser les icônes** : glissez-déposez-les. Un faisceau lumineux montre où l'icône va se
  poser, puis les icônes glissent vers leur nouvelle place.
- Au survol, les icônes grossissent un peu, sans sortir de la barre.
- **Lecteur de musique** dans la barre dès qu'une application joue un média (Spotify,
  navigateur…) : pochette et logo de l'application, précédent / lecture-pause / suivant,
  répétition du morceau, titre et progression. La barre prend la couleur de la pochette, ou celle
  du fond d'écran quand rien ne joue.
- **Aperçu des fenêtres** : restez un instant sur l'icône d'une application ouverte pour voir ses
  fenêtres en miniature ; un clic l'amène au premier plan, la croix la ferme.
- **Glisser un fichier vers une application** : amenez un fichier, une image ou un lien sur son
  icône, attendez une demi-seconde, sa fenêtre passe devant et vous pouvez déposer.
- **Volume à la molette** : molette sur la barre pour monter ou baisser le son, avec un petit
  indicateur animé.
- **Icônes cachées** (option) : un bouton ⌃ liste les applications de la zone de notification
  (Discord, OneDrive…) ; clic pour ouvrir, clic droit pour l'emplacement ou forcer la fermeture.
- **Centre de contrôle** : Win+A (ou les icônes Wi-Fi, son et batterie de la barre) ouvre un
  panneau dans le thème : Wi-Fi, Bluetooth, mode avion, luminosité, volume, batterie, et un curseur
  de volume pour chaque application qui joue du son.
- **Recherche rapide** : Alt+Espace, deux lettres, Entrée. Elle ouvre applications et fichiers du
  bureau, fait les calculs (`45*12`), convertit (`20 usd en eur`), pose un rappel (`rappel 18h pizza`) et
  obéit (`verrouiller`, `vider la corbeille`).
- **Corbeille dans la barre** : glissez-y un fichier, il part.
- **Espaces d'applis** : une seule icône ouvre toutes les applis d'un usage.
- **Mode concentration** : la barre se cache, un minuteur démarre, les widgets s'estompent.
- **Raccourcis au choix** : cacher la barre, changer de page, mettre la musique en pause…
- **Ambiances** (Pro) : Travail, Jeu, Nuit. Un clic change fond, couleurs, barre et widgets ; aussi
  selon l'heure ou l'application ouverte. Tout votre bureau tient dans un fichier à envoyer à vos amis.
- **Menu Démarrer** (Pro) : la touche Windows ouvre un menu dans le thème, avec les épinglés, les
  applis et fichiers récents, toutes les applis et la recherche dès qu'on tape.
- **Fond vivant** (Pro) : il suit le coucher du soleil, et il pleut ou neige dessus comme dehors.
- **Visualiseur** (Pro) : des ondes de lumière dans la barre au rythme de la musique.
- **Piles de fichiers** (Pro) : les fichiers du bureau réunis par type, dépliés d'un clic.
- **Historique du presse-papiers** (Pro, à activer) : recherche et épinglage, sans rien envoyer.
- **Widgets du bureau** : horloge et notes ; avec Pro, calendrier, musique, système, minuteur,
  photos, météo animée, paroles, bilan de la journée et extinction programmée. Trois tailles ;
  on les déplace, et on en pose un sur un autre pour les empiler.
- **Fond d'écran** : 22 fonds animés, dont 5 gratuits, ou une image à vous, derrière les icônes du
  bureau. Un fond animé se télécharge quand on le choisit dans la page Apparence (5 à 50 Mo) ; la vidéo se met en pause dès que des fenêtres
  cachent le bureau. Avec Pro, elle bat avec la musique.
- **Calendrier** : un clic sur l'horloge ouvre le calendrier du mois.
- **Animations des fenêtres** (Pro) : un faisceau de lumière parcourt une nouvelle fenêtre ; réduite,
  elle est aspirée dans son icône et en ressort.

Un clic sur le bouton ⚙ ouvre les **réglages rapides** (barre flottante, pleine largeur, alignement,
horloge, lecteur…, appliqués en direct). Le clic droit sur une icône ouvre son menu (fenêtres, épingler,
fermer).

Tout se règle dans **Paramètres de Prisme** (« Tous les paramètres… » dans les réglages rapides, ou menu
Démarrer), page **Barre des tâches** : pleine largeur, alignement des icônes, mode flottant (jamais,
avec une application ouverte, ou sauf application agrandie), masquage, taille, arrondi, opacité…
Les changements s'appliquent en direct. Liste complète des réglages : [docs/PARAMETRES.md](docs/PARAMETRES.md).

## Récupérer la barre des tâches Windows

- **Raccourci d'urgence** : `Ctrl + Alt + Maj + R`.
- **Menu du dock** : clic droit → « Restaurer la barre des tâches Windows ».
- **Paramètres** : page Barre des tâches → « Barre des tâches Windows » → Garder.

Prisme mémorise l'état d'origine avant toute modification et le restaure s'il est fermé, s'il
plante ou s'il se fige (un processus gardien surveille le dock). Détails et procédure manuelle :
[docs/RECUPERATION.md](docs/RECUPERATION.md).

## Désinstaller : une seule commande

```
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/loris05nav-byte/prisme/main/uninstall.ps1 | iex"
```

Remet la barre Windows en place, puis supprime le démarrage automatique, les raccourcis, les
exécutables et la configuration.

## Compiler soi-même

Seulement pour modifier le code. Il faut [Rust](https://rustup.rs) et, sous Windows, les
« Visual Studio Build Tools » (composant *Desktop development with C++*, proposé par
`rustup-init.exe`).

```powershell
cargo build --release -p prisme-dock -p prisme-settings
cargo test -p prisme-core
```

Les exécutables sont dans `target\release\`. Plus de détails : [docs/INSTALLATION.md](docs/INSTALLATION.md).

## Organisation du code

| Crate | Rôle |
|---|---|
| `prisme-core` | Configuration, thèmes, stockage atomique, géométrie et animations. Sans dépendance Windows, testé sur toute plateforme. |
| `prisme-win` | Intégration Windows : barre des tâches, appbar, fenêtres ouvertes, icônes, écrans, démarrage automatique. |
| `prisme-render` | Rendu : Direct3D 11 + DirectComposition + Direct2D/DirectWrite, peinture du verre. |
| `prisme-dock` | L'exécutable du dock (un dock par écran) et son gardien. |
| `prisme-settings` | L'application de paramètres. |

Documentation : [paramètres](docs/PARAMETRES.md) · [récupération](docs/RECUPERATION.md) ·
[architecture](docs/ARCHITECTURE.md) · [performances](docs/PERFORMANCES.md) ·
[feuille de route](docs/FEUILLE_DE_ROUTE.md)

## Licence

MIT, voir [LICENSE](LICENSE).
