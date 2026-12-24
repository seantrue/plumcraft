# A built or installed Plummer on the signed-in desktop (a one-shot Interactive scheduled task), on scratch roots only:
# its status file, its version from app.about over the control port, then the conformance suite from the C#
# runner, both halves. Stopped by the process id its status file gives.
#   conform-app.ps1 -Exe <Plummer.exe> -Src <checkout> -Base <scratch> [-Timeout 180] [-Halves read,edit]
#     [-Case NAME] [-Cases cases.json] [-NoSuite] [-EngineCheck]   (-EngineCheck: its engine programs start too)
# Exit 1 when it never got ready or a case failed.
param([string]$Cases = "", [string]$Exe, [string]$Src, [string]$Base, [int]$Timeout = 180, [switch]$NoSuite, [string]$Halves = 'read,edit', [string]$Case = '', [switch]$EngineCheck)
$env:DOTNET_CLI_TELEMETRY_OPTOUT = '1'; $env:DOTNET_NOLOGO = '1'
$s = Join-Path $Base 'conform'
$root = "$s\root"; $status = "$s\status.json"; $log = "$s\app.log"; $engines = "$s\engines"
$cli = "$Src\native\windows\src\PlumCraft.ConformanceCli\bin\x64\Release\net10.0\plumcraft-conformance.dll"
Remove-Item -Recurse -Force $s -ErrorAction SilentlyContinue
New-Item -ItemType Directory -Force "$root\tmp", $engines | Out-Null
# the suite's engines folder, copied: the app may write to its engines folder, never to the checkout's
Copy-Item "$Src\crates\editor-core\fixtures\conformance\engines\*" $engines -Recurse
$appArgs = "--root `"$root`" --status `"$status`" --control-port 0 --token-file `"$root\control-token`""
$cmd = "$s\run.cmd"
Set-Content -Encoding ascii $cmd @('@echo off', "set TEMP=$root\tmp", "set TMP=$root\tmp", "set PLUMCRAFT_ENGINE_FOLDER=$engines", "`"$Exe`" $appArgs > `"$log`" 2>&1")
$name = 'plumcraft-conform-app'
Unregister-ScheduledTask -TaskName $name -Confirm:$false -ErrorAction SilentlyContinue
$action = New-ScheduledTaskAction -Execute 'cmd.exe' -Argument "/c `"$cmd`"" -WorkingDirectory $s
$principal = New-ScheduledTaskPrincipal -UserId $env:USERNAME -LogonType Interactive
Register-ScheduledTask -TaskName $name -Action $action -Principal $principal -Settings (New-ScheduledTaskSettingsSet -ExecutionTimeLimit (New-TimeSpan -Minutes 30)) | Out-Null
$t0 = Get-Date
Start-ScheduledTask -TaskName $name
$ready = $false; $appPid = $null; $failed = 0
for ($i = 0; $i -lt $Timeout * 4; $i++) {
    Start-Sleep -Milliseconds 250
    if (Test-Path $status) {
        try { $j = Get-Content $status -Raw | ConvertFrom-Json } catch { continue }
        if ($j.pid) { $appPid = $j.pid }
        if ($j.windows -and $j.windows[0].ready) { $ready = $true; break }
    }
}
"ready $ready after $([math]::Round(((Get-Date)-$t0).TotalSeconds, 1)) s"
if ($appPid) {
    $p = Get-Process -Id $appPid -ErrorAction SilentlyContinue
    "app pid $appPid, path $($p.Path), session $($p.SessionId)"
}
if (-not $ready) {
    $failed = 1
    if (Test-Path $status) { Get-Content $status -Raw }
    Get-Content $log -Tail 15 -ErrorAction SilentlyContinue
} else {
    $j = Get-Content $status -Raw | ConvertFrom-Json
    "port $($j.port), document $($j.windows[0].doc), window " + ($j.windows[0] | ConvertTo-Json -Compress)
    "app.about: " + ((& dotnet $cli call --port $j.port --token-file $j.tokenFile --doc $j.windows[0].doc command.run '{\"command\":\"app.about\"}' 2>&1) -join ' ')
    if ($EngineCheck) {
        $dir = Split-Path -Parent $Exe
        foreach ($e in 'text', 'array', 'audio') {
            $r = (& dotnet $cli call --port $j.port --token-file $j.tokenFile --doc $j.windows[0].doc command.run ('{\"command\":\"engine.use\",\"params\":{\"engine\":\"' + $e + '\",\"mode\":\"process\"}}') 2>&1) -join ' '
            "engine.use $e process: " + $r.Substring(0, [Math]::Min(300, $r.Length))
            $found = $null; $t1 = Get-Date
            while (-not $found -and ((Get-Date) - $t1).TotalSeconds -lt 30) {
                $found = Get-Process -Name "plumcraft-$e-engine" -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($dir) } | Select-Object -First 1
                if (-not $found) { Start-Sleep -Milliseconds 500 }
            }
            if ($found) { "  running: pid $($found.Id) $($found.Path)" } else { $failed = 1; "  no plumcraft-$e-engine process from $dir within 30 s" }
            Start-Sleep 2
            "  status: " + ((Get-Content $status -Raw | ConvertFrom-Json).windows[0].engine)
        }
    }
    $caseArg = if ($Case) { @('--case', $Case) } else { @() }
    New-Item -ItemType Directory -Force "$s\cases" | Out-Null
    # not $halves: names ignore case, and that is the [string] parameter, which would join the two
    $runs = @(if (-not $NoSuite) { $Halves -split ',' })
    foreach ($half in $runs) {
        $sw = [Diagnostics.Stopwatch]::StartNew()
        & dotnet $cli --port $j.port --token-file $j.tokenFile --doc $j.windows[0].doc --measured --engine text --engine array --engine audio --has manifests --has install --has saves --scratch "$s\cases" @caseArg --cases $(if ($Cases) { $Cases } else { "$Src\crates\editor-core\fixtures\conformance\cases.json" }) --half $half 2>&1 | Tee-Object -FilePath "$s\conform-$half.log" | Select-String -Pattern 'CASE FAIL|cases passed|view is chosen' | ForEach-Object Line
        if ($LASTEXITCODE) { $failed = 1 }
        "runner $half exit $LASTEXITCODE after $([math]::Round($sw.Elapsed.TotalSeconds, 1)) s"
    }
}
if ($appPid) {
    $p = Get-Process -Id $appPid -ErrorAction SilentlyContinue
    if ($p -and $p.Path -eq $Exe) { Stop-Process -Id $appPid -Force; "stopped $appPid" } elseif ($p) { "pid $appPid is $($p.Path), not ours: left alone" }
}
# engine programs the app started from its own folder, if any outlived it (ours by their path)
Start-Sleep 2
Get-Process -Name 'plumcraft-*-engine' -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith((Split-Path -Parent $Exe)) } | ForEach-Object { Stop-Process -Id $_.Id -Force; "stopped leftover engine $($_.Id) $($_.Path)" }
Stop-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue
Unregister-ScheduledTask -TaskName $name -Confirm:$false -ErrorAction SilentlyContinue
"task removed: $(-not (Get-ScheduledTask -TaskName $name -ErrorAction SilentlyContinue))"
exit $failed
