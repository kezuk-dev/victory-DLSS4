# VIctory-Fusion

La version unifiée pour ce PC : **Ryzen 7 5700X3D** (8 cœurs / 16 threads), **RTX 4060 Ti 8 Go**,
**32 Go de RAM**, écran **1920x1080 à 260 Hz**, clavier **AZERTY**.

## Jouer

Double-clic sur **`Vyron.exe`** (le lanceur), choisis une version, puis **Jouer**. Pour l'avoir sur
le Bureau et dans le menu Démarrer : **`Installer Vyron.exe`**, une fois (il remplace l'ancien lanceur
« GTA VI » s'il est installé). Les deux exe se construisent avec `launcher\construire.ps1`.
`Jouer.cmd` fait la même chose dans une console et reste là. Les modes :

| Mode | Réglages | Images affichées par seconde, mesurées sur ce PC |
|---|---|---|
| 1 | Series S, DLSS Performance, sans génération d'images | **conseillé** : environ 26 sur le trajet léger des essais, 19 à 21 dans les scènes chargées (séries BJ à BM, 10 décembre), textures complètes |
| 2 | Series S, DLSS Qualité, sans génération d'images | environ une image par seconde de moins que le 1, un peu plus net |
| 3 | Series S, DLSS Qualité + génération d'images 2x | environ 40 affichées (20 calculées), moins de place pour les textures |
| 4 | Series X en **1920x1080 natif**, DLSS Performance + génération 2x | plus détaillé, non mesuré dans cette configuration |
| 5 | Series X 1080p natif, DLSS Qualité + génération 2x | non mesuré |

Avec la génération d'images, deux images sont affichées pour chaque image calculée. Les modes 4
et 5 compilent de nouvelles pipelines pendant les premières minutes des premières parties.
Les plans de cinématique les plus chargés (6 000 à 8 000 dessins par image) descendent vers
10 images calculées par seconde dans tous les modes : voir « Profil du processeur (2026-12-01) ».

En jeu : **F1** ouvre le menu des réglages (DLSS, génération d'images, limite de fps, console,
résolution, touches GTA...), **F2** le menu des touches (et de la souris), **F3** les statistiques.
Ce que le menu F1 enregistre passe avant le mode choisi au lancement. L'option **R** de `Jouer.cmd`
efface ces choix.

### Le menu des touches (F2), la souris en joystick et le HUD (2026-12-05)

**F2** ouvre le menu des touches de la manette clavier-souris (`VICTORY_KBM_GTA=1`, que le lanceur
met). Pour chaque action (avancer, sprinter, tirer, viser, véhicule, roue des armes, téléphone…),
jusqu'à trois touches ou boutons de souris :

- **↑ ↓** choisissent l'action, **← →** l'une de ses trois touches ; **Entrée** attend la nouvelle
  touche (n'importe quelle touche ou bouton de souris ; **Échap** : rien ne change), **Suppr**
  l'enlève. Le changement compte tout de suite, sans relancer : l'entrée du jeu relit la table
  toutes les 8 ms (`crates/victory-gpu/src/binds.rs`, lue par
  `crates/victory-hle/src/modules/gameinput.rs`). Une touche qui sert à plusieurs actions est en
  jaune, et le menu le dit ;
- les touches s'affichent comme elles sont imprimées sur le clavier (AZERTY ici) ;
- tout est écrit dans `victory-binds.txt`, à côté de `victory-settings.txt`. Sans ce fichier, les
  touches sont celles de « GTA PC keys » d'avant, **à leur place** : **Tout remettre par défaut** y
  revient ;
- *à leur place* : sur ce PC seule la disposition française est installée, donc
  `VICTORY_IME_ENGLISH=1` (passer la fenêtre du jeu en US) n'a jamais pu s'appliquer (« en-US keyboard
  layout unavailable » à chaque partie, au moins depuis le 4 décembre). Le jeu recevait les touches en
  AZERTY face à une table pensée en QWERTY : Z ouvrait la mini-carte, Q mettait à couvert, avancer était
  sur W. Désormais chaque touche par défaut passe par son code de touche US vers la touche que la
  disposition en service met à cet endroit : avancer, reculer, gauche, droite sont **Z Q S D**, la
  mini-carte W, le téléphone `,` (`binds.rs`, `placed`). Avec la disposition US installée, rien ne
  change. Les touches changées dans F2 sont prises telles quelles ;
- tant que le menu est ouvert, le jeu ne reçoit ni touche ni bouton de souris, et rien non plus
  avant que la touche qui l'a fermé soit relâchée (Échap ne met pas le jeu en pause en refermant).

**La souris est le joystick droit** (la caméra) : son mouvement, moyenné sur 40 ms, pousse le
stick droit de la manette clavier-souris. Un mouvement lent passe le seuil mort du stick (18 %),
donc la caméra suit aussi les petits gestes ; souris immobile, le stick revient au centre en 40 ms.
Le mouvement n'est alors plus donné au périphérique souris que le jeu lit lui-même, pour que la
caméra ne tourne pas deux fois ; les boutons restent. Trois lignes du menu F2 la règlent en direct,
enregistrées avec les touches : *Souris = joystick de caméra* (Non : comme avant), *Sensibilité*
(0,25 à 5 ; à 1, 1 800 points par seconde poussent le stick à fond), *Inverser haut et bas*.

**Le HUD** (la ligne d'images en haut à gauche, le panneau F3, les menus F1 et F2) a l'allure du menu
Échap du jeu : panneau latéral ardoise, texte blanc cassé, ligne choisie sur une barre blanche qui
tourne au lavande, rose du logo pour ce qui ressort, aides de touches en capitales étroites, tout en
français. Il est dessiné sur le processeur seulement quand il change (polices de Windows : Segoe UI,
Bahnschrift, Segoe Fluent Icons), puis posé par la carte avec sa transparence
(`crates/victory-gpu/src/host/hud.rs` ; un test le vérifie sur la carte). `VICTORY_HUD=0`, ou si
quelque chose ne peut pas être créé : les anciennes boîtes blanches sur noir.

Ses couleurs sont celles que le jeu **stocke**, pas celles d'une capture : sur ce PC, l'image passe
par un HDR ajouté par-dessus le jeu en SDR (Auto HDR de Windows ou RTX HDR) qui la rend environ 3,8
fois plus lumineuse en lumière linéaire, coupée au blanc (mesuré avec `VICTORY_HUD_RAMP=1`, une
rampe de gris : 0,1 → 0,22, 0,3 → 0,56, 0,5 → 0,91, 0,6 et plus → blanc). Le panneau du menu Échap
vu `#444659` est stocké `#21222D`. Avec les couleurs vues, le HUD sortait presque deux fois trop
clair ; avec les couleurs stockées, il sort `#434458` à côté du `#444659` du jeu. Si cet HDR est
coupé, le jeu et le HUD foncent ensemble et restent assortis.

Pour regarder le HUD sans lancer le jeu : `cargo test -p victory-gpu --lib keys_menu -- --ignored`
avec `VICTORY_HUD_PREVIEW=<dossier>` et `VICTORY_HUD_BACKGROUND=<capture 1920x1080 en BMP>` (le
gain de l'écran est simulé). En jeu, `VICTORY_KEYS_OPEN=1` ouvre le menu F2 dès le départ (comme
`VICTORY_MENU_OPEN=1` pour F1), et `%LOCALAPPDATA%\victory\tools\fenetre-jeu.ps1` capture la seule
fenêtre du jeu, même cachée, sans rien d'autre de l'écran.

Au premier lancement, `Jouer.cmd` :

1. sauvegarde tes parties dans `%USERPROFILE%\victory-save-backups` (les 5 dernières sont gardées) ;
2. te demande s'il faut télécharger les fichiers DLSS de NVIDIA (environ 70 Mo, depuis le GitHub
   de NVIDIA). Sans eux, pas de DLSS ni de génération d'images ;
3. traduit les shaders du jeu à l'avance (quelques minutes, puis seulement après une nouvelle
   compilation) et fait les pipelines que les parties d'avant ont utilisées (environ une seconde
   quand il n'y en a pas de nouvelles).

### Le lanceur Vyron (`Vyron.exe`, 2026-12-05 ; renommé et redessiné le 2026-12-10)

Une fenêtre aux couleurs de Vyron (le site vyron-web), à la place du menu de la console. Il s'appelait
`GTA VI.exe`, avec une image officielle du jeu en fond ; cette image n'avait pas sa place sur GitHub
(règle 1 du dépôt) : le fond est maintenant dessiné par le lanceur, le grand V de Vyron dont la
pointe désigne **Jouer**.

- la version choisie en grand à gauche (console, DLSS, génération d'images, images par seconde mesurées
  sur ce PC), et dessous les cinq versions en liste : un clic choisit, un double-clic ou **Entrée** lance ; les touches
  **1** à **5** et les flèches choisissent aussi. La dernière version choisie est retenue ;
- si le menu F1 a enregistré une console, un DLSS, la génération d'images ou un plafond d'images,
  un avis le dit au-dessus de la liste, puisque ces choix passent avant la version choisie. **Effacer
  ce choix** retire ces lignes de `victory-settings.txt` ; les autres réglages du menu F1 restent ;
- en haut à droite : **Image**, **Vérifier** (ce que montre `Jouer.cmd check`) et **Refaire les shaders**
  (l'option W de `Jouer.cmd`, après une mise à jour du pilote) ; en bas à droite : la date de la
  couche compilée, et si les shaders et le DLSS sont prêts.

Après **Jouer**, un écran de chargement suit les étapes de `scripts\play-fusion.ps1` : sauvegarde
des parties, traduction des shaders (seulement après une nouvelle compilation, avec le nombre de
shaders traduits), pipelines des parties précédentes, lancement. **Annuler** arrête tout. Quand la
fenêtre du jeu s'ouvre, le lanceur se réduit ; il revient à la fin de la partie, avec les dernières
lignes et le journal si le jeu a planté (panique ou exception de Windows). Fermer le lanceur pendant
la partie n'arrête pas le jeu : la sortie du script va dans `%LOCALAPPDATA%\victory\lanceur-sortie.txt`,
pas dans un tuyau.

`Vyron.exe 1` à `5` lance une version tout de suite, comme `Jouer.cmd 1` à `5`. Copié ailleurs (sur
le Bureau), il retrouve le dépôt de ce PC.

En haut à droite (`launcher\Reglages.cs`) :

- **Console** : ce que la préparation et le jeu écrivent (les étapes, puis les avertissements et
  erreurs du jeu ; tout le reste est dans son journal), en direct et dans le lanceur, plus dans une
  fenêtre de commande ; ouverte avant une partie, celle de la dernière. *Ouvrir le journal complet*,
  *Copier*. Le « Enregistrer et relancer » du menu F1 n'ouvre plus de console PowerShell : lancé par le
  lanceur, le jeu laisse `%LOCALAPPDATA%\victory\lanceur-relance.txt` (`VICTORY_LAUNCHER_RESTART`, que
  `play-fusion.ps1 -Gui` lui passe) et se ferme ; le lanceur le relance aussitôt, écran de chargement
  compris.
- **Image** : des réglages du rendu écrits dans `victory-settings.txt` (comme ceux du menu F1), pour
  le prochain lancement : **Luminosité (gamma)** de 0,8 à 1,5 (`VICTORY_GAMMA`, ci-dessous), **Brume
  au loin** (`VICTORY_AMBIENT_AIR` : légère 1, normale 1,5, plus forte 2, ou celle du jeu), **Lumière
  indirecte estimée** (`VICTORY_AMBIENT` : coupée, 0,5, 0,8, 1). La **distance de vue** n'y est pas :
  elle suit le profil de console de la version (Series X voit plus loin que Series S) et la couche n'a
  pas d'autre réglage de distance ; il faudrait retrouver dans le jeu les variables de ses niveaux de
  détail. La page le dit plutôt que d'offrir un faux réglage.

L'icône de Vyron est sur la fenêtre du lanceur et de l'installateur, et le lanceur la pose aussi sur celle
du jeu (`WM_SETICON`, toutes les cinq secondes pendant la partie) : barre de titre et barre des tâches.

**`VICTORY_GAMMA`** (0,5 à 2,5 ; 1 ou rien : l'image du jeu) : juste avant le HUD, la couche copie
l'image et la redessine avec chaque canal à la puissance 1/gamma (`host/hud.rs`, `grade` ; un test le
vérifie sur la carte : 0,25 à gamma 2 donne 0,5). Le HUD garde ses couleurs. Avec la génération
d'images, un gamma coupe la copie de l'image sans interface donnée à DLSS (`streamline.rs`) : elle ne
serait plus la même image et DLSS prendrait tout pour de l'interface.

**L'installateur** `Installer Vyron.exe` (le lanceur est dedans) l'installe pour l'utilisateur, sans
droits d'administrateur : `%LOCALAPPDATA%\Programs\Vyron` (« Modifier » en choisit un autre), un
raccourci sur le Bureau et dans le menu Démarrer (cases à cocher), et une entrée « Vyron » dans les
applications installées de Windows, qui le désinstalle (`Désinstaller.exe`,
une copie de l'installateur ; il s'efface avec son dossier deux secondes après sa fermeture, et le
dossier seulement s'il est vide). Avant d'installer, il montre ce dont le jeu a besoin sur ce PC : le
dossier victory-DLSS4, le jeu (`game_dir` de `victory.toml`), la couche compilée, le DLSS, la
planification GPU (comme `play-fusion.ps1` : coupée seulement si `HwSchMode` vaut 1, ou s'il manque
avant Windows 11), la mémoire validable. Relancé quand c'est installé, il propose **Mettre à jour**
ou **Désinstaller**. Le jeu, la couche, les parties et les réglages ne sont jamais copiés ni touchés ;
seule la ligne `depot=` de `%LOCALAPPDATA%\victory\lanceur.txt` dit au lanceur installé où est le
dépôt. S'il trouve l'ancienne installation « GTA VI » (`Programs\GTA VI`, ses raccourcis `GTA VI.lnk`, son
entrée), il la retire : les raccourcis seulement s'ils mènent à son dossier, le dossier seulement s'il
est vide ensuite. Quand le `Vyron.exe` du dépôt est reconstruit (plus récent de 5 s que la copie installée),
le lanceur installé lui passe la main : pas besoin de réinstaller après une reconstruction.
`--essai <dossier>` met tout dans ce dossier (Programs, Bureau, Menu, `registre.txt` au lieu du
registre) et `--auto` le fait sans fenêtre : c'est ainsi qu'il a été testé (installation, mise à
jour, désinstallation par le désinstalleur installé, puis depuis le dépôt ; le 10 décembre, le
remplacement d'une installation « GTA VI » simulée). `--capture fichier.png
accueil` (ou `progression`, `fini`, `desinstaller`) dessine ses écrans.

Le code est dans `launcher\` : `Commun.cs` (couleurs, polices, le V de Vyron, boutons, étapes),
`Lanceur.cs`, `Reglages.cs`, `EnLigne.cs` et `Installateur.cs` (C# 5, WPF). `launcher\construire.ps1`
refait les deux exe avec le compilateur de .NET Framework 4 que Windows a déjà : rien à installer. Il
dessine `icone.ico` (le V sur un carré d'encre, comme l'icône du site) à chaque construction, et
retire du dépôt les anciens `GTA VI.exe` et `Installer GTA VI.exe`. Les titres sont en Bahnschrift
(la police DIN de Windows), le reste en Segoe UI. `Vyron.exe --capture fichier.png menu` (ou
`chargement`, `chargement2`, `message`, `console`, `image`, `compte`, `serveurs`)
dessine la fenêtre dans un fichier, pour vérifier la mise en page sans l'ouvrir. Pour le lanceur,
`play-fusion.ps1 -Gui` écrit en UTF-8, marque ses étapes (`@@etape …`, `@@fin <code>`), montre
l'avancement des pipelines et ne pose pas de question (`-GetDlss` télécharge le DLSS s'il manque ;
le lanceur l'a demandé avant).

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

## Profil du processeur (2026-12-01)

Un profileur par échantillonnage marche dans la version normale (pas seulement en diagnostic) :
`VICTORY_PROFILE=<début en s>,<durée en s>[,<fichier>]`. À partir de tant de secondes après la
première image, toutes les 2 ms, chaque thread qui a tourné est arrêté un instant, ses registres
et le haut de sa pile copiés, puis relâché ; la copie est déroulée ensuite (aucun verrou attendu
pendant l'arrêt). Le fichier (`%LOCALAPPDATA%\victory\profile-<début>.txt` par défaut) dit, par
sorte de thread, le temps de processeur par image, les fonctions les plus coûteuses (seules et
avec ce qu'elles appellent), les lignes de code les plus chaudes, et par quels appels on arrive
aux attentes de verrous. Code : [crates/victory-gpu/src/profile.rs](crates/victory-gpu/src/profile.rs).
Si les noms manquent : le test `names_of_a_profile` (dans ce fichier) les remet d'après le PDB.

Ce qu'il montre dans les plans les plus chargés (mode 1, 24 s) : 10,4 des 16 processeurs
logiques occupés, 680 ms de processeur par image de 65 ms.

| Threads | ms de processeur par image | Surtout |
|---|---|---|
| ceux du jeu | 236 | son propre code ; 8 ms bloqués dans des fautes d'écriture sur le verrou des gardes |
| traduction des listes (12) | 164 | tables de descripteurs des dessins (70), verrous entre eux (25) |
| streaming (16) | 105 | zlib et BCPack décompressés sur le processeur (36), lecture (10) |
| aide aux rafraîchissements (4) | 45 | 40 % de leur travail à attendre le verrou des gardes |
| soumission | 39 | rafraîchissement des copies, suivi des écritures |

Le jeu attend à chaque `Present` que le thread de soumission ait fini l'image d'avant (41 ms
dans une image de 100 ms). Ses rafraîchissements de copies attendent le verrou des gardes
d'écriture, que se disputent aussi les fautes des threads du jeu et le streaming. (La section
suivante montre que ni ce thread seul ni ce verrou ne bornent ces plans.)

Essais (images calculées par seconde, médiane / secondes sous 20 sur 150, mode 1) :

| Essai | Médiane | Sous 20 |
|---|---|---|
| Référence | 21,5 | 53 |
| streaming sous la priorité normale (`VICTORY_DSTORAGE_PRIORITY=-1`) | 21,4 | 54 |
| un cœur physique réservé au thread de soumission (`VICTORY_OWN_CORE=1`) | 21,5 | 51 |
| blocs réécrits laissés ouverts 250 ms (`VICTORY_GUARD_HOT=250`) | 13,3 | 144 (copiés à chaque rafraîchissement) |

Aucun ne gagne ; les deux premiers restent disponibles (désactivés par défaut), avec
`VICTORY_DSTORAGE_WORKERS=<n>`. Le verrou des gardes a été mesuré ensuite : ce n'est pas lui
qui borne ces plans (section suivante).

## Le verrou des gardes et la chaîne d'attente, mesurés (2026-12-02)

Deux outils de plus, désactivés par défaut :

- `VICTORY_PROFILE_WALL=<sortes de threads>` (avec `VICTORY_PROFILE` ; `victory-submit` si
  rien n'est donné, `-` pour aucun) : ces threads sont regardés à chaque passage, qu'ils
  calculent ou non, et chaque regard compte le temps écoulé. On voit où passe leur temps,
  attentes comprises (groupes « (wall) » du rapport). Les threads du jeu, sans nom, ont chacun
  leur groupe, classés par temps de calcul.
- `VICTORY_GUARD_HOLDS=1` : toutes les 5 s dans le journal, qui prend le verrou des gardes (par
  ligne de `watch.rs`), combien de temps il le tient, et combien les autres l'ont attendu.

Ce qu'ils montrent dans les plans les plus lourds (6 000 à 8 000 dessins, environ 10 images/s) :

- Le verrou est pris environ 3 300 fois par image et tenu environ 20 ms en tout : protections
  des rafraîchissements 11 ms, fautes d'écriture du jeu 6,4 ms (700 par image), streaming
  1,6 ms. Les threads l'attendent 135 à 210 ms par image entre eux : fautes du jeu 82 ms,
  streaming 59 ms, rafraîchissements 50 ms.
- **Ce n'est pas lui qui borne.** Divisées par trois (134 → 43 ms par image), ces attentes ne
  changent pas la vitesse (tableau ci-dessous).
- Le processeur est presque plein : 65 à 89 % des 16 processeurs logiques au total, dont le
  jeu (avec la couche) 68 à 81 %. Ce qu'un thread n'attend plus, un autre l'attend.
- Le thread principal du jeu passe environ 55 ms de ses 73 ms par image dans sa propre boucle
  d'attente d'une barrière du GPU (code du jeu à `+0x4fb0ad0` : `MONITORX`/`MWAITX`, puis
  `Sleep`). Il attend que le travail soumis soit passé par notre thread de soumission, la carte,
  puis le relais. La carte n'est occupée qu'à 45 % environ, le thread de soumission travaille
  63 à 78 ms par image, les 12 threads de traduction environ 20 % de leur temps : chacun attend
  un peu l'autre, sur un processeur plein.
- Avant de prévenir le jeu, le relais attend environ 5 ms par image le verrou des remappages de
  la mémoire (`MAPPING`), dans les relectures de textures. Après l'avoir prévenu, il passe
  environ 5 ms par image à détruire des ressources.

Essais (mode 1, 150 s, médiane / secondes sous 20). La machine a accéléré au fil de la session
(21,0 puis 22,4 pour le même code) : seuls des passages faits l'un après l'autre se comparent.

| Essai | Médiane | Sous 20 |
|---|---|---|
| Référence (avec le compteur) | 21,0 | 58 |
| verrou gardé d'un tenant dans `guard()` (`VICTORY_GUARD_KEEP=1`) | 22,3 | 49 |
| + 30 µs d'attente éveillée avant de dormir (`VICTORY_GUARD_SPIN=30`) | 21,4 | 56 |
| + fautes du jeu sans le verrou (`VICTORY_FAULT_UNLOCKED=1`) | 20,7 | 60 |
| 2 images d'avance (`VICTORY_SUBMIT_FRAMES=2`, `VICTORY_SUBMIT_DEPTH=128`) | 21,6 | 43 |
| 2 images d'avance avec `KEEP` et `BURY_ASIDE` | 21,2 | 55 |
| `KEEP` + ressources détruites hors du relais (`VICTORY_BURY_ASIDE=1`) | 22,4 | 46 |
| comportement d'origine, juste après la ligne précédente | 22,4 | 50 |

Aucun gain mesurable : les deux dernières lignes, passées l'une après l'autre, sont égales.
Les options restent disponibles, désactivées par défaut. Gagner sur ces plans demande moins de
calcul au total (traduction des listes, décompression du streaming, rafraîchissements des
copies), pas moins d'attente.

## Moins de travail par image : textures, mémoire neuve (2026-12-02, après-midi)

Les lignes du journal le disent dans les plans lourds : le thread de soumission travaille 60 à
66 ms par image, et pendant 33 ms de ce temps la carte n'a plus rien à faire. Une douzaine de
soumissions l'attendent en file. La moitié de son temps passe dans les rafraîchissements des
copies, faits à 5 threads (lui et 4 aides).

Nouvelles lignes du journal, toutes les 5 s :

- `work spread over threads` : comment le travail partagé se répartit. Les aides arrivent en
  12 à 20 µs et prennent 80 % des morceaux. Le partage marche ; ce sont les morceaux qui
  coûtent cher : 136 ms de thread par image pour 7 000 morceaux.
- `pieces of refreshes` et `askings of what was written` : où va ce temps. Il se répartit entre
  les textures (45 à 50 ms), les questions aux gardes (200 par image, 120 à 170 µs chacune) et les
  copies elles-mêmes (13 à 29 ms) ; les 4 000 plages sans rien de nouveau ne coûtent que 4 ms.
- `texture refreshes per frame by what they did` : pourquoi chaque texture a été lue et hachée.
  150 à 200 textures « chaudes » par image étaient lues et hachées en entier (130 à 175 Mo), sans
  aucune écriture vue par la garde. Ce sont des textures neuves, hachées à chaque contrôle pendant
  leurs 64 premières images.
- `new card memory waited for` (par sorte de thread) et `shared and unordered-access buffers
  made ... by where` : la mémoire neuve de la carte. Sur un passage, le moteur attendait
  31 000 fois qu'elle soit résidente (16 s) puis mappée (8 s), surtout sur les threads de
  traduction.
- `VICTORY_WIDE_THREADS=<n>` choisit le nombre d'aides (4 par défaut sur 16 processeurs
  logiques).

Trois corrections, actives par défaut, chacune avec son interrupteur :

- `VICTORY_TEXTURE_HASH_ONCE` (`=0` : comme avant). Une texture que la garde n'a pas vue écrite,
  chaude ou à son tour, est hachée une fois par image au plus, et non à chaque soumission qui la
  lit. Une écriture vue par la garde est toujours relue aussitôt ; une écriture par une autre vue
  des pages se montre à l'image suivante. Dans les plans lourds, on passe de 200 à 90 hachages et
  de 40-49 à 28-33 ms de thread par image.
- `VICTORY_SHARED_POOL` (`=0` : comme avant). Avec `VICTORY_CARD_STEPS=2`, que `Jouer.cmd` règle,
  chaque tampon d'envoi d'une liste était un tampon partagé neuf : création, mise en résidence,
  attente du mappage, environ 1 ms chacune. Ils sont maintenant gardés par taille, une puissance
  de 2 de 64 Kio au moins, et rendus quand la liste qui les tenait a été réinitialisée. On passe de
  19 000 à 8 900 tampons créés par passage, de 16 à 8,8 s d'attente de résidence et de 6,7 à 2,3 s
  d'attente de mappage sur les threads de traduction.
- `VICTORY_MAPPED_SHARED` (`=0` : comme avant). L'attente du mappage se fait hors de son verrou,
  et un appel couvert par un signal déjà envoyé attend celui-là au lieu d'en envoyer un autre.
  Effet faible seul : le temps d'attente vient du mappage par le système.

Mesures (mode 1, 150 s, médiane / secondes sous 20), dans l'ordre de passage :

| Passage | Médiane | Sous 20 | Plans de 6 000 dessins et plus |
|---|---|---|---|
| W1, origine (avec les compteurs) | 21,1 | 62 | 10,2 images/s |
| W6, les trois corrections | 23,0 | 39 | 10,6 |
| W7, les trois corrections | 22,4 | 45 | 10,5 |
| W8, origine (les trois à `0`), juste après | 20,7 | 59 | 10,4 |
| W9, les trois corrections, juste après | 23,4 | 40 | 11,5 |
| W10, + `VICTORY_FAULT_UNLOCKED=1` | 22,7 | 45 | 10,8 |

La séquence W7, W8, W9, passée d'un trait, donne environ **+2 images/s de médiane** et un quart
de secondes sous 20 en moins. Toutes les tranches de charge gagnent ; les plans de 3 000 à 4 000
dessins passent de 20,7 à 22,2-23,1. `VICTORY_FAULT_UNLOCKED=1` reste neutre, et désactivé.

## Les à-coups des plans lourds (2026-12-02, fin d'après-midi)

Les chronologies de la version de diagnostic (`VICTORY_TIMELINE=118+124+128,15,<fichier>`,
lancée avec `-Build diag`) remontent la chaîne de chaque longue image. Deux causes apparaissent.

**1. Les pipelines à échantillonneurs statiques, recompilés à chaque lancement.** Les images de
480 à 610 ms attendaient un thread `victory-pipelines` qui en compilait un, jusqu'à une seconde.
Leur durée correspond au budget d'attente de 0,5 s par image (`VICTORY_PIPELINE_WAIT_MS`). Ces
pipelines étaient exclus exprès du cache disque, environ 1 700 par lancement, car le pilote NVIDIA
range les échantillonneurs statiques dans sa propre table, à des places qui dépendent de l'ordre
de création. Chargés dans un autre lancement, ils lisaient de mauvais échantillonneurs (le défaut
de lumière en paliers du 26/11).

Mesure avec la sonde `examples/lut3d_probe.rs` sur la RTX 4060 Ti :
- **le défaut se reproduit** : une sauvegarde puis un chargement avec 10 autres échantillonneurs
  créés avant donnent 56 échantillons bruts sur 56 ;
- **l'ordre fixe le corrige** : avec les trois échantillonneurs créés en tout premier dans les
  deux processus (`PRE=1`), on obtient 56 filtrés sur 56. Le pilote partage une place entre
  signatures, quel que soit le registre.

**Correction** (`crate::pipeline::samplers`, `VICTORY_FIXED_SAMPLERS=0` pour revenir en arrière) :
- La liste des échantillonneurs rencontrés est gardée dans `static-samplers.txt`, à côté du cache.
  Elle compte 24 échantillonneurs pour la cinématique d'ouverture.
- Au lancement suivant, ils sont créés juste après le périphérique, avant toute signature, dans cet
  ordre, et gardés tout le lancement.
- Un pipeline ne passe par le cache que si tous ses échantillonneurs viennent de cette liste ; son
  nom porte une empreinte du début de la liste, qui fixe leurs places.

Résultat : le cache passe de 30 à 166 Mo, et un lancement compile 0 à 7 pipelines au lieu de
1 700. Les captures à 120 s ne montrent ni palier ni frange.

Le cache, désormais plus gros, est réécrit entier (166 Mo) quand un pipeline s'y ajoute. Une telle
réécriture en pleine scène lourde coïncidait avec ses pires images (passage S3 : 400 à 900 ms).
Elle se fait maintenant sur un thread de fond, en priorité basse pour le processeur, le disque et
la mémoire (`VICTORY_LIBRARY_SAVE_ASIDE=0` pour revenir en arrière). Un pipeline fait pendant la
réécriture est rangé après, au lieu de l'attendre.

**2. Les passes de textures avant les cuissons.** Une fois les pipelines en cache, la plus longue
image restante (441 ms) est un seul appel de liste de 321 ms, dans `draw::State::heap_textures`,
à un changement de plan. Ce n'est pas la passe ordinaire d'une image : le lanceur la borne à 16 ms
(`VICTORY_TEXTURE_STAGE_MS=16`, `VICTORY_TEXTURE_CATCHUP=0`, dans `apps/victory/src/play.rs` et
`scripts/play-foxhound.ps1` ; les 250 ms du code ne servent qu'hors du lanceur). C'est celle qui
précède une cuisson de décoration (`VICTORY_BAKE_TEXTURES_MS`, 1 500 ms par image). Elle envoie
ses textures sur une liste à part et attend la carte, sinon la cuisson garde de mauvais octets
(taches de couleur sur un visage, déjà vues). Elle est laissée telle quelle. Dans les secondes
lourdes, environ 480 ms par seconde passent dans ces passes, sur tous les threads : création des
copies et de leur résidence, envois, vues.

Mesures, passées d'un trait (médiane / secondes sous 20 / 95e centile de la plus longue image
d'une seconde / pire image) :

| Passage | Médiane | Sous 20 | p95 | Pire |
|---|---|---|---|---|
| S6, sans l'ordre fixe (1 720 pipelines compilés) | 21,9 | 54 | 212 ms | 376 ms |
| S4, ordre fixe (7 compilés) | 21,9 | 51 | 232 ms | 335 ms |
| R1, ordre fixe, passe d'une image à 80 ms | 21,4 | 52 | 178 ms | 303 ms |
| R2, ordre fixe, passe d'une image à 16 ms (le lanceur) | 22,4 | 47 | 193 ms | 307 ms |
| R3, ordre fixe, passe d'une image à 80 ms | 21,9 | 51 | 167 ms | 431 ms |

En version normale, l'ordre fixe ne change pas la vitesse des scènes : les compilations y avaient
lieu surtout pendant le chargement. Il retire 1 700 compilations par lancement et les attentes de
pipelines qui arrivent tard. Passer la passe d'une image de 16 à 80 ms n'apporte rien (R1-R2-R3) :
elle reste à 16 ms.

Ce qui reste dans les plans lourds :

- **Les passes de textures aux changements de plan**, dont celles avant les cuissons (voir plus
  haut), et à 75 à 95 ms les autres images.
- **Les questions aux gardes** : 200 à 670 par image, bornées par leur propre verrou, tenu pendant
  les changements de protection.
- **Les textures chaudes**, encore une centaine de lectures complètes par image.

## Plans lourds, suite (2026-12-02, soir)

**Un profileur sans biais.** `VICTORY_PROFILE_RUNNING=1`, avec `VICTORY_PROFILE`, ne compte que les
regards qui trouvent un thread en train de tourner, chacun pour le temps écoulé depuis le regard
précédent. Jusqu'ici, le travail d'un thread qui s'endormait ensuite était compté pour son attente
(149 ms par image « dans » `NtWaitForSingleObject` chez les threads du jeu). Il donne, en ms de
processeur par image, dans les plans lourds (passage P7, 584 ms en tout) :

- traduction des listes : 178 ms (tables de descripteurs 117 ms avec ce qu'elles appellent) ;
- threads du jeu : 193 ms, dont sa boucle d'attente de la carte (26 ms), Bink (18 ms), les
  mappages de pages `XMemMapPhysicalPages` (21 ms) et l'audio Opus (8 ms) ;
- streaming : 80 ms (zlib 40 ms, BCPack 22 ms, lectures 10 ms).

La boucle d'attente du jeu (`+0x4fb0ad0`) cède la main au système (`Sleep(0)`) à chaque tour,
entre deux `MWAITX` : elle n'empêche pas les autres threads prêts de tourner. Elle est laissée
telle quelle.

Trois changements, chacun avec son interrupteur, et trois mesures A-B-A (médiane / secondes sous 20) :

- `VICTORY_GUARD_NOTES` et `VICTORY_GUARD_KEEP` (actifs par défaut, `=0` pour revenir en arrière) :
  une vérification d'écriture sur une zone gardée prend le verrou des gardes **une fois** au lieu
  de trois. La note au journal et la publication se font dans la même prise que la protection.
  Résultats : G1 22,3/42, G2 (origine) 21,6/54, G3 22,1/45.
- `VICTORY_TEXTURE_HOT_START` (64 images par défaut) : la période où une texture neuve est hachée à
  chaque contrôle. À 16 images, les textures chaudes des plans lourds passent de 87 à 4 par image
  (30 → 7,7 ms de thread), sans gain de vitesse : H1 22,0/41, H2 (64) 22,9/39, H3 22,4/47. Elle
  reste à 64.
- `VICTORY_PRELUDE_SPARE` (actif par défaut, `=0` pour revenir en arrière) : les listes de commandes
  des préludes, qui envoient les textures juste avant une liste, sont créées d'avance par un thread
  de fond (`victory-preludes`, priorité basse), qui en garde 32 en réserve. Avant, chaque liste
  hôte créait la sienne à son premier prélude, sur le thread de soumission, en environ 1 ms. Aux
  changements de plan, cela faisait 19 créations et **18 ms par image**. Résultats : Q1 22,4/43,
  Q2 (origine) 21,9/49, Q3 23,1/36 ; pire image 324 / 394 / 301 ms.

Nouvelles lignes du journal :
- `steps of ours in submissions` : les étapes de la soumission, dont les rafraîchissements en
  avant, les étapes des listes, les préludes et les dernières copies ;
- `preludes recorded per frame` : remise à zéro, barrières, copies, fermeture, création de listes ;
- `prelude lists per frame` : listes prises dans la réserve, ou créées sur le moment.

Ce qui reste dans les plans lourds : le thread de soumission y travaille encore 60 à 70 ms par
image. Rafraîchissements 18 à 26 ms, copies dans la mémoire de la carte 8 à 12 ms, questions au
noyau 4,5 ms, plan des étapes faites sur la carte 3 à 6 ms. La carte n'y est occupée qu'à 41 à
57 %, contre 82 à 86 % dans les plans à 19 images/s.

## Plans lourds, la carte et le thread de soumission (2026-12-02, nuit)

**Où la carte attend.** Dans les plans les plus lourds (6 000 à 8 000 dessins, environ 10 images/s),
la ligne `the card's clock` montre la carte sans rien à faire de chez nous 50 à 63 ms par image :
31 à 42 ms derrière le thread de soumission, le reste à attendre que le jeu soumette. Chaque
milliseconde ôtée à ce thread y compte donc directement.

**Une ligne de plus :** `card work on the submitting thread per frame` détaille ce que ce thread
fait pour les copies dans la mémoire de la carte (`Host::card_before`) et pour les étapes faites
sur la carte (`Host::card_steps`) : ce qui a changé, l'attente du verrou, les premiers hachages,
les envois propres, leur liste, la comparaison ; puis le regard sur les vols, le plan, ce qui
tient les octets, notre liste, ses copies, les emplacements. Dans les plans lourds (passage P13,
sous profileur) : 7 à 10 ms pour les étapes faites sur la carte, 6 à 7 ms pour les copies.

**Le profileur ne s'arrête plus en route.** Il copie 96 Kio de la pile de chaque thread ; en
déroulant une fonction dont le cadre dépasse la copie, le système lit un peu plus loin. Au
passage P12, c'était 14 Ko au-delà, dans une mémoire réservée mais pas engagée : le processus
s'est arrêté. La copie a maintenant 1 Mio de zéros derrière elle.

**Les tampons de hachage faits d'avance.** Quand des écritures de shaders sont déclarées pour la
première fois sur une copie dans la mémoire de la carte, il lui faut un tampon qui tient le
hachage de chacun de ses morceaux de 64 Kio. Le thread de soumission le créait sur le moment :
création, mise en résidence, attente du mappage. Aux coupes vers les plans lourds, cela faisait
6 à 7 tampons par image, et 1 à 5 ms par image de ce thread. Avec `VICTORY_HASH_SPARE` (actif
par défaut, `=0` pour revenir en arrière), un thread de fond (`victory-hashes`, priorité basse)
en garde 32 d'avance, de 64 Kio chacun, assez pour une copie de 256 Mo. Les premiers hachages
coûtent alors 0,01 ms par image.
Ces tampons coûtaient 0,5 ms par image en moyenne sur un passage, et 3 à 3,5 ms aux coupes. La
vitesse ne bouge pas de façon mesurable : K1 20,9/61, K2 (origine) 21,4/58, K3 21,6/51 (médiane /
secondes sous 20). La réserve reste active : elle ne coûte que 2 Mo de mémoire de la carte.

**Essayé, sans effet, puis retiré :** répartir sur plusieurs threads, dès 512 Kio au lieu de
4 Mio, les octets que chaque soumission envoie d'elle-même (`host/send.rs`, 18 à 25 Mo par image
dans les plans lourds). Le temps n'a pas baissé (2 à 4,5 ms par image ; médiane 20,3, 68 secondes
sous 20, passage S1) : ces octets
vont dans la mémoire de la carte par le bus, à environ 10 Go/s, près de ce qu'il porte.

**La machine est presque pleine dans ces plans.** Le processeur y est occupé à 72-90 %, dont
62-75 % pour le jeu et la couche (relevé `cpu-*.txt`). Ajouter des threads d'aide n'y gagnerait
rien : seul moins de calcul au total peut aider. Le plus gros poste qui nous appartient reste la
traduction des listes (160 à 190 ms de processeur par image, dont environ 100 ms pour les tables
de descripteurs des dessins, `State::tables`). Le thread de soumission, lui, attend encore environ
11 ms par image le verrou des gardes pendant les rafraîchissements en tête.

**À savoir pour lire les mesures :** la médiane et les secondes sous 20 dépendent surtout des
plans moyens. Les plans les plus lourds ne font qu'environ 6 secondes par passage ; pour un
changement qui ne touche qu'eux, il faut regarder aussi leurs secondes à part (au moins 6 000
dessins), à ±0,5 image/s près.

## Les tables de descripteurs des dessins (2026-12-03, nuit)

**Ce qu'elles font.** Une nouvelle ligne du journal, `descriptor tables per frame`, compte le
travail de `State::tables`. Dans un plan lourd (passage T1), les threads de traduction y passent
260 à 420 ms d'horloge cumulée par image, pour 100 ms de processeur (profil P13). Chaque image
voit environ 16 000 liaisons et 14 000 tables faites à neuf, soit environ 100 000 emplacements :
- 80 000 sont copiés depuis les vues de la liste ;
- 20 000 sont des tampons de constantes ;
- 2 800 sont faits en entier.

Une table est refaite presque à chaque dessin, parce qu'elle tient le tampon de constantes du
dessin. On y passe environ 3 µs d'horloge par emplacement.

**Gardé (actif par défaut) :**
- `VICTORY_TABLE_COPIES` : les emplacements qu'une table copie depuis les vues de la liste sont
  copiés en un seul appel `CopyDescriptors` quand la table est faite, au lieu d'un appel par
  emplacement, plus un par jumeau brut.
- `VICTORY_KEEP_LATER` : un emplacement dynamique ne prend de référence sur la ressource qu'il
  montre que s'il en montrait une autre. Ce qu'il montrait avant est confié 64 objets à la fois à
  la liste de ce qui est relâché plus tard, au lieu de prendre son verrou commun à chaque
  emplacement. Le numéro de soumission est pris au moment de ce dépôt : jamais relâché plus tôt.

L'emplacement garde sa propre référence. Le jeu lit parfois des emplacements par un index faux
(voir `constant_at`, session n02) : un emplacement ne doit jamais montrer de la mémoire libérée.
Une première version faisait tenir ces références par la liste seule ; elle a été abandonnée
avant toute mesure pour cette raison.

Mesures A-B-A avec le même exécutable :

| Passage | Médiane | Secondes sous 20 | Secondes ≥ 6 000 dessins | µs par emplacement fait |
|---|---|---|---|---|
| U1, actifs | 22,2 | 40 | 10,9 images/s | 2,56 |
| U2, `=0` tous deux | 22,2 | 49 | 10,6 images/s | 2,85 |
| U3, actifs | 22,4 | 43 | 10,9 images/s | 2,62 |

Le gain est petit (environ 8 % de temps en moins pour faire les tables) mais il va dans le même
sens à chaque passage. Les rectangles blancs de l'iguane varient d'un passage à l'autre et se
voient aussi sans ces changements (T2).

**Essayé, sans gain : `VICTORY_DSTORAGE_IO=direct`** (lectures sans le cache de fichiers,
passage T2 : médiane 21,4, 58 secondes sous 20, contre 21,9 et 50 pour T1). Dans les plans
lourds, DirectStorage fait environ 3 400 lectures par seconde de 28 Ko en moyenne (93 Mo/s).
Sans cache, les lectures attendent le disque 4 fois plus longtemps et l'image ne va pas plus vite.
La ligne `dstorage: last` du journal (niveau info désormais) donne les lectures, leurs octets et
leur temps. (Les 100 ms par image que P13 donnait à `NtReadFile` étaient de l'attente du disque,
pas du processeur : voir la section suivante.)

## DirectStorage, la mémoire et le profileur (2026-12-03, nuit)

**Le profileur comptait l'attente des lectures comme du calcul.** Avec
`VICTORY_PROFILE_RUNNING=1`, un thread arrêté hors des attentes connues comptait pour tout le
temps écoulé depuis le dernier coup d'œil. Une lecture synchrone attend le disque *dans*
`NtReadFile`. Désormais, un thread arrêté juste après une instruction `syscall` ne compte que
pour les cycles qu'il a vraiment utilisés (`in_system_call`, `profile.rs`).

Avec cette correction (profil P15), DirectStorage coûte 88 ms de processeur par image, et non
plus 216 :
- décompression zlib : environ 58 ms, dont 7 ms à refaire les tables de Huffman de chaque bloc ;
- BCPack : environ 17 ms ;
- lecture : seulement 6 ms.

**Le jeu redemande beaucoup, mais de loin.** Avec `VICTORY_DSTORAGE_REPEATS=1` (coupé par
défaut), la ligne `dstorage: last` compte les requêtes compressées déjà vues. Dans les secondes
chargées, c'est 50 à 98 % des requêtes. Le plus souvent, elles reviennent après plus de 1 Go, et
souvent plus de 4 Go, d'autres données décompressées (passage R1). Un cache de ce qui a été
décompressé devrait donc faire plusieurs gigaoctets, et il ne reste que 0,8 à 2 Go de mémoire
réservable pendant le jeu. Écarté.

**libdeflate n'est que 1,21 fois plus rapide que zlib-rs** sur 30 000 vrais blocs du jeu, sur
un seul thread, avec des sorties identiques : 934 Mo/s contre 770 Mo/s. Les blocs viennent du
journal des requêtes, `VICTORY_DSTORAGE_LOG`, passage D1. Le gain serait d'environ 10 ms de
processeur par image : écarté, pas de nouvelle dépendance en C.

**La mémoire réservable manque, pas la mémoire physique.** Le journal le montre à chaque passage
(`host memory pressure`) : il reste 8,2 Go de mémoire physique libre, mais moins de 4 Go de
mémoire réservable. Le fichier d'échange est géré par Windows et fait 5 Go, donc la limite
totale est d'environ 37 Go. Sous ce seuil, la couche réduit le préchargement des textures et
garde moins de blocs libres en réserve. La ligne `dstorage: last` donne cette marge
(`headroom_mb`, la plus petite des deux mémoires) : elle descend à environ 750 Mo. Un fichier
d'échange plus grand lèverait cette limite sans prendre de mémoire physique. C'est un réglage de
Windows : à l'utilisateur de le faire.

## Le fichier d'échange agrandi, et le délestage chaque seconde (2026-12-03, nuit)

Avec un fichier d'échange fixe de 32 à 48 Go, la pression mémoire disparaît. La marge ne descend
plus sous 3,6 Go. **Mais le jeu est tombé à 16,5-17 de médiane** (passages M1, M2 et M6, 120 à
132 secondes sous 20). La machine n'y est pour rien : en forçant le mode pression
(`VICTORY_HOST_PRESSURE=1`, nouveau réglage de test), on retrouve 22,3 (M3).

Le mode pression change trois choses. Elles ont été essayées une à une, toutes sans pression :

| Passage | Ce qui change | Médiane | Sous 20 | Attente des vols par image |
|---|---|---|---|---|
| M2 | rien | 16,6 | 125 | 11,8 ms |
| M4 | préchargement plafonné à 64 Mo (`VICTORY_PREFETCH_MB`, nouveau) | 17,8 | 106 | 10,2 ms |
| M5 | réserve de blocs de 2 (`VICTORY_KEEP_FREED=0`) | 16,8 | 131 | 12,5 ms |
| M8 | délestage chaque seconde (`VICTORY_TRIM_SPARES=1`) | **22,3** | **43** | **0,6 ms** |
| M3 | pression forcée (les trois) | 22,3 | 41 | 0,7 ms |

**La cause : les tampons d'envoi partagés et les morceaux de mémoire gardés en réserve.** Sous
pression, `trim_spare_chunks` les rend chaque seconde. Hors pression, ils restent gardés, et les
soumissions refusent alors de faire leurs étapes sur la carte. La raison, désormais comptée dans
le journal (`submissions refused steps on the card`), est presque toujours *« a copy at its place
in a list writes what it reads »* : 1 232 refus en un passage (M6), 58 avec le délestage (M8).
Chaque refus fait attendre toutes les soumissions en vol, environ 40 ms, soit 0,3 fois par image.
`VICTORY_PLACED_ORDER=1`, la parade prévue pour ce cas, n'y change rien (M7 : 17,1 et 1 157 refus).

**Corrigé : le délestage a lieu chaque seconde même sans pression** (`VICTORY_TRIM_SPARES`, actif
par défaut ; `=0` le réserve aux moments de pression). C'est le fonctionnement de toutes les
mesures d'avant, puisque la machine était toujours en pression. Avec le nouvel exécutable et le
fichier d'échange de 32 Go, M9 donne **22,7 de médiane** et 42 secondes sous 20. L'image la plus
longue du 95ᵉ centile y est de 172 ms (environ 200 avant), sans aucune pression mémoire. Sans
pression, le préchargement des textures n'est plus plafonné à 64 Mo (ou 16 Mo) par image : les
textures arrivent plus tôt.

**Pourquoi (suite, même nuit).** Les deux réserves ont été délestées séparément :

| Passage | Délestage chaque seconde | Médiane | Sous 20 | Refus |
|---|---|---|---|---|
| M10 | tampons partagés seulement | 17,0 | 124 | 1 194 |
| M11 | morceaux de mémoire de rechange seulement | 21,8 | 47 | 39 |

C'est donc la réserve des morceaux de mémoire (`SPARE`) qui compte. Le détail des refus est
journalisé (`card steps refused:`, 40 au plus par passage). Il montre toujours le même motif dans
une seule liste :
- l'étape 3 est une copie placée qui écrit 560 octets (ou 208) à une adresse X de l'anneau de
  constantes, depuis une mémoire qu'un shader écrit ;
- l'étape 17 (ou 14) est un remplissage qui relit exactement X ;
- X est encore écrit par le vol de l'image précédente.

Quand les morceaux sont gardés, les listes ne s'arrêtent jamais pour en créer de nouveaux. Les
soumissions s'enchaînent alors sans laisser la file des vols se vider. Le délestage recrée chaque
seconde quelques morceaux, et ces petits arrêts laissent la file se vider.

Deux corrections, actives par défaut :
- **`VICTORY_PLACED_FORWARD`** : un remplissage qui ne lit que des octets qu'une copie placée plus
  tôt dans sa liste écrit lit la source de cette copie (`place::forwarded`). Rien ne doit écrire
  la zone ni la source entre les deux, et rien dans la liste ne doit avoir écrit la source avant
  la copie. C'est ce que le remplissage lisait de toute façon après l'attente de 40 ms : la
  mémoire du jeu en X recevait alors les octets de la source. Il y a 3 tests.
- **`VICTORY_CARD_RESULTS_MB`** : la zone des résultats de comparaison des copies sur la carte
  passe de 1 à 16 Mo. Elle ne repart du début que lorsqu'aucune soumission n'est en vol, et à
  moitié pleine, elle fait attendre tous les vols. Sans file vidée, 1 Mo se remplissait en
  environ deux images (7,9 ms par image d'attente, N1 ; 5,6 avec 16 Mo, N3).

Sans délestage, ces deux corrections ne suffisent pas. N1 (renvoi seul) donne 16,9 et N3 (les
deux) 18,6 : il reste des attentes « lists in the air », plus de 256 listes en vol, alors que la
carte est moins occupée (54 % contre 69 %).

**Ce dernier point est expliqué (2026-12-03, matin).** Un passage profilé sans délestage (P16) suit
le thread d'atterrissage à l'horloge. Il passe 46 ms par image dans `bury`, à détruire des
ressources : environ 20 ms à attendre un verrou du pilote NVIDIA, 16 ms à libérer des adresses
de la carte, 6 ms à libérer de la mémoire. C'est un cercle vicieux :
- beaucoup de listes en vol retiennent beaucoup de morceaux de mémoire ;
- les nouvelles listes en créent donc d'autres ;
- à leur retour, la réserve plafonnée à 128 Mo (`SPARE_MOST`, PC de 32 Go) déborde et les
  morceaux en trop sont détruits ;
- les destructions ralentissent l'atterrissage, et plus de listes restent en vol.

Le journal compte maintenant ces morceaux (`scratch chunks of lists per frame`), et un réglage de
test fixe le plafond de la réserve (`VICTORY_SPARE_MB`) :

| Passage | Réglages | Médiane | Sous 20 | Lourdes | Morceaux créés / détruits par image | Gardés |
|---|---|---|---|---|---|---|
| N7 | sans délestage, `VICTORY_BURY_ASIDE=1` | 19,5 | 81 | | | |
| N8 | par défaut (délestage) | 21,9 | 49 | 11,5 | 2,2 / 2,1 | 30 Mo |
| N9 | sans délestage, réserve de 1 Go, `BURY_ASIDE=1` | 22,3 | 41 | 11,6 | 0,1 / 0 | 295 Mo |

Avec une réserve assez grande, le mode sans délestage rattrape le mode par défaut, sans le
dépasser. Le délestage reste le défaut : même vitesse, 265 Mo de mémoire en moins.

## Plans lourds, profil P17 avec le profileur corrigé (2026-12-03, matin)

Les plans lourds tombent entre 113 et 123 s environ après le début d'un passage, avec 6 300 à
8 200 dessins par image. Le profil P17 couvre de 112 à 124 s (12,7 images/s dans cette fenêtre).
Le processus y prend 735 ms de processeur par image, soit 9,3 processeurs logiques occupés sur 16 :

| Threads | ms de processeur par image |
|---|---|
| ceux du jeu | 239 |
| traduction des listes (`victory-list`, 12) | 229 |
| DirectStorage | 132 |
| aides des rafraîchissements (`victory-wide`) | 41 |
| soumission (`victory-submit`) | 40 (79 ms d'horloge) |

- **Le goulot reste le thread de soumission.** La carte attend 31 à 42 ms par image pendant qu'il
  travaille. Il calcule environ 45 ms et attend 14 ms le verrou des gardes, pendant les
  rafraîchissements qu'il partage avec ses aides. Ce verrou a déjà été étudié sans gain : voir la
  section « Le verrou des gardes et la chaîne d'attente ».
- **Dans la traduction, les tables de descripteurs pèsent 146 ms sur 229.** Le coût est réparti
  entre plusieurs postes :
  - `readable` 44 ms ;
  - vues faites 28 ms ;
  - copies hôtes trouvées par adresse 16 ms ;
  - références des emplacements 16 ms.
- **La cause de fond : presque chaque dessin refait sa table.** Elle contient son tampon de
  constantes, dont l'adresse change à chaque dessin : 14 000 tables et 19 000 à 21 000 tampons de
  constantes par image. Les shaders traduits lisent ces constantes par un index compté depuis le
  début de la table (`emit/lower.rs`, `handle(..., (13, 0x1_0000))`). La table doit donc rester
  d'un tenant, tampon de constantes compris.
- **Le levier qui reste est un chantier.** Les shaders liraient les constantes d'une table
  ailleurs : un tampon de constantes de la racine, ou une lecture brute à une adresse donnée par
  dessin. Les tables ne tiendraient plus que des vues et se garderaient d'un dessin à l'autre. Il
  faut changer le traducteur, les signatures de racine et la liaison par dessin. Tous les shaders
  seraient traduits à nouveau, et le premier lancement recompilerait les pipelines.

## Les tampons de constantes des tables en racine (2026-12-03, après-midi)

Le chantier est fait, derrière le réglage `VICTORY_TABLE_ROOT_CBV=1`, coupé par défaut.

**Côté traducteur** (`victory-shader`) :
- Une lecture de tampon de constantes (`s_buffer_load` et lectures par voie) passe par un tampon
  de constantes de racine qui lui est propre, si trois conditions sont réunies :
  - le descripteur vient d'une table, à une position fixe (sans registre de décalage) ;
  - la liste des ressources utilisées y déclare un tampon de constantes qui commence là ;
  - le shader n'en a pas déjà 4 (chacun prend 2 des 64 mots de la signature de racine).
- Ce tampon est déclaré en `b<n>` dans l'espace 2 (`TABLE_CBV_SPACE`), avec
  `n = (paramètre << 12) | mot` (`table_cbv_register`).
- `HostShader::table_cbvs` donne ces entrées, et indique pour chacune si le shader la lit aussi par
  le tas (lecture brute, décalage dynamique, lecture par voie) : la table la garde alors aussi.
- Le cache des traductions enregistre le champ, et sa clé tient compte du réglage.
- Un test couvre les deux états du réglage.

**Côté hôte :**
- Chaque étage reçoit ses paramètres de racine (`Stage::table_cbvs`).
- Le plan des tables ne compte plus ces entrées : une table qui ne les tenait qu'à cause de cela
  n'est plus refaite, et le shader lit ses vues dans les emplacements du jeu.
- À chaque dessin, `State::table_constants` lit l'enregistrement de l'entrée et
  `HostList::root_constants` copie les constantes à la soumission :
  - dans un tampon partagé que la carte peut écrire, alignées sur 256 octets, avec 64 Kio libres
    derrière (un tampon de racine n'a pas de taille) ;
  - une fois par liste tant qu'elle n'écrit pas la mémoire du jeu ;
  - quand un vol en cours les écrit, une étape faite sur la carte les remplit à leur place
    (`FillTo::Buffer` a maintenant une position).
- Ce qui ne tient pas de tampon de constantes donne 64 Kio de zéros.
- Les vues lues dans les emplacements du jeu ont reçu le cache des tables fraîches
  (`VICTORY_DIRECT_ONCE`, actif par défaut) : sans lui, ces entrées passaient de 60 000 à
  100 000 par image, toutes retraitées à chaque dessin, et les plans lourds tombaient à 9,5
  images/s (W2).

**Mesures A-B-A**, même exécutable, après un passage de chauffe pour chaque traduction :

| Passage | Réglages | Médiane | Sous 20 | Lourdes | Tables (ms d'horloge par image) | Tables refaites |
|---|---|---|---|---|---|---|
| W3 | racines | 22,3 | 41 | 11,3 | 316 | 8 000 |
| W5 | ancien chemin | 21,7 | 51 | 12,0 | 330 | 14 000 |
| W6 | racines | 21,8 | 52 | 11,1 | 321 | 8 000 |

Les tables refaites sont divisées par deux. Celles qui restent dépassent la taille du tas de la
carte : ce n'est pas lié aux constantes. Leur temps baisse d'environ 5 %, le processeur reste
occupé à 62-63 %, et la vitesse ne bouge pas. Le rendu est le même. Le premier passage avec le
réglage actif a recompilé tous les pipelines : deux minutes à environ 3,5 images/s (W1). **Le
réglage reste donc coupé.** La traduction est alors identique à l'ancienne, et les pipelines déjà
compilés resservent.

A-B-A avec les réglages par défaut (délestage actif) et le même exécutable :

| Passage | Réglages | Médiane | Sous 20 | Secondes lourdes | Refus |
|---|---|---|---|---|---|
| N4 | renvoi + 16 Mo | 21,9 | 55 | 11,8 | 0 |
| N5 | sans renvoi, 1 Mo | 21,6 | 55 | 11,2 | 35 |
| N6 | renvoi + 16 Mo | 21,6 | 53 | 10,7 | 0 |

L'effet sur la vitesse est neutre, à la dérive de la machine près : M9 donnait 22,7 avec le même
fonctionnement que N5. Mais il n'y a plus aucun refus, soit environ 35 arrêts de 40 ms de moins
par passage. Les captures de l'iguane, à 120 s, n'ont presque plus les rectangles blancs
(N5 comme N6). C'est probablement l'effet de la fin de la pression mémoire : le préchargement des
textures n'est plus plafonné.

## La chaîne des plans lourds, revue (2026-12-03, soir)

Deux chronologies de diagnostic des plans lourds (`VICTORY_TIMELINE=114+119+124,10,…`), dans
les conditions actuelles (fichier d'échange agrandi, délestage, renvoi des copies placées).
Attention : `play-foxhound.ps1` ne recompile pas une version `diag` qui existe déjà. La première
(T4) a donc tourné sur celle du 2 décembre. La seconde (T5) a été recompilée exprès
(`cargo build --locked --profile diag -p victory --features diagnostics`).

Ce que montre T5 (images de 74 à 92 ms) :

- **La chaîne de chaque image est éparpillée.** Le thread de soumission en porte 13 à 21 ms par
  image, ses 4 aides de rafraîchissement 8 à 20 ms à eux tous, le relais 0 à 9 ms, la carte 3 à
  15 ms. Le reste se partage entre les threads du jeu, la traduction des listes et le streaming.
- **Ce qui laisse la carte sans travail varie d'une fenêtre à l'autre :** destructions sur le
  relais (6 ms), longs appels de liste (5 à 12 ms), streaming (1 à 6 ms). Seuls les
  rafraîchissements de copies reviennent partout (4,5 à 7 ms par image).
- **Sur le relais**, avant le signal au jeu : destructions (`bury`) 7 à 14 ms par image, avec des
  pointes à 79 ms, et recopie des textures d'océan (`texback`, une vingtaine par image) 8 à 11 ms.
  Des repères de chronologie les distinguent maintenant (`landing: burying`, `landing: textures
  read back`, `landing: tables let go`…). Hors version de diagnostic, ils ne coûtent rien.

Le verrou des gardes (`VICTORY_GUARD_HOLDS=1`, passage G4, fenêtre la plus lourde) est tenu
19,8 ms par image, et les threads l'attendent 184 ms au total :

- les fautes d'écriture du jeu (`on_write`) : 650 par image, 83,5 ms d'attente ;
- les questions des rafraîchissements (`guard_then`) : 40 ms d'attente pour 8,9 ms de prise ;
- les écritures de la couche dans la mémoire du jeu (`writing`, `kernel_writing` et sa fin),
  surtout celles de DirectStorage : environ 49 ms d'attente.

Deux réglages déjà existants ont été remesurés en A-B-A dans ces conditions :

| Passage | Réglages | Médiane | Sous 20 | Secondes lourdes |
|---|---|---|---|---|
| B1 | défauts | 22,2 | 39 | 11,6 |
| B2 | `VICTORY_BURY_ASIDE=1` | 21,8 | 47 | 12,0 |
| B3 | défauts | 22,3 | 49 | 11,6 |
| F1 | `VICTORY_FAULT_UNLOCKED=1` | 21,8 | 48 | 11,2 |
| F2 | défauts | 21,9 | 46 | 11,6 |
| F3 | `VICTORY_FAULT_UNLOCKED=1` | 21,5 | 50 | 11,1 |

Les destructions faites ailleurs libèrent bien le relais (« the rest » passe de 5-13 ms à 0),
mais les plans lourds ne gagnent que 0,4 image/s, dans le bruit. Les fautes sans verrou
suppriment l'attente des threads du jeu, et les plans lourds perdent plutôt 0,4. **Les deux
restent coupés.**

**Leçon :** ni le relais ni l'attente des threads du jeu sur le verrou ne fixent la cadence des
plans lourds. Avec la traduction des listes (tables en racine, même résultat), cela fait trois
travaux retirés de la chaîne sans effet visible. Un gain de moins de 5 % sur les plans lourds
(environ 6 secondes par passage) ne se voit de toute façon pas en A-B-A.

### Les gardes des copies posées d'avance (2026-12-04)

Dans le profil P17, le thread de soumission passait 23,5 ms par image dans sa part des
rafraîchissements, dont 14,4 ms endormi sur le verrou des gardes : environ 290 questions de
garde par image, chacune prenant le verrou, tenu 33 µs en moyenne et attendu 150 à 240 µs.

`VICTORY_GUARD_AHEAD=1` (coupé par défaut) les regroupe. Avant que les rafraîchissements d'une
soumission se répartissent sur les threads, le thread de soumission garde d'un coup toutes les
plages de vues des copies (`watch::guard_ahead`) :

- le verrou est pris une fois, puis rendu entre les suites protégées, comme dans `guard_then` ;
- ce qui a été trouvé écrit est noté au journal sous un seul numéro ;
- jusqu'à la fin des rafraîchissements, une question de garde dans une de ces plages est
  répondue par le journal, sans verrou.

Comme pour la question au noyau d'une soumission (`ask_once`), une écriture du jeu après ce
moment est vue par la question suivante. Le test `ranges_guarded_ahead_are_answered_from_the_journal`
le vérifie. Au passage, la vérification « tout est propre » de `guard_then` se fait mot à mot
(`Blocks::all`) et non plus bloc à bloc ; cela vaut pour les deux réglages.

| Passage | Réglages | Médiane | Sous 20 | Secondes lourdes |
|---|---|---|---|---|
| V1 | `VICTORY_GUARD_AHEAD=1` | 21,3 | 57 | 10,2 |
| V2 | défauts | 22,0 | 48 | 11,4 |
| V3 | `VICTORY_GUARD_AHEAD=1` | 21,9 | 48 | 11,2 |

(V1 compte en plus l'image de 4,2 s de l'entrée dans le monde, présente dans tous les passages
mais d'habitude avant la fenêtre mesurée ; V1 était aussi le premier passage après la
compilation.)

Dans les secondes lourdes, avec le réglage :

- les questions de toutes les threads tombent de 62-88 ms à 9-17 ms par image, les questions de
  garde de 300-360 à 50-90 ;
- le regroupement prend 7 à 9,5 ms par image, en 5 ou 6 fois ;
- la recopie de ce qui a été écrit, pour les mêmes 75-87 Mo, passe de 15-28 ms à 32-45 ms (somme
  des threads) : les 5 threads copient maintenant en même temps et se partagent le débit ;
- les rafraîchissements du thread de soumission restent à 24-31 ms, comme sans le réglage.

Le profil P18 (réglage actif) dit pourquoi :

- l'attente du thread de soumission sur le verrou tombe de 14,4 à 4,2 ms par image, mais son
  calcul monte de 44,8 à 53,5 ms ;
- le regroupement (`take_written`) coûte 11,9 ms par image, dont 10,1 ms dans `cover`, qui rend
  lecture seule les autres vues des mêmes pages physiques ;
- `VirtualProtect` y prend 6,9 ms, un appel par bloc et par vue.

C'est ce travail que le verrou sérialisait déjà entre les threads : il est le même quel que soit
le thread qui le fait. Le thread de soumission attend toujours 13 ms par image que le jeu et les
listes lui donnent du travail, et le processus consomme toujours 727 ms de processeur par image
(8,9 processeurs occupés en moyenne, sur 8 cœurs). **Le réglage reste coupé.**

Regrouper les `VirtualProtect` des autres vues en suites contiguës retirerait peut-être 5 ms de
ce travail, soit moins de 1 % du processeur d'une image lourde. **Leçon :** les plans lourds
sont limités par le processeur total ; seule une forte baisse de ce total, venant du jeu
(240 ms), des listes (190-230 ms) ou de DirectStorage (130-150 ms), pourrait les faire bouger.

### Les autres vues protégées en suites (2026-12-04)

`VICTORY_ALIAS_RUNS=1` (coupé par défaut) essaie ces 5 ms. Pendant une garde (`take_written`),
les autres vues à rendre lecture seule ne sont plus protégées bloc par bloc dans `cover`. Elles
sont mises de côté, puis `cover_many` les trie et `alias_run` protège chaque suite contiguë :

- un `VirtualQuery` vérifie d'abord que la zone est engagée et en lecture-écriture ou lecture
  seule ; un seul `VirtualProtect` couvre alors la suite, jusqu'à la fin de la zone ;
- un bloc seul, une zone d'un autre état ou un appel refusé repassent par l'ancien chemin
  (`alias_call`, un bloc à la fois) ;
- le verrou n'est rendu entre deux suites protégées qu'après 100 µs de prise (`HOLD_MOST`), et
  seulement après avoir protégé ce qui est en attente, pour laisser les suites s'allonger.

Réglage coupé, le chemin est exactement l'ancien. Deux tests : les tests des autres vues
rejoués avec le réglage, et `the_other_view_of_a_guarded_run_is_guarded_as_a_run`.

| Passage | Réglages | Médiane | Sous 20 | Secondes lourdes |
|---|---|---|---|---|
| C1 | `VICTORY_ALIAS_RUNS=1` + `VICTORY_GUARD_AHEAD=1` | 21,7 | 46 | 10,4 |
| C2 | défauts | 22,1 | 46 | 11,6 |
| C3 | `VICTORY_ALIAS_RUNS=1` + `VICTORY_GUARD_AHEAD=1` | 22,0 | 42 | 10,9 |

Dans les secondes lourdes, le regroupement des gardes prend toujours 8,4 et 8,8 ms par image
(8,3 à 9,2 sans les suites, V1 et V3). La raison se lit dans la ligne `askings of what was
written` : par image lourde, 134 à 148 blocs des autres vues tombent dans des suites, 613 à 638
restent seuls, et le nombre d'appels au système (869 à 915, `VirtualQuery` compris) dépasse
celui des blocs. Les pages écrites par le jeu sont éparses : il n'y a presque rien à regrouper.
**Le réglage reste coupé.**

Sur les quatre passages avec `VICTORY_GUARD_AHEAD=1` (V1, V3, C1, C3), les secondes lourdes sont
toutes en dessous des deux passages par défaut (10,2 à 11,2 contre 11,4 et 11,6). Chaque écart
reste dans le bruit d'environ 0,5, mais aucun gain n'est à espérer de ce côté.

## Le son qui saccade et les feuilles rouges de Palmetto (2026-12-04, nuit)

Partie du joueur du 2026-12-04 (journal `foxhound-20261204-005500.log`, génération d'images x2,
22 minutes dans le monde) : le son saccade, et après la mission du bateau, en arrivant à
Palmetto, la végétation montre des reflets rouges.

**Les textures.** De l'arrivée à Palmetto à la fin, la file des textures n'a presque jamais eu de
place : 5 690 à 6 000 Mo pesés contre une ligne de 5 688 Mo (80 % d'un budget de 7 110 Mo), 6 555
Mo de la carte utilisés, environ 29 000 emplacements retenus faute de place toutes les 5 s. Un
emplacement que le jeu réécrit avec une autre texture de même description (`Kin::Moved`, plus de
100 000 fois dans la partie) garde l'ancienne tant que la nouvelle n'est pas envoyée
(`VICTORY_KEEP_SHOWN=1`) : sans place, il la garde pour de bon, d'où des feuilles avec la texture
d'autre chose. Les 80 % viennent du lanceur quand la génération d'images est active dès le début :
ses 1,5 à 2 Go sont faits à sa première image générée, après les premières textures du monde.
Une fois faits, l'usage de la carte les compte déjà : le cinquième retenu l'est deux fois.

`VICTORY_TEXTURE_ROOM_PERCENT_FG` (88 par défaut, 0 : comme avant) : tant que la génération
d'images montre des images générées (`streamline::framegen_generating`), la part des textures
passe de la part réglée (80) à 88 %. Test `the_textures_share_grows_once_frame_generation_runs`.

**Le son.** Le décodeur XMA est un thread à nous (`victory XMA decoder`), à priorité normale : dans
les plans chargés, il attendait 10 à 40 ms entre deux passes (un bloc dure 2,7 ms) et les voix
se vidaient. `VICTORY_AUDIO_PRIORITY` (unset ou `1` : ce thread en temps critique ; `title` : en
plus, les threads du jeu qui envoient des commandes audio montent à « highest » ; `0` : comme
avant). Une ligne `sound in the last 10 s` (module `audio::timing`, `VICTORY_AUDIO_STATS=0` pour
la taire) donne : passes du décodeur et plus longue attente, prises du jeu qui trouvent l'anneau
moins que plein ou vide (`ran dry`), paquets Opus décodés et leur temps.

L'Opus du jeu (dialogues, musiques : 3 000 à 6 400 paquets par seconde) est décodé sur le thread
de mixage du jeu (priorité 15) qui envoie la commande, 1 à 2,6 s de calcul toutes les 10 s.
`VICTORY_APU_THREAD` (unset ou `1` : actif par défaut depuis le 2026-12-04 ; `0` : comme avant)
les décode sur un thread à nous, comme le coprocesseur de la console ; le jeu n'a jamais
demandé un résultat pas encore fait (0 sur tout A3). Test
`decodes_opus_on_a_thread_of_ours_as_the_title_drives_it`. Le tampon de chaque paquet (46 Ko) est
gardé par thread au lieu d'être alloué et mis à zéro à chaque fois.

Mesures avec génération d'images (essai.ps1 sans `-NoFG`, DLSS performance) :

| Passage | Son | Textures | Médiane | Sous 20 | Lourdes | Carte pleine | Décodeur : plus longue attente | Voix vidées |
|---|---|---|---|---|---|---|---|---|
| A2 | avant | 80 % | 21,4 | 57 | 11,5 | 12/40 | 10 à 40 ms | 19 |
| A4 | priorité + Opus à part | 80 % | 21,0 | 59 | 11,9 | 13/40 | < 5 ms | 4 |
| A1 | priorité | 88 % | 20,4 | 67 | 11,1 | 6/39 | < 5 ms | 5 |
| A3 | priorité + Opus à part | 88 % | 20,4 | 69 | 11,1 | 6/40 | < 5 ms | 5 |
| A5 | défaut (priorité + Opus à part) | 88 % | 20,3 | 65 | 10,8 | 8/40 | < 5 ms | 7 |

- La priorité du décodeur supprime ses attentes (plus aucune de plus de 10 ms). Elle reste active.
- L'Opus à part ne change ni la cadence du mixage du jeu (ses pauses de 35 à 60 ms entre deux
  prises sont les mêmes dans tous les passages, et les anneaux restent pleins) ni la fluidité.
  D'abord coupé, il est actif par défaut depuis que le joueur l'a demandé, contre les
  saccades du son : il retire ce calcul du thread de mixage du jeu sans rien coûter (passage A5 ci-dessous).
- La part de 88 % divise par deux les relevés « carte pleine » sur ce parcours, pour 0,5 à 1 image
  par seconde de moins (plus de textures envoyées). Avec 88 %, l'usage de la carte monte à 7 019
  Mo pour un budget de 7 084 : l'espace libre des blocs de textures (jusqu'à 1,2 Go) y est compté.
  Elle reste active : le joueur veut toutes ses textures. Sans génération d'images, la part est
  de 86 % (prête mais coupée) ou 90 % (pas prête).

Observé aussi : aucune sauvegarde de partie n'a été écrite pendant ces 22 minutes (`SARC0015`
date du 2026-11-30 ; seuls les réglages, à 02:13).

## Vers 30 images par seconde : quel thread fixe la cadence (2026-12-08 et 09, nuit)

Sur la partie du joueur (Series S, DLSS Performance, sans génération d'images, 150 s par passage,
`%LOCALAPPDATA%\victory\tools\file-essais-v2.ps1`), les passages sont comparés **à nombre de dessins
égal** (`par-dessins.ps1`) : d'un passage à l'autre, le même parcours donne 5 400 ou 8 000 dessins par
image, et la médiane seule trompe.

**La carte n'est pas le mur.** Relevé à côté d'un passage (`tools\echantillon-carte.ps1`, nvidia-smi et
compteurs Windows par moteur) : le moteur 3D est « occupé » 90 % du temps, mais la carte ne tire que
55 W sur 160, et la ligne `the card's clock` la montre sans rien de chez nous 26 ms par image, derrière
le thread de soumission. Elle attend surtout nos signaux.

**Test causal (`VICTORY_SLOW`, [slow.rs](crates/victory-gpu/src/slow.rs)).** Trois travaux retirés du
thread de soumission en décembre n'avaient rien fait gagner. Plutôt que d'en retirer, on en ajoute :
un type de thread tourne à vide un temps donné, et l'on regarde ce que l'image perd.

| Passage | Ralenti | Image à dessins égaux |
|---|---|---|
| X2 | thread de soumission, +8 ms par image | +3 à +8 ms |
| X3, Y3 | thread du jeu qui présente, +8 ms | rien (+0,9 puis −0,6 image/s : bruit) |
| X4 | relais (retour de ce qu'écrivent les shaders), +8 ms | −0,2 image/s |
| Z3 | threads de traduction, 300 µs par liste (≈ 5,6 ms par thread) | −0,5 image/s |

C'est le thread de soumission qui fixe la cadence ; le jeu et le relais ont de la marge.

**Gardé (actif par défaut dans `play-foxhound.ps1`) :**
- Jonctions élargies : `VICTORY_JOIN_PARTS=32`, `VICTORY_JOIN_LISTS=256` (avant 8 et 48). Moins de
  passes de rafraîchissement par image (43 → 34-37), préparation de 52 à 40-45 ms.
- `VICTORY_LAND_ASIDE=1` (nouveau) : après chaque envoi, les listes que la carte a finies sont remises
  à zéro par le thread d'aide (`late_helper`) et non plus par le thread de soumission (« after the
  sending » : 3 → 0,2 ms par image).

| Passage | Réglages | Image/s à 5 000-5 999 dessins |
|---|---|---|
| Y1, Z1, Z4, A4 | base | 18,3 ; 18,2 ; 17,8 ; 18,2 |
| Y2, A1, A5 | jonctions 32 / 256 | 19,6 ; 19,2 ; 18,9 |
| A2, A6 | jonctions + listes rendues à part | 19,5 ; 19,5 |
| A3 | jonctions 64 / 1 024 | 19,2 (rien de plus) |
| Z2, Z5 | 8 aides de rafraîchissement au lieu de 4 | 17,8 ; 16,8 (plus lent) |

Soit environ +1,3 image/s (+7 %) sur ce parcours. Les 30 images/s restent loin : il faudrait encore
environ 18 ms de moins par image sur ce thread. Le plus gros poste restant est le rafraîchissement des
copies (16 à 19 ms), dont près de la moitié du temps des morceaux est fait de 160 questions aux gardes
par image (173 µs chacune, surtout l'attente de leur verrou), contre 1,6 ms pour 517 questions au
noyau (`GetWriteWatch`).

**Séries C à L (2026-12-09), avec ces réglages (base 19,5-20,0 image/s, 5 300-5 500 dessins) :**

| Piste | Mesure | Effet sur l'image |
|---|---|---|
| Verrou des gardes (`FAULT_UNLOCKED`, `GUARD_SPIN=30`) | temps des gardes 25-28 → 19 ms | aucun (19,7-20,0) |
| Travail réel de la carte (diag, `VICTORY_CARD_SPANS=1`) | ≈ 35 ms par image : indirects 20, dispatchs 10, maillages 2,5, dessins 1,4 (diag `VICTORY_GPU_TIMING=1` avec `VICTORY_D3D12_DRED=1`) ; aucune passe lourde seule | – |
| Barrières du jeu (`VICTORY_BARRIER_TEST`, nouveau `VICTORY_BARRIER_SKIP_UNSYNCED=1`) | ≈ 2 ms de carte en tout | 19,0 contre 19,9 : rien |
| Fusion des indirects | le jeu change ses liaisons entre presque chaque exécution | impossible |
| Bus PCIe (`nvidia-smi dmon`) | la carte lit 5,3-5,6 Go/s dans la mémoire du PC (pointes 10), ≈ 280 Mo par image | – |
| Fenêtres de mémoire du jeu sur la carte (`VICTORY_CARD_WINDOWS_MB=640/1024`, `VICTORY_WINDOWS_BAR_MB=640`) | bus 5,3 → 3,3 Go/s | 20,0-20,1 contre 19,8 : rien, et la carte pleine pour les textures 30 fois sur 38 à 1 024 |
| Fenêtres lues en place (`VICTORY_INPLACE=1`) | 75 fenêtres sur 718 (356 Mo) s'ouvrent ; 502 (2 Go) sont dans la réserve de pages du jeu, faite `SEC_RESERVE`, que Windows refuse d'ouvrir | 19,5 contre 19,5 : rien |

Le bus n'est donc pas ce qui fixe la cadence (moins de trafic, même image), et la carte n'est pas
pleine (59 W). `victory replay` de capture-1 fait tomber le périphérique (0x887A0006) avec toutes
les options.

Ce qui reste sur le thread de soumission (44 ms par image) : rafraîchir les copies 16,5 ms, dont, tous
threads confondus, 762 questions (`GetWriteWatch` et gardes) 22 ms, soit 29 µs chacune, et 45 Mo
recopiés en 14 ms (≈ 3 Go/s). Ces deux postes sont des appels du noyau sur la mémoire et des copies :
ceux que l'intégrité de la mémoire (HVCI, active sur ce PC) et la mémoire vive à 2 133 MHz (barrettes
prévues pour 2 666 en XMP) ralentissent. Ce sont des réglages du système, à faire par le joueur.

**Séries M à S (2026-12-09), mémoire vive passée à 3 200 MHz par le joueur :**

| Piste | Mesure | Effet sur l'image |
|---|---|---|
| Mémoire vive 2 133 → 3 200 MHz | image 50 → 42 ms, préparation ≈ 31 ms | 19,7 → 23,8-23,9 |
| HVCI (mesuré à part, HVCI active) | `VirtualProtect` de 64 Kio ≈ 1 µs, `GetWriteWatch` sur 4 Mio ≈ 5,5 µs, `memcpy` 14,3 Gio/s | ce n'est pas le frein : rien à demander au joueur |
| Carte (`nvidia-smi dmon`) | du travail en file ≈ 88-90 % de l'image, 65 W, SM 96 %, contrôleur mémoire 15 % | la carte attend des réponses plus qu'elle ne calcule |
| Fenêtres du jeu sur la carte (série N) | +0,5 image/s | textures manquantes : refusé |
| Écritures du jeu à côté des gardes (`VICTORY_STORE_BESIDE=1`, `VICTORY_COPY_BESIDE=1`) | questions aux gardes 163 → 81 par image | 23,7-23,9 → 24,9-25,2 |
| Endroits du code qui écrivent ce qui est déjà là (`VICTORY_WRITE_SITES`, 24 endroits) | appris une fois dans un fichier, regardent d'abord au chargement | 24,6 → 24,8-25,5 |
| `VICTORY_OWN_CORE`, `VICTORY_THIN_THREADS=8`, `VICTORY_BARRIER_SKIP_UNSYNCED=1` | – | rien |

Images comparées (version diag, `VICTORY_CAPTURE_WORLD=1`, même plan de la scène d'ouverture) sans et
avec les écritures à côté : la même image. Ces trois réglages sont maintenant ceux du lanceur
(`scripts/play-foxhound.ps1`, fichier `%LOCALAPPDATA%\victory\write-sites.txt`).

Avec ces réglages la préparation ne prend plus que 29-30 ms : c'est la carte (≈ 36 ms de travail par
image, 90 % du temps) qui fixe la cadence (24,5-25,6 image/s). Séries S à V, côté carte :

| Piste | Mesure | Effet |
|---|---|---|
| DLSS ultra performance (mesure seule, 1/3 au lieu de 1/2) | travail de la carte 36 → 33,4 ms | 25,5 → 25,8 : ≈ 31 ms ne dépendent pas de la définition |
| Envoi des octets des soumissions dans la mémoire de la carte (`VICTORY_SEND_BAR=1`) | – | 24,5 et 24,9 contre 24,9-25,6 : rien |
| 6 threads d'aide aux rafraîchissements (`VICTORY_WIDE_THREADS=6`) | – | 24,6 : rien |
| Shaders lisant 4 mots d'un appel (`VICTORY_SHADER_OPT=127`) | – | 23,3-23,6 : plus lent |
| Banc `bare_command_cost` sur la 4060 Ti (`cargo test -p victory-gpu --release --lib -- --ignored bare_command_cost --nocapture`) | un dessin 0,02 µs, indirect ou non, joint ou non ; une table ou une vue changée 0,02 µs ; listes envoyées ensemble 0 µs ; une liste par appel ≈ 21 µs ; un calcul entre deux dessins 4,5 µs | fusionner les indirects ne gagnerait rien |
| Ce que le jeu change entre deux indirects (nouvelle ligne) | une table ≈ 3 400 fois par image, une vue racine ≈ 2 700 | fusion impossible de toute façon |
| Passages dessin ↔ calcul dans les listes (nouvelle ligne) | ≈ 140 du jeu et ≈ 35 des nôtres par image | ≈ 0,8 ms de carte |
| Lots d'indirects gardés ouverts après un dessin qui écrit (`VICTORY_BATCH_STORING_DRAWS=1`, nouveau) | lots 203 → 186 par image | 25,8 contre 25,5-26,0 : rien |
| Filtrage anisotrope 8× au lieu de 16×, estimation de la lumière coupée (mesures) | – | 25,8 et 26,1 : rien à gagner, on les garde |
| Relevé de la carte (`nvidia-smi`) | P0, 2 850 / 9 001 MHz, PCIe 4.0 ×8, 98-100 % occupée, 66-69 W | fréquences et lien normaux |
| Banc `mesh_command_cost` (nouveau, `indirect/mesh_cost.rs`) | une exécution indirecte mesh de 5 groupes : 0,03 µs, sous notre forme (maxima déclarés, primitives éliminées) comme sous la sienne, lectures dans la mémoire du PC ou de la carte | la forme des mesh shaders n'est pas un frein |
| **Sans aucun dessin mesh** (`VICTORY_MESH_TEST=skip`, mesure : 5 451 → 936 dessins) | carte occupée 91 → 69 % | **25,5 : la même cadence** |

Ce dernier essai tranche : le travail de dessin de la carte n'est pas ce qui fixe la cadence. Notre
thread de soumission (`VICTORY_ASYNC_SUBMIT`) travaille ≈ 36,5 ms par image de ≈ 39,5 ms dans tous les
essais, 11 à 13 soumissions du jeu attendent derrière lui, et le jeu l'attend 3 à 4 ms à chaque
présentation : c'est lui la limite.

Le plan à deux files (`VICTORY_ASYNC_QUEUE=plan`) : sur 10 soumissions de calcul du jeu par image,
1,5 seulement pourraient partir sans attendre la file de dessin ; les autres attendent des copies dans
la carte (5,7) ou un état de texture changé d'abord (5,7). Une vraie file de calcul ne rendrait donc
presque rien en l'état.

**Séries Z à AE (2026-12-09, après-midi) : le thread de soumission et ce qu'il attend.**

| Piste | Mesure | Effet sur l'image |
|---|---|---|
| 4 / 6 / 8 traducteurs de listes (`VICTORY_THIN_THREADS`) | les mêmes ≈ 43 000 appels par image en 170 / 225 / 335 ms cumulées : ils se gênent entre eux | 22,8 avec 4 (listes en retard), le reste égal |
| Une vue tenue une fois par liste (`VICTORY_LIST_KEEPS=1` avec `VICTORY_SLOT_HOLDS=0`, nouveau) | – | rien |
| Le dernier cœur pour le thread de soumission seul (`VICTORY_SUBMIT_CORE=1`, nouveau) | – | +0,5 au plus : bruit |
| Traducteurs au rang des aides (`VICTORY_HELPER_PRIORITY=1`) | traduction 318 → 206 ms cumulées | 24,5 : rien, le thread de soumission reste à ≈ 35 ms |
| Aides au rang normal (`VICTORY_HELPER_PRIORITY=0`), `VICTORY_ASK_EARLY=2` | – | 24,3 ; rien |

Le thread de soumission travaille ≈ 35 ms d'une image de ≈ 39 ms (série AD) : question au noyau
(`GetWriteWatch`) 4,3 ms, étapes des listes 17,3 ms (dont rafraîchissements devant 8-9 ms, répartis
sur 4 aides : 11,3 ms d'horloge pour 27,5 ms de morceaux ; 75 « preludes » enregistrés 2,8 ms, dont
1,3 ms de remises à zéro), copies dans la mémoire de la carte 5,0 ms, envoi 1,8 ms.

La chronologie diag AC6 (`VICTORY_TIMELINE`, fichiers `timeline-AC6.75` et `.110`) montre deux choses :

- des arrêts de 15 à 22 ms de 4-5 traducteurs à la fois, quand un autre thread remet une liste à zéro
  (22-24 ms) ou libère des objets (« burying », jusqu'à 15,5 ms) : une nouvelle ligne du journal,
  « letting go of host objects », chronomètre maintenant ces libérations ;
- **le verrou des gardes** (`watch::guards`) : les threads du jeu passent ≈ 110 ms par image (cumulées)
  dans notre gestionnaire de fautes d'écriture (≈ 780 fautes par image), dont 90 % à attendre ce
  verrou ; le thread de soumission l'attend 3 à 7 ms par image, et ses aides de rafraîchissement 6 à
  7 ms de plus. `VICTORY_FAULT_UNLOCKED=1` (fautes sans ce verrou), neutre quand la cadence se jouait
  ailleurs, est donc à mesurer de nouveau.

**Séries AE à AH : un cœur à lui pour le thread de soumission.**

| Essais | Réglages | Image/s |
|---|---|---|
| AE1, AE5, AF1, AF6 (+ AD1, AD5) | base | 24,5 ; 25,8 ; 25,6 ; 23,7 (25,6 ; 25,5) : moyenne 25,1 |
| AE4, AF2, AF7, AH1, AH7 | `VICTORY_HELPER_PRIORITY=1` + `VICTORY_OWN_CORE=1` | **27,0 ; 26,4 ; 26,6 ; 26,3 ; 26,6** |
| AE2, AE6 | `HELPER_PRIORITY=1` + `SUBMIT_CORE=1` | 25,5 ; 26,1 |
| AE3 | idem + `VICTORY_BURY_ASIDE=1` | 25,7 |
| AF3 | + `VICTORY_PRELUDE_AHEAD=1` (nouveau : 1,1 ms de moins sur le thread de soumission) | 26,4 |
| AF4 | + `VICTORY_FAULT_UNLOCKED=1` | 26,2 |
| AF5 | + les deux | 26,5 |
| AH2, AH6 | + une aide sur l'autre moitié du cœur gardé (`VICTORY_WIDE_BESIDE=1`, nouveau) | 25,5 ; 25,7 : plus lent |
| AH3 | `OWN_CORE=2` (le relais aussi) | 26,1 |
| AH4 | + `VICTORY_ASK_EARLY=2` | 24,8 : plus lent |
| AH5 | + `VICTORY_WIDE_SPIN=30` | 26,5 |

`OWN_CORE=1` garde le dernier cœur physique (ses deux processeurs logiques) au seul thread de
soumission ; tout le reste du processus, jeu compris, tourne sur les 7 autres. Avec les traducteurs et
les aides à sa priorité, c'est **+1,5 image/s** en cinq essais : ces deux réglages sont maintenant ceux
du lanceur (`scripts/play-foxhound.ps1`). Une aide placée sur l'autre moitié de ce cœur y arrive bien
plus vite (8 µs au lieu de 22) mais ralentit le thread de soumission : il lui faut le cœur seul.

Le verrou des gardes mesuré (`VICTORY_GUARD_HOLDS=1`, série AG) n'est tenu que 6 à 8 ms par image en
tout ; les fautes du jeu l'attendent 38 ms (cumulées), les rafraîchissements 4 à 5 ms. Le thread de
soumission le prenait 16 800 fois par image pour savoir si un remplissage lit de la mémoire que les
shaders ont écrite : il regarde maintenant d'abord, sans verrou, si un shader a écrit ces pages
récemment.

**Séries AI à AK (2026-12-09, fin d'après-midi).**

- **AI, nouvelle base** (priorité et cœur gardé par défaut) : 26,3 images/s ; le premier passage,
  à 23,9, était à froid. 6 ou 7 traducteurs au lieu des 12 de `pc-settings.txt` donnent 26,2 à 27,0,
  et `PRELUDE_AHEAD` 26,8. Tout cela reste dans le bruit : le plateau est vers 26,5.
- **Depuis 16 h 33, la scène varie d'un passage à l'autre**, de 5 300 à 8 500 dessins par image,
  avec des arrêts de 3,7 s. Les comparaisons se font donc par tranches de dessins
  (`par-dessins.ps1`).
- **AJ, la charge de la carte** (diagnostic) : DLSS ultra performance et le modèle E ne gagnent
  rien de net à dessins égaux. À 5 000-5 999 dessins, la base fait 25,4, l'ultra performance 21,6
  et 24,2, le modèle E 23,8.
- **AK, `VICTORY_SEND_STAGED=1`** (nouveau). Les envois de la couche (20 à 28 Mo par image) passent
  d'abord par une file de copie, vers un tampon dans la mémoire de la carte. La file de dessin
  attend la barrière, puis copie dans sa propre mémoire. Le réglage marche (11 à 13 soumissions par
  image), mais n'apporte rien : 24,1 et 24,7 contre 25,4 à 5 000-5 999 dessins. Il coûte aussi 1 ms
  de plus au thread de soumission. **Il reste coupé.**
- **Ce qu'on en retient : la carte n'est pas la limite.** La chronologie AC6 lui donne pourtant
  26 ms de travail sur une image de 32 ms, et la place sur le chemin du `Present`.
- **AL** (scène normale, environ 5 400 dessins) :
  - base : 26,3 et 25,9 ;
  - `BURY_ASIDE=1` : 26,5 et 26,4 (+0,3, qui se répète, mais dans le bruit) ;
  - `TABLE_ROOT_CBV=1` : 23,6 et 24,8, alors que 200 à 550 pipelines étaient encore en compilation.
    Les tables refaites passent de 94 à 50 ms, mais le temps des traducteurs bouge à peine et le
    thread de soumission prend +1,3 ms. Pas retenu.
- **AM, décompte des ressources libérées** (`VICTORY_BURY_COUNT=1`, nouveau) : les 72 600
  références par image ne portent que sur **3 500 ressources distinctes**. Une seule en fait
  18 900, et les 16 premières 33 500. Les prises et libérations de références se disputent donc les
  mêmes compteurs entre les threads. Les ramener à une par ressource distincte demanderait de
  changer la garantie de durée de vie des emplacements, pour un gain estimé de 10 à 15 ms de
  processeur chez les traducteurs. Cela ne change pas le chemin critique : mis de côté.
- **AM, chronologie avec les réglages actuels** (`timeline-AM2.75.txt`, `timeline-AM2.110.txt`).
  - À 75 s, la chaîne commence par « réveillé, pas encore en marche » (8,3 ms par image).
  - Une faute d'écriture du jeu y reste 8,5 ms d'un coup.
  - À 110 s, c'est la carte (18 ms), puis le code du jeu.
  - Les fautes d'écriture du jeu y coûtent 61 ms de processeur par image (cumulées, 222 fautes),
    dont 34 à 37 ms d'attente du verrou des gardes. Les essais déjà faits (`FAULT_UNLOCKED`,
    `GUARD_SPIN`) montrent que ce verrou ne règle pas la cadence.
  - Le décodage Opus prend 20 à 30 % d'un cœur (2 à 3 s par 10 s), sans être un frein.
- **AN, moins de threads d'aide** (traducteurs, « under », atterrissage) :

  | Réglage | Images/s (5 000-5 999 dessins) |
  |---|---|
  | base (12 / 8 / 6) | 24,7 ; 26,3 |
  | 6 / 4 / 4 | 26,1 ; 25,4 |
  | 8 / 4 / 3 | 26,2 ; 26,4 |

  Tout reste dans le bruit, et la base varie à elle seule de 1,6 image/s : la taille de ces groupes
  ne compte pas.
- **Ce qui borne toujours : le thread de soumission**, environ 33 ms de travail sur une image de
  37,7 ms. Le détail par image :
  - suivi des écritures : 3,7 ms ;
  - octets du jeu sous les écritures en vol : 2,6 ms ;
  - étapes des listes : 16 ms, dont 8 de rafraîchissements en tête, 3,3 d'étapes et 2,4 de
    préludes ;
  - copies dans la mémoire de la carte : 5,8 ms, dont 2,7 d'envois propres, 1,9 de leur liste et
    0,7 de comparaison ;
  - envoi : 1,5 ms ;
  - attente des registres des tas : 1,2 à 1,8 ms.

  Une image compte environ 42 soumissions, mais seulement 17,5 préparations : 24,5 soumissions sont
  jointes à la précédente. Une nouvelle ligne du journal (série AO) dit pourquoi une soumission n'en
  prend pas davantage avec elle.
- **AO** : `PRELUDE_AHEAD=1` + `BURY_ASIDE=1` donnent 26,5 et 25,4, contre une base à 26,2 et 25,8.
  Rien de net. La nouvelle ligne (« why a submission took no more along ») compte, par image,
  pourquoi une soumission n'en prend pas d'autres :
  - rien derrière elle sur sa file : 9 fois ;
  - une valeur mémoire pas encore atteinte : 4 à 5 fois ;
  - une copie ou une étape à faire par le processeur : 2,7 fois ;
  - une présentation : 1 fois ;
  - des listes encore en traduction : 0,5 à 0,9 fois.

  Les plafonds de `JOIN_PARTS` et `JOIN_LISTS` ne sont jamais atteints.
- **`VICTORY_JOIN_QUEUES=1`** (nouveau, coupé par défaut ; série AP) : quand sa file n'a rien
  derrière elle, une soumission prend avec elle l'entrée la plus ancienne de la ligne, sur une autre
  file du jeu. Toutes les files vont de toute façon à l'unique file de l'hôte, dans l'ordre de la
  ligne. Une attente d'une autre file n'est prise que si sa barrière est atteinte, ou signalée par
  ce qui a été pris avant elle. Ce qu'on donne ensuite à ces files reste derrière l'envoi groupé
  (`State::along`). Sinon, un signal passerait avant les soumissions déjà prises.
- **AP** (trois paires alternées) :

  | | Base | `JOIN_QUEUES=1` |
  |---|---|---|
  | Images/s (5 000-5 999 dessins) | 26,0 ; 26,7 ; 26,0 | 26,2 ; 26,4 ; 26,7 |
  | Soumissions jointes à la précédente | 24,5 | 30,3 |
  | Préparations par image | 17,5 | 11,7 |
  | Travail du thread de soumission | 35,2 ms | 33,9 ms |

  Le thread de soumission gagne 1,3 ms à chaque passage, mais les images/s restent dans le bruit
  (+0,2). Ce thread attend maintenant environ 3,5 ms par image, en partie sur des valeurs mémoire
  que personne n'a encore écrites (4 à 5 par image).
- **AQ** : `JOIN_QUEUES=1` donne 27,0 et 27,1, contre une base à 24,6 et 25,4. Sur les cinq paires
  d'AP et AQ :

  | | Base | `JOIN_QUEUES=1` |
  |---|---|---|
  | Images/s | 25,7 | 26,7 |
  | Travail du thread de soumission | 35,7 ms | 33,6 ms |

  **C'est maintenant un réglage par défaut du lanceur** (`scripts/play-foxhound.ps1`).
- **Profil AQ1** (avec `JOIN_QUEUES`) : le thread de soumission calcule 29,2 ms par image, sans
  fonction qui domine. Les plus lourdes :
  - `GetWriteWatch` : 2,9 ms. Son coût suit les pages trouvées écrites et remises à zéro (environ
    2 600 par image), pas la taille des plages.
  - les copies : 2,3 ms ;
  - l'envoi au pilote : environ 2 ms.

  En temps d'horloge, ce thread attend 8,3 ms, dont :
  - 1,45 ms les aides des rafraîchissements ;
  - 1,1 ms un verrou de lecture de la mémoire du jeu, pris par le remplissage des **plans vidéo**
    (1,6 ms d'horloge en tout) ;
  - 0,9 ms qu'il y ait du travail dans la ligne ;
  - 0,7 ms les registres des tas.
- **`VICTORY_PLANE_BESIDE=1`** (nouveau, coupé par défaut ; série AR) : les plans vidéo écrits par
  le processeur sont remplis sur un thread à eux (`victory-planes`). Le thread de soumission les
  attend avant une étape qui écrit la mémoire du jeu (copie, copie à sa place, étape qui peut
  l'écrire) et avant d'envoyer les listes.
  - **Résultat AR : rien de mesurable, l'option reste coupée.**
  - Hors profileur, les trois plans par image ne coûtent que 0,3 à 0,5 ms, et le thread de
    soumission les attend encore 0,03 à 0,26 ms.
  - Images/s : base 26,6 / 26,6 / 24,9 ; plans à côté 26,8 / 25,0 ; avec `PRELUDE_AHEAD` en plus
    26,9. AR5 ne compte pas : une autre scène, avec 9 000 dessins.
- **`VICTORY_JOIN_QUEUES=2`** (série AS) : comme 1, mais une file arrêtée ne coupe plus le
  regroupement des autres files. Une file est arrêtée par une attente non tenue (valeur mémoire ou
  barrière) ou par des listes encore en traduction. On continue de prendre la tête la plus ancienne
  des autres files, comme la ligne le ferait de toute façon (`Lane::step` choisit déjà la plus
  ancienne tête de file prête).
  - **Résultat AS : rejeté.** Le thread de soumission travaille 1,5 ms de plus par image (35,6 à
    36,4 ms contre 33,5 à 34,8). Images/s : 25,5 / 25,9 / 26,2 / 26,1, contre 26,8 / 26,8 / 26,1 /
    25,8 pour la base. Le réglage par défaut reste 1.
- **Série AT** : `VICTORY_ASK_EARLY=2` et `=1`, une option qui existait déjà. Entre deux
  soumissions, un thread demande à Windows les pages écrites des zones chaudes, pour qu'une partie
  de la remise à zéro (2,9 ms par image) quitte le thread de soumission.
  - **Résultat AT : rien, comme dans les séries AC/AD et AH.** Images/s : 26,3 / 26,6 (`=2`) et
    26,2 (`=1`), contre 25,9 à 26,5 pour la base. AT8 a tourné dans une autre scène et ne compte
    pas.
- **Ce que coûtent les rafraîchissements** (journal d'AS3, base) :
  - 1 003 plages mises à jour par image coûtent 13,9 ms, tous threads confondus, pour 32,5 MB
    copiés ;
  - 5 850 plages sans rien de neuf coûtent 3,9 ms ;
  - 284 textures coûtent 4,4 ms.

  Le thread de soumission passe 13,1 ms dans les appels répartis, dont 9,4 à faire lui-même des
  morceaux. Le reste est surtout l'attente des derniers morceaux des aides.
- **`VICTORY_WIDE_LONGEST=1`** (nouveau, coupé par défaut ; série AU) : les plages de
  rafraîchissement d'une soumission partent dans l'ordre du temps que leur morceau a pris la fois
  d'avant, la plus longue d'abord. Aucun long morceau ne devrait plus commencer quand les autres
  sont finis. Le journal donne aussi, nouveau, la somme du plus long morceau de chaque appel et
  l'attente de l'appelant une fois qu'il ne trouve plus de morceau.
  - **Résultat AU : rejeté.** Toute la série a tourné dans une scène plus lourde (7 000 à 8 600
    dessins, 19 à 21 images/s). Paire par paire, le réglage ne gagne rien : 20,9 / 19,0 / 17,2 /
    18,4 contre 20,1 / 20,5 / 18,7 / 19,0.
  - La nouvelle mesure explique pourquoi : **le plus long morceau de chaque appel fait à lui seul
    12 à 15 ms des 20 à 25 ms passées dans les appels**. Réordonner n'y change rien.
  - Ces longs morceaux sont les interrogations des gardes. Dans la scène lourde, il y en a 214 à
    231 par image, pour 36 à 46 ms au total, contre 64 à 71 (8,4 ms) dans la scène légère.
- **La scène lourde vidange la file de la carte.** Il y a 0,7 à 0,8 vidange par image, d'environ
  20 ms chacune : le thread de soumission attend la carte 13 à 16 ms par image. Dans la scène
  légère, il n'y en a aucune.
  - Le motif est « title memory read », mais pas par une copie, un remplissage ou une texture. Il
    vient donc du chemin des copies posées sur la carte : une étape plus loin dans la même
    soumission relit sur le processeur ce qu'une de ces copies écrit (`place::read_by`).
  - Le fil de relais y travaille 48 ms par image, contre 23,6 dans la scène légère. La carte
    n'est occupée qu'à environ 65 %.
  - La série AV (version de diagnostic) cherche quelle étape relit (lignes `waited for flights`).
- **Réponse d'AV et AW** : c'est un remplissage de mémoire d'envoi (0xd0 octets à 0x98fc5fea0).
  Il lit la destination d'une copie posée dont la source (0x98fc7f360+0xa00) est écrite par des
  shaders encore en cours.
  - `VICTORY_PLACED_ORDER=1` (nouveau, coupé) ne compte que les lectures postérieures à la copie.
  - AW montre que ce remplissage vient bien **après** la copie (« read after it by a fill ») :
    l'option n'y change rien. Ces attentes coûtent 1 à 7 ms par image en continu dans la scène
    lourde.
- **Les vidanges « blocking fence wait »** (5 à 35 ms par image, en rafales) viennent en grande
  partie du manque de **cases dynamiques de descripteurs**.
  - Le tas de vues de l'hôte est plafonné à 1 000 000 alors que le jeu en déclare 1 245 184 :
    l'anneau dynamique reste au minimum, 2^18 cases.
  - La scène lourde demande 17 700 à 24 800 tables par image. Des rafales de 243 à 342 tables
    sont refusées par image.
  - Chaque refus fait vidanger toute la file par le traducteur (`settle_for_fence`), en tenant le
    verrou des soumissions, soit environ 20 ms. Une table refusée fait aussi perdre son dessin.
  - Les cases ne sont rendues qu'à la fin de l'atterrissage du vol, après ses relectures. Or le
    fil de relais est presque saturé (48 ms par image).
- **Deux options nouvelles, coupées par défaut** (série AX) :
  - `VICTORY_TABLES_EARLY=1` : le relais rend les cases des vols qu'il prend dès qu'il les prend.
    La carte les a exécutés, plus rien ne lit ces cases.
  - `VICTORY_SLOTS_WAIT=<ms>` : un traducteur sans case libre attend qu'on en rende, au plus ce
    délai, sans tenir le verrou des soumissions. Ce n'est qu'ensuite qu'il vidange comme avant.
    Une ligne du journal compte ces attentes.
- Autre observation : dans ces scènes, 2 000 à 2 400 dessins par image sont parfois écartés faute
  de pipeline prête (colonne « abandonnés »), contre 170 à 270 d'habitude.
  - Ce sont les passes de lancer de rayons (constructeur de structures coupé), écartées exprès. Il
    ne manque aucun objet.
- **Séries AX et AY** : toutes les parties se sont jouées dans la scène légère (5 400 dessins).
  - AX (`TABLES_EARLY=1` + `SLOTS_WAIT=30`) : 26,4 contre 26,4, du bruit.
    - Même dans la scène légère, des traducteurs manquent de cases pendant les rafales du début.
    - Leurs attentes de 30 ms finissent souvent en vidange quand même (12,8 attentes, 1 servie).
      `SLOTS_WAIT` reste coupé.
  - AY : `PLACED_FORWARD_LISTS=1` donne 26,4/26,6 contre 26,3/26,6 pour la base, rien.
  - AY : `TABLES_EARLY=1` seul donne 26,7/26,9, environ +0,4. C'est à confirmer (série AZ).
  - Dans ces parties, le fil d'envoi travaille 34 à 35 ms et la carte est occupée à 93-94 % d'une
    image de 37,4 ms : les deux sont au plafond.
  - AZ3 mesure, sans les dessins mesh, si c'est désormais la carte qui borne l'image.
- **Série AZ** :
  - `TABLES_EARLY=1` : 27,0, 26,3 et 26,1 contre 27,2 et 26,3. Sur AY et AZ, la moyenne est la même
    (26,6). Du bruit : l'option reste coupée.
  - Sans dessins mesh (mesure seulement) : la carte passe à 76 % et les traducteurs à 128 ms au
    lieu de 216. L'image ne gagne que 0,6 à 1 image par seconde (35,2 contre 36,6 ms).
  - Le fil d'envoi travaille toujours environ 30 à 33 ms. Ni la carte ni le temps de processeur
    des traducteurs ne bornent donc l'image.
  - La série BA (`VICTORY_SLOW` submit ou title à 4 ms) dit lequel du fil d'envoi ou du fil du
    jeu la borne.
- **Série BA (mesure de cause)** :
  - Base : 26,0 et 26,8 (image de 37,8 ms).
  - 4 ms d'attente active sur le fil d'envoi : 25,5 et 25,0, image +1,7 ms.
  - 4 ms sur le fil du jeu qui présente : 26,1 et 25,9, image +0,4 ms.
  - Le fil d'envoi borne donc l'image pour environ 60 % ; la carte (92 %) borne le reste. Le fil
    du jeu a de la marge.
  - Pour 30 images par seconde, il faut gagner sur les deux.
  - Nouveau compteur, sans option : « the line's thread had nothing to do ». Il dit à quoi le fil
    d'envoi attend quand il ne travaille pas : file vide, listes en traduction, barrière, valeur
    en mémoire.
- **Série BB (le compteur)** : le fil d'envoi travaille 33 à 36 ms par image. Il reste inactif
  environ 3 ms, en trois parts d'environ 1 ms : file vide, listes encore en traduction, valeur en
  mémoire pas encore écrite. Aucune de ces attentes ne cache un gros gain.
- **Dans le fil d'envoi, les rafraîchissements** prennent 11 ms de temps réel pour 26 ms de
  morceaux répartis sur 5 fils.
  - Les plus longs morceaux pèsent 7,3 ms cumulés. Ce sont les 64 demandes aux gardes par image,
    d'environ 130 µs chacune.
  - Ces demandes refont les protections sous le verrou commun des gardes : couper les morceaux ne
    les rendrait pas parallèles.
  - Seule une refonte des gardes, avec protection hors du verrou et numéros de séquence, pourrait y
    gagner. C'est un travail délicat : une écriture manquée donnerait des données périmées à la
    carte.
- **Série BC** : base contre `PLACED_FORWARD_LISTS=1` + `TABLES_EARLY=1`, en attendant que la
  scène lourde revienne pour les comparer à charge égale.
  - Résultat : la scène lourde n'est pas revenue (5 400 dessins partout). Base 26,7, 26,8 et 26,6
    contre 26,7, 25,6 et 26,2 avec les deux options.
  - Rien à garder : les deux restent coupées.
- **Consommation de la carte (10 décembre)** : nouveau module `host/power.rs`. Il lit le pilote
  NVIDIA (`nvml.dll`) toutes les demi-secondes, sauf avec `VICTORY_POWER=0`. Le journal reçoit une
  ligne « the card's power » par seconde, et le panneau F3 montre :
  - les watts sur la limite, en pour cent, et la température ;
  - la charge de calcul et celle du contrôleur mémoire ;
  - les fréquences ;
  - le bus PCIe ;
  - ce qui bride les fréquences.
- **Série BD (scène légère, 27 images par seconde)** : 69 W sur 160 (43 %), charge 99 %, contrôleur
  mémoire 17 %, 2 865 MHz, mémoire à 9 001 MHz.
  - Le pilote ne donne aucune raison de brider : pas de limite de puissance, pas de chaleur (44 °C).
  - Le bus PCIe porte 4,5 Go/s vers la carte et 1,2 Go/s en retour.
  - La carte est donc occupée sans travailler à plein : elle attend.
- **Série BE (1 Go de fenêtres de l'allocateur dans la carte, `VICTORY_CARD_WINDOWS_MB=1024`)** :
  - Le bus vers la carte tombe de 4,5 à 3,1 Go/s, mais la carte reste à 67 W et 16 % de contrôleur
    mémoire.
  - Résultat : 27,7 et 26,8 images par seconde, contre 26,5 et 27,0 pour la base.
  - La file des textures se retrouve sans place 31 fois sur 38.
  - Ce ne sont donc pas les lectures des fenêtres par le bus qui font attendre la carte. Rejeté.
- **Série BF (marques de temps, coupée par une coupure de courant)** : sur ~41 ms d'image, les
  listes du jeu prennent 36 à 38 ms de carte. Le reste de la carte se répartit ainsi :
  - nos comparaisons : 1,5 ms ;
  - nos préludes : 0,1 ms ;
  - l'attente entre deux envois : 2 à 4 ms.
  - Notre propre travail sur la carte est donc petit : ce sont les commandes du jeu qui sont lentes.
  - La sauvegarde automatique à moitié écrite a été remplacée par la copie d'avant les essais.
- **Série BG (mesure, toutes les fenêtres de l'allocateur dans la carte, 1,6 Go)** :
  - les listes du jeu passent de 36,1-36,7 ms à 31,1-31,5 ms ;
  - les images par seconde passent de 24,4-24,8 à 26,0-26,7 ;
  - mais la file des textures est sans place 31 fois sur 38.
  - Les lectures par le bus coûtent donc environ 5 ms de carte.
- **Série BH (256, 384 et 512 Mo de fenêtres)** : pas de gain net à nombre de dessins égal (la
  scène lourde est revenue dans 4 parties sur 6). Le gain demande presque toutes les fenêtres.
- **Série BI (compte de la mémoire de la carte, `VICTORY_CARD_ACCOUNTING=1`)** :
  - les copies des textures que le jeu remplit ne font que 2,6 Go, dont 484 Mo de niveaux que le
    jeu ne tient pas ;
  - la carte utilise 6,0 Go d'un budget de 7,1 : la limite des textures à 86 % laisse environ
    1 Go qui ne sert pas.
  - `VICTORY_LEVELS_ON_DEMAND=1` ne marche pas avec la réserve de textures de foxhound : aucune copie
    n'est faite niveau par niveau, les textures montent à 6,6 Go, la carte à 9,3 Go (au-delà de
    son budget) et le jeu tombe à 16,9 images/s. À ne pas utiliser.
- **Séries BJ et BK (gardé, réglage par défaut des modes sans génération d'images)** : le Go
  inutilisé reçoit 768 Mo des fenêtres de l'allocateur du jeu, avec la limite des textures montée
  à 93 % (`VICTORY_CARD_WINDOWS_MB=768`, `VICTORY_TEXTURE_ROOM_PERCENT=93`, dans
  `scripts\play-fusion.ps1`). Sur 5 parties de chaque côté, à 5 000-5 999 dessins par image :

  | | listes du jeu (ms de carte) | images/s | carte pleine pour les textures | carte au plus |
  |---|---|---|---|---|
  | avant (86 %) | 36,1-36,8 | 24,3-24,5 | 1 à 3 fois sur 38 | 5,9-6,1 Go |
  | 768 Mo, 93-95 % | 32,4-33,4 | 25,2-26,1 | 1 à 4 fois sur 38 | 6,6-6,9 Go |

  1 Go avec 97 % donne autant (25,5-25,9) pour plus de mémoire. Si le menu F1 allume la génération
  d'images par-dessus un mode sans elle, le lanceur reprend la part de 75 % et laisse les fenêtres
  dans la mémoire du PC (`scripts\play-foxhound.ps1`).
- **Série BL** (`VICTORY_WINDOW_CARD_LINE=1`, retiré du code depuis) : les fenêtres demandées après le
  chargement auraient pu reprendre la place de la carte libérée par celles que le jeu lâche. Sur ce
  trajet, il n'en lâche presque aucune : environ 700 fenêtres (2,9 Go), dont 184 dans la carte
  (768 Mo), et 0 à 7 lâchées par relevé. Aucun gain (25,4-25,7 contre 25,7-26,2). Une nouvelle ligne
  du journal, « windows of title memory outside buffers », donne ces chiffres.
- **Série BM (4 ms de plus au fil d'envoi, `VICTORY_SLOW=submit:4000`)** : l'image prend de 0,9 à
  4,7 ms de plus, et la carte attend plus longtemps entre deux envois (3,6-4,1 ms → 5,5-8,2 ms).
  Avec la carte plus rapide, le fil d'envoi freine de nouveau. Il travaille 33 ms par image :
  - les recopies avant les étapes : 8,1 ms ;
  - les étapes : 3,3 ms ;
  - les préludes : 3,0 ms ;
  - le travail pour la carte : 5 ms ;
  - le reste : la demande des pages écrites, l'envoi et le plan.
- **Le fil d'envoi en deux étages ne convient pas.** Le fil prend en une fois tout ce qui peut
  partir : 42 soumissions par image en une douzaine d'envois. Il n'y a presque jamais de soumission
  suivante prête à préparer en avance : derrière, les listes sont encore en traduction ou attendent
  une valeur en mémoire.
- **Ce que cela dit de la consommation de la carte** (60 W de 160, 99 % de charge) : la carte est
  occupée mais attend. Une partie de cette attente vient des lectures par le bus : 768 Mo de
  fenêtres dans la carte retirent environ 3,5 ms de travail par image, et toutes les fenêtres
  (1,6 Go) en retirent environ 5. La consommation, elle, bouge à peine (58 à 60 W).
- **Mesure `VICTORY_CARD_PARTS=1`** (nouveau, `host/parts.rs`, en release) : des marques de temps
  entre les sortes de listes de chaque envoi. Elle sépare le temps de la carte entre :
  - les listes du jeu ;
  - nos préludes (envois et hachages) ;
  - nos comparaisons après les listes ;
  - nos listes d'étapes ;
  - le temps entre deux envois.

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
