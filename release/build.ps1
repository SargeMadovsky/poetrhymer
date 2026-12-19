param(
    [Parameter(Mandatory=$true)][string]$SigningSeed,
    [string]$Iscc = 'ISCC.exe'
)
$ErrorActionPreference = 'Stop'
$SigningSeed = (Resolve-Path -LiteralPath $SigningSeed).Path
Set-Location (Split-Path $PSScriptRoot -Parent)
$releaseVersion = (Select-String -LiteralPath Cargo.toml -Pattern '^version = "([^"]+)"').Matches[0].Groups[1].Value
cargo test --release --locked
if ($LASTEXITCODE -ne 0) { throw 'Tests failed' }
cargo build --release --locked --bin poetrhymer --target-dir target
if ($LASTEXITCODE -ne 0) { throw 'Build failed' }
python tools\verify_windows_icon.py target\release\poetrhymer.exe
if ($LASTEXITCODE -ne 0) { throw 'Invalid Windows resources' }
if ((Get-Item -LiteralPath target\release\poetrhymer.exe).VersionInfo.ProductVersion -ne $releaseVersion) {
    throw 'Binary version does not match Cargo.toml'
}
New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item -LiteralPath target\release\poetrhymer.exe -Destination dist\Poetrhymer.exe
Copy-Item -LiteralPath LICENSE -Destination dist\LICENSE.txt
Copy-Item -LiteralPath release\THIRD_PARTY_NOTICES.txt -Destination dist\THIRD_PARTY_NOTICES.txt
& $Iscc "/DAppVersion=$releaseVersion" release\installer.iss
if ($LASTEXITCODE -ne 0) { throw 'Installer compilation failed' }
python release\sign.py --seed $SigningSeed --version $releaseVersion
if ($LASTEXITCODE -ne 0) { throw 'Release signing failed' }
