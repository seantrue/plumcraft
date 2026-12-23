# Build Plummer for Windows in a clone on the guest: the Rust pieces it carries (release, no debug
# info), then the app, the kit's tests and the conformance command line. Errors and warnings only.
#   build.ps1 -Src <clone> [-Only rust|dotnet]
param([Parameter(Mandatory)][string]$Src, [ValidateSet('', 'rust', 'dotnet')][string]$Only = '')
$env:CARGO_PROFILE_RELEASE_DEBUG = '0'; $env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'; $env:DOTNET_NOLOGO = '1'
$failed = 0
if ($Only -ne 'dotnet') {
    Set-Location $Src
    $sw = [Diagnostics.Stopwatch]::StartNew()
    & cargo build --release --locked --target x86_64-pc-windows-msvc -p plumcraft-ffi -p plumcraft-text -p plumcraft-array -p plumcraft-audio -p plumcraft-craft -p plumcraft 2>&1 |
        ForEach-Object { "$_" } | Select-String -Pattern '^(error|warning: unused)|Finished|could not' | ForEach-Object Line | Select-Object -First 40
    if ($LASTEXITCODE) { $failed = 1 }
    "cargo exit $LASTEXITCODE after $([math]::Round($sw.Elapsed.TotalSeconds)) s"
}
if ($Only -ne 'rust' -and -not $failed) {
    Set-Location "$Src\native\windows"
    foreach ($p in 'src\PlumCraft.App', 'tests\PlumCraft.Kit.Tests', 'src\PlumCraft.ConformanceCli') {
        $sw = [Diagnostics.Stopwatch]::StartNew()
        & dotnet build $p -c Release -nologo -v q -p:Platform=x64 2>&1 | ForEach-Object { "$_" } |
            Where-Object { $_ -match 'error|warn' -and $_ -notmatch 'WMC1509' } | Select-Object -Unique -First 60
        if ($LASTEXITCODE) { $failed = 1 }
        "$p exit $LASTEXITCODE after $([math]::Round($sw.Elapsed.TotalSeconds)) s"
    }
}
exit $failed
