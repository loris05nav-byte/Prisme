# Feuille de route et état des fonctionnalités

Légende : ✅ implémenté et compilé · 🧪 testé automatiquement · ⏳ à venir.
**Aucune fonctionnalité n'a encore été essayée sur un vrai Windows** : la compilation est
faite depuis Linux. Les tests automatiques couvrent la partie indépendante de Windows.

## Étape 1 — Socle et dock (livrée)

| Fonction | État |
|---|---|
| Configuration TOML complète, valeurs bornées, copie de secours, fichier corrompu isolé | ✅ 🧪 |
| Profils (enregistrer, charger, supprimer), export/import de configuration | ✅ 🧪 (sans interface) |
| 5 thèmes intégrés, thèmes personnels, import/export `.prisme-theme` | ✅ 🧪 (sans interface) |
| Rechargement à chaud quand `config.toml` change | ✅ |
| Dock par écran, 4 bords, DPI par écran | ✅ |
| Verre : flou DWM + voile, reflet spéculaire, caustique, contour lumineux, ombre douce | ✅ |
| 5 niveaux de qualité + économie + plafonnement sur batterie | ✅ 🧪 (calcul) |
| Agrandissement au survol, étiquettes, rebond au lancement | ✅ 🧪 (géométrie) |
| Épinglées + ouvertes regroupées par application, indicateurs, application active | ✅ |
| Clic : lancer / activer / réduire / faire défiler les fenêtres ; clic milieu : nouvelle instance | ✅ |
| Menus contextuels (fenêtres, épingler, emplacement, fermer, quitter…) | ✅ |
| Déplacer les icônes, déposer un programme pour l'épingler, déposer des fichiers sur une app | ✅ |
| Bouton Démarrer (logo Prisme → menu Démarrer Windows), horloge + date, bouton paramètres | ✅ |
| Masquage automatique, masquage en plein écran, réservation d'espace | ✅ |
| Barre Windows : garder / masquage auto / masquer, gardien, raccourci d'urgence, panique, reprise après coupure | ✅ |
| Démarrage avec Windows, mode portable, instance unique, journal borné | ✅ |

## Étape 2 — Application de paramètres (livrée)

| Fonction | État |
|---|---|
| Fenêtre indépendante `prisme-settings.exe`, sombre, cartes de verre, navigation latérale 15 pages, instance unique | ✅ |
| Application en temps réel (écriture groupée 250 ms) ou brouillon + Appliquer / Annuler | ✅ |
| Aperçu interactif du dock (même moteur de mise en page que le dock, vraies icônes) | ✅ |
| Accueil : état du dock, démarrer / arrêter, RAM, CPU, modules, version, accès rapide, mode économie | ✅ |
| Apparence : couleurs, verre, bordure, ombre, arrondi, animations, thèmes intégrés et personnels, import / export | ✅ |
| Barre des tâches : bord, visibilité, plein écran, réservation, dimensions, éléments, mode de la barre Windows | ✅ |
| Applications : ajouter (sélecteur), renommer, arguments, icône personnalisée, réordonner, retirer | ✅ |
| Écrans : liste, DPI, activation, bord et taille d'icônes par écran | ✅ |
| Performances : RAM, CPU, threads, historique 90 s, qualité, économie, batterie, fréquence | ✅ |
| Général : démarrage avec Windows, langue (date), profils, export / import, réinitialisations avec confirmation | ✅ |
| Gaming, Raccourcis, À propos (dossiers, récupération de la barre) | ✅ |
| Widgets, Musique, Audio, Fichiers, Extensions : pages descriptives, sans réglage factice | ✅ |
| Utilisation GPU | ⏳ non mesurée (compteurs PDH « GPU Engine » à ajouter) |
| Traduction anglaise de l'interface | ⏳ |

## Étapes suivantes

| Étape | Contenu |
|---|---|
| 3 | Audio : volume par application (WASAPI), périphériques, accès rapide depuis le dock |
| 4 | Musique : lecteur via les contrôles multimédias Windows (SMTC), pochette, progression, lecteur détachable ; paroles synchronisées en option (réseau facultatif) |
| 5 | Widgets chargés à la demande : horloge, calendrier, statistiques système, batterie, réseau, météo (réseau facultatif) |
| 6 | Presse-papiers (exclusion des gestionnaires de mots de passe via les formats d'exclusion Windows) et File Shelf (raccourcis, aucune copie) |
| 7 | Gaming : suspension des widgets, réduction des effets, priorité EcoQoS en plein écran |
| 8 | Zone de notification (icônes de la barre système) si faisable sans injection |
| 9 | Installateur (NSIS), désinstallation propre, mises à jour signées SHA-256 |
| 10 | Mesures RAM/CPU sur machine réelle, optimisations, traduction anglaise complète |

## Risques identifiés

| Risque | Parade |
|---|---|
| Flou acrylique via API non documentée (`SetWindowCompositionAttribute`) | Repli automatique sur une teinte peinte par Prisme si l'appel échoue. |
| Windows 11 réaffiche parfois sa barre | Réapplication sur `TaskbarCreated` et à chaque changement de fenêtres. |
| Icônes d'applications du Store (ApplicationFrameHost) | Résolution du vrai processus via la fenêtre CoreWindow, sinon icône de fenêtre. |
| Perte du GPU (pilote, veille) | Toutes les ressources sont recréées à la première erreur de rendu. |
| Pas de GPU compatible | Repli sur WARP (rendu logiciel) — effets à réduire automatiquement (à faire). |
