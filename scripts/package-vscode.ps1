[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string]$Compiler,
    [Parameter(Mandatory)] [string]$Version,
    [string]$OutputDirectory = 'dist',
    [string]$Scratch = ($env:RUNNER_TEMP ?? [IO.Path]::GetTempPath())
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (-not $IsWindows -or $Version -cnotmatch '\A0\.1\.(0|[1-9][0-9]*)\z') {
    throw 'Packaging requires Windows and an Oak 0.1.N version.'
}
$compilerPath = (Resolve-Path -LiteralPath $Compiler).Path
if ((& $compilerPath --version).Trim() -cne "oak $Version") {
    throw "The bundled compiler must report 'oak $Version'."
}
$probe = 'function main(process: CurrentProcess) -> Int32 { return 0; }' | & $compilerPath editor | ConvertFrom-Json
if ($probe.diagnostics.Count -ne 0 -or $probe.symbols[0].name -cne 'main') {
    throw 'The bundled compiler must support the Oak editor protocol.'
}

$root = Split-Path -Parent $PSScriptRoot
$extension = Join-Path $root 'extension/vscode'
$output = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
$stage = Join-Path $Scratch "oak-vscode-$([Guid]::NewGuid())"
$asset = Join-Path $output "oak-$Version-win32-x64.vsix"
$null = New-Item -ItemType Directory -Path $stage
try {
    Get-ChildItem -LiteralPath $extension -Force | Where-Object {
        $_.Name -cnotin @('bin', 'node_modules', 'test', 'scripts')
    } | Copy-Item -Destination $stage -Recurse
    $null = New-Item -ItemType Directory -Path (Join-Path $stage 'bin')
    Copy-Item -LiteralPath $compilerPath -Destination (Join-Path $stage 'bin/oak.exe')
    $manifestPath = Join-Path $stage 'package.json'
    $manifest = Get-Content -LiteralPath $manifestPath -Raw | ConvertFrom-Json
    $manifest.version = $Version
    $manifest | ConvertTo-Json -Depth 30 | Set-Content -LiteralPath $manifestPath -Encoding utf8
    Push-Location $stage
    try {
        $candidate = Join-Path $stage (Split-Path -Leaf $asset)
        npx.cmd --yes --package=@vscode/vsce@4.1.1 -- vsce package --target win32-x64 --no-dependencies --out $candidate | Out-Host
        $null = New-Item -ItemType Directory -Force -Path $output
        Copy-Item -LiteralPath $candidate -Destination $asset
    } finally {
        Pop-Location
    }
    Write-Output $asset
} finally {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
