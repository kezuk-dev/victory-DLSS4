# victory-7600 : lance le jeu avec les réglages d'un PC Intel Core i5-13600KF, Radeon RX 7600 8 Go, 32 Go de
# DDR4, écran 1920x1080 (pc-settings.txt). Jouer.cmd l'appelle. Dans l'ordre :
#   1. trouve le jeu (game_dir de victory.toml)
#   2. sauvegarde les parties (%LOCALAPPDATA%\victory\data\7952987A), copie vérifiée fichier par fichier
#   3. compile la couche la première fois (Rust et les outils MSVC, README) si target\release\victory.exe manque
#   4. traduit les shaders du jeu à l'avance après chaque nouvelle compilation, et fait les pipelines que les
#      parties d'avant ont utilisées (moins de saccades)
#   5. lance scripts\play-foxhound.ps1 avec le mode choisi ; pc-settings.txt ajoute les réglages de ce PC
#
# Sans DLSS ni génération d'images NVIDIA : l'agrandissement est celui du jeu (son FidelityFX FSR). Modes (non
# mesurés sur une RX 7600 ; du plus rapide au plus détaillé, à peu près) :
#         1 Series S : scène 1280x720, agrandie par le jeu en 1920x1080
#         2 Series X en 1920x1080, FSR du jeu en Qualité (scène 1280x720) : objets et effets du Series X
#         3 Series X en 1920x1080, FSR du jeu en Performance (scène 960x540)
#         4 Series X en 1920x1080 natif, sans agrandissement
# Le cache de la couche est à part (%LOCALAPPDATA%\victory-7600\cache) ; les parties restent où elles sont.
param(
    [ValidateSet('1', '2', '3', '4')][string]$Mode = '1',
    [switch]$Check,
    [switch]$Shaders,
    # Toutes les pipelines connues refaites dans le cache du pilote : après une mise à jour du pilote AMD ou un
    # cache de shaders réinitialisé dans Adrenalin.
    [switch]$Pipelines,
    [switch]$NoBackup
)
$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot -Parent
$victory = Join-Path $repo 'target\release\victory.exe'
# Le cache de cette copie, à part de celui de VIctory-Fusion (play-foxhound.ps1 fait de même).
if (-not $env:VICTORY_CACHE_DIR) { $env:VICTORY_CACHE_DIR = Join-Path $env:LOCALAPPDATA 'victory-7600\cache' }
$own = Split-Path $env:VICTORY_CACHE_DIR -Parent

function Get-GameDir {
    $toml = Join-Path $repo 'victory.toml'
    if (Test-Path $toml) {
        foreach ($line in Get-Content $toml -Encoding UTF8) {
            if ($line -match "^\s*game_dir\s*=\s*'([^']+)'") { return $Matches[1] }
            if ($line -match '^\s*game_dir\s*=\s*"([^"]+)"') { return $Matches[1] }
        }
    }
    if ($env:VICTORY_GAME_DIR) { return $env:VICTORY_GAME_DIR }
    return $null
}

$gameDir = Get-GameDir
$gameExe = if ($gameDir) { Join-Path $gameDir 'game_scarlett_master.exe' } else { $null }
if (-not $gameExe -or -not (Test-Path -LiteralPath $gameExe)) {
    Write-Host "Jeu introuvable. Indique le dossier qui contient game_scarlett_master.exe dans victory.toml"
    Write-Host "(dans le dossier de victory-7600 ; victory.example.toml en est un modèle) :"
    Write-Host "  [paths]"
    Write-Host "  game_dir = 'C:\chemin\vers\le\jeu'"
    exit 1
}

switch ($Mode) {
    '1' { $opts = @{ SeriesS = $true }; $what = 'Series S, scène 1280x720 agrandie par le jeu en 1920x1080 (le plus rapide)' }
    '2' { $opts = @{ Res = '1080'; Fsr = 'quality' }; $what = 'Series X en 1920x1080, FSR du jeu en Qualité (scène 1280x720)' }
    '3' { $opts = @{ Res = '1080'; Fsr = 'performance' }; $what = 'Series X en 1920x1080, FSR du jeu en Performance (scène 960x540)' }
    '4' { $opts = @{ Res = '1080' }; $what = 'Series X en 1920x1080 natif, sans agrandissement (le plus net, le plus lent)' }
}

# Le cache de shaders du pilote : les pipelines faites pour victory.exe, dans un dossier de
# %LOCALAPPDATA%\D3DSCache propre à l'exécutable, s'il y range les siennes (celui que la couche vient d'ouvrir,
# noté dans driver-cache.txt). Vidé (pilote mis à jour, cache réinitialisé dans Adrenalin), il est à refaire.
$cacheNote = Join-Path $own 'driver-cache.txt'
function Get-DriverCache {
    if (-not (Test-Path $cacheNote)) { return $null }
    $dir = Join-Path $env:LOCALAPPDATA ('D3DSCache\' + (Get-Content $cacheNote -TotalCount 1))
    Get-ChildItem $dir -Filter '*_VEN_1002*.dxcache' -File -ErrorAction SilentlyContinue | Select-Object -First 1
}
function Write-DriverCacheHint {
    Write-Host 'cache    : le cache de shaders du pilote est presque vide : option W de Jouer.cmd, sinon l''entrée'
    Write-Host '           dans le monde saccade le temps que le pilote refasse les pipelines. Dans AMD Software'
    Write-Host '           (Adrenalin) > Jeux > Graphiques : Cache de shaders activé, et ne pas le réinitialiser.'
}

# L'état du PC pour la mémoire et la carte.
$os = Get-CimInstance Win32_OperatingSystem
$commitGB = [math]::Round($os.TotalVirtualMemorySize / 1MB, 1)
$ramGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)
$gpu = @(Get-CimInstance Win32_VideoController -ErrorAction SilentlyContinue | ForEach-Object Name) -join ', '

if ($Check) {
    Write-Host "dépôt    : $repo"
    Write-Host "jeu      : $gameExe"
    Write-Host "mode     : $Mode ($what)"
    Write-Host "carte    : $gpu"
    Write-Host "compilé  : $(if (Test-Path $victory) { (Get-Item $victory).LastWriteTime } else { 'non (compilé au premier lancement)' })"
    Write-Host "mémoire  : $ramGB Go de RAM, $commitGB Go de mémoire validable (RAM + fichier d'échange)"
    Write-Host "cache    : $env:VICTORY_CACHE_DIR (celui de la couche)"
    $cache = Get-DriverCache
    if ($cache) {
        Write-Host ('pilote   : {0:N1} Go de pipelines dans son cache ({1})' -f ($cache.Length / 1GB), $cache.Directory.Name)
        if ($cache.Length -lt 256MB) { Write-DriverCacheHint }
    }
    exit 0
}
if (Get-Process victory -ErrorAction SilentlyContinue) { Write-Host 'Le jeu tourne déjà. Ferme-le d''abord.'; exit 1 }
if ($gpu -and $gpu -notmatch 'Radeon|AMD') {
    Write-Host "Carte : $gpu. Cette copie est réglée pour une Radeon RX 7600 (VIctory-Fusion l'est pour une carte NVIDIA)."
}

# 2. Sauvegarde des parties, vérifiée fichier par fichier ; les 5 plus récentes sont gardées.
if (-not $NoBackup) {
    $src = Join-Path $env:LOCALAPPDATA 'victory\data\7952987A'
    if (Test-Path $src) {
        $root = Join-Path $env:USERPROFILE 'victory-save-backups'
        $dst = Join-Path $root ('7952987A-{0:yyyyMMdd-HHmmss}' -f (Get-Date))
        New-Item -ItemType Directory -Force $root | Out-Null
        Copy-Item $src $dst -Recurse -Force
        $files = @(Get-ChildItem $src -Recurse -File)
        $bad = 0
        foreach ($f in $files) {
            $t = Join-Path $dst $f.FullName.Substring($src.Length)
            try { if (-not (Test-Path $t) -or (Get-FileHash $f.FullName).Hash -ne (Get-FileHash $t).Hash) { $bad++ } } catch { $bad++ }
        }
        if ($bad) { Write-Host "La vérification de la sauvegarde a échoué ($bad fichiers sur $($files.Count)). Lancement annulé."; exit 1 }
        Write-Host "Parties sauvegardées : $dst ($($files.Count) fichiers)"
        Get-ChildItem $root -Directory -Filter '7952987A-*' | Sort-Object Name -Descending | Select-Object -Skip 5 |
            ForEach-Object { Remove-Item $_.FullName -Recurse -Force }
    }
}

if ($commitGB -lt 48) {
    Write-Host ''
    Write-Host "Mémoire validable : $commitGB Go (RAM + fichier d'échange). Le jeu peut en demander plus de 30 :"
    Write-Host "s'il se ferme seul (erreur 1455), mets un fichier d'échange fixe de 32 Go sur C:"
    Write-Host "(Paramètres > Système > Informations système > Paramètres avancés > Performances > Avancé)."
}

# 3. La compilation, la première fois (ou si target\release\victory.exe a été effacé).
if (-not (Test-Path $victory)) {
    if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
        Write-Host "Pas de $victory, et pas de cargo pour le compiler : installer Rust et les outils MSVC (README),"
        Write-Host 'ou copier target\release\victory.exe depuis le PC qui l''a compilé.'
        exit 1
    }
    Write-Host 'Première fois : compilation de la couche (quelques minutes) ...'
    Push-Location $repo
    try { cargo build --release --locked -p victory } finally { Pop-Location }
    if (-not (Test-Path $victory)) { Write-Host "La compilation n'a pas produit $victory."; exit 1 }
}

# 4. Les shaders du jeu traduits à l'avance, une fois par compilation (sinon des objets manquent et l'image
# saccade le temps que chacun soit traduit en jouant). La couche demande à la carte la largeur de ses vagues :
# 64 sur une Radeon RDNA 3, comme sur la console.
New-Item -ItemType Directory -Force $own | Out-Null
$mark = Join-Path $own 'shaders-done.txt'
$stamp = [string](Get-Item $victory).LastWriteTimeUtc.Ticks
$done = if (Test-Path $mark) { (Get-Content $mark -TotalCount 1) } else { '' }
if ($Shaders -or $done -ne $stamp) {
    Write-Host 'Traduction des shaders du jeu à l''avance (quelques minutes, une fois par compilation) ...'
    Push-Location $repo
    try { & $victory shaders; if ($LASTEXITCODE -eq 0) { Set-Content -Path $mark -Value $stamp -Encoding ASCII } }
    finally { Pop-Location }
}
# Les pipelines que les parties d'avant ont dessinées et que le pilote n'a pas encore faites (environ une
# seconde quand il n'y en a pas). Avec -Pipelines : toutes les pipelines connues, refaites (`warm --again`).
Write-Host $(if ($Pipelines) { 'Toutes les pipelines connues, dans le cache du pilote (plusieurs minutes) ...' } else { 'Pipelines des parties précédentes ...' })
$env:VICTORY_LOG = 'warn'
$warmed = Get-Date
Push-Location $repo
try {
    if ($Pipelines) { & $victory warm --again 2>$null | Select-Object -Last 1 }
    else { & $victory warm --used 2>$null | Select-Object -Last 1 }
}
finally { Pop-Location; Remove-Item Env:VICTORY_LOG -ErrorAction SilentlyContinue }
# Le dossier du cache que le pilote vient d'ouvrir pour la couche, s'il y en a un.
$opened = Get-ChildItem (Join-Path $env:LOCALAPPDATA 'D3DSCache') -Recurse -Filter '*_VEN_1002*.dxcache-shm' -File -ErrorAction SilentlyContinue |
    Where-Object { $_.LastWriteTime -ge $warmed.AddSeconds(-2) } | Sort-Object LastWriteTime | Select-Object -Last 1
if ($opened) { Set-Content -Path $cacheNote -Value $opened.Directory.Name -Encoding ASCII }
$cache = Get-DriverCache
if (-not $Pipelines -and $cache -and $cache.Length -lt 256MB) { Write-DriverCacheHint }
if ($Shaders -or $Pipelines) { exit 0 }

# 5. Lancement.
Write-Host ''
Write-Host "Lancement : $what"
Write-Host 'En jeu : F1 menu des réglages, F3 statistiques. Garde cette fenêtre ouverte pendant la partie.'
Write-Host 'Les choix enregistrés dans le menu F1 passent avant ce mode (option R de Jouer.cmd pour les effacer).'
$ErrorActionPreference = 'Continue'
& (Join-Path $PSScriptRoot 'play-foxhound.ps1') -Exe $gameExe -Build release @opts
