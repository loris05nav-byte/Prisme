# Installation

## En une commande (recommandé)

Dans PowerShell ou l'invite de commandes, sans rien installer avant :

```
powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://raw.githubusercontent.com/loris05nav-byte/prisme/main/install.ps1 | iex"
```

Voir le [README](../README.md) pour ce que fait la commande et pour la désinstallation.
La suite de ce document décrit l'installation à la main.

## Version de test

Aucune installation de développement n'est nécessaire : l'exécutable est compilé pour vous.

1. Récupérez `Prisme-windows.zip` (fichiers du projet, dossier `prisme/`) et extrayez-le (clic droit → « Extraire tout… »). Il contient `prisme-dock.exe` (le dock) et `prisme-settings.exe` (les paramètres).
2. Créez le dossier `C:\Users\<vous>\AppData\Local\Programs\Prisme\` (tapez
   `%LOCALAPPDATA%\Programs` dans la barre d'adresse de l'Explorateur, puis créez `Prisme`).
3. Copiez-y **les deux** exécutables (ils doivent rester dans le même dossier : le bouton ⚙ du dock ouvre `prisme-settings.exe` situé à côté de lui).
4. Double-cliquez sur `prisme-dock.exe`. Le dock apparaît en bas de l'écran principal, **au-dessus** de la barre
   Windows (qui reste en place).
5. Windows SmartScreen peut afficher « Windows a protégé votre ordinateur » car l'exécutable
   n'est pas signé : « Informations complémentaires » → « Exécuter quand même ».

Vérifier que ça fonctionne : le dock s'affiche ; le fichier
`%APPDATA%\Prisme\config.toml` a été créé ; `%LOCALAPPDATA%\Prisme\prisme.log` contient
« Prisme 0.1.0 démarré ».

Paramètres : bouton ⚙ à droite du dock, clic droit → « Paramètres de Prisme… », ou double-clic sur
`prisme-settings.exe`. Les changements s'appliquent au dock en direct.

Quitter : clic droit sur le dock → « Quitter Prisme ».

Configuration requise : Windows 10 (1803 ou plus récent) ou Windows 11, 64 bits. L'application de
paramètres utilise OpenGL (présent sur tout PC avec un pilote graphique installé ; certaines
machines virtuelles sans accélération graphique ne pourront pas l'ouvrir).

### Mode portable

Créez un fichier vide `portable.txt` à côté de `prisme-dock.exe` : configuration et journal
seront alors rangés dans un dossier `data` à côté de l'exécutable (clé USB, essai sans trace).

### Désinstaller (version de test)

1. Quittez Prisme. 2. Supprimez le dossier de l'exécutable. 3. Supprimez `%APPDATA%\Prisme` et
`%LOCALAPPDATA%\Prisme`. 4. Si vous aviez activé le démarrage automatique, désactivez-le d'abord
(`autostart = false`), ou supprimez la valeur `Prisme` de
`HKEY_CURRENT_USER\Software\Microsoft\Windows\CurrentVersion\Run`.

L'installateur Windows (désinstallation propre incluse) est prévu à une étape suivante.

## Compiler sur Windows

Seulement si vous voulez recompiler vous-même.

1. Installez Rust : téléchargez `rustup-init.exe` sur https://rustup.rs et lancez-le ; acceptez
   l'installation des « Visual Studio Build Tools » quand il la propose (composant « Desktop
   development with C++ »).
2. Ouvrez **PowerShell** (menu Démarrer → « PowerShell »), puis :
   ```powershell
   cd chemin\vers\prisme
   cargo build --release -p prisme-dock -p prisme-settings
   ```
3. Les exécutables sont dans `target\release\` (`prisme-dock.exe`, `prisme-settings.exe`).
4. Tests : `cargo test -p prisme-core` doit afficher `test result: ok`.
