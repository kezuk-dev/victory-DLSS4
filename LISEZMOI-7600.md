# victory-7600

La couche de VIctory-Fusion préparée pour un autre PC : **Intel Core i5-13600KF** (6 cœurs P
avec hyperthreading + 8 cœurs E, 20 threads), **Radeon RX 7600 8 Go**, **32 Go de DDR4**,
écran 1920x1080. Branche `rx7600`, partie du commit publié `f90fc27` de VIctory-Fusion
(branche `fusion`). Le dossier VIctory-Fusion n'a pas été modifié.

**Rien n'a encore été mesuré sur ce PC.** Les réglages viennent des mesures de VIctory-Fusion
(Ryzen 7 5700X3D, RTX 4060 Ti 8 Go) et de Belobug (i9-12900K, Radeon RX 7900 XTX). La
section « Mesurer » dit comment vérifier chaque choix.

## Jouer

Double-clic sur **`Jouer.cmd`**, puis choisis un mode :

| Mode | Réglages | À quoi s'attendre |
|---|---|---|
| 1 | Series S : scène 1280x720, agrandie par le jeu en 1920x1080 | **recommandé** : le plus rapide |
| 2 | Series X en 1920x1080, FSR du jeu en Qualité (scène 1280x720) | objets et effets du Series X, un peu plus lent que le 1 |
| 3 | Series X en 1920x1080, FSR du jeu en Performance (scène 960x540) | plus de marge que le 2, image plus douce |
| 4 | Series X en 1920x1080 natif, sans agrandissement | le plus net, le plus lent |

Sur la RTX 4060 Ti, le mode le plus proche du 1 (Series S, sans génération d'images)
faisait 20 à 23 images par seconde, limité par le thread qui prépare le travail de la
carte. Une RX 7600 est environ 20 % moins rapide qu'une RTX 4060 Ti en rendu classique. Les
cœurs P du 13600KF sont plus rapides que ceux du 5700X3D, mais avec bien moins de cache
(24 Mo contre 96), et ce thread en profite beaucoup : l'écart n'est pas connu. Compte à
peu près 18 à 22 images par seconde en mode 1, à vérifier.

Au premier lancement, `Jouer.cmd` :

1. sauvegarde tes parties dans `%USERPROFILE%\victory-save-backups` (les 5 dernières) ;
2. compile la couche si `target\release\victory.exe` manque : il faut alors Rust et les outils
   MSVC (README). Sinon, copie `target\release\victory.exe` depuis le PC qui l'a compilé : il est
   compilé pour x86-64-v3 (AVX2), il tourne sur le 13600KF comme sur un Ryzen ;
3. traduit les shaders du jeu à l'avance (quelques minutes, puis après chaque nouvelle
   compilation), et fait les pipelines que les parties d'avant ont utilisées.

Le chemin du jeu est dans `victory.toml` (`game_dir`, modèle : `victory.example.toml`). Sur un
autre PC, il faut le changer.

En jeu : **F1** ouvre le menu des réglages, **F3** les statistiques. Les options DLSS du menu
ne servent pas sur une carte AMD.

## Ce qui change par rapport à VIctory-Fusion

| | VIctory-Fusion (RTX 4060 Ti) | victory-7600 (RX 7600) |
|---|---|---|
| Agrandissement | DLSS (modèle K) | le FSR du jeu (`VICTORY_FSR_PATH`), ou celui du Series S |
| Génération d'images | DLSS Frame Generation 2x | aucune dans la couche ; AMD Fluid Motion Frames possible (plus bas) |
| `Present` sur un thread à part | oui (pour la génération d'images) | non : sans génération d'images, il ne fait rien |
| Constantes lues en place + fenêtres dans la Resizable BAR | seulement sans génération d'images | **dans tous les modes** (pas de génération d'images) |
| Biais des textures | `auto` d'après le DLSS | `auto` calculé par le lanceur : -0,58 en Series S et FSR Qualité, -1 en FSR Performance, 0 en natif |
| Filtrage anisotrope 16x, réserve des cibles à 1536 Mo | oui | oui (même mémoire de carte : 8 Go) |
| Code compilé pour | le processeur qui compile (`native`) | x86-64-v3, commun au 13600KF et au 5700X3D |
| Cache de la couche | `%LOCALAPPDATA%\victory\cache` | `%LOCALAPPDATA%\victory-7600\cache` (à part) |
| Parties | `%LOCALAPPDATA%\victory\data` | les mêmes |

Ce que la couche fait déjà pour un processeur hybride comme le 13600KF, sans réglage : le
thread qui prépare le travail de la carte (la limite), ses aides et les threads qui
rapatrient ce que la carte a écrit sont gardés sur les cœurs P (`VICTORY_FAST_CORES=2`). Le
processus sort du mode efficacité de Windows et tourne au-dessus de la priorité normale. La
traduction des listes de commandes (12 threads) peut aller sur les cœurs E.

Le code du jeu est écrit pour le processeur de la console (AMD Zen 2). Quelques instructions
propres à AMD, qu'un Ryzen exécute, provoquent une faute sur un Intel. La couche en remplace
la plupart en place à leur première faute : `monitorx`/`mwaitx` (`VICTORY_PATCH_WAITS`),
`clwb`, et les boucles `clzero` qui mettent la mémoire à zéro (`VICTORY_PATCH_CLZERO`).
Les plus rares (`clzero` isolée, `rdpru`, `extrq`/`insertq`) sont émulées à chaque passage.
C'est le seul coût propre au 13600KF, et le journal le compte (section « Mesurer »).

Ce que la couche fait déjà pour une Radeon RDNA 3 : les programmes du jeu sont traduits pour
des vagues de 64, la largeur de la console. Les opérations flottantes de la console sont
celles de la carte (`VICTORY_RDNA_FLOAT`).

Le correctif d'ordre des samplers fixes, en cours de mesure sur VIctory-Fusion, n'est pas dans
cette branche. Il répare un comportement du pilote NVIDIA ; il pourra être ajouté ici une fois
mesuré.

## Réglages du PC (une fois)

- **BIOS : Resizable BAR** (« Re-Size BAR Support » et « Above 4G Decoding » activés ; chez AMD,
  Smart Access Memory). Les fenêtres de mémoire de `VICTORY_WINDOWS_BAR_MB` s'en servent. Sans
  elle, elles restent dans la mémoire du PC.
- **BIOS : profil XMP de la DDR4.** La couche copie 40 à 110 Mo par image vers la carte dans les
  scènes lourdes. La mémoire à sa vitesse nominale compte.
- **AMD Software (Adrenalin) > Jeux > Graphiques** : Cache de shaders activé, et ne pas le
  réinitialiser (sinon, option **W** de `Jouer.cmd`). Radeon Chill, Radeon Boost et HYPR-RX
  désactivés. Radeon Super Resolution désactivé : le jeu agrandit déjà son image.
- **Windows** : mode Jeu activé ; mode d'alimentation « Performances optimales ». Laisser les
  cœurs E actifs : la couche choisit elle-même où vont ses threads.
- **Fichier d'échange** : le jeu peut demander plus de 30 Go. S'il se ferme seul
  (erreur 1455), mets un fichier d'échange fixe de 32 Go sur C:.

## Génération d'images : AMD Fluid Motion Frames

La couche ne fait pas de génération d'images sur une carte AMD : celle qu'elle a est celle
de NVIDIA (DLSS Frame Generation). Le pilote AMD en a une à lui, **AMD Fluid Motion Frames**
(AFMF 2, sur les RX 6000 et suivantes) : AMD Software > Jeux > Graphiques > AMD Fluid Motion
Frames. Elle marche en plein écran sans bordure, le mode du jeu. AMD la conseille à partir de
55 à 60 images calculées par seconde. Autour de 20, elle double encore le nombre d'images
affichées, mais les mouvements rapides montrent des défauts et la latence augmente. À
essayer, et à couper si l'image gêne.

## Mesurer

Le banc d'essai de VIctory-Fusion marche ici. Il charge la dernière sauvegarde avec des
touches programmées, laisse tourner le jeu, le ferme, et ajoute une ligne à
`%LOCALAPPDATA%\victory-7600\bench.txt` (médiane et minimum des images par seconde dans le
monde).

```powershell
.\scripts\bench-fusion.ps1 -Name mode1 -SeriesS -Seconds 200 -Measure 60
.\scripts\bench-fusion.ps1 -Name mode2 -Res 1080 -Fsr quality -Seconds 200 -Measure 60
.\scripts\bench-fusion.ps1 -Name sans-bar -SeriesS -More @{VICTORY_WINDOWS_BAR_MB=''}
.\scripts\bench-fusion.ps1 -Name sans-constantes -SeriesS -More @{VICTORY_PORT_CONSTANTS=''}
.\scripts\bench-fusion.ps1 -Name coeurs-3 -SeriesS -More @{VICTORY_FAST_CORES='3'}
```

Les trois derniers essais vérifient les choix propres à ce PC. Un réglage qui fait perdre
des images par seconde se retire de `pc-settings.txt` (ligne vide). Deux essais d'affilée
doivent attendre que le jeu soit fermé.

Les instructions du processeur de la console émulées sur l'Intel : chercher dans le journal
de la partie (`%LOCALAPPDATA%\victory\logs\foxhound-*.log`) la ligne « console CPU
instructions emulated so far ». Elle revient à 65 536, 131 072, 262 144 émulations, et ainsi
de suite. Si elle revient toutes les quelques secondes en jouant, ce coût compte, et une
compilation de diagnostic peut dire quelles instructions le font.

## Compiler à la main

```powershell
cargo build --release --locked -p victory
```

Le résultat est `target\release\victory.exe`. `.cargo\config.toml` choisit x86-64-v3.
