# Build, test and package the Windows beta (unsigned). Run from the repository root in Windows PowerShell.
# Output: out\  (NSIS installer, zip of the binaries, SHA256SUMS). Needs rustup/cargo and the MSVC Build Tools.
$ErrorActionPreference = 'Stop'
function Run { param([string]$what) & $args[0] @($args | Select-Object -Skip 1); if ($LASTEXITCODE) { throw "$what failed ($LASTEXITCODE)" } }
# Build outside the checkout: on a runner that works from the SYSTEM profile, the NSIS tools cannot find their files
# under C:\Windows (WOW64 redirection). By hand, C:\ci\dsdbox keeps target\ between runs, so rebuilds are
# incremental. A build that others install must start empty: desktop.yml sets DSDTB_WORK to a new folder for each run.
$src = (Get-Location).Path
$work = if ($env:DSDTB_WORK) { $env:DSDTB_WORK } else { 'C:\ci\dsdbox' }
New-Item -ItemType Directory $work -Force | Out-Null
robocopy $src $work /MIR /XD .git target out dump stage /XF *.pdb /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw "robocopy failed ($LASTEXITCODE)" }
Set-Location $work
$ver = (Get-Content packaging\VERSION -Raw).Trim()
$tag = "dsdbox-$ver-x86_64-windows-unsigned"

Write-Output "== toolchain"
$tools = Get-Content packaging\ci\tools.env -Raw | ConvertFrom-StringData
foreach ($name in 'RUST_VERSION', 'TAURI_CLI_VERSION', 'CMAKE_VERSION', 'CMAKE_SHA256_WINDOWS_X86_64') { if (-not $tools[$name]) { throw "tools.env has no $name" } }
Run toolchain rustup toolchain install $tools.RUST_VERSION --profile minimal --no-self-update
$env:RUSTUP_TOOLCHAIN = $tools.RUST_VERSION
# libflac-sys builds libFLAC and libogg with CMake. Always the pinned one, so a copy on the machine is never used.
$cmake = "cmake-$($tools.CMAKE_VERSION)-windows-x86_64"
if (-not (Test-Path "target\tools\$cmake\bin\cmake.exe")) {
  New-Item -ItemType Directory target\tools -Force | Out-Null
  $zip = "target\tools\$cmake.zip"
  [Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
  $ProgressPreference = 'SilentlyContinue'  # the progress bar makes the download many times slower
  Invoke-WebRequest -UseBasicParsing -OutFile $zip "https://github.com/Kitware/CMake/releases/download/v$($tools.CMAKE_VERSION)/$cmake.zip"
  $sum = (Get-FileHash $zip -Algorithm SHA256).Hash
  if ($sum -ne $tools.CMAKE_SHA256_WINDOWS_X86_64) { Remove-Item $zip; throw "$cmake.zip has the wrong SHA-256: $sum" }
  Expand-Archive $zip target\tools -Force
  Remove-Item $zip
}
$env:PATH = "$work\target\tools\$cmake\bin;$env:PATH"
Run cmake cmake --version
Run rustc rustc --version
Run cargo cargo --version
Run rustup rustup target list --installed

Write-Output "== build release binaries"
Run build cargo build --release --locked -p dsdbox-gui -p dsdbox

Write-Output "== smoke test"
$tui = 'target\release\dsdbox.exe'
Run version $tui --version
if (Test-Path dump) { Remove-Item -Recurse -Force dump }
New-Item -ItemType Directory dump | Out-Null
Run dump $tui --dump dump testdata\test-stereo-dsd64-1khz.dsf
$pages = @(Get-ChildItem dump -File)
if ($pages.Count -eq 0) { throw 'tui --dump wrote nothing' }
Write-Output "dump wrote $($pages.Count) files"

Write-Output "== core tests (real conversions)"
Run test cargo test -p dsdbox-core --release --locked --no-fail-fast

Write-Output "== installer"
# The bundler lives in the work folder and is called by its path, so a cargo-tauri left on the machine is never used.
Run install cargo install tauri-cli --version "=$($tools.TAURI_CLI_VERSION)" --locked --root target\tools
$tauri = "$work\target\tools\bin\cargo-tauri.exe"
# target\ is kept between runs and the bundler leaves installers of earlier versions there: start with none.
$nsis = 'target\release\bundle\nsis'
if (Test-Path $nsis) { Remove-Item -Recurse -Force $nsis }
Push-Location apps\tauri\src-tauri
Run icons $tauri icon icons\icon.png
Run bundle $tauri build --config ..\..\..\packaging\tauri.bundle.conf.json --bundles nsis
Pop-Location

Write-Output "== collect"
if (Test-Path out) { Remove-Item -Recurse -Force out }
New-Item -ItemType Directory out | Out-Null
$exe = @(Get-ChildItem "$nsis\*.exe")
if ($exe.Count -ne 1) { throw "expected one NSIS installer, found $($exe.Count): $($exe.Name -join ', ')" }
Write-Output "installer: $($exe[0].Name), $($exe[0].Length) bytes"
Copy-Item $exe[0].FullName "out\$tag-setup.exe"
$stage = "stage\$tag"
New-Item -ItemType Directory $stage -Force | Out-Null
Copy-Item target\release\dsdbox-gui.exe, target\release\dsdbox.exe, LICENSE, docs\third-party-notices.md $stage
Compress-Archive -Path $stage -DestinationPath "out\$tag.zip"
Get-ChildItem out -File | Where-Object Name -ne SHA256SUMS | ForEach-Object {
  "$((Get-FileHash $_.FullName -Algorithm SHA256).Hash.ToLower())  $($_.Name)"
} | Set-Content -Encoding ascii out\SHA256SUMS
Get-ChildItem out | Format-Table Name, Length
Get-Content out\SHA256SUMS

Write-Output "== hand back"
if (Test-Path "$src\out") { Remove-Item -Recurse -Force "$src\out" }
Copy-Item -Recurse "$work\out" "$src\out"
