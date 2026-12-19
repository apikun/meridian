#Requires -Version 7.4
# Meridian on Sunrise: builds the Android APK. Adapted from 10yukine/meridian's
# packaging/android/Build-Apk.ps1, without the Horizon-only steps (the wasm std member, the
# built-in mod packages and the precompiled exporters): this port's v1 carries no wasm mods and
# no Horizon exporters (docs/meridian.md, "Roadmap").
[CmdletBinding()]
param(
    [ValidateSet('release', 'fast')]
    [string]$Profile = 'release',
    [switch]$Release,
    [int]$VersionCode,
    [string]$VersionName,
    [string]$OutputDirectory
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Add-Type -AssemblyName System.IO.Compression.FileSystem
$root = (Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '../..')).Path
$cargoOutput = if ($env:CARGO_TARGET_DIR) {
    [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR, $root)
} else {
    Join-Path $root 'target'
}

if ($Release) {
    if ($VersionCode -lt 1 -or [string]::IsNullOrWhiteSpace($VersionName)) {
        throw 'Release builds require -VersionCode (a positive integer) and -VersionName.'
    }
    foreach ($name in 'MERIDIAN_RELEASE_KEYSTORE', 'MERIDIAN_RELEASE_KEY_ALIAS',
        'MERIDIAN_RELEASE_STORE_PASS', 'MERIDIAN_RELEASE_KEY_PASS') {
        if ([string]::IsNullOrEmpty([Environment]::GetEnvironmentVariable($name))) {
            throw "Set $name before building a release APK."
        }
    }
    if (!(Test-Path -LiteralPath $env:MERIDIAN_RELEASE_KEYSTORE -PathType Leaf)) {
        throw 'MERIDIAN_RELEASE_KEYSTORE must point to an existing keystore file.'
    }
    $keystore = (Resolve-Path -LiteralPath $env:MERIDIAN_RELEASE_KEYSTORE).Path
    # apksigner reads the password values directly from the environment.
    $signing = @('--ks', $keystore, '--ks-key-alias', $env:MERIDIAN_RELEASE_KEY_ALIAS,
        '--ks-pass', 'env:MERIDIAN_RELEASE_STORE_PASS', '--key-pass', 'env:MERIDIAN_RELEASE_KEY_PASS')
} elseif ($PSBoundParameters.ContainsKey('VersionCode') -or $PSBoundParameters.ContainsKey('VersionName')) {
    throw '-VersionCode and -VersionName require -Release.'
}

if (!$env:ANDROID_HOME) { throw 'Set ANDROID_HOME to the Android SDK directory.' }
$tools = Join-Path $env:ANDROID_HOME 'build-tools/36.0.0'
$platform = Join-Path $env:ANDROID_HOME 'platforms/android-36/android.jar'
$ndk = if ($env:ANDROID_NDK_HOME) { $env:ANDROID_NDK_HOME } else {
    Join-Path $env:ANDROID_HOME 'ndk/28.2.13676358'
}
# The NDK's host toolchain folder differs per OS; the build runs where the SDK is.
$hostTag = if ($IsWindows) { 'windows-x86_64' } else { 'linux-x86_64' }
$toolchain = Join-Path $ndk "toolchains/llvm/prebuilt/$hostTag"
$readelf = Join-Path $toolchain 'bin/llvm-readelf' + $(if ($IsWindows) { '.exe' } else { '' })
$strip = Join-Path $toolchain 'bin/llvm-strip' + $(if ($IsWindows) { '.exe' } else { '' })
$clang = Join-Path $toolchain 'bin/aarch64-linux-android26-clang' + $(if ($IsWindows) { '.cmd' } else { '' })
$aapt2 = Join-Path $tools 'aapt2' + $(if ($IsWindows) { '.exe' } else { '' })
$zipalign = Join-Path $tools 'zipalign' + $(if ($IsWindows) { '.exe' } else { '' })
$apksigner = Join-Path $tools 'apksigner' + $(if ($IsWindows) { '.bat' } else { '' })
$d8 = Join-Path $tools 'd8' + $(if ($IsWindows) { '.bat' } else { '' })
foreach ($required in $aapt2, $zipalign, $apksigner, $d8, $readelf, $strip, $clang, $platform) {
    if (!(Test-Path -LiteralPath $required -PathType Leaf)) {
        throw "Android SDK file is missing: $required"
    }
}
Get-Command javac -ErrorAction Stop | Out-Null

# The debug keystore keeps installs updatable across debug builds; made once, kept outside the repo.
if (!$Release) {
    $keystore = Join-Path $HOME '.android/meridian-debug.keystore'
    if (!(Test-Path -LiteralPath $keystore -PathType Leaf)) {
        $javaBin = Split-Path (Get-Command java).Source
        $keytool = Join-Path $javaBin 'keytool'
        & $keytool -genkeypair -keystore $keystore -alias meridian -keyalg RSA -keysize 2048 `
            -validity 10000 -storepass meridian -keypass meridian `
            -dname 'CN=Meridian Debug,O=Meridian,C=US' | Out-Null
        Write-Host "Made the debug keystore at $keystore"
    }
    $signing = @('--ks', $keystore, '--ks-key-alias', 'meridian', '--ks-pass', 'pass:meridian',
        '--key-pass', 'pass:meridian')
}

# The shell crate: libmeridian.so boots the sunrise engine from NativeActivity
# (crates/meridian-android/src/lib.rs).
$env:ANDROID_NDK_HOME = $ndk
$previousLinker = $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER
Push-Location -LiteralPath $root
try {
    # The NDK's clang wrapper is the linker, exactly what cargo-ndk would set up; the crate's
    # cfg(target_os = "android") dependencies build against it.
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $clang
    cargo build --locked -p meridian-android --target aarch64-linux-android "--profile=$Profile"
    if ($LASTEXITCODE -ne 0) { throw 'cargo build failed.' }
} finally {
    Pop-Location
    $env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $previousLinker
}

$nativeLib = Join-Path $cargoOutput "aarch64-linux-android/$Profile/libmeridian.so"
if (!(Test-Path -LiteralPath $nativeLib -PathType Leaf)) {
    throw "The build did not produce $nativeLib"
}

# The APK output, the profile in the name like the upstream project's.
$packageName = if ($Release) { 'meridian-release' } else { 'meridian-dev' }
$output = if ($OutputDirectory) { [IO.Path]::GetFullPath($OutputDirectory, $root) } else { Join-Path $cargoOutput 'android' }
New-Item -ItemType Directory -Force -Path $output | Out-Null
$apk = Join-Path $output "$packageName-arm64-v8a.apk"
$apkUnsigned = Join-Path $output "$packageName-arm64-v8a-unsigned.apk"
$staging = Join-Path $cargoOutput "android/$packageName-stage"
if (Test-Path -LiteralPath $staging) { Remove-Item -Recurse -Force -LiteralPath $staging }
New-Item -ItemType Directory -Force -Path (Join-Path $staging 'dex') | Out-Null

# The Java glue (java/, MeridianActivity) compiles against the platform jar and becomes classes.dex.
$sources = Get-ChildItem -Recurse -Filter '*.java' -LiteralPath (Join-Path $root 'packaging/android/java') |
    ForEach-Object { $_.FullName }
& javac -source 17 -target 17 -classpath $platform -d (Join-Path $staging 'classes') @sources
if ($LASTEXITCODE -ne 0) { throw 'javac failed.' }
& $d8 --release --min-api 26 --output (Join-Path $staging 'dex') (Get-ChildItem -Recurse -Filter '*.class' -LiteralPath (Join-Path $staging 'classes') | ForEach-Object { $_.FullName })
if ($LASTEXITCODE -ne 0) { throw 'd8 failed.' }

# The APK: resources and manifest through aapt2, then the native library and the dex on top.
& $aapt2 link -o $apkUnsigned -I $platform --manifest (Join-Path $root 'packaging/android/AndroidManifest.xml') `
    (Join-Path $root 'packaging/android/res') --auto-add-overlay
if ($LASTEXITCODE -ne 0) { throw 'aapt2 link failed.' }
$zip = [IO.Compression.ZipFile]::Open($apkUnsigned, [IO.Compression.ZipFileMode]::Update)
try {
    $dexEntry = $zip.CreateEntry('classes.dex')
    using ($stream = $dexEntry.Open()) {
        [IO.File]::OpenRead((Join-Path $staging 'dex/classes.dex')).CopyTo($stream)
    }
    $libEntry = $zip.CreateEntry('lib/arm64-v8a/libmeridian.so')
    using ($stream = $libEntry.Open()) {
        [IO.File]::OpenRead($nativeLib).CopyTo($stream)
    }
} finally {
    $zip.Dispose()
}

# 16 KB page alignment (Android 15+ devices), then the signature.
& $zipalign -f -P 16 4 $apkUnsigned $apk
if ($LASTEXITCODE -ne 0) { throw 'zipalign failed.' }
& $apksigner sign @signing --out $apk $apk
if ($LASTEXITCODE -ne 0) { throw 'apksigner failed.' }
& $apksigner verify $apk
if ($LASTEXITCODE -ne 0) { throw 'The APK signature did not verify.' }
Remove-Item -Recurse -Force -LiteralPath $staging, $apkUnsigned

Write-Host "The APK is $apk"
