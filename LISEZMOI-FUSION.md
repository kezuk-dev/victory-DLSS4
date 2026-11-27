# VIctory-Fusion

La version unifiée pour ce PC : **Ryzen 7 5700X3D** (8 cœurs / 16 threads), **RTX 4060 Ti 8 Go**,
**32 Go de RAM**, écran **1920x1080 à 260 Hz**, clavier **AZERTY**.

## Jouer

Double-clic sur **`Jouer.cmd`**, puis choisis un mode :

| Mode | Réglages | Images affichées par seconde, mesurées sur ce PC |
|---|---|---|
| 1 | Series S, DLSS Qualité + génération d'images 2x | **recommandé** : 42 (au moins 38 à l'arrêt ; en marche 40, 36 au 5e centile) |
| 2 | Series S, DLSS Performance + génération d'images 2x | 44 (au moins 42 à l'arrêt ; en marche 44, 36 au 5e centile), image plus douce |
| 3 | Series S, DLSS Performance, sans génération d'images | 23, la latence la plus faible |
| 4 | Series X en **1920x1080 natif**, DLSS Performance + génération 2x | plus détaillé, non mesuré dans cette configuration |
| 5 | Series X 1080p natif, DLSS Qualité + génération 2x | non mesuré |

Avec la génération d'images, deux images sont affichées pour chaque image calculée (environ
20 calculées par seconde). Les modes 4 et 5 compilent de nouvelles pipelines pendant les
premières minutes des premières parties.

En jeu : **F1** ouvre le menu des réglages (DLSS, génération d'images, limite de fps, console,
résolution, touches GTA...), **F3** les statistiques. Ce que le menu F1 enregistre passe avant le
mode choisi au lancement. L'option **R** de `Jouer.cmd` efface ces choix.

Au premier lancement, `Jouer.cmd` :

1. sauvegarde tes parties dans `%USERPROFILE%\victory-save-backups` (les 5 dernières sont gardées) ;
2. te demande s'il faut télécharger les fichiers DLSS de NVIDIA (environ 70 Mo, depuis le GitHub
   de NVIDIA). Sans eux, pas de DLSS ni de génération d'images ;
3. traduit les shaders du jeu à l'avance (quelques minutes, puis seulement après une nouvelle
   compilation) et fait les pipelines que les parties d'avant ont utilisées (environ une seconde
   quand il n'y en a pas de nouvelles).

Commandes du clavier (AZERTY) : **Z Q S D** pour se déplacer, la souris pour la caméra, **Maj**
sprint, **Espace** saut, **F** monter dans un véhicule ou en descendre, **R** recharger, **Tab** roue
des armes, **Ctrl** s'accroupir, **E** interagir, **A** se mettre à couvert, **flèche haut**
téléphone, **clic gauche** tirer, **clic droit** viser, **Échap** pause. Une manette Xbox ou PS5
marche aussi.

## Ce qui a été mesuré (2026-11-27)

Chaque essai lance le jeu, passe les menus avec des touches programmées, charge la dernière
sauvegarde et mesure dans le monde : la médiane des images par seconde, et seconde par seconde
le minimum et le 5e centile ([scripts/bench-fusion.ps1](scripts/bench-fusion.ps1) ; résultats
dans `%LOCALAPPDATA%\victory\bench.txt`). « En marche » : le personnage avance pendant deux
minutes dans des zones qui se chargent. Series S sauf indication.

Sans génération d'images (images calculées par seconde) :

| Essai | Médiane |
|---|---|
| Départ, DLSS Qualité | 19,6 |
| + tas de constantes lu en place (`VICTORY_PORT_CONSTANTS`) | 20,4 |
| + DLSS Performance | 22,0 |
| + fenêtres de mémoire dans la Resizable BAR (`VICTORY_WINDOWS_BAR_MB=512`) | **23,2** (mode 3) |
| tampons sur la carte à partir de 1 Mo seulement | 15,5 (laissé de côté) |

Avec la génération d'images 2x (images affichées par seconde) :

| Essai | Arrêt : médiane / minimum | En marche : médiane / 5e centile / minimum |
|---|---|---|
| Ta première partie (Performance) | 28 / – | – |
| Constantes en place + BAR (Performance) | 40 / 30 | 34 / 32 / 26 |
| `Present` sur un thread à part, sans constantes en place ni BAR (Performance) | 44 / 42 | 44 / 36 / 26 |
| la même en DLSS Qualité (mode 1) | 42 / 38 | 40-42 / 36 / 22-24 |

Les 3 à 4 secondes sous 30 sur deux minutes de marche tombent à l'entrée dans une nouvelle
zone : le thread qui prépare le travail de la carte passe alors de 45 à 65-90 ms par image
(vérifications de copies, descripteurs, verrou de soumission). Les pipelines vues une fois sont
lancées d'avance aux parties suivantes, et le pilote les a toutes en cache (`victory warm` :
83 556, certaines prenaient jusqu'à 13 s à compiler).

Textures : la réserve de 3 Go pour les cibles de rendu (prévue pour la 4K) n'était jamais
rendue en 1080p. À 1536 Mo, 1,9 Go reviennent aux textures, et dans le mode 1 elles ne sont
plus mises en attente, même en marche. Elles arrivent 0,4 à 0,7 image après leur demande.

30 images **calculées** par seconde ne sont pas à portée sur ce PC. Le travail du jeu sur la
carte prend à lui seul environ 38 ms par image, réparti sur plus de 1 000 pipelines traduites.
Le thread de soumission en prend 45. Sur un Ryzen 9800X3D et une RTX 5070, les auteurs de
foxhound sont eux-mêmes à 26-30.

`VICTORY_PRESENT_THREAD=1` (VIctory-Fusion, dans `pc-settings.txt`) fait le `Present` de la
génération d'images sur un thread à part. NVIDIA y attend environ une demi-image pour
intercaler l'image générée. Sur le thread de soumission, cette attente coûtait jusqu'à la
moitié des images calculées. La profondeur et les vecteurs de mouvement sont copiés à part,
pour que l'image suivante ne les écrase pas avant leur lecture.

## L'image (2026-11-27, soir)

Trois réglages dans `pc-settings.txt`, chacun dans le menu F1. Ils ont été mesurés sans perte de fps
(mode 1 : 20,3-20,5 images calculées et 42 affichées, au moins 38 à l'arrêt ; en marche 40 en
médiane et 38 au 5e centile), puis vérifiés sur des captures en taille réelle (aucun artefact) :

| Réglage | Ce qu'il fait |
|---|---|
| `VICTORY_DLSS_PRESET=k` (DLSS MODEL) | le modèle transformer de DLSS 4 au lieu du modèle par défaut : plus net, moins de traînées derrière ce qui bouge |
| `VICTORY_ANISOTROPY=16` (TEXTURE FILTERING) | filtrage anisotrope 16x : le jeu filtrait 33 de ses 64 samplers en trilinéaire et 25 en anisotrope 1x à 8x ; les 58 passent en 16x (ombres, minimum/maximum et ponctuels laissés tels quels). Sols, routes et murs vus de biais restent nets au loin |
| `VICTORY_MIP_BIAS=auto` (TEXTURE DETAIL) | le jeu échantillonne toutes ses textures avec un biais de 0, comme si l'image en 720p était l'image finale. Avec le DLSS, NVIDIA demande log2 de l'échelle : -0,58 en Qualité, -1 en Performance. Les textures ont alors le détail du 1080p |

Le code : `crates/victory-gpu/src/sampler.rs`. Au démarrage, le journal dit combien de samplers
du jeu sont touchés (« the title's samplers, the first 64 »).

Ce qui ne manque pas : les 850 dessins écartés par image sont tous voulus (les passes de lancer de
rayons, désactivées faute de structure accélératrice, et deux passes que foxhound retire : la brume
de chaleur et la défragmentation des décalques). Aucun objet ne disparaît faute de pipeline.

## Essais en exploration (2026-11-27, nuit)

Un banc plus dur : le personnage court (Maj) en ligne droite, tourne, recourt
(`scripts/bench-fusion.ps1 -Keys '...,75-140:W,75-140:Shift,140-143:L,...'` ; les touches programmées
connaissent maintenant `Shift`, `Space` et `Ctrl`). Mode 1, images calculées par seconde dans chaque
phase :

| Essai | Phase 1 | Phase 2 | Phase 3 (vue plus lourde) |
|---|---|---|---|
| Référence | 20,7 | 20,1 | 17,8 |
| `VICTORY_HELPER_PRIORITY=1` (threads d'aide plus prioritaires) | 20,0 | 19,7 | 17,4 |
| `VICTORY_REFLEX_BOOST=1` (Reflex « boost », ajouté) | 20,1 | 20,0 | 17,5 |
| Pools de threads par défaut (8 / 6 / 4) | 20,4 | 20,1 | 17,8 |
| `VICTORY_FAULT_UNLOCKED=1` (fautes d'écriture sans verrou) | 20,1 | 20,1 | 18,0 |

Aucun ne gagne : tous restent à l'écart près. Un profil du processeur
([diagnostics] `VICTORY_PROFILE`) montre que le thread de soumission passe le plus de temps
dans les vérifications de copies réparties sur les threads d'aide, la mise à jour des copies et le
suivi des écritures, et dans le verrou des gardes d'écriture. Belobug a un correctif pour ce
verrou (renderer port 6). Il touche au même code que la solution propre à VIctory-NVIDIA
(`VICTORY_FAULT_UNLOCKED`) : il n'est pas repris, car mélanger les deux risquerait des
écritures perdues.

**Le cache de shaders du pilote NVIDIA.** Il est plafonné par application (un fichier de
2 048 Mo). Faire *toutes* les pipelines connues d'avance (`victory warm` sans `--used` : 83 556,
celles des parties anciennes comprises) l'a rempli. Depuis, le pilote n'y range plus rien, et
environ 300 pipelines sont recompilées au début de chaque partie : saccades, et 3 à 8 images
par seconde pendant une minute. Les pipelines à samplers fixes ne peuvent pas passer par la
bibliothèque de la couche (le pilote NVIDIA y garde des places propres au processus, ce qui donne
une lumière en paliers). Le remède : **Panneau de configuration NVIDIA > Gérer les paramètres 3D
> Taille du cache de shaders : Illimitée.** `Jouer.cmd` ne fait que `warm --used` (les pipelines
utilisées).

## D'où vient chaque partie

La base est **[VIctory-NVIDIA](https://github.com/trustno1-coder/VIctory-NVIDIA)** (sur foxhound),
la seule des trois réglée et mesurée sur des cartes NVIDIA RTX : 26 à 30 images par seconde sur
une RTX 5070, à peu près deux fois `victory-gta6` sur ce PC. Elle apporte DLSS, la génération
d'images, les menus F1 et F3 et la souris. Elle contient déjà l'essentiel du travail de rendu de
Belobug (renderer port 1, records des tas au moment de la soumission, listes fines, étapes sur la
carte) et le correctif audio XMA de cool_fox.

Ajouté par-dessus :

- **Sortie native 1920x1080 en profil Series X** (`-Res 1080`, `VICTORY_NATIVE_1080P=1`, menu F1
  *SERIES X PICTURE*). L'idée vient de Belobug (`VICTORY_OUTPUT=1920x1080`, environ 16 ms de
  carte en moins qu'en 4K). Elle reprend le correctif 1440p de DexNom, vérifié octet par octet,
  plus deux points trouvés en jeu : l'entrée 2560x1440 de la liste des modes du jeu ramenée à
  1920x1080 (sinon il la prend), et la réserve d'origine des tampons d'affichage gardée, avec sa
  vérification de reste sautée comme chez Belobug (sinon `int3` à l'allocation).
- **Touches style GTA V PC** de Belobug (#295), `VICTORY_KBM_GTA=1`, menu F1 *GTA PC KEYS*.
  Seule la partie clavier et boutons de souris est reprise, car VIctory-NVIDIA déplace déjà la
  caméra avec la souris.
- **Réglages de ce PC** (`pc-settings.txt`) : plein écran, capture de la souris, disposition en-US
  pour la fenêtre du jeu (ZQSD sur AZERTY), pools de threads pour 16 threads (+22 à 29 % mesurés
  sur un 8 cœurs / 16 threads).
- **Le `Present` de la génération d'images sur un thread à part** (`VICTORY_PRESENT_THREAD`,
  [crates/victory-gpu/src/streamline/apart.rs](crates/victory-gpu/src/streamline/apart.rs)).
- **Réglages mesurés** (voir plus haut) : la réserve des cibles de rendu à la taille du 1080p
  (le même défaut que `victory-gta6` avait corrigé sur ce PC) dans `pc-settings.txt` ; le tas de
  constantes en place et la BAR pour le mode sans génération d'images seulement.
- **Compilation optimisée** : LTO thin et une seule unité de code, comme dans Belobug et
  `victory-gta6`, plus `target-cpu=native` (instructions Zen 3 du 5700X3D).

Non repris, avec la raison :

- De `victory-gta6` : son code de soumission et de textures vient d'une autre lignée
  (fxceless/origin), que VIctory-NVIDIA remplace par la sienne. Ses réglages pour 8 Go servent à
  des textures « niveaux à la demande », que foxhound n'utilise pas. Le choix du profil Series S
  en 1080p, lui, vient de ses mesures sur ce PC.
- De Belobug : les renderer ports 2, 4 et 5 entrent en conflit avec la soumission de foxhound,
  sont désactivés par défaut chez Belobug et n'ont jamais été testés sur NVIDIA. Les patchs AMD
  (RDNA, FSR 4 PC) ne servent à rien sur une RTX.

## Mémoire

Le jeu peut demander plus de 30 Go de mémoire validable (RAM et fichier d'échange). Ce PC en a
34,5 Go, avec un fichier d'échange géré par Windows. Si le jeu se ferme seul (erreur 1455),
mets un fichier d'échange fixe de 32 Go sur C:, dans Paramètres > Système > Informations système >
Paramètres avancés du système > Performances > Avancé > Mémoire virtuelle.

## Compiler à la main

```powershell
cargo build --release --locked -p victory
```

Les tests des parties modifiées :

```powershell
cargo test -p victory-hle --lib modules::gameinput
cargo test -p victory-gpu --lib -- host::menu draw::tests
$env:VICTORY_DISPLAY_PROFILE_TEST_IMAGE = 'C:\chemin\du\jeu\game_scarlett_master.exe'
cargo test -p victory --bins -- play native_1440p
```
