#Requires -RunAsAdministrator
<#
.SYNOPSIS
    Removes Hearth without the Inno Setup uninstaller (Safe Mode, or a broken uninstaller).

.DESCRIPTION
    1. Stops Hearth in every session and shows the taskbar.
    2. Reverts machine settings (HAGS, power plan, Run key).
    3. Reverts per-user settings for every user.
    4. Restores taskbar auto-hide if Hearth changed it.
    5. Removes program files, shortcuts and the Apps entry.
    Uses hearth.exe when it works; falls back to doing it in PowerShell.

.PARAMETER RemoveData
    Also delete config, backups and logs (machine and every user).

.EXAMPLE
    powershell -ExecutionPolicy Bypass -File "C:\Program Files\Hearth\Uninstall-Hearth.ps1"
#>
[CmdletBinding()]
param([switch]$RemoveData)

$ErrorActionPreference = 'Continue'
$AppId     = '{7B1E4C52-3A9D-4F68-8E21-5D0C9A6B3F14}_is1'
$InstallDir = $PSScriptRoot
$Exe       = Join-Path $InstallDir 'hearth.exe'
$MachineDir = Join-Path $env:ProgramData 'Hearth'
$LogFile   = Join-Path $MachineDir 'uninstall.log'

function Write-Log([string]$msg) {
    $line = '{0:yyyy-MM-dd HH:mm:ss} [ps1] {1}' -f (Get-Date), $msg
    Write-Host $line
    New-Item -ItemType Directory -Force $MachineDir | Out-Null
    Add-Content -Path $LogFile -Value $line -Encoding utf8
}

function Invoke-Hearth([string]$arguments) {
    if (-not (Test-Path $Exe)) { return $null }
    try {
        $p = Start-Process -FilePath $Exe -ArgumentList $arguments -Wait -PassThru -WindowStyle Hidden -ErrorAction Stop
        return $p.ExitCode
    } catch {
        Write-Log "hearth.exe $arguments failed to start: $_"
        return $null
    }
}

Add-Type -ErrorAction SilentlyContinue -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class CmTaskbar {
    [DllImport("user32.dll")] static extern IntPtr FindWindow(string c, string t);
    [DllImport("user32.dll")] static extern IntPtr FindWindowEx(IntPtr p, IntPtr a, string c, string t);
    [DllImport("user32.dll")] static extern bool ShowWindow(IntPtr h, int cmd);
    [StructLayout(LayoutKind.Sequential)] struct RECT { public int l, t, r, b; }
    [StructLayout(LayoutKind.Sequential)] struct APPBARDATA {
        public int cbSize; public IntPtr hWnd; public uint msg; public uint edge; public RECT rc; public IntPtr lParam;
    }
    [DllImport("shell32.dll")] static extern UIntPtr SHAppBarMessage(uint msg, ref APPBARDATA d);
    public static void Show() {
        ShowWindow(FindWindow("Shell_TrayWnd", null), 8);
        IntPtr h = IntPtr.Zero;
        while ((h = FindWindowEx(IntPtr.Zero, h, "Shell_SecondaryTrayWnd", null)) != IntPtr.Zero) ShowWindow(h, 8);
    }
    public static void SetAutoHide(bool on) {
        var d = new APPBARDATA();
        d.cbSize = Marshal.SizeOf(typeof(APPBARDATA));
        d.hWnd = FindWindow("Shell_TrayWnd", null);
        d.lParam = (IntPtr)(on ? 1 : 2);
        SHAppBarMessage(10, ref d);
    }
}
'@

function Set-RegBackup($root, [string]$path, [string]$name, $backup) {
    if ($null -eq $backup) { return }
    $full = "Registry::$root\$path"
    switch ($backup.kind) {
        'absent' { Remove-ItemProperty -Path $full -Name $name -ErrorAction SilentlyContinue; Write-Log "  $name -> removed (was absent)" }
        'dword'  { New-Item -Path $full -Force | Out-Null; Set-ItemProperty -Path $full -Name $name -Value ([int]$backup.value) -Type DWord; Write-Log "  $name -> $($backup.value)" }
        'string' { New-Item -Path $full -Force | Out-Null; Set-ItemProperty -Path $full -Name $name -Value $backup.value -Type String; Write-Log "  $name -> '$($backup.value)'" }
        default  { Write-Log "  $name -> left as is" }
    }
}

function Remove-SwapToken($root, $prior) {
    $full = "Registry::$root\Software\Microsoft\DirectX\UserGpuPreferences"
    $cur = (Get-ItemProperty -Path $full -Name DirectXUserGlobalSettings -ErrorAction SilentlyContinue).DirectXUserGlobalSettings
    if ($null -eq $cur) { return }
    $tokens = @($cur -split ';' | ForEach-Object { $_.Trim() } | Where-Object { $_ -and $_ -notmatch '^SwapEffectUpgradeEnable=' })
    if ($prior) { $tokens += $prior }
    if ($tokens.Count -eq 0) {
        Remove-ItemProperty -Path $full -Name DirectXUserGlobalSettings -ErrorAction SilentlyContinue
    } else {
        Set-ItemProperty -Path $full -Name DirectXUserGlobalSettings -Value (($tokens -join ';') + ';') -Type String
    }
    Write-Log "  DirectXUserGlobalSettings: SwapEffectUpgradeEnable entry reverted"
}

function Revert-UserHive($root, [string]$profileDir) {
    $backupFile = Join-Path $profileDir 'AppData\Local\Hearth\backup.json'
    $marker = (Get-ItemProperty -Path "Registry::$root\Software\Hearth" -Name UserSettingsApplied -ErrorAction SilentlyContinue).UserSettingsApplied
    $b = $null
    if (Test-Path $backupFile) { try { $b = Get-Content $backupFile -Raw | ConvertFrom-Json } catch { $b = $null } }
    if ($b) {
        if ($b.swap_effect) { Remove-SwapToken $root $b.swap_effect.prior_token }
        Set-RegBackup $root 'Software\Microsoft\GameBar' 'AutoGameModeEnabled' $b.auto_game_mode 
        if ($b.xbox_button) { Set-RegBackup $root 'Software\Microsoft\GameBar' 'UseNexusForGameBarEnabled' $b.xbox_button }
        Move-Item $backupFile ($backupFile -replace 'backup\.json$', 'backup.reverted.json') -Force -ErrorAction SilentlyContinue
    } elseif ($marker -eq 1) {
        Write-Log "  backup.json missing/corrupt: removing only SwapEffectUpgradeEnable=1, leaving AutoGameModeEnabled on"
        $full = "Registry::$root\Software\Microsoft\DirectX\UserGpuPreferences"
        $cur = (Get-ItemProperty -Path $full -Name DirectXUserGlobalSettings -ErrorAction SilentlyContinue).DirectXUserGlobalSettings
        if ($cur) {
            $tokens = @($cur -split ';' | ForEach-Object { $_.Trim() } | Where-Object { $_ -and $_ -ne 'SwapEffectUpgradeEnable=1' })
            if ($tokens.Count -eq 0) { Remove-ItemProperty -Path $full -Name DirectXUserGlobalSettings -ErrorAction SilentlyContinue }
            else { Set-ItemProperty -Path $full -Name DirectXUserGlobalSettings -Value (($tokens -join ';') + ';') -Type String }
        }
    } else {
        Write-Log "  nothing to revert"
    }
    Remove-Item -Path "Registry::$root\Software\Hearth" -Recurse -Force -ErrorAction SilentlyContinue
}

function Get-Profiles {
    Get-ChildItem 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList' |
        Where-Object { $_.PSChildName -match '^S-1-(5-21|12-1)-' -and $_.PSChildName -notlike '*.bak' } |
        ForEach-Object {
            [pscustomobject]@{ Sid = $_.PSChildName; Dir = [Environment]::ExpandEnvironmentVariables((Get-ItemProperty $_.PSPath).ProfileImagePath) }
        }
}

Write-Log "Uninstall-Hearth.ps1 starting (install dir: $InstallDir)"
Set-Location $env:SystemRoot

# 1. Stop sessions
$code = Invoke-Hearth '--stop-all'
if ($code -ne 0) {
    Write-Log "1. stopping Hearth processes directly"
    Get-Process hearth, hearth-home, consolemode, consolemode-home -ErrorAction SilentlyContinue | Stop-Process -Force
}
[CmTaskbar]::Show()
Write-Log "1. sessions stopped, taskbar shown"

# 2 + 3. Revert settings
$code = Invoke-Hearth '--revert-settings'
if ($code -eq 0) {
    Write-Log "2-3. settings reverted by hearth.exe (details above in this log)"
} else {
    Write-Log "2-3. hearth.exe could not revert (exit $code); reverting in PowerShell"
    $mb = Join-Path $MachineDir 'backup.json'
    $b = $null
    if (Test-Path $mb) { try { $b = Get-Content $mb -Raw | ConvertFrom-Json } catch { $b = $null } }
    if ($b) {
        Set-RegBackup 'HKEY_LOCAL_MACHINE' 'SYSTEM\CurrentControlSet\Control\GraphicsDrivers' 'HwSchMode' $b.hags
        if ($b.power_scheme) { powercfg /setactive $b.power_scheme | Out-Null; if ($LASTEXITCODE -ne 0) { powercfg /setactive SCHEME_BALANCED | Out-Null } ; Write-Log "  power plan -> $($b.power_scheme)" }
        if ($b.power_created_scheme) { powercfg /delete $b.power_created_scheme | Out-Null }
        Set-RegBackup 'HKEY_LOCAL_MACHINE' 'Software\Microsoft\Windows\CurrentVersion\Run' 'Hearth' $b.run_key
        # Quieter sign-in (only present if that install option was chosen).
        Set-RegBackup 'HKEY_LOCAL_MACHINE' 'SOFTWARE\Microsoft\Windows\CurrentVersion\Policies\System' 'DisableStatusMessages' $b.status_messages
        Set-RegBackup 'HKEY_LOCAL_MACHINE' 'SOFTWARE\Policies\Microsoft\Windows\System' 'DisableLogonBackgroundImage' $b.logon_background
        Move-Item $mb (Join-Path $MachineDir 'backup.reverted.json') -Force -ErrorAction SilentlyContinue
    } else {
        Write-Log "  machine backup.json missing/corrupt: HwSchMode left as is, power plan -> Balanced, Run key removed"
        powercfg /setactive SCHEME_BALANCED | Out-Null
        Remove-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Hearth -ErrorAction SilentlyContinue
    }
    # Early start: take only our entry out of Winlogon's Userinit list, and only
    # if what remains still starts with userinit.exe (this value is critical).
    $wl = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Winlogon'
    $ui = (Get-ItemProperty $wl -Name Userinit -ErrorAction SilentlyContinue).Userinit
    if ($ui) {
        $entries = @($ui -split ',' | ForEach-Object { $_.Trim() } | Where-Object { $_ })
        $kept = @($entries | Where-Object { -not $_.Trim('"').ToLower().EndsWith('\hearth.exe') -and -not $_.Trim('"').ToLower().EndsWith('\consolemode.exe') })
        if ($kept.Count -lt $entries.Count -and $kept.Count -gt 0 -and $kept[0].Trim('"').ToLower().EndsWith('userinit.exe')) {
            $new = ($kept -join ',') + ','
            Set-ItemProperty $wl -Name Userinit -Value $new -Type String
            Write-Log "  Userinit -> '$new'"
        }
    }
    foreach ($p in Get-Profiles) {
        Write-Log "  user $($p.Sid) ($($p.Dir))"
        if (Test-Path "Registry::HKEY_USERS\$($p.Sid)") {
            Revert-UserHive "HKEY_USERS\$($p.Sid)" $p.Dir
        } elseif (Test-Path (Join-Path $p.Dir 'NTUSER.DAT')) {
            & reg.exe load 'HKU\HearthTmp' (Join-Path $p.Dir 'NTUSER.DAT') | Out-Null
            if ($LASTEXITCODE -eq 0) {
                Revert-UserHive 'HKEY_USERS\HearthTmp' $p.Dir
                [gc]::Collect(); [gc]::WaitForPendingFinalizers()
                & reg.exe unload 'HKU\HearthTmp' | Out-Null
            } else {
                Write-Log "  could not load hive; skipped"
            }
        }
    }
}

# 4. Taskbar auto-hide (current user)
$statePath = Join-Path $env:LOCALAPPDATA 'Hearth\state.json'
if (Test-Path $statePath) {
    try {
        $st = Get-Content $statePath -Raw | ConvertFrom-Json
        if ($null -ne $st.autohide_prev) { [CmTaskbar]::SetAutoHide([bool]$st.autohide_prev); Write-Log "4. taskbar auto-hide restored to $($st.autohide_prev)" }
        '{"taskbar_hidden":false,"autohide_prev":null}' | Set-Content $statePath -Encoding ascii
    } catch { }
}

# 5. Files, shortcuts, Apps entry
& schtasks.exe /Delete /TN Hearth /F 2>$null | Out-Null
& schtasks.exe /Delete /TN "Hearth Network" /F 2>$null | Out-Null
& schtasks.exe /Delete /TN "Hearth CPU" /F 2>$null | Out-Null
foreach ($t in 'ConsoleMode', 'ConsoleMode CPU', 'ConsoleMode Network') { & schtasks.exe /Delete /TN $t /F 2>$null | Out-Null }
Remove-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run' -Name ConsoleMode -ErrorAction SilentlyContinue
Remove-ItemProperty 'HKLM:\Software\Microsoft\Windows\CurrentVersion\Run' -Name Hearth -ErrorAction SilentlyContinue
Remove-Item (Join-Path $env:ProgramData 'Microsoft\Windows\Start Menu\Programs\Hearth') -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item "HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\$AppId" -Recurse -Force -ErrorAction SilentlyContinue
if ($RemoveData) {
    $code = Invoke-Hearth '--purge'
    foreach ($p in Get-Profiles) { Remove-Item (Join-Path $p.Dir 'AppData\Local\Hearth') -Recurse -Force -ErrorAction SilentlyContinue }
    Remove-Item $MachineDir -Recurse -Force -ErrorAction SilentlyContinue
    Remove-Item (Join-Path $env:ProgramData 'ConsoleMode') -Recurse -Force -ErrorAction SilentlyContinue
    Write-Host "5. config, backups and logs removed"
}
Remove-Item $InstallDir -Recurse -Force -ErrorAction SilentlyContinue
Write-Host "5. program files and shortcuts removed"

Write-Host ""
Write-Host "Hearth removed. Reboot so hardware-accelerated GPU scheduling reverts."
