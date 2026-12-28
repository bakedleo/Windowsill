# Puts a release from git.szehner.com on GitHub too, with the same files and notes. The commits and tags get there
# through the mirror of Forgejo; releases do not, so tools/release.ps1 calls this at its end.
#   tools/github.ps1 -SetToken         asks for the address of the GitHub repository and for a token, and keeps them
#   tools/github.ps1 -Tag v1.0.0       makes the GitHub release (from 1.0.0 on; nothing happens when it is there already)
# The token is a fine-grained one for this repository, with "Contents: Read and write". It is kept outside the
# repository, encrypted by Windows for this user on this PC, and is never printed.
param([switch]$SetToken, [string]$Tag)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"
$kept = Join-Path $HOME ".windowsill\github.json"

function Invoke-GitHub([string]$Method, [string]$Url, [securestring]$Token, $Body, [string]$File) {
    $a = @{
        Method = $Method; Uri = $Url; Authentication = "Bearer"; Token = $Token; UserAgent = "windowsill-release"
        Headers = @{ Accept = "application/vnd.github+json"; "X-GitHub-Api-Version" = "2022-11-28" }
    }
    if ($File) { $a.InFile = $File; $a.ContentType = "application/octet-stream" }
    elseif ($Body) { $a.Body = [Text.Encoding]::UTF8.GetBytes(($Body | ConvertTo-Json)); $a.ContentType = "application/json; charset=utf-8" }
    try { Invoke-RestMethod @a }
    catch {
        $code = [int]$_.Exception.Response.StatusCode
        if ($code -eq 404 -and $Method -eq "Get") { return $null }
        $why = switch ($code) { 401 { "the token is wrong or has expired" } 403 { "the token may not do this" } default { $_.Exception.Message } }
        throw "GitHub: $why ($Method $($Url -replace '\?.*'))"
    }
}

if ($SetToken) {
    $where = (Read-Host "Address of the GitHub repository (https://github.com/owner/name)").Trim()
    if ($where -notmatch '^(?:https://github\.com/)?([\w.-]+/[\w.-]+?)(?:\.git)?/?$') { throw "that is no address of a GitHub repository" }
    $name = $Matches[1]
    $token = Read-Host "Token (it does not show while you paste it)" -AsSecureString
    if (-not $token.Length) { throw "no token entered" }
    $r = Invoke-GitHub Get "https://api.github.com/repos/$name" $token
    if (-not $r) { throw "this token does not reach $name" }
    if (-not $r.permissions.push) { throw "this token cannot write to $name" }
    New-Item -ItemType Directory -Force (Split-Path $kept) | Out-Null
    @{ repo = $r.full_name; token = ($token | ConvertFrom-SecureString) } | ConvertTo-Json | Set-Content $kept -Encoding utf8
    Write-Host "Saved. Releases go to https://github.com/$($r.full_name) from now on."
    return
}

if ($Tag -notmatch '^v(\d+)\.\d+\.\d+(-[\w.]+)?$') { throw "which release? (-Tag v1.0.0)" }
if ([int]$Matches[1] -lt 1) { throw "releases before 1.0.0 do not go to GitHub" }
if (-not (Test-Path $kept)) { throw "no GitHub token yet: run tools/github.ps1 -SetToken" }
$set = Get-Content $kept -Raw | ConvertFrom-Json
$token = $set.token | ConvertTo-SecureString
$api = "https://api.github.com/repos/$($set.repo)"

# The mirror comes first: a release made without its tag would put a tag of its own on whatever is there
$commit = ((git -C $PSScriptRoot ls-remote origin "refs/tags/$Tag") -split "\s+")[0]
if (-not $commit) { throw "git.szehner.com has no tag $Tag" }
$there = $null
for ($i = 0; $i -lt 20 -and -not $there; $i++) {
    if ($i) { Start-Sleep 15 }
    $there = Invoke-GitHub Get "$api/git/ref/tags/$Tag" $token
}
if (-not $there) { throw "$($set.repo) has no tag ${Tag}: the mirror has not run" }
if ($there.object.sha -ne $commit) { throw "tag $Tag is another commit on GitHub" }
if (Invoke-GitHub Get "$api/releases/tags/$Tag" $token) { Write-Host "$Tag is on GitHub already"; return }

$rel = Invoke-RestMethod "https://git.szehner.com/api/v1/repos/claude/windowsill/releases/tags/$Tag"
$files = Join-Path ([IO.Path]::GetTempPath()) "windowsill-github-$PID"
New-Item -ItemType Directory $files | Out-Null
$new = $null
try {
    foreach ($a in $rel.assets) {
        $f = Join-Path $files (Split-Path $a.name -Leaf)
        Invoke-WebRequest $a.browser_download_url -OutFile $f
        if ((Get-Item $f).Length -ne $a.size) { throw "$($a.name) did not arrive whole" }
    }
    foreach ($s in Get-ChildItem $files -Filter *.sha256) {
        $want = ((Get-Content $s -Raw) -split "\s+")[0]
        if ((Get-FileHash ($s.FullName -replace '\.sha256$') -Algorithm SHA256).Hash -ne $want) { throw "$($s.BaseName) is not what was released" }
    }
    # (a draft until every file is there, so that nobody finds half a release)
    $new = Invoke-GitHub Post "$api/releases" $token @{ tag_name = $Tag; name = $rel.name; body = $rel.body; prerelease = $rel.prerelease; draft = $true }
    foreach ($a in $rel.assets) {
        $null = Invoke-GitHub Post "https://uploads.github.com/repos/$($set.repo)/releases/$($new.id)/assets?name=$([uri]::EscapeDataString($a.name))" $token $null (Join-Path $files $a.name)
        Write-Host "uploaded $($a.name) to GitHub"
    }
    $done = Invoke-GitHub Patch "$api/releases/$($new.id)" $token @{ draft = $false }
    $new = $null
    Write-Host "on GitHub: $($done.html_url)"
}
finally {
    if ($new) { try { $null = Invoke-GitHub Delete "$api/releases/$($new.id)" $token } catch { Write-Host "an unfinished draft of $Tag is left on GitHub" } }
    Remove-Item $files -Recurse -Force -Confirm:$false
}
