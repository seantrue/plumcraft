# The Windows kit's tests (native/windows/tests) with every root under a scratch folder.
#   kit-test.ps1 -Src <clone> -Base <scratch>       (the whole log: <scratch>\kit-test.log)
param([Parameter(Mandatory)][string]$Src, [Parameter(Mandatory)][string]$Base)
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'; $env:DOTNET_NOLOGO = '1'
$t = Join-Path $Base 'tests'
Remove-Item -Recurse -Force $t -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$t\tmp" | Out-Null
$env:TEMP = "$t\tmp"; $env:TMP = "$t\tmp"
$env:PLUMCRAFT_TEST_SCRATCH = $t
$env:COMMONKIT_STORE_ROOT = "$t\store"; $env:COMMONKIT_MARK_DIR = "$t\marks"; $env:COMMONKIT_TEST_RUN = "$t\run"
$env:PLUMCRAFT_CRAFT_ROOT = "$t\craft"; $env:PLUMCRAFT_EDITOR_PREFS = "$t\prefs\prefs.json"
$env:COMMONKIT_HASH = 'b3'; $env:COMMONKIT_STORE_MIN_FREE_GB = '2'
Set-Location "$Src\native\windows"
$sw = [Diagnostics.Stopwatch]::StartNew()
& dotnet test tests\PlumCraft.Kit.Tests -c Release --logger 'console;verbosity=normal' --blame-hang-timeout 10m 2>&1 | Tee-Object -FilePath "$Base\kit-test.log" | Select-String -Pattern 'error|Failed |\[FAIL\]|Total tests|     Passed:|     Failed:|     Skipped:|^\s*(Passed|Failed)!' | ForEach-Object Line | Select-Object -First 60
$code = $LASTEXITCODE
"dotnet test exit $code after $([math]::Round($sw.Elapsed.TotalSeconds)) s"
exit $code
