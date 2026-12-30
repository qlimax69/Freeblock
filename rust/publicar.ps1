# Compila, firma y deja en rust\publicar\ lo que hay que subir a la Release de GitHub.
# -NuevaClave crea la clave de firma (una sola vez). La privada queda fuera del repositorio.
param([switch]$NuevaClave)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Core
$clave = Join-Path $env:USERPROFILE '.freeblock\firma.key'
$publico = [Security.Cryptography.CngKeyBlobFormat]::EccPublicBlob
$privado = [Security.Cryptography.CngKeyBlobFormat]::EccPrivateBlob

if ($NuevaClave) {
    if (Test-Path $clave) { throw "Ya existe $clave. Si la cambias, las apps instaladas rechazarán las versiones nuevas." }
    $opciones = New-Object Security.Cryptography.CngKeyCreationParameters
    $opciones.ExportPolicy = [Security.Cryptography.CngExportPolicies]::AllowPlaintextExport
    $key = [Security.Cryptography.CngKey]::Create([Security.Cryptography.CngAlgorithm]::ECDsaP256, $null, $opciones)
    New-Item -ItemType Directory -Force (Split-Path $clave) | Out-Null
    [IO.File]::WriteAllBytes($clave, $key.Export($privado))
    "Clave creada en $clave. Haz una copia en un sitio seguro y no la subas a ningún lado."
    "Clave pública para PUBLIC_KEY en src\update.rs:"
    ($key.Export($publico) | ForEach-Object { $_.ToString('x2') }) -join ''
    return
}

if (-not (Test-Path $clave)) { throw "No está la clave privada en $clave." }
$key = [Security.Cryptography.CngKey]::Import([IO.File]::ReadAllBytes($clave), $privado)
$hex = ($key.Export($publico) | ForEach-Object { $_.ToString('x2') }) -join ''
if (-not (Get-Content "$PSScriptRoot\src\update.rs" -Raw).Contains($hex)) {
    throw 'La clave privada no corresponde a la PUBLIC_KEY de src\update.rs.'
}
$version = [regex]::Match((Get-Content "$PSScriptRoot\Cargo.toml" -Raw), '(?m)^version = "(\d+\.\d+\.\d+)"').Groups[1].Value
if (-not $version) { throw 'No encuentro la versión en Cargo.toml.' }

cargo build --release --manifest-path "$PSScriptRoot\Cargo.toml"
if ($LASTEXITCODE) { throw 'La compilación ha fallado.' }

$out = "$PSScriptRoot\publicar"
New-Item -ItemType Directory -Force $out | Out-Null
# Directamente de lo recién compilado: las copias de rust\ fallan si están abiertas y se quedarían viejas.
foreach ($nombre in 'Freeblock-Setup.exe', 'Freeblock-Portable.exe') { Copy-Item "$PSScriptRoot\target\release\freeblock.exe" "$out\$nombre" -Force }
[IO.File]::WriteAllText("$out\version.txt", $version)
# Se firma la versión junto al archivo: así no se puede hacer pasar un instalador viejo por nuevo.
$datos = [Text.Encoding]::ASCII.GetBytes("$version`n") + [IO.File]::ReadAllBytes("$out\Freeblock-Setup.exe")
$firmante = New-Object Security.Cryptography.ECDsaCng $key
[IO.File]::WriteAllBytes("$out\Freeblock-Setup.exe.sig", $firmante.SignData([byte[]]$datos))

"Versión $version lista en $out. Para publicarla (con tu cuenta activa en gh):"
"  gh release create v$version --repo qlimax69/Freeblock --title v$version --generate-notes (Get-ChildItem '$out').FullName"
