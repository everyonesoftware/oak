[CmdletBinding()]
param(
    [switch]$VerifyOnly,
    [string]$GccBin,
    [ValidateSet('1.93.0-x86_64-pc-windows-msvc', '1.93.0-x86_64-pc-windows-gnu')]
    [string]$Toolchain = '1.93.0-x86_64-pc-windows-msvc'
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Remove-Item Env:GH_TOKEN -ErrorAction SilentlyContinue
$root = Split-Path -Parent $PSScriptRoot
$work = Join-Path ($env:RUNNER_TEMP ?? [IO.Path]::GetTempPath()) "oak-release-$([Guid]::NewGuid())"
Push-Location $root
try {
    if (-not $VerifyOnly) {
        $source = (git rev-parse HEAD).Trim()
        if ((git rev-parse --show-prefix) -or (git rev-parse --is-shallow-repository) -cne 'false' -or
            ($env:GITHUB_SHA -and $env:GITHUB_SHA -cne $source)) {
            throw 'The build requires the exact source SHA in a full checkout.'
        }
        $count = (git rev-list --count HEAD).Trim()
        if ($count -cnotmatch '\A[1-9][0-9]*\z' -or $env:RELEASE_VERSION -cne "0.1.$count") {
            throw "Unexpected release version; expected 0.1.$count."
        }
        if ($env:RELEASE_ARTIFACT_DIR -cne 'dist/windows') { throw 'Unexpected release staging directory.' }
        $env:OAK_RELEASE_VERSION = $env:RELEASE_VERSION
    } else {
        Remove-Item Env:OAK_RELEASE_VERSION -ErrorAction SilentlyContinue
    }

    $null = New-Item -ItemType Directory -Path $work
    if (-not $GccBin) {
        $package = Join-Path $work 'w64devkit.exe'
        curl.exe --fail --silent --show-error --location --retry 4 --retry-all-errors --max-time 120 `
            --output $package 'https://github.com/skeeto/w64devkit/releases/download/v2.5.0/w64devkit-x64-2.5.0.7z.exe'
        if ((Get-FileHash -LiteralPath $package -Algorithm SHA256).Hash.ToLowerInvariant() -cne
            '7ac8f55befb93720f048f2c788704543fbc632c0164a8239ecbdefc9559481c5') {
            throw 'w64devkit download has an unexpected SHA-256.'
        }
        # The GUI self-extractor must finish before GCC is resolved.
        $extract = Start-Process -FilePath $package -ArgumentList '-y' -WorkingDirectory $work -Wait -PassThru
        if ($extract.ExitCode -ne 0) { throw "w64devkit extraction failed ($($extract.ExitCode))." }
        $GccBin = Join-Path $work 'w64devkit/bin'
    }
    $GccBin = (Resolve-Path -LiteralPath $GccBin).Path
    if ((& (Join-Path $GccBin 'gcc.exe') -dumpmachine).Trim() -cne 'x86_64-w64-mingw32') {
        throw 'The native tests require Windows x64 MinGW-w64 GCC.'
    }
    $env:PATH = "$GccBin;$env:PATH"
    $env:CARGO_TARGET_DIR = Join-Path $work 'target'
    $env:RUSTFLAGS = if ($Toolchain.EndsWith('-gnu')) { '-C link-self-contained=yes' } else { '-C target-feature=+crt-static' }
    rustup toolchain install $Toolchain --no-self-update --profile minimal --component rustfmt --component clippy
    rustup run $Toolchain cargo fmt --check
    rustup run $Toolchain cargo clippy --locked --release --all-targets -- -D warnings
    # Integration tests exercise the release-profile CLI Cargo builds here; publish those exact bytes.
    rustup run $Toolchain cargo test --locked --release

    $testedCompiler = Join-Path $env:CARGO_TARGET_DIR 'release/oak.exe'

    if (-not $VerifyOnly) {
        $version = $env:OAK_RELEASE_VERSION
        $stage = Join-Path $root $env:RELEASE_ARTIFACT_DIR
        if (Test-Path -LiteralPath $stage) { throw "Release stage already exists: $stage" }
        $null = New-Item -ItemType Directory -Path $stage
        $asset = "oak-$version-windows-x64.exe"
        $executable = Join-Path $stage $asset
        Copy-Item -LiteralPath $testedCompiler -Destination $executable
        if ((& $executable --version).Trim() -cne "oak $version") { throw 'Packaged compiler reports the wrong version.' }
        $digest = (Get-FileHash -LiteralPath $executable -Algorithm SHA256).Hash.ToLowerInvariant()
        $vsix = & (Join-Path $PSScriptRoot 'package-vscode.ps1') -Compiler $executable -Version $version -OutputDirectory $stage -Scratch $work
        @{
            version = $version
            sourceSha = $source
            asset = $asset
            sha256 = $digest
            vsix = Split-Path -Leaf $vsix
            vsixSha256 = (Get-FileHash -LiteralPath $vsix -Algorithm SHA256).Hash.ToLowerInvariant()
        } | ConvertTo-Json | Set-Content -LiteralPath (Join-Path $stage 'build.windows.json') -Encoding utf8
        Write-Host "Verified Oak $version ($source): $asset sha256:$digest"
    } else {
        & (Join-Path $PSScriptRoot 'package-vscode.ps1') -Compiler $testedCompiler -Version '0.1.0' -OutputDirectory $work -Scratch $work
    }
} finally {
    Pop-Location
    if (Test-Path -LiteralPath $work) {
        try { Remove-Item -LiteralPath $work -Recurse -Force }
        catch { Write-Warning "Temporary build cleanup failed: $_" }
    }
}
