# Builds, signs and publishes a Windowsill release on git.szehner.com: the app (zip and installer) and the
# Home Assistant integration (windowsill-ha.zip, which HACS installs). Both have the same version.
#   tools/release.ps1 -Notes notes.md              version from Cargo.toml; 0.x and "-mN" versions go out as pre-releases
#   tools/release.ps1 -Notes notes.md -DryRun      build, zip and sign only (dist\)
# Run with PowerShell 7 (pwsh). Needs: the release key (tools/release-key.ps1 -New, once), the "Zehner Software"
# certificate that all our apps share (~/.zehner-signing: only this Windows user on this PC can use it)
# and the Forgejo token in ~/.ssh/forgejo_claude.token (never printed).
param([Parameter(Mandatory)] [string]$Notes, [switch]$DryRun)
$ErrorActionPreference = "Stop"
$repo = Resolve-Path (Join-Path $PSScriptRoot "..")
Set-Location $repo
# Windows' own signature. It changes the file, so it comes before any checksum. The app does not look at it when
# it updates: that is what the .minisig files are for, and not every PC knows the certificate.
$codesign = Join-Path $HOME ".zehner-signing\codesign.ps1"
if (-not (Test-Path $codesign)) { throw "no ${codesign}: releases are made on the PC that has the certificate" }
function Set-CodeSignature([string]$file) {
    pwsh -NoProfile -File $codesign -Sign $file
    if ($LASTEXITCODE) { throw "signing $file failed" }
}

$version = (Select-String -Path Cargo.toml -Pattern '^version\s*=\s*"([^"]+)"' | Select-Object -First 1).Matches[0].Groups[1].Value
$tag = "v$version"
$pre = $version.Contains("-") -or $version.StartsWith("0.")
$manifest = Get-Content custom_components\windowsill\manifest.json -Raw | ConvertFrom-Json
if ($manifest.version -ne $version) { throw "manifest.json has version $($manifest.version), Cargo.toml $version" }
# (HAIGS installs from the source archive, and refuses it when there is a second manifest.json in it)
$manifests = @(git ls-files | Where-Object { (Split-Path $_ -Leaf) -eq "manifest.json" })
if ($manifests.Count -ne 1) { throw "there must be exactly one manifest.json in the repository: $manifests" }
Write-Host "Windowsill $version ($(if ($pre) { 'pre-release' } else { 'release' }))"

if (-not $DryRun) {
    if (git status --porcelain) { throw "commit first: the working tree has changes" }
    $head = (git rev-parse HEAD).Trim()
    $remote = (git ls-remote origin refs/heads/main) -split "\s+" | Select-Object -First 1
    if ($remote -ne $head) { throw "push main first (origin/main is $remote, HEAD is $head)" }
}

cargo test --lib --quiet
if ($LASTEXITCODE) { throw "tests failed" }
# (the programs name the source files they were made from: without the folders of this PC)
$flags = "--remap-path-prefix=$HOME=~", "--remap-path-prefix=$repo=windowsill", "-Clink-arg=/PDBALTPATH:%_PDB%"
$env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
cargo build --release
$built = $LASTEXITCODE
$env:CARGO_ENCODED_RUSTFLAGS = $null
if ($built) { throw "build failed" }
foreach ($f in "target\release\windowsill.exe", "target\release\WindowsillService.exe") {
    $text = [Text.Encoding]::Latin1.GetString([IO.File]::ReadAllBytes((Join-Path $repo $f)))
    foreach ($p in $HOME, $HOME.Replace("\", "/")) {
        if ($text.Contains($p, [StringComparison]::OrdinalIgnoreCase)) { throw "$f names a folder of this user" }
    }
}

$dist = Join-Path $repo "dist"
$stage = Join-Path $dist "stage"
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Force $stage | Out-Null
# (with the capital: Task Manager shows the name of the file)
Copy-Item target\release\windowsill.exe (Join-Path $stage "Windowsill.exe")
Set-CodeSignature (Join-Path $stage "Windowsill.exe")
# The background service. It is installed with administrator rights, and only if this signature is right
$service = Join-Path $stage "WindowsillService.exe"
Copy-Item target\release\WindowsillService.exe $service
Set-CodeSignature $service
& (Join-Path $PSScriptRoot "release-key.ps1") -Sign $service -Version $version
if (-not (Test-Path "$service.minisig")) { throw "signing the service failed" }
Copy-Item README.md, LICENSE, THIRD-PARTY.md, assets\mdi-license.txt $stage
# The notices of the libraries inside the programs
node (Join-Path $PSScriptRoot "notices.mjs") (Join-Path $stage "THIRD-PARTY.md")
if ($LASTEXITCODE) { throw "the notices of the libraries are not complete" }
# What teaches the installed uninstaller about this version goes into the zip too, for in-app updates
$iscc = Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"
if (-not (Test-Path $iscc)) { $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
$numeric = ($version -split "-")[0]
$un = Join-Path $dist "uninstaller"
& $iscc /Qp "/DUninstallerOnly" "/DAppVer=$version" "/DFileVer=$numeric" "/DOutDir=$un" (Join-Path $repo "installer\windowsill.iss")
if ($LASTEXITCODE) { throw "uninstaller build failed" }
Set-CodeSignature (Join-Path $un "uninstaller.exe")
Copy-Item (Join-Path $un "uninstaller.exe") (Join-Path $stage "uninstaller.bin")

$zipName = "windowsill-windows-x64.zip"
$zip = Join-Path $dist $zipName
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip -CompressionLevel Optimal
$hash = (Get-FileHash $zip -Algorithm SHA256).Hash.ToLower()
Set-Content -Path "$zip.sha256" -Value "$hash  $zipName" -NoNewline -Encoding ascii
& (Join-Path $PSScriptRoot "release-key.ps1") -Sign $zip -Version $version
if (-not (Test-Path "$zip.minisig")) { throw "signing failed" }
Write-Host "dist ready: $zipName  sha256 $hash"

# The integration: its files at the top of the zip, as HACS wants them
$ha = Join-Path $dist "windowsill-ha.zip"
$parts = Join-Path $dist "ha"
New-Item -ItemType Directory $parts | Out-Null
Copy-Item custom_components\windowsill\* $parts -Recurse -Exclude __pycache__
Compress-Archive -Path (Join-Path $parts "*") -DestinationPath $ha -CompressionLevel Optimal
$hahash = (Get-FileHash $ha -Algorithm SHA256).Hash.ToLower()
Write-Host "integration ready: windowsill-ha.zip  sha256 $hahash"

# Per-user installer (Inno Setup); version info needs plain numbers
& $iscc /Qp "/DAppVer=$version" "/DFileVer=$numeric" "/DSrcDir=$stage" "/DOutDir=$dist" (Join-Path $repo "installer\windowsill.iss")
if ($LASTEXITCODE) { throw "installer build failed" }
$setup = Join-Path $dist "windowsill-setup-x64.exe"
Set-CodeSignature $setup
$shash = (Get-FileHash $setup -Algorithm SHA256).Hash.ToLower()
Set-Content -Path "$setup.sha256" -Value "$shash  windowsill-setup-x64.exe" -NoNewline -Encoding ascii
& (Join-Path $PSScriptRoot "release-key.ps1") -Sign $setup -Version $version
if (-not (Test-Path "$setup.minisig")) { throw "signing the installer failed" }
Write-Host "installer ready: sha256 $shash"

# As the app will see them: what was signed, and the service as it comes out of the zip
$out = Join-Path $dist "check"
Expand-Archive $zip $out
foreach ($f in @($zip, $setup, (Join-Path $out "WindowsillService.exe"))) {
    node (Join-Path $PSScriptRoot "minisign.mjs") verify $f $version (Join-Path $repo "assets\release.pub.b64")
    if ($LASTEXITCODE) { throw "the signature of $f is wrong" }
}
if ($DryRun) { return }

$token = (Get-Content (Join-Path $HOME ".ssh\forgejo_claude.token") -Raw).Trim()
$api = "https://git.szehner.com/api/v1/repos/claude/windowsill"
$headers = @{ Authorization = "token $token" }
$body = @{
    tag_name         = $tag
    target_commitish = "main"
    name             = "Windowsill $version"
    # (the store reads the checksum of the integration from this line; there must be only one)
    body             = [IO.File]::ReadAllText((Resolve-Path $Notes)).TrimEnd() + "`n`nSHA-256: $hahash`n"
    prerelease       = $pre
    draft            = $false
} | ConvertTo-Json
$rel = Invoke-RestMethod -Method Post -Uri "$api/releases" -Headers $headers -ContentType "application/json; charset=utf-8" -Body ([Text.Encoding]::UTF8.GetBytes($body))
foreach ($f in @($zip, "$zip.sha256", "$zip.minisig", $setup, "$setup.sha256", "$setup.minisig", $ha)) {
    $name = Split-Path $f -Leaf
    $form = @{ attachment = Get-Item $f }
    Invoke-RestMethod -Method Post -Uri "$api/releases/$($rel.id)/assets?name=$name" -Headers $headers -Form $form | Out-Null
    Write-Host "uploaded $name"
}
$token = $null
Write-Host "published: https://git.szehner.com/claude/windowsill/releases/tag/$tag"

# The copy on GitHub, where the app looks for updates (up to 1.0.1 it looked at the release above).
# Whatever goes wrong there, the release above stands
if (-not $version.StartsWith("0.")) {
    try { & (Join-Path $PSScriptRoot "github.ps1") -Tag $tag }
    catch { Write-Warning "not on GitHub: $($_.Exception.Message). The app is not offered this version until you run: tools/github.ps1 -Tag $tag" }
}

# What tests and trials have built since the last release only takes up space: it grows by gigabytes a day
$debug = Join-Path (Get-Location) "target\debug"
if (Test-Path $debug) {
    Remove-Item $debug -Recurse -Force -Confirm:$false -ErrorAction SilentlyContinue
    if (Test-Path $debug) { Write-Host "some of the old debug build is in use and stays" } else { Write-Host "old debug build cleared" }
}
# (every version leaves its own programs behind here; the libraries stay, so that the next release is quick)
Remove-Item (Join-Path (Get-Location) "target\release\build\windowsill") -Recurse -Force -Confirm:$false -ErrorAction SilentlyContinue
