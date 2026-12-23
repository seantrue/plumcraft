# The Windows Plummer installer's artifacts, checked on the guest (scratch folders under $Base only).
# Prints what it finds, for a person to read; install and uninstall change this user's installed Plummer.
#   verify-installer.ps1 -Base <folder> -Dist <dist folder> -Version X.Y.Z -Step zip|install|uninstall
param([Parameter(Mandatory)][string]$Base, [Parameter(Mandatory)][string]$Dist, [Parameter(Mandatory)][string]$Version,
    [Parameter(Mandatory)][ValidateSet('zip', 'install', 'uninstall')][string]$Step)
$ErrorActionPreference = 'Continue'
$zip = Join-Path $Dist "Plummer-$Version-windows-x86_64.zip"
$setup = Join-Path $Dist "Plummer-$Version-windows-x86_64-setup.exe"
$appId = '{73A1CCEA-5A85-4F61-99D6-31220D499852}_is1'
$uninstKey = "HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\$appId"
$inst = Join-Path $Base 'installed'

function Machine($f) {
    $b = [IO.File]::ReadAllBytes($f); $pe = [BitConverter]::ToInt32($b, 60)
    '{0:x4}' -f [BitConverter]::ToUInt16($b, $pe + 4)
}
function Describe($dir) {
    $files = Get-ChildItem $dir -Recurse -File
    "files: $($files.Count), bytes: {0:N0} ({1:N1} MB)" -f ($files | Measure-Object Length -Sum).Sum, (($files | Measure-Object Length -Sum).Sum / 1MB)
    "top level:"
    Get-ChildItem $dir | Sort-Object Name | ForEach-Object { if ($_.PSIsContainer) { "  $($_.Name)\ ($((Get-ChildItem $_.FullName -Recurse -File).Count) files)" } else { "  {0} {1:N0}" -f $_.Name, $_.Length } }
    foreach ($n in 'Plummer.exe', 'plumcraft_ffi.dll', 'plumcraft-text-engine.exe', 'plumcraft-array-engine.exe', 'plumcraft-audio-engine.exe', 'plumcraft-craft-engine.exe', 'Microsoft.WindowsAppRuntime.Bootstrap.dll', 'Microsoft.ui.xaml.dll', 'coreclr.dll', 'plumcraft.exe') {
        $f = Get-ChildItem $dir -Recurse -File -Filter $n | Select-Object -First 1
        if ($f) { "  $n machine $(Machine $f.FullName) version '$($f.VersionInfo.FileVersion)'" } else { "  $n MISSING" }
    }
}
function Reg-State {
    foreach ($k in $uninstKey, 'HKCU:\Software\Classes\.plum', 'HKCU:\Software\Classes\.plum\OpenWithProgids', 'HKCU:\Software\Classes\Plummer.plum', 'HKCU:\Software\Classes\Plummer.plum\shell\open\command') {
        if (Test-Path $k) { "  $k : " + ((Get-ItemProperty $k | Select-Object * -ExcludeProperty PS* | ConvertTo-Json -Compress) -replace '\s+', ' ') } else { "  $k : absent" }
    }
    $sm = Join-Path ([Environment]::GetFolderPath('Programs')) 'Plummer.lnk'; $dt = Join-Path ([Environment]::GetFolderPath('Desktop')) 'Plummer.lnk'
    "  start menu shortcut: $(Test-Path $sm); desktop shortcut: $(Test-Path $dt)"
}

switch ($Step) {
    'zip' {
        $u = Join-Path $Base 'unzipped'
        Remove-Item -Recurse -Force $u -ErrorAction SilentlyContinue
        Expand-Archive $zip $u
        "zip: {0:N0} bytes; SHA256 {1}" -f (Get-Item $zip).Length, (Get-FileHash $zip).Hash
        "setup: {0:N0} bytes; SHA256 {1}" -f (Get-Item $setup).Length, (Get-FileHash $setup).Hash
        "setup version: '$((Get-Item $setup).VersionInfo.FileVersion)' product '$((Get-Item $setup).VersionInfo.ProductName)'"
        "zip top level: " + ((Get-ChildItem $u | ForEach-Object Name) -join ', ')
        Describe (Join-Path $u 'Plummer')
        "licences: " + ((Get-ChildItem (Join-Path $u 'Plummer\licences') | ForEach-Object { "{0} ({1:N0})" -f $_.Name, $_.Length }) -join ', ')
        $tp = Get-Content (Join-Path $u 'Plummer\licences\THIRD-PARTY.txt')
        $tp | Select-String '^Third-party crates|^NuGet packages|^[A-Za-z.]+ [0-9][^:]*: ' | Where-Object { $_.Line -match '^(Third|NuGet|Microsoft|System|Win)' } | ForEach-Object Line
    }
    'install' {
        "before:"; Reg-State
        Remove-Item -Recurse -Force $inst -ErrorAction SilentlyContinue
        $p = Start-Process -FilePath $setup -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', '/CURRENTUSER', "/DIR=`"$inst`"", '/NOICONS', "/LOG=`"$Base\install.log`"") -PassThru
        if (-not $p.WaitForExit(600000)) { "install still running after 600 s: stopping it ($($p.Id))"; Stop-Process -Id $p.Id -Force }
        "install exit $($p.ExitCode)"
        "after:"; Reg-State
        Describe $inst
    }
    'uninstall' {
        $un = Join-Path $inst 'unins000.exe'
        $p = Start-Process -FilePath $un -ArgumentList @('/VERYSILENT', '/SUPPRESSMSGBOXES', '/NORESTART', "/LOG=`"$Base\uninstall.log`"") -PassThru
        if (-not $p.WaitForExit(600000)) { "uninstall still running after 600 s: stopping it ($($p.Id))"; Stop-Process -Id $p.Id -Force }
        "uninstall exit $($p.ExitCode)"
        # the uninstaller copies itself to TEMP and returns before it has finished: wait (limit 120 s) for the folder to go
        $t0 = Get-Date
        while ((Test-Path $inst) -and ((Get-Date) - $t0).TotalSeconds -lt 120) { Start-Sleep 1 }
        "folder left: $(Test-Path $inst)"
        if (Test-Path $inst) { Get-ChildItem $inst -Recurse | ForEach-Object FullName | Select-Object -First 20 }
        "after:"; Reg-State
    }
}
