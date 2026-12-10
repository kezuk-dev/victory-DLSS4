# VIctory-Fusion : lance le jeu avec les réglages de ce PC (Ryzen 7 5700X3D, RTX 4060 Ti 8 Go, 32 Go de RAM,
# écran 1920x1080). Jouer.cmd et le lanceur Vyron.exe (dossier launcher) l'appellent. Dans l'ordre :
#   1. trouve le jeu (game_dir de victory.toml)
#   2. sauvegarde les parties (%LOCALAPPDATA%\victory\data\7952987A), copie vérifiée fichier par fichier
#   3. propose une fois de récupérer les fichiers DLSS de NVIDIA (environ 70 Mo, depuis le GitHub de NVIDIA)
#   4. traduit les shaders du jeu à l'avance après chaque nouvelle compilation, et fait les pipelines que les
#      parties d'avant ont utilisées (moins de saccades)
#   5. lance scripts\play-foxhound.ps1 avec le mode choisi ; pc-settings.txt ajoute les réglages de ce PC
#
# Modes (mesurés sur ce PC le 2026-12-01 sur la dernière sauvegarde, cinématiques puis marche et course ; images
# calculées par seconde, compté seconde par seconde ; tools\essai.ps1 et secondes.ps1 sous %LOCALAPPDATA%\victory) :
#         (2026-12-08, sur une partie plus loin et plus chargée : mode 1 médiane 15,8 avec les réglages
#         d'aujourd'hui ; avec les choix enregistrés alors dans le menu F1 (lancer de rayons, pipelines
#         précompilées « TEST », tampons dès 1 Mo) : 3,3. Voir pc-settings.txt.)
#         1 Series S, DLSS Performance, sans génération d'images    médiane 21,5, 5e centile 11,1, 53 s sous 20 sur 151
#         2 Series S, DLSS Qualité, sans génération d'images        médiane 20,5, 5e centile 10,6, 65 s sous 20 sur 150
#           (textures, sans génération : carte pleine 3 à 4 fois sur 40 ; la génération d'images en prend la place :
#           9 à 15 fois sur 40 avec elle)
#         3 Series S, DLSS Qualité + génération d'images 2x         19,6 calculées, 40 affichées (5e centile 24)
#         Sous 20 : les plans de cinématique les plus chargés (5 000 à 7 600 dessins par image), où le thread de
#         soumission passe 75 à 95 ms par image à tenir à jour les copies de la mémoire du jeu.
#         4 et 5 Series X en 1920x1080 natif + génération d'images 2x (non mesurés)
# Essayés sans génération et laissés de côté : le tas de constantes lu en place (19,4, 5e centile 11,1), avec les
# fenêtres dans la Resizable BAR (17,0, 5e centile 3,2), deux images d'avance (19,5, 5e centile 3,9).
param(
    [ValidateSet('1', '2', '3', '4', '5')][string]$Mode = '1',
    [switch]$Check,
    [switch]$Shaders,
    [switch]$NoBackup,
    # Appelé par le lanceur (Vyron.exe, dossier launcher) : sortie en UTF-8, étapes marquées « @@etape … »
    # pour son écran de chargement, avancement des pipelines ligne à ligne, et aucune question (-GetDlss :
    # télécharger les fichiers DLSS s'ils manquent ; le lanceur l'a demandé avant).
    [switch]$Gui,
    [switch]$GetDlss
)
$ErrorActionPreference = 'Stop'
if ($Gui) { [Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false }
function Step([string]$Name) { if ($Gui) { Write-Host "@@etape $Name" } }
$repo = Split-Path $PSScriptRoot -Parent
$victory = Join-Path $repo 'target\release\victory.exe'
$sl = Join-Path $repo 'nvidia-sdk\Streamline\bin\x64'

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
    Write-Host "Jeu introuvable. Indique le dossier qui contient game_scarlett_master.exe dans victory.toml :"
    Write-Host "  [paths]"
    Write-Host "  game_dir = 'C:\chemin\vers\le\jeu'"
    exit 1
}

switch ($Mode) {
    # Sans génération d'images (ni prête) : sa mémoire va aux textures (la limite des textures passe de 80 à
    # 90 % du budget de la carte) et les images calculées sont celles qu'on voit.
    '1' { $opts = @{ SeriesS = $true; Dlss = 'performance'; NoFrameGenReady = $true }; $what = 'Series S, DLSS Performance, sans génération d''images (le plus fluide, textures complètes)' }
    '2' { $opts = @{ SeriesS = $true; Dlss = 'quality'; NoFrameGenReady = $true }; $what = 'Series S, DLSS Qualité, sans génération d''images (un peu plus net)' }
    '3' { $opts = @{ SeriesS = $true; Dlss = 'quality'; FrameGen = $true }; $what = 'Series S, DLSS Qualité + génération d''images 2x' }
    '4' { $opts = @{ Res = '1080'; Dlss = 'performance'; FrameGen = $true }; $what = 'Series X en 1920x1080 natif, DLSS Performance + génération d''images 2x (plus détaillé)' }
    '5' { $opts = @{ Res = '1080'; Dlss = 'quality'; FrameGen = $true }; $what = 'Series X en 1920x1080 natif, DLSS Qualité + génération d''images 2x' }
}
# La part de la carte pour les textures (mesuré le 2026-12-08, voir pc-settings.txt) : 75 % avec génération
# d'images (elle prend 1,5 à 2 Go de la carte).
# Sans elle (séries BJ-BK du 2026-12-10) : 768 Mo des fenêtres de l'allocateur du jeu (sommets, indices,
# constantes) vont dans la mémoire de la carte au lieu d'être lus par le bus. Les listes du jeu prennent
# 32,4-33,4 ms de carte au lieu de 36,1-36,8, pour 25,3-26,1 images/s au lieu de 24,3-24,5. La limite des
# textures passe de 86 à 93 % pour qu'elles gardent leur place (carte pleine 1 à 4 fois sur 38 comme avant,
# au plus 6,6 à 6,9 Go utilisés d'un budget de 7,1).
$opts.Base = if ($opts.FrameGen) { @{ VICTORY_TEXTURE_ROOM_PERCENT = '75' } } else { @{ VICTORY_TEXTURE_ROOM_PERCENT = '93'; VICTORY_CARD_WINDOWS_MB = '768' } }

# L'état du PC pour la génération d'images et la mémoire.
$hags = (Get-ItemProperty 'HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers' -Name HwSchMode -ErrorAction SilentlyContinue).HwSchMode
$hagsOff = ($hags -eq 1) -or ($null -eq $hags -and [Environment]::OSVersion.Version.Build -lt 22000)
$os = Get-CimInstance Win32_OperatingSystem
$commitGB = [math]::Round($os.TotalVirtualMemorySize / 1MB, 1)
$ramGB = [math]::Round($os.TotalVisibleMemorySize / 1MB, 1)

if ($Check) {
    Write-Host "dépôt    : $repo"
    Write-Host "jeu      : $gameExe"
    Write-Host "mode     : $Mode ($what)"
    Write-Host "compilé  : $(if (Test-Path $victory) { (Get-Item $victory).LastWriteTime } else { 'non (compilé au premier lancement)' })"
    Write-Host "DLSS     : $(if (Test-Path (Join-Path $sl 'sl.interposer.dll')) { 'présent' } else { 'absent (proposé au lancement)' })"
    Write-Host "HAGS     : $(if ($hagsOff) { 'désactivé : la génération d''images ne marchera pas' } else { 'activé' })"
    Write-Host "mémoire  : $ramGB Go de RAM, $commitGB Go de mémoire validable (RAM + fichier d'échange)"
    # Le cache de shaders du pilote NVIDIA, plafonné par application : un fichier plein n'en garde plus.
    # Les pilotes récents le découpent en fichiers de 256 à 512 Mo : c'est le total qui compte.
    $dx = @(Get-ChildItem "$env:LOCALAPPDATA\NVIDIA\DXCache" -File -ErrorAction SilentlyContinue)
    $dxGB = [math]::Round((($dx | Measure-Object Length -Sum).Sum) / 1GB, 1)
    Write-Host "cache    : cache de shaders NVIDIA $dxGB Go ($($dx.Count) fichiers)"
    if ($dxGB -ge 1.8) {
        Write-Host '           Proche ou au-delà de 2 Go : si la taille du cache n''est pas Illimitée, le pilote n''y range'
        Write-Host '           plus rien et des pipelines se recompilent à chaque partie (saccades). Panneau de configuration'
        Write-Host '           NVIDIA > Gérer les paramètres 3D > Taille du cache de shaders : Illimitée.'
    }
    exit 0
}
if (Get-Process victory -ErrorAction SilentlyContinue) { Write-Host 'Le jeu tourne déjà. Ferme-le d''abord.'; exit 1 }

# 2. Sauvegarde des parties, vérifiée fichier par fichier ; les 5 plus récentes sont gardées.
if (-not $NoBackup) {
    Step 'sauvegarde'
    $src =Join-Path $env:LOCALAPPDATA 'victory\data\7952987A'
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

# 3. Les fichiers DLSS et génération d'images de NVIDIA : demandés une fois.
if (-not (Test-Path (Join-Path $sl 'sl.interposer.dll'))) {
    Write-Host ''
    Write-Host 'Les fichiers DLSS et génération d''images de NVIDIA ne sont pas là (environ 70 Mo,'
    Write-Host 'téléchargés depuis github.com/NVIDIA-RTX/Streamline, sous la licence de NVIDIA).'
    $answer = if ($Gui) { if ($GetDlss) { 'o' } else { 'n' } } else { Read-Host 'Les télécharger maintenant ? (O/N)' }
    if ($answer -match '^[oOyY]') {
        Step 'dlss'
        try { &(Join-Path $PSScriptRoot 'get-nvidia-sdks.ps1') }
        catch { Write-Host "Échec ($($_.Exception.Message)) : le jeu tourne sans DLSS ni génération d'images." }
    } else {
        Write-Host 'Sans eux, le jeu utilise sa propre mise à l''échelle, sans génération d''images.'
    }
}
if ($opts.FrameGen -and $hagsOff) {
    Write-Host 'La planification GPU à accélération matérielle est désactivée : la génération d''images ne'
    Write-Host 'marchera pas (Paramètres > Système > Écran > Graphiques > Paramètres par défaut).'
}
if ($commitGB -lt 48) {
    Write-Host ''
    Write-Host "Mémoire validable : $commitGB Go (RAM + fichier d'échange). Le jeu peut en demander plus de 30 :"
    Write-Host "s'il se ferme seul (erreur 1455), mets un fichier d'échange fixe de 32 Go sur C:"
    Write-Host "(Paramètres > Système > Informations système > Paramètres avancés > Performances > Avancé)."
}

# La compilation, la première fois (ou si target\release\victory.exe a été effacé).
if (-not (Test-Path $victory)) {
    Step 'compilation'
    Write-Host 'Première fois : compilation de la couche (quelques minutes) ...'
    Push-Location $repo
    try { cargo build --release --locked -p victory } finally { Pop-Location }
    if (-not (Test-Path $victory)) { Write-Host "La compilation n'a pas produit $victory."; exit 1 }
}

# 4. Les shaders du jeu traduits à l'avance, une fois par compilation (sinon des objets manquent et l'image
# saccade le temps que chacun soit traduit en jouant).
$mark = Join-Path $env:LOCALAPPDATA 'victory\fusion-shaders.txt'
$stamp = [string](Get-Item $victory).LastWriteTimeUtc.Ticks
$done = if (Test-Path $mark) { (Get-Content $mark -TotalCount 1) } else { '' }
# Ces deux étapes préparent seulement : si l'une échoue, le jeu se lance quand même. ($ErrorActionPreference
# 'Stop' faisait d'un message d'erreur de victory.exe un arrêt du script : le jeu ne démarrait plus.)
$ErrorActionPreference = 'Continue'
if ($Shaders -or $done -ne $stamp) {
    Step 'shaders'
    Write-Host'Traduction des shaders du jeu à l''avance (quelques minutes, une fois par compilation) ...'
    $env:VICTORY_HOST_WAVE = '32'   # NVIDIA : vagues de 32
    Push-Location $repo
    try {
        & $victory shaders
        if ($LASTEXITCODE -eq 0) { Set-Content -Path $mark -Value $stamp -Encoding ASCII }
        else { Write-Host "La traduction des shaders s'est arrêtée (code $LASTEXITCODE) : elle reprendra au prochain lancement." }
    }
    catch { Write-Host "La traduction des shaders a échoué ($($_.Exception.Message)) : le jeu se lance quand même." }
    finally { Pop-Location; Remove-Item Env:VICTORY_HOST_WAVE -ErrorAction SilentlyContinue }
}
# Les pipelines que les parties d'avant ont dessinées et que le pilote n'a pas encore faites (environ une
# seconde quand il n'y en a pas ; quelques minutes après une mise à jour du pilote ou de la couche).
Step 'pipelines'
Write-Host 'Pipelines des parties précédentes ...'
$env:VICTORY_HOST_WAVE = '32'
$env:VICTORY_LOG = 'warn'
Push-Location $repo
try {
    # Le lanceur montre l'avancement (« 3000 of 8000, 41 s ») : toutes les lignes ; la console, la dernière.
    if ($Gui) { & $victory warm --used 2>$null | ForEach-Object { "$_" } }
    else { & $victory warm --used 2>$null | Select-Object -Last 1 }
    if ($LASTEXITCODE -ne 0) { Write-Host "Les pipelines d'avance n'ont pas été faites (code $LASTEXITCODE) : le jeu se lance quand même." }
}
catch { Write-Host "Les pipelines d'avance ont échoué ($($_.Exception.Message)) : le jeu se lance quand même." }
finally { Pop-Location; Remove-Item Env:VICTORY_HOST_WAVE, Env:VICTORY_LOG -ErrorAction SilentlyContinue }
if ($Shaders) { exit 0 }

# 5. Lancement.
Step 'lancement'
Write-Host ''
Write-Host "Lancement : $what"
Write-Host 'En jeu : F1 menu des réglages, F3 statistiques. Garde cette fenêtre ouverte pendant la partie.'
Write-Host 'Les choix enregistrés dans le menu F1 passent avant ce mode (option R de Jouer.cmd pour les effacer).'
$ErrorActionPreference = 'Continue'
# Pour le lanceur : « Enregistrer et relancer » du menu F1 laisse ce fichier et finit la partie ; le lanceur
# relance le jeu lui-même (pas de console PowerShell à part).
if ($Gui) { $opts.More = @{ VICTORY_LAUNCHER_RESTART = (Join-Path $env:LOCALAPPDATA 'victory\lanceur-relance.txt') } }
& (Join-Path $PSScriptRoot 'play-foxhound.ps1') -Exe $gameExe -Build release @opts
if ($Gui) { Write-Host "@@fin $LASTEXITCODE" }
