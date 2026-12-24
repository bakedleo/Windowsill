# Windowsill release key.
#   tools/release-key.ps1 -New                 makes the key (once): secret -> %USERPROFILE%\.windowsill\release-key.dpapi
#                                              (DPAPI, this Windows user on this PC only), public -> assets\release.pub.b64
#   tools/release-key.ps1 -Sign <file> -Version <v>   writes <file>.minisig
#   tools/release-key.ps1 -ExportKey <file>    password-protected backup of the secret (AES-256, PBKDF2)
param([switch]$New, [string]$Sign, [string]$Version, [string]$ExportKey)
$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Security
$repo = Resolve-Path (Join-Path $PSScriptRoot "..")
$dir = Join-Path $HOME ".windowsill"
$keyFile = Join-Path $dir "release-key.dpapi"
$mjs = Join-Path $PSScriptRoot "minisign.mjs"

function Invoke-Node([string]$arguments, [string]$stdin) {
    $psi = [Diagnostics.ProcessStartInfo]::new("node", $arguments)
    $psi.RedirectStandardInput = $true; $psi.RedirectStandardOutput = $true; $psi.UseShellExecute = $false
    $p = [Diagnostics.Process]::Start($psi)
    if ($stdin) { $p.StandardInput.Write($stdin) }
    $p.StandardInput.Close()
    $out = $p.StandardOutput.ReadToEnd(); $p.WaitForExit()
    if ($p.ExitCode) { throw "node failed ($($p.ExitCode))" }
    return $out
}

function Get-Secret {
    $bytes = [Security.Cryptography.ProtectedData]::Unprotect([IO.File]::ReadAllBytes($keyFile), $null, "CurrentUser")
    $b64 = [Convert]::ToBase64String($bytes); [Array]::Clear($bytes, 0, $bytes.Length)
    return $b64
}

if ($New) {
    if (Test-Path $keyFile) { throw "a key already exists at $keyFile" }
    New-Item -ItemType Directory -Force $dir | Out-Null
    $k = Invoke-Node "`"$mjs`" keygen" "" | ConvertFrom-Json
    $secret = [Convert]::FromBase64String($k.secret)
    [IO.File]::WriteAllBytes($keyFile, [Security.Cryptography.ProtectedData]::Protect($secret, $null, "CurrentUser"))
    [Array]::Clear($secret, 0, $secret.Length)
    [IO.File]::WriteAllText((Join-Path $repo "assets\release.pub.b64"), $k.public + "`n")
    [IO.File]::WriteAllText((Join-Path $dir "release.pub.b64"), $k.public + "`n")
    Write-Host "release key made; public key: $($k.public)"
    return
}
if ($ExportKey) {
    $password = Read-Host "Password for the backup" -AsSecureString
    $plain = [Net.NetworkCredential]::new("", $password).Password
    $key = [Convert]::FromBase64String((Get-Secret))
    $salt = [Security.Cryptography.RandomNumberGenerator]::GetBytes(16)
    $derive = [Security.Cryptography.Rfc2898DeriveBytes]::new($plain, $salt, 600000, "SHA256")
    $aes = [Security.Cryptography.Aes]::Create(); $aes.Key = $derive.GetBytes(32); $aes.GenerateIV()
    $cipher = $aes.CreateEncryptor().TransformFinalBlock($key, 0, $key.Length)
    [IO.File]::WriteAllBytes($ExportKey, $salt + $aes.IV + $cipher)
    Write-Host "key backup written to $ExportKey"
    return
}
if ($Sign) {
    if (-not $Version) { throw "-Version is needed" }
    Invoke-Node "`"$mjs`" sign `"$Sign`" $Version" (Get-Secret) | Write-Host
    return
}
throw "use -New, -Sign <file> -Version <v>, or -ExportKey <file>"
