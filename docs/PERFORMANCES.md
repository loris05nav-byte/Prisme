# Consommation de ressources

## Objectifs

| Mesure | Objectif |
|---|---|
| RAM au repos | < 80 Mo (visé : 20–35 Mo) |
| RAM en utilisation | < 120 Mo |
| CPU au repos | ≈ 0 % |

## Ce qui est fait pour y arriver (étape 1)

- **Aucune boucle de rendu** : image dessinée seulement après un événement ; minuterie
  d'animation arrêtée dès que tout est immobile.
- **Aucun sondage** : fenêtres suivies par les notifications du Shell (`RegisterShellHookWindow`),
  plein écran par la notification appbar `ABN_FULLSCREENAPP`, configuration par
  `FindFirstChangeNotification`, batterie par `WM_POWERBROADCAST`. Le gardien vérifie la
  réactivité du dock une fois toutes les 5 s (un appel système).
- **Horloge** : une minuterie calée sur la minute suivante (1/min, ou 1/s avec les secondes).
- **Pas de capture d'écran** : le flou est fait par DWM.
- **Textures** : une texture par icône et par taille, cache LRU limité à 96 entrées, échecs
  mémorisés pour ne pas réessayer en boucle. Deux tampons d'affichage par fenêtre.
- **Rafraîchissements inutiles évités** : un changement de titre de fenêtre (onglet de
  navigateur) ne redessine rien si le contenu visible du dock n'a pas changé.
- **Dépendances minimales** : `windows`, `serde`, `toml`. Exécutable Release ≈ 0,9 Mo,
  aucune DLL autre que celles de Windows.

## Application de paramètres

Processus séparé (egui + OpenGL), lancé uniquement à la demande : 0 Mo quand elle est fermée.
Ouverte, elle se redessine une fois par seconde (mesures) et à chaque interaction. Estimation
non mesurée : 30–60 Mo pendant qu'elle est ouverte. Elle affiche sa propre consommation en bas de
la page Performances.

## Mesures

Aucune mesure n'a encore été faite sur un vrai Windows (environnement de développement Linux).
Pour mesurer : Gestionnaire des tâches → Détails → colonnes « Plage de travail (mémoire) »,
« Mémoire (privée) » et « Processeur » pour `prisme-dock.exe` (deux processus si le gardien est
actif). La future page Performances de l'application de paramètres affichera ces valeurs.

| Mesure | Valeur | Date |
|---|---|---|
| RAM au repos | à mesurer | |
| CPU au repos | à mesurer | |
