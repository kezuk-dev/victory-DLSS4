# Lance le serveur multijoueur VIctory (comme un serveur Minecraft), dans le dossier victory-DLSS4\serveur :
# server.properties (port, joueurs au plus, mot de passe, message d'accueil, page web…), server.log,
# banned-ips.txt, extensions\ (les modes de jeu et le roleplay en Lua), carte.json (les lieux de la carte),
# donnees\ (ce que les extensions gardent), web\ (l'image de fond de la carte).
# Le dossier du jeu (Engine, à côté de victory-DLSS4) est trouvé tout seul : seuls les joueurs qui ont
# exactement le même game_scarlett_master.exe entrent (require-same-build=false dans server.properties
# pour accepter tout le monde).
#
#   .\scripts\serveur.ps1              (port de server.properties, 7777 au départ ; page web sur 7778)
#   .\scripts\serveur.ps1 -Port 25565
#   .\scripts\serveur.ps1 -PareFeu     (une fois, en administrateur : ouvre le port dans le pare-feu de Windows)
#   .\scripts\serveur.ps1 -Paquet      (fait serveur-a-heberger.zip : le serveur seul, à poser sur un autre PC)
#
# Les joueurs tapent dans le jeu : F8 puis /connect <ip:port> [mot de passe].
param([int]$Port = 0, [switch]$PareFeu, [switch]$Paquet)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$dir = Join-Path $repo 'serveur'
New-Item -ItemType Directory -Force $dir | Out-Null

if ($PareFeu) {
    $p = if ($Port) { $Port } else { 7777 }
    New-NetFirewallRule -DisplayName "VIctory serveur (TCP $p)" -Direction Inbound -Protocol TCP -LocalPort $p -Action Allow -Profile Any | Out-Null
    # La découverte sur le réseau local (la liste Serveurs du lanceur) : UDP au même port, réseau privé seulement.
    New-NetFirewallRule -DisplayName "VIctory serveur, découverte (UDP $p)" -Direction Inbound -Protocol UDP -LocalPort $p -Action Allow -Profile Private,Domain | Out-Null
    "Port TCP $p ouvert dans le pare-feu de Windows (et UDP $p sur le réseau privé, pour que le lanceur trouve le serveur)."
    "Pour jouer par Internet, redirige le port TCP $p sur ta box vers ce PC."
    "La page web de la carte (port $($p + 1)) reste fermée au-dehors, sauf si tu l'ouvres aussi (et mets un admin-password)."
    return
}

$exe = Join-Path $repo 'target\release\victory-server.exe'
$sources = Get-ChildItem (Join-Path $repo 'apps\victory-server\src'), (Join-Path $repo 'apps\victory-server\extensions-exemples'), (Join-Path $repo 'crates\victory-net\src') -Recurse -File
$newest = ($sources | Measure-Object LastWriteTime -Maximum).Maximum
if (-not (Test-Path $exe) -or (Get-Item $exe).LastWriteTime -lt $newest) {
    "Construction du serveur…"
    & cargo build --release -p victory-server --manifest-path (Join-Path $repo 'Cargo.toml')
    if ($LASTEXITCODE) { throw "la construction du serveur a échoué" }
}
Copy-Item $exe $dir -Force

# Les extensions d'exemple, la première fois (ensuite le dossier est à toi : rien n'est écrasé).
$ext = Join-Path $dir 'extensions'
if (-not (Test-Path $ext)) {
    New-Item -ItemType Directory -Force $ext | Out-Null
    Copy-Item (Join-Path $repo 'apps\victory-server\extensions-exemples\*.lua') $ext
    "Extensions d'exemple copiées dans $ext (bienvenue, roleplay, course, zones)."
}

if ($Paquet) {
    # Le serveur seul, avec ses exemples : à dézipper n'importe où sur un PC Windows (un VPS, le PC d'un ami).
    $tmp = Join-Path $env:TEMP 'victory-serveur-paquet'
    if (Test-Path $tmp) { Remove-Item $tmp -Recurse -Force }
    New-Item -ItemType Directory -Force (Join-Path $tmp 'extensions') | Out-Null
    Copy-Item $exe $tmp
    Copy-Item (Join-Path $repo 'apps\victory-server\extensions-exemples\*.lua') (Join-Path $tmp 'extensions')
    Copy-Item (Join-Path $repo 'LISEZMOI-MULTIJOUEUR.md') $tmp
    $zip = Join-Path $repo 'serveur-a-heberger.zip'
    if (Test-Path $zip) { Remove-Item $zip -Force }
    Compress-Archive -Path (Join-Path $tmp '*') -DestinationPath $zip
    Remove-Item $tmp -Recurse -Force
    "Paquet prêt : $zip (dézipper, lancer victory-server.exe, ouvrir le port TCP 7777)."
    return
}

$arguments = @()
if ($Port) { $arguments += @('--port', "$Port") }
Push-Location $dir
try { & (Join-Path $dir 'victory-server.exe') @arguments } finally { Pop-Location }
