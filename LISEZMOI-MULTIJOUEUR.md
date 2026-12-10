# Multijoueur (serveur à la Minecraft + console F8)

## Ce que ça fait aujourd'hui

- **Un serveur dédié**, `victory-server.exe`, qui se lance comme un serveur Minecraft : un dossier,
  un `server.properties`, une console avec des commandes.
- **Dans le jeu, une console sur F8.** On y tape `/connect <ip:port>` pour rejoindre un serveur,
  puis on peut écrire aux autres joueurs.
- **Dans le lanceur, un compte et la liste des serveurs** : inscription, connexion, serveurs de
  l'annuaire, du réseau local et favoris, rejoints d'un clic. Voir
  [Depuis le lanceur](#depuis-le-lanceur--compte-et-liste-des-serveurs).
- **Le serveur reçoit la position de chaque joueur** (10 fois par seconde, en véhicule ou à pied) et
  la renvoie aux autres.
- **Quand on est connecté et la console fermée**, un encadré à gauche de l'écran montre :
  - qui est là ;
  - à quelle distance ;
  - dans quelle direction, en heures d'horloge (12 h devant, 3 h à droite, 6 h derrière) ;
  - les derniers messages.
- **Un radar à droite de l'écran** (on se voit sur la carte) :
  - il tourne avec toi : ce qui est devant toi est en haut, un « N » rose marque le nord ;
  - les autres joueurs sont des flèches bleues qui pointent où ils regardent, avec leur pseudo ;
    un cadre autour quand ils sont en véhicule ;
  - les lieux et zones du serveur sont dans leurs couleurs ;
  - ce qui est trop loin reste sur le bord, dans sa direction : les autres joueurs, et les repères
    des extensions (le prochain point d'une course) ;
  - il voit à 200 m à pied et à 450 m en véhicule ;
  - `/radar` le cache ou le remontre.
- **Sous le radar, les lignes du serveur** : ton personnage, ton métier, ton argent, ta course…
  Ce sont les extensions du serveur qui les écrivent.
- **En haut de l'écran, les annonces du serveur** (« Bienvenue », « Partez ! », « Zone sûre »…).
- **Le serveur peut agir sur ton jeu** : te téléporter (`/rejoindre`), régler l'heure et la météo
  pour tout le monde. Ce sont les fonctions du jeu lui-même qui le font, sur sa propre file de tâches.
- **Le serveur a ses extensions en Lua** : des modes de jeu, du roleplay, tout ce qu'on veut, sans
  toucher au jeu. Quatre sont fournies, voir [Extensions](#extensions).
- **Le serveur a une page web pour dessiner la carte** : lieux, zones, image de fond, joueurs en
  direct, console. Voir [La carte du serveur](#la-carte-du-serveur-page-web).

**Ce que ça ne fait pas :** les autres joueurs ne sont **pas dessinés en 3D** dans le monde. Tu les
vois sur le radar et dans l'encadré.

Chacun joue sa propre partie (ses missions, ses voitures, ses passants). Le serveur partage les
positions, le chat, les lieux, l'heure et la météo.

Faire apparaître un personnage 3D par joueur distant demande d'appeler la fonction de création de
personnage du jeu lui-même, pour cette version précise. Aucune n'est connue aujourd'hui : ni dans
ReVictory-RDNA3, ni dans larp, ni dans ce dépôt. Les fonctions de véhicule et de placement sont
connues, celle de personnage non. C'est un travail de rétro-ingénierie à part entière. Le protocole et
le serveur sont prêts : les positions et les caps sont déjà là.

**« Créer son personnage » existe côté roleplay** : `/personnage Jean Dupont 32` crée ta fiche
(prénom, nom, âge), gardée sur le serveur. Elle s'affiche sous le radar, et c'est ton personnage
(`Jean_Dupont`) qui parle dans le chat de proximité et dans les `/me`.

## Héberger (toi)

```powershell
.\scripts\serveur.ps1
```

- **Le premier lancement** compile le serveur (une ou deux minutes) et crée dans `serveur\` :
  - `server.properties` (les réglages) ;
  - `extensions\` avec les quatre extensions d'exemple ;
  - `carte.json` quand tu poses ton premier lieu sur la page web ;
  - `donnees\` (ce que les extensions gardent : fiches, argent, records) ;
  - `server.log`.
- **Héberger ailleurs que sur ton PC** (un VPS Windows, le PC d'un ami qui reste allumé) :

  ```powershell
  .\scripts\serveur.ps1 -Paquet
  ```

  Ça fait `serveur-a-heberger.zip` : le serveur seul (sans le jeu), ses extensions et ce guide. On le
  dézippe n'importe où, on lance `victory-server.exe`, on ouvre le port TCP 7777. Pour que le serveur
  vérifie la version du jeu, il lui faut `engine-dir` ; sinon mets `require-same-build=false`.
- **Le serveur affiche les commandes `/connect` à donner** :
  - sur ce PC : `/connect 127.0.0.1:7777` ;
  - sur le même réseau : `/connect 192.168.x.y:7777`.
- **Pour que les autres puissent entrer, ouvre le port dans le pare-feu de Windows.** À faire une seule
  fois, dans un PowerShell lancé **en administrateur** :

  ```powershell
  .\scripts\serveur.ps1 -PareFeu
  ```
- **Pour jouer par Internet :**
  1. sur ta box, redirige le port TCP 7777 vers ce PC ;
  2. donne ton adresse IP publique à tes amis.

  Une alternative plus simple et plus sûre : un réseau privé virtuel comme Tailscale, ZeroTier ou
  Radmin VPN. Tes amis tapent alors l'adresse que l'outil vous donne.

### server.properties

| réglage | défaut | rôle |
|---|---|---|
| `server-port` | 7777 | le port TCP |
| `max-players` | 8 | joueurs en même temps |
| `motd` | Serveur VIctory | message d'accueil |
| `password` | (vide) | mot de passe : `/connect ip:port motdepasse` |
| `engine-dir` | (trouvé seul) | le dossier `Engine` du jeu |
| `require-same-build` | true | n'accepte que le même `game_scarlett_master.exe` que celui du serveur |
| `tick-rate` | 10 | envois de positions par seconde (1 à 30) |
| `timeout-seconds` | 20 | un joueur muet plus longtemps est déconnecté |
| `view-distance` | 0 | au-delà de cette distance (en m), les joueurs ne sont pas envoyés (0 : tous) |
| `http-port` | port + 1 | la page web de la carte (0 : pas de page) |
| `admin-password` | (vide) | vide : la page ne répond qu'à ce PC ; sinon elle répond partout et le demande |
| `online-mode` | false | `true` : seuls les joueurs connectés à un compte (depuis le lanceur) entrent ; leur pseudo est celui du compte |
| `hub` | (vide) | vide : ce serveur tient lui-même les comptes et l'annuaire ; sinon l'adresse du serveur qui les tient (`ip:port`) |
| `public` | true | se montrer dans la liste Serveurs du lanceur : l'annuaire du `hub` et la découverte sur le réseau local |
| `allow-register` | true | accepter les nouveaux comptes créés depuis le lanceur (si ce serveur tient les comptes) |
| `vyron-url` | (vide) | l'adresse du site Vyron qui gère ce serveur (ex. `https://vyron.exemple.fr`) ; vide : pas de panel |
| `vyron-key` | (vide) | la clé API du serveur, créée sur le site (Panel, « Lier un serveur ») ; à garder secrète |

### Commandes de la console du serveur

| commande | effet |
|---|---|
| `list` | les joueurs, leur adresse et leur position |
| `say <texte>` | un message à tous les joueurs |
| `notify <texte>` | une annonce en haut de l'écran de tous |
| `tp <pseudo> <x> <y> <z>` | téléporte un joueur |
| `time <h> [m]` | l'heure du jeu pour tous (`time 22 30`) |
| `weather <nom>` | la météo pour tous (`weather rain`) ; un nom inconnu du jeu fait afficher ceux qu'il a |
| `ext` | les extensions chargées |
| `reload` | relit `carte.json` et recharge les extensions, sans arrêter le serveur |
| `kick <pseudo>` | déconnecte un joueur |
| `ban <pseudo ou ip>` | déconnecte et bannit (`banned-ips.txt`) |
| `pardon <ip>` | lève un bannissement |
| `comptes` | les comptes tenus ici ; `comptes suppr <pseudo>` en supprime un |
| `annuaire` | les serveurs inscrits à l'annuaire de ce serveur |
| `stop` | arrête le serveur |

Tout est aussi écrit dans `serveur\server.log`.

### La carte du serveur (page web)

Le serveur affiche l'adresse au démarrage : `http://127.0.0.1:7778/` (le port du jeu + 1). Ouvre-la
dans un navigateur sur le PC du serveur.

- **Les joueurs en direct**, une flèche par joueur (rafraîchi chaque seconde).
- **Les outils**, en haut :
  - *Déplacer* : glisser la carte, la molette zoome ; un clic choisit un lieu, qu'on peut glisser ;
  - *Point* : un clic pose un lieu nommé, avec sa catégorie (un garage, un départ de course…) ;
  - *Zone ronde* : on clique le centre, puis on glisse pour le rayon ;
  - *Zone à contour* : un clic par coin, double-clic (ou Entrée) pour finir ;
  - *Image de fond* : une capture de la carte du jeu, un plan (PNG, JPEG, WebP) ;
  - *Calibrer l'image* : on clique un endroit de l'image, puis on donne sa position dans le monde
    (x y), ou le pseudo d'un joueur qui s'y tient. Deux points suffisent ; trois ou plus corrigent les
    déformations. *Effacer la calibration* recommence ;
  - *Tout voir* : recadre sur les joueurs et les lieux.
  - Un lieu qu'on vient de poser s'ouvre dans l'onglet Lieux, son nom prêt à être tapé.
- **L'onglet Lieux** : nom, catégorie, couleur, visible ou non pour les joueurs, coordonnées, rayon,
  supprimer (deux clics, ou deux fois la touche Suppr).
  - Un lieu *visible* apparaît sur le radar des joueurs.
  - La **catégorie** sert aux extensions : `course` pour les points d'une course, `sure` et
    `interdite` pour les zones (voir plus bas).
- **L'onglet Console** : le journal du serveur et ses commandes (sauf `stop`), et *Recharger les
  extensions et la carte*.

Tout est enregistré tout seul dans `serveur\carte.json` (on peut aussi l'écrire à la main ; un lieu
sans `"visible"` est visible). Les joueurs connectés voient les changements tout de suite.

Pour ouvrir la page depuis un autre PC, mets un `admin-password` : la page le demande alors, et ne
répond qu'à qui le connaît. N'ouvre pas ce port sur Internet sans mot de passe.

### Le panel Vyron (gérer le serveur depuis le site)

Sur le site Vyron, connecte-toi, ouvre **Panel**, donne un nom au serveur et clique **Créer sa clé**.
Colle les deux lignes données (`vyron-url=…` et `vyron-key=vyr_…`) dans `server.properties`, puis
relance le serveur : sa console dit « panel Vyron : lié ».

Le panel montre alors l'état du serveur (joueurs et positions, extensions, dernières lignes de la
console) et tape ses commandes : `say`, `kick`, `tp`, `notify`, `time`, `weather`, `reload`… sauf `stop`,
qui se tape dans la console du serveur. C'est le serveur qui appelle le site toutes les 3 secondes
(`vyron.rs`) : rien à ouvrir de plus, il marche derrière une box. Une clé qui a fuité se régénère dans
le panel : l'ancienne cesse de marcher tout de suite.

## Extensions

Une extension est un fichier `.lua` dans `serveur\extensions\` (ou un dossier avec un `main.lua`).
Elles sont chargées au démarrage du serveur, et `reload` les recharge. Un fichier dont le nom commence
par `_` est mis de côté.

Les quatre fournies, à garder, changer ou effacer :

| extension | ce qu'elle fait |
|---|---|
| `bienvenue.lua` | une annonce à chaque arrivée ; `/joueurs`, `/heure`, `/rejoindre <pseudo>` (te téléporte près de lui) |
| `roleplay.lua` | `/personnage <prénom> <nom> <âge>` ; le chat n'est entendu qu'à 30 m ; `/me`, `/do`, `/ooc` ; `/metier`, `/argent`, `/payer <pseudo> <montant>` à moins de 5 m ; un salaire toutes les 10 minutes ; fiche, métier et argent affichés sous le radar et gardés dans `donnees\roleplay.json` |
| `course.lua` | une course sur les points de catégorie `course` de la carte, dans l'ordre de leur nom (`1 Départ`, `2 Pont`…) : `/course` pour s'inscrire, `/course go` (décompte de 5 s), chacun voit son prochain point sur le radar ; `/record` |
| `zones.lua` | une annonce quand on entre ou sort d'une zone ; « zone sûre » pour la catégorie `sure` ; la catégorie `interdite` prévient l'administrateur |

Dans le jeu, `/help` montre les commandes du jeu puis celles du serveur. Une commande que le jeu ne
connaît pas part au serveur.

### Écrire une extension

```lua
-- extensions/salut.lua
on("join", function(id)
  player.notify(id, "Salut " .. player.name(id) .. " !", 5)
end)

command("soigne", "te soigne (pour l'exemple)", function(id, texte, mots)
  player.tell(id, "Voilà.")
end)

timer.every(60, function()
  server.say("Une minute de plus sur le serveur.")
end)
```

Ce qu'une extension peut appeler :

| | |
|---|---|
| **événements** `on(nom, fonction)` | `start` (au chargement, et quand la carte change), `join(id)`, `leave(id, pseudo, raison)`, `chat(id, texte)` (renvoyer `false` empêche l'envoi à tous), `tick(dt)` (10 fois par seconde), `enter(id, zone)`, `exit(id, zone)` |
| **commandes** | `command(nom, aide, fonction(id, texte, mots))` : `/nom` dans le jeu |
| **joueurs** `player.` | `list()`, `name(id)`, `key(id)` (pseudo en minuscules, pour garder des données), `pos(id)` (`x y z heading vehicle`), `find(pseudo ou id)`, `near(id, mètres)`, `distance(a, b)`, `tell(id, texte)`, `notify(id, texte, secondes)`, `hud(id, clé, texte)` (texte vide : l'enlève), `kick(id, raison)`, `teleport(id, x, y, z, cap)`, `chat(de, texte, {ids}, nom)` |
| **serveur** `server.` | `say(texte)`, `notify(texte, secondes)`, `hud(clé, texte)`, `time(h, m, [id])`, `weather(nom, [id])`, `name`, `max_players`, `now()` (secondes), `clock()` (« 14:05 ») |
| **carte** `map.` | `points([catégorie])`, `zones([catégorie])`, `inside(id)` |
| **repères** | `mark{x=, y=, z=, radius=, color="#rrggbb", label=, to=id}` rend un numéro ; `unmark(numéro)` |
| **minuteries** | `timer.after(secondes, f)`, `timer.every(secondes, f)` rendent un numéro ; `timer.cancel(numéro)` |
| **données gardées** | `store.get(clé, défaut)`, `store.set(clé, valeur)` (nombres, textes, tables ; `nil` efface), `store.keys([préfixe])` ; dans `donnees\<extension>.json` |
| **divers** | `log(...)` (console du serveur), `include("autre.lua")` (un autre fichier du même dossier) |

Chaque extension a ses propres variables. Elles n'ont pas accès aux fichiers, au réseau ni au
système. Un appel qui dure plus de 2 s est arrêté, et l'erreur est écrite dans la console du serveur
avec le nom de l'extension : le serveur, lui, continue.

## Rejoindre (toi et tes amis)

Chacun a besoin :
- de sa propre copie du jeu, **la même version** (le serveur compare les empreintes) ;
- de victory-DLSS4 compilé avec ce code.

### Depuis le lanceur : compte et liste des serveurs

En haut à droite du lanceur Vyron (`Vyron.exe`), deux boutons :

- **Se connecter** (ton pseudo une fois connecté) ouvre la page **Compte** :
  - *Serveur de comptes* : l'adresse du serveur qui tient les comptes (`127.0.0.1` si c'est le
    tien, sur ce PC ; sinon l'`ip:port` que l'hôte te donne) ;
  - *Pseudo* et *Mot de passe*, puis **Créer un compte** la première fois, **Se connecter** ensuite.
  - Le mot de passe ne quitte pas ton PC : seule une empreinte part au serveur, qui n'en garde
    lui-même qu'une empreinte salée. Ta session (30 jours) est gardée chiffrée pour ton compte
    Windows dans `%LOCALAPPDATA%\victory\compte.dat`.
- **Serveurs** ouvre la liste :
  - les serveurs inscrits à l'annuaire de ton serveur de comptes ;
  - ceux de ton réseau local (trouvés tout seuls) ;
  - tes favoris (case en bas, **Ajouter**).
  - Pour chacun : son nom, joueurs / places, ping, cadenas s'il a un mot de passe, « compte requis »
    s'il est en `online-mode`.
  - **Rejoindre** lance le jeu et s'y connecte tout seul dès que ton personnage est dans le monde.
    Connecté à un compte, tu y entres avec ton pseudo de compte (`/name` ne le change plus).

Côté hôte, rien à faire pour être dans la liste : un serveur seul tient ses comptes et son annuaire.
Plusieurs serveurs peuvent partager les comptes d'un seul : mets `hub=ip:port` du premier dans le
`server.properties` des autres. Ils s'inscrivent alors à son annuaire toutes les 30 secondes, et
vérifient auprès de lui le compte de chaque joueur. Les comptes sont dans `serveur\comptes.json`.
`online-mode=true` réserve le serveur aux joueurs connectés à un compte.

### Depuis la console du jeu

Dans le jeu :

1. **F8** ouvre la console.
2. Tape `/name TonPseudo`. C'est enregistré pour les fois suivantes.
3. Tape `/connect 192.168.1.20:7777`. Sans `:port`, c'est 7777. Avec un mot de passe :
   `/connect 192.168.1.20:7777 motdepasse`.
   La fois suivante, `/connect` seul suffit : il retourne au dernier serveur.
4. Écris un texte sans `/` puis **Entrée** : il part à tous les joueurs.
5. **Échap** ou **F8** ferme la console. Le jeu reprend le clavier.

Les autres commandes de la console :

| commande | effet |
|---|---|
| `/players` | qui est là, à quelle distance et dans quelle direction |
| `/pos` | ta position |
| `/ping` | le délai jusqu'au serveur |
| `/disconnect` | quitter le serveur |
| `/radar` | cacher ou remontrer le radar (`VICTORY_NET_RADAR=0` dans `pc-settings.txt` : caché au départ) |
| `/clear` | vider la console |
| `/help` | l'aide du jeu, puis les commandes du serveur |
| `/<autre chose>` | part au serveur (les commandes de ses extensions : `/personnage`, `/me`, `/course`…) |

Les touches de la console :

| touche | effet |
|---|---|
| ↑ ↓ | reprendre ce qui a déjà été tapé |
| Tab | compléter une commande |
| Pg↑ Pg↓ | faire défiler |
| Ctrl+V | coller |

La console tape avec **ta** disposition de clavier : AZERTY, accents, `^` et `¨` compris. C'est vrai
même si `VICTORY_IME_ENGLISH=1` donne au jeu le clavier anglais (pour ZQSD).

### Se connecter tout seul à chaque lancement

Ajoute cette ligne dans `pc-settings.txt` :

```
VICTORY_NET_AUTORUN=/connect 192.168.1.20:7777
```

- Les lignes sont séparées par `;`. Par exemple : `/name Lucas;/connect 192.168.1.20:7777;salut tout le monde`.
- Elles sont tapées dès que ton personnage est dans le monde.
- Après un `/connect`, la ligne suivante attend que la connexion soit faite.

### Discord : « Joue à Vyron »

Si Discord est ouvert sur le PC, ton profil montre que tu joues à **Vyron** pendant la partie :

- en solo : « En solo », avec le temps de jeu ;
- en multijoueur : « En multijoueur », « Sur « nom du serveur » » et le nombre de joueurs (par exemple
  3 sur 8), avec le temps passé sur le serveur.

Le serveur est montré par son nom (son `motd` dans `server.properties`), jamais par son adresse : ton
adresse IP ou celle de l'hôte n'apparaît pas. Tout passe par le Discord de ton PC (`crates\victory-gpu\src\discord.rs`) :
rien n'est envoyé ailleurs. Si Discord s'ouvre après le jeu, l'activité apparaît dans les 20 secondes ;
elle disparaît quand le jeu se ferme.

Pour ne pas l'afficher, ajoute cette ligne dans `victory-settings.txt` (le fichier du menu F1, dans le
dossier victory-DLSS4) :

```
VICTORY_DISCORD=0
```

Le nom « Vyron » et le logo viennent de l'application Discord « Vyron » (discord.com/developers) : son
identifiant (1580600631067156512) est écrit dans `discord.rs` (`APP`), son logo est l'image `vyron` de ses « Rich Presence Art
Assets ». `VICTORY_DISCORD_APP=<identifiant>` en prend une autre.

## Pour les développeurs

- **Le protocole** est dans `crates/victory-net` : du texte en lignes, séparé par des tabulations, sur
  TCP.
  - Messages du joueur vers le serveur : `HELLO`, `AUTH`, `POS`, `CHAT`, `CMD`, `PING`, `BYE`.
  - Questions du lanceur, à la place du `HELLO` (une question, ses réponses, puis la connexion se
    ferme) : `STATUS`, `REGISTER`, `LOGIN`, `LIST` ; et entre serveurs : `ANNOUNCE` (annuaire),
    `VERIFY` (compte). Réponses : `STATUS`, `ACCOUNT`, `ENTRY`… `END`, `VERIFIED`.
  - Découverte sur le réseau local : UDP au port du jeu, `VICTORY?` → `VICTORY!` port, joueurs,
    places, drapeaux, nom.
  - Le compte : le lanceur envoie SHA-256(`victory-compte`, pseudo en minuscules, mot de passe) ; le
    serveur garde un BLAKE3 salé et étiré 50 000 fois. Le jeu prouve son jeton de session par `AUTH`
    BLAKE3(nonce, jeton), comme le mot de passe d'un serveur.
  - Messages du serveur vers le joueur : `SERVER`, `WELCOME`, `DENY`, `JOIN`, `LEAVE`, `POS`, `CHAT`,
    `INFO`, `PONG`, `KICK`, `MARK`, `UNMARK`, `NOTIFY`, `HUD`, `TP`, `TIME`, `WEATHER`.
  - Une ligne inconnue est ignorée : un jeu plus ancien rejoint un serveur plus récent.
  - Le mot de passe ne passe jamais en clair. Le joueur envoie BLAKE3(nonce du serveur, mot de passe).
- **Le lanceur** : `launcher/EnLigne.cs` (pages Compte et Serveurs).
- **Le serveur** est `apps/victory-server` : `main.rs` (réseau, console), `accounts.rs` (les comptes), `scripts.rs` (les
  extensions, Lua 5.4 par mlua, sur un fil à part), `map.rs` (`carte.json`), `web.rs` et `carte.html`
  (la page de la carte).
- **Le client** est `crates/victory-gpu/src/net.rs`, et sa console, son radar, ses annonces et ses
  lignes `host/net_console.rs`. Ils ne sont redessinés que quand un pixel change (au plus 10 fois par
  seconde pour le radar).
- **La position du joueur** est lue dans la mémoire du jeu par `apps/victory/src/pose.rs`.
  - Les adresses viennent de ReVictory-RDNA3, pour la version `b99f876b…`.
  - Les octets du jeu sont vérifiés avant toute lecture. Une autre version n'envoie simplement pas de
    position.
- **Ce que le serveur demande au jeu** (téléportation, heure, météo) est fait par
  `apps/victory/src/actions.rs`, avec les fonctions du jeu lui-même :
  - la fonction de file de tâches du jeu (+0x2E5B80) est détournée. Quand une demande attend, le
    premier fil du jeu qui a ses files y dépose la nôtre (file 4, celle des cheats du jeu) ;
  - on y place le joueur avec `CEntity::SetMatrix`, on règle l'horloge (+0x1AB9B20) et la météo
    (+0x2371E60, verrouillée pour que tous gardent celle du serveur) ;
  - toutes les fonctions sont comparées octet par octet au chargement. Sur une autre version, rien
    n'est détourné, et la console dit que le jeu ne sait pas le faire ;
  - `VICTORY_NET_ACTIONS=0` coupe tout.
- **Les tests :**

  ```powershell
  cargo test -p victory-net -p victory-server
  cargo test -p victory-gpu --lib -- net:: net_console
  cargo test -p victory --bins -- actions pose
  ```

  Le test du serveur fait tourner les quatre extensions d'exemple avec deux joueurs : accueil,
  `/help`, métier, personnage, chat de proximité, `/me`, zone sûre, course entière, sauvegarde.
- **L'essai dans le vrai jeu**, sans toucher au clavier : `%LOCALAPPDATA%\victory\tools\essai-multi-2.ps1`.
  - Il lance un serveur sur le port 7790, avec les extensions et une extension d'essai : elle pose
    des repères près de toi, règle 22 h 30 et la pluie, puis te déplace de 3 m.
  - Il lance aussi un « ami » simulé qui suit ton personnage à 25 m.
  - Il lance le jeu avec `VICTORY_NET_AUTORUN`, avec captures d'écran.
  - Ta partie est sauvegardée avant et remise après.
- **L'aperçu de la console, du radar, des lignes et des annonces en images**, sans lancer le jeu :

  ```powershell
  $env:VICTORY_HUD_PREVIEW = 'dossier'; $env:VICTORY_HUD_BACKGROUND = 'capture-1920x1080.bmp'
  cargo test -p victory-gpu --lib net_console -- --ignored
  ```
