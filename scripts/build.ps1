# Builds dist/trayserve.exe and the npm package dist/trayserve-<version>.tgz, with the macOS and
# Linux programs of this commit's CI run, and writes the version and the SHA256 of the exe into
# template/get.ps1. A release must publish exactly these files.
$ErrorActionPreference = 'Stop'
Set-Location (Split-Path $PSScriptRoot)
$version = (Get-Content package.json -Raw | ConvertFrom-Json).version
if ((Get-Content Cargo.toml -Raw) -notmatch "(?m)^version = `"$([regex]::Escape($version))`"") { throw 'package.json and Cargo.toml have different versions' }

# Panic messages carry source paths: without the remaps the exe would show the builder's folders.
# RUSTFLAGS replaces the flags of .cargo/config.toml, so the static CRT is repeated here.
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $HOME '.cargo' }
$env:CARGO_ENCODED_RUSTFLAGS = @(
  '-Ctarget-feature=+crt-static'
  '-Clink-arg=/Brepro'   # no build date inside: the same source gives the same SHA256
  "--remap-path-prefix=$(rustc --print sysroot)=/rust"
  "--remap-path-prefix=$cargoHome=/cargo"
  "--remap-path-prefix=$PWD=/trayserve"
) -join [char]0x1f
try { cargo build --release --locked } finally { $env:CARGO_ENCODED_RUSTFLAGS = $null }
if ($LASTEXITCODE) { throw 'cargo build failed' }

New-Item -ItemType Directory -Force dist | Out-Null
Copy-Item target\release\trayserve.exe dist\trayserve.exe -Force
$hash = (Get-FileHash dist\trayserve.exe -Algorithm SHA256).Hash.ToLower()
$get = [IO.File]::ReadAllText("$PWD\template\get.ps1")
$get = $get -replace '(?m)^\$Sha256 = .*$', "`$Sha256 = '$hash'"
$get = $get -replace '(?m)^\$Version = .*$', "`$Version = '$version'"
$get = $get -replace '/download/v[^/]+/', "/download/v$version/"
[IO.File]::WriteAllText("$PWD\template\get.ps1", $get)
# The macOS and Linux programs come from the CI run of this very commit (.github/workflows/build.yml):
# Windows cannot build them. Old copies are removed first, so a package never mixes commits.
$unix = 'trayserve-darwin-arm64', 'trayserve-darwin-x64', 'trayserve-linux-x64'
Remove-Item (@($unix | ForEach-Object { "dist\$_" }) + 'dist\ci') -Recurse -Force -ErrorAction SilentlyContinue
if ((Get-Command gh -ErrorAction SilentlyContinue) -and -not (git status --porcelain)) {
  $run = gh run list --workflow build.yml --commit (git rev-parse HEAD) --status success --json databaseId --jq '.[0].databaseId'
  if ($run) {
    gh run download $run --dir dist\ci
    if ($LASTEXITCODE) { throw "could not download the artifacts of run $run" }
    Get-ChildItem dist\ci -Recurse -File | Where-Object Name -in $unix | Copy-Item -Destination dist
    Remove-Item dist\ci -Recurse -Force
  }
}
# dist\trayserve.exe is ready either way; a package without the other systems is never made.
$missing = $unix | Where-Object { -not (Test-Path "dist\$_") }
if ($missing) { throw "dist\trayserve.exe is built, but the npm package needs $($missing -join ', '): commit, push, wait for the build workflow and build again" }
npm pack --silent --pack-destination dist
if ($LASTEXITCODE) { throw 'npm pack failed' }
"{0}  {1:N0} bytes" -f $hash, (Get-Item dist\trayserve.exe).Length
