# Runs on a clean Windows (GitHub's machine or Windows Sandbox) with the prepared folder at C:\jk.
# Installs, closes and uninstalls the app with no one at the keyboard, for one scenario named in
# C:\jk\scenario.txt:
#   webview    removes the WebView2 registry entries the Sandbox reports, installs, then opens the
#              app's window and looks for the WebView2 processes under it
#   lifecycle  fresh install over a seeded journal, install over a running copy, --quit, uninstall
#              keeping the journal, then install five times more and uninstall deleting it
#   update     the same, starting from the live version (C:\jk\previous holds its installer) and
#              updating the running copy the way the app's updater does
# Every journalko start in the lifecycle steps is named by its parent (process start trace, needs
# the elevated console). The script first waits for Explorer's sign-in pass over the Run values
# (a sentinel value, at most 60 s), so that pass cannot start the app in the middle of a step.
# Writes C:\jk\out\result.txt: first line PASS or FAIL: <first failing check>, then one OK or FAIL
# line per check, then notes, then the whole app.log. A check that could not run is a FAIL.
# PowerShell 5.1: no newer syntax.
$ErrorActionPreference = 'Stop'

$jk = 'C:\jk'
$outDir = Join-Path $jk 'out'
$resultFile = Join-Path $outDir 'result.txt'
$dataDir = Join-Path $env:LOCALAPPDATA 'JournalKO'
$progDir = Join-Path $env:LOCALAPPDATA 'Programs\JournalKO'
$exe = Join-Path $progDir 'journalko.exe'
$uninstaller = Join-Path $progDir 'uninstall.exe'
$appLog = Join-Path $dataDir 'diagnostics\app.log'
$runKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
$approvedKey = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run'
$junctionTarget = Join-Path $env:LOCALAPPDATA 'jk-junction-target'
$junction = Join-Path $dataDir 'jk-junction'
$traceId = 'jk-journalko-start'

# Explorer runs the per-user Run values once per sign-in, some seconds after it, and this script
# starts at sign-in: a Run value the app writes during the test could be started by that pass.
# So the first thing done is to plant a sentinel value that writes a flag file; the script waits
# for the flag (at most 60 s) before any step, then removes the value. A flag that never comes
# means the pass ran before the script. The flag goes to the user's temp folder, which the pass
# (same user, not elevated) can always write to.
$scriptStart = Get-Date
$runPassName = 'jk-run-pass'
$runPassFlag = Join-Path $env:TEMP 'jk-run-pass.flag'
$runPassPlantError = $null
try {
    if (Test-Path -LiteralPath $runPassFlag) { Remove-Item -LiteralPath $runPassFlag -Force }
    # -Force creates a missing key; the guard keeps it from replacing an existing key.
    if (-not (Test-Path -LiteralPath $runKey)) { New-Item -Path $runKey -Force | Out-Null }
    Set-ItemProperty -Path $runKey -Name $runPassName -Value ('cmd.exe /d /c type nul > "' + $runPassFlag + '"') -ErrorAction Stop
} catch { $runPassPlantError = $_.Exception.Message }

function Say([string]$text) { Write-Host $text }


$planned = New-Object System.Collections.Generic.List[string]
$checks = @{}
$extraOrder = New-Object System.Collections.Generic.List[string]
$notes = New-Object System.Collections.Generic.List[string]
$script:logSnapshot = $null

function Plan([string[]]$names) { foreach ($n in $names) { $planned.Add($n) } }

function Check([string]$name, [bool]$passed, [string]$detail) {
    if (-not $planned.Contains($name) -and -not $extraOrder.Contains($name)) { $extraOrder.Add($name) }
    $checks[$name] = [pscustomobject]@{ Passed = $passed; Detail = $detail }
    if ($passed) { Write-Host "  OK   $name ($detail)" -ForegroundColor Green }
    else { Write-Host "  FAILED: $name ($detail)" -ForegroundColor Red }
}

function Note([string]$text) {
    $notes.Add($text)
    Say "  note: $text"
}

function Step-Failed([string]$step, $err) {
    $msg = "$step stopped: $($err.Exception.Message)"
    Write-Host "FAILED: $msg" -ForegroundColor Red
    $notes.Add("FAILED: $msg")
}

function Write-Result {
    $lines = New-Object System.Collections.Generic.List[string]
    $order = New-Object System.Collections.Generic.List[string]
    foreach ($n in $planned) { $order.Add($n) }
    foreach ($n in $extraOrder) { $order.Add($n) }
    $rows = New-Object System.Collections.Generic.List[string]
    # A check that failed names the fault; one that did not run only follows from it.
    $firstFail = $null
    $firstMissing = $null
    foreach ($n in $order) {
        if ($checks.ContainsKey($n)) {
            $c = $checks[$n]
            $passed = $c.Passed
            $detail = $c.Detail
            if (-not $passed -and $null -eq $firstFail) { $firstFail = $n }
        } else {
            $passed = $false
            $detail = 'did not run: an earlier step stopped'
            if ($null -eq $firstMissing) { $firstMissing = $n }
        }
        $rows.Add("$(if ($passed) { 'OK  ' } else { 'FAIL' }) $n ($detail)")
    }
    if ($null -eq $firstFail) { $firstFail = $firstMissing }
    if ($order.Count -eq 0) { $firstFail = 'no checks ran' }
    if ($null -eq $firstFail) { $lines.Add('PASS') } else { $lines.Add("FAIL: $firstFail") }
    foreach ($r in $rows) { $lines.Add($r) }
    $lines.Add('')
    $lines.Add('--- notes ---')
    foreach ($n in $notes) { $lines.Add($n) }
    $lines.Add('')
    try {
        if (Test-Path -LiteralPath $appLog) {
            $lines.Add('--- app.log ---')
            foreach ($l in @(Get-Content -LiteralPath $appLog)) { $lines.Add([string]$l) }
        } elseif ($null -ne $script:logSnapshot) {
            $lines.Add('--- app.log (copied before the data folder was deleted) ---')
            foreach ($l in $script:logSnapshot) { $lines.Add([string]$l) }
        } else {
            $lines.Add('--- app.log ---')
            $lines.Add('(no app.log)')
        }
    } catch {
        $lines.Add("(app.log could not be read: $($_.Exception.Message))")
    }
    Say ''
    if ($null -eq $firstFail) { Write-Host 'PASS' -ForegroundColor Green }
    else { Write-Host "FAILED: $firstFail" -ForegroundColor Red }
    try {
        New-Item -ItemType Directory -Force -Path $outDir | Out-Null
        [IO.File]::WriteAllLines($resultFile, [string[]]$lines, (New-Object Text.UTF8Encoding($false)))
        Say "result written to $resultFile"
    } catch {
        Write-Host "FAILED: result.txt could not be written: $($_.Exception.Message)" -ForegroundColor Red
        Write-Host '--- the result, for copying by hand ---'
        foreach ($l in $lines) { Write-Host $l }
    }
}


# The WebView2 runtime the app's window needs: the version its own installer records in the
# registry, and how many runtime programs are on disk.
function Get-WebView2State {
    $id = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
    $found = @()
    foreach ($key in @("HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$id", "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$id", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$id")) {
        $pv = (Get-ItemProperty -Path $key -Name pv -ErrorAction SilentlyContinue).pv
        if ($pv) { $found += "$key pv=$pv" }
    }
    $dir = Join-Path ${env:ProgramFiles(x86)} 'Microsoft\EdgeWebView\Application'
    $exes = @(Get-ChildItem -LiteralPath $dir -Recurse -Filter 'msedgewebview2.exe' -File -ErrorAction SilentlyContinue)
    $reg = if ($found.Count -gt 0) { $found -join '; ' } else { 'no registry entry' }
    return "$reg | runtime programs on disk: $($exes.Count)"
}

function Get-LogLines {
    if (Test-Path -LiteralPath $appLog) { return ,@(Get-Content -LiteralPath $appLog) }
    return ,@()
}

function Get-LogMark { return (Get-LogLines).Count }

# Index of the first line at or after $from that matches, or -1.
function Find-LogLine([int]$from, [string]$pattern) {
    $lines = Get-LogLines
    # The log rotates at 1 MB: a shorter log than the mark is a new file.
    if ($from -gt $lines.Count) { $from = 0 }
    for ($i = $from; $i -lt $lines.Count; $i++) { if ($lines[$i] -match $pattern) { return $i } }
    return -1
}

function Wait-LogLine([int]$from, [string]$pattern, [int]$timeoutSec) {
    $deadline = (Get-Date).AddSeconds($timeoutSec)
    while ($true) {
        $i = Find-LogLine $from $pattern
        if ($i -ge 0) { return $i }
        if ((Get-Date) -gt $deadline) { return -1 }
        Start-Sleep -Milliseconds 250
    }
}

function Get-LogLineAt([int]$index) {
    $lines = Get-LogLines
    if ($index -ge 0 -and $index -lt $lines.Count) { return [string]$lines[$index] }
    return $null
}

function Get-LogTime([string]$line) {
    if ($null -eq $line) { return $null }
    $m = [regex]::Match($line, '^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}\.\d{3}Z) ')
    if (-not $m.Success) { return $null }
    $styles = [Globalization.DateTimeStyles]::AssumeUniversal -bor [Globalization.DateTimeStyles]::AdjustToUniversal
    return [DateTime]::ParseExact($m.Groups[1].Value, "yyyy-MM-dd'T'HH:mm:ss.fff'Z'", [Globalization.CultureInfo]::InvariantCulture, $styles)
}

$exitLine = ' INFO exit$'
$watchingLine = 'status: Watching$'
$startLine = ' INFO JournalKO \d'

function Get-AppProcesses { return ,@(Get-Process -Name 'journalko' -ErrorAction SilentlyContinue) }

# Starts the installed app and keeps its process handle (so its exit code can be read later).
function Start-App([string[]]$arguments) {
    if ($arguments -and $arguments.Count -gt 0) { $p = Start-Process -FilePath $exe -ArgumentList $arguments -PassThru }
    else { $p = Start-Process -FilePath $exe -PassThru }
    $null = $p.Handle
    return $p
}

# Runs the installer and waits for it alone (the WebView2 setup it runs is waited for by the
# installer itself; anything that setup leaves running is not ours to wait for). The installer
# waits for that setup with no limit, so this wait has one: $setupLimitSec, set per scenario.
# With -Watch the wait lists the processes as it goes (see Update-ProcessCache), so the starts the
# install causes can be named afterwards.
function Invoke-Setup([string]$setupPath, [string[]]$arguments, [switch]$Watch) {
    $started = Get-Date
    $startedUtc = [DateTime]::UtcNow
    $p = Start-Process -FilePath $setupPath -ArgumentList $arguments -PassThru
    # Without this, Windows PowerShell may report no exit code.
    $null = $p.Handle
    if ($Watch) {
        $deadline = $started.AddSeconds($setupLimitSec)
        while (-not $p.HasExited -and (Get-Date) -lt $deadline) {
            Update-ProcessCache
            Start-Sleep -Milliseconds 50
        }
        $finished = $p.HasExited
    } else {
        $finished = $p.WaitForExit($setupLimitSec * 1000)
    }
    $code = if ($finished) { $p.ExitCode } else { $null }
    return [pscustomobject]@{ Code = $code; Finished = $finished; Seconds = ((Get-Date) - $started).TotalSeconds; StartedUtc = $startedUtc; Pid = [int]$p.Id }
}

# Every process seen alive while the cache was being filled, by id: Name, Parent, CommandLine.
# A start that ended before it was looked at, or whose parent has ended since, can still be named.
$script:procCache = @{}
function Update-ProcessCache($listing) {
    if ($null -eq $listing) { $listing = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue) }
    foreach ($p in @($listing)) {
        $id = [int]$p.ProcessId
        $old = $script:procCache[$id]
        if ($null -eq $old -or $old.Name -ne [string]$p.Name -or (-not $old.CommandLine -and $p.CommandLine)) {
            $script:procCache[$id] = [pscustomobject]@{ Name = [string]$p.Name; Parent = [int]$p.ParentProcessId; CommandLine = [string]$p.CommandLine }
        }
    }
}

# Keeps the cache filling for a while (instead of a plain sleep).
function Watch-Processes([double]$seconds) {
    $until = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $until) {
        Update-ProcessCache
        Start-Sleep -Milliseconds 100
    }
}

# True when $id is one of $roots or a process under one of them, as far as the cache knows.
function Test-UnderRoots([int]$id, [int[]]$roots) {
    $cur = $id
    for ($depth = 0; $depth -lt 8; $depth++) {
        if ($roots -contains $cur) { return $true }
        $info = $script:procCache[$cur]
        if ($null -eq $info -or $info.Parent -le 0 -or $info.Parent -eq $cur) { return $false }
        $cur = $info.Parent
    }
    return $false
}

# The exit-code check of an install; throws (stopping the step) when the installer did not end.
function Check-Setup([string]$name, $r) {
    if (-not $r.Finished) {
        Check $name $false "the installer was still running after $setupLimitSec s"
        throw "the installer was still running after $setupLimitSec s"
    }
    Check $name ($r.Code -eq 0) "exit code $($r.Code)"
}

# Visible top-level windows of the journalko processes: title and window class. A message box has
# the class #32770; its text is read from the box's static text (control id 0xFFFF).
$script:windowsApi = $false
try {
    Add-Type -ErrorAction Stop @'
using System; using System.Text; using System.Collections.Generic; using System.Runtime.InteropServices;
public static class JkWindows {
  delegate bool EnumProc(IntPtr h, IntPtr l);
  [DllImport("user32.dll")] static extern bool EnumWindows(EnumProc p, IntPtr l);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder sb, int n);
  [DllImport("user32.dll", CharSet=CharSet.Unicode)] static extern uint GetDlgItemText(IntPtr h, int id, StringBuilder sb, int n);
  public static List<string[]> Visible(uint[] pids) {
    var r = new List<string[]>();
    EnumWindows((h, l) => {
      uint p; GetWindowThreadProcessId(h, out p);
      if (Array.IndexOf(pids, p) >= 0 && IsWindowVisible(h)) {
        var t = new StringBuilder(256); GetWindowText(h, t, 256);
        var c = new StringBuilder(256); GetClassName(h, c, 256);
        var x = new StringBuilder(512); GetDlgItemText(h, 0xFFFF, x, 512);
        r.Add(new string[] { p.ToString(), t.ToString(), c.ToString(), x.ToString() });
      }
      return true; }, IntPtr.Zero);
    return r;
  }
}
'@
    $script:windowsApi = $true
} catch {
    $script:windowsApiError = $_.Exception.Message
}

function Get-AppWindows {
    $ids = @((Get-AppProcesses) | ForEach-Object { [uint32]$_.Id })
    $list = @()
    if ($ids.Count -eq 0) { return ,$list }
    if ($script:windowsApi) {
        foreach ($w in [JkWindows]::Visible([uint32[]]$ids)) {
            $list += [pscustomobject]@{ Pid = $w[0]; Title = $w[1]; Class = $w[2]; Text = $w[3] }
        }
    } else {
        foreach ($p in (Get-AppProcesses)) {
            if ($p.MainWindowTitle) { $list += [pscustomobject]@{ Pid = $p.Id; Title = $p.MainWindowTitle; Class = '?'; Text = '' } }
        }
    }
    return ,$list
}

# Waits for a process and everything it started (an NSIS uninstaller copies itself to the temp
# folder, starts that copy and exits at once). Children are found by their parent's id; a process
# created before the root is never counted, so a reused id cannot pull in a stranger.
function Wait-ProcessTree([System.Diagnostics.Process]$root, [DateTime]$startedAt, [int]$timeoutSec) {
    $since = $startedAt.AddSeconds(-1)
    $known = @{}
    $known[[int]$root.Id] = $true
    $deadline = (Get-Date).AddSeconds($timeoutSec)
    while ($true) {
        $all = @(Get-CimInstance Win32_Process -ErrorAction SilentlyContinue)
        Update-ProcessCache $all
        $grew = $true
        while ($grew) {
            $grew = $false
            foreach ($p in $all) {
                $id = [int]$p.ProcessId
                if ($known.ContainsKey([int]$p.ParentProcessId) -and -not $known.ContainsKey($id) -and $p.CreationDate -and $p.CreationDate -ge $since) {
                    $known[$id] = $true
                    $grew = $true
                }
            }
        }
        $alive = @($all | Where-Object { $known.ContainsKey([int]$_.ProcessId) -and ([int]$_.ProcessId -ne [int]$root.Id -or -not $root.HasExited) })
        if ($alive.Count -eq 0) { return $true }
        if ((Get-Date) -gt $deadline) { return $false }
        Start-Sleep -Milliseconds 250
    }
}

$uninstallLimitSec = 120
function Invoke-Uninstall([string[]]$arguments) {
    $started = Get-Date
    $startedUtc = [DateTime]::UtcNow
    $p = Start-Process -FilePath $uninstaller -ArgumentList $arguments -PassThru
    $null = $p.Handle
    $done = $p.WaitForExit($uninstallLimitSec * 1000) -and (Wait-ProcessTree $p $started $uninstallLimitSec)
    $code = if ($p.HasExited) { $p.ExitCode } else { $null }
    return [pscustomobject]@{ Code = $code; Finished = $done; Seconds = ((Get-Date) - $started).TotalSeconds; StartedUtc = $startedUtc; Pid = [int]$p.Id }
}

# Asks the running copy to close with --quit and waits up to $timeoutSec; asks once more if it is
# still there. True when no journalko process is left.
function Stop-AppCleanly([int]$timeoutSec) {
    foreach ($attempt in 1, 2) {
        if ((Get-AppProcesses).Count -eq 0) { return $true }
        if (-not (Test-Path -LiteralPath $exe)) { return $false }
        $q = Start-App @('--quit')
        $null = $q.WaitForExit(10000)
        $deadline = (Get-Date).AddSeconds($timeoutSec)
        while ((Get-AppProcesses).Count -gt 0 -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 100 }
    }
    return ((Get-AppProcesses).Count -eq 0)
}

function Get-RawHashes {
    $rawDir = Join-Path $dataDir 'raw'
    $map = @{}
    if (-not (Test-Path -LiteralPath $rawDir)) { return $null }
    $prefix = (Resolve-Path -LiteralPath $rawDir).Path.TrimEnd('\') + '\'
    foreach ($f in @(Get-ChildItem -LiteralPath $rawDir -Recurse -File -Force)) {
        $map[$f.FullName.Substring($prefix.Length).Replace('\', '/')] = (Get-FileHash -LiteralPath $f.FullName -Algorithm SHA256).Hash
    }
    return $map
}

# "<n> recorded, <m> missing, <a> new, <c> changed" and whether all are zero.
function Compare-Hashes($before, $now) {
    if ($null -eq $before) { return @($false, 'no hashes were recorded before') }
    if ($null -eq $now) { return @($false, 'the raw folder is missing now') }
    if ($before.Count -eq 0) { return @($false, 'the seed had no raw files') }
    $missing = @($before.Keys | Where-Object { -not $now.ContainsKey($_) })
    $added = @($now.Keys | Where-Object { -not $before.ContainsKey($_) })
    $changed = @($before.Keys | Where-Object { $now.ContainsKey($_) -and $now[$_] -ne $before[$_] })
    $ok = ($missing.Count + $added.Count + $changed.Count) -eq 0
    return @($ok, "$($before.Count) recorded, $($missing.Count) missing, $($added.Count) new, $($changed.Count) changed")
}

function Get-DataListing {
    if (-not (Test-Path -LiteralPath $dataDir)) { return ,@() }
    $prefix = (Resolve-Path -LiteralPath $dataDir).Path.TrimEnd('\') + '\'
    $items = @(Get-ChildItem -LiteralPath $dataDir -Recurse -Force | ForEach-Object { $_.FullName.Substring($prefix.Length) })
    [Array]::Sort($items, [StringComparer]::OrdinalIgnoreCase)
    return ,$items
}

function Get-RunValue([string]$key, [string]$name) {
    $item = Get-ItemProperty -Path $key -Name $name -ErrorAction SilentlyContinue
    if ($null -eq $item) { return $null }
    return $item.$name
}

# The one installer in C:\jk\<folder>: its Path and the Version in its name.
function Get-OnlySetup([string]$folder) {
    $found = @(Get-ChildItem -LiteralPath (Join-Path $jk $folder) -Filter '*-setup.exe' -File -ErrorAction SilentlyContinue)
    if ($found.Count -ne 1) { throw "expected exactly one installer in C:\jk\$folder, found $($found.Count)" }
    $m = [regex]::Match($found[0].Name, '^JournalKO_(\d+\.\d+\.\d+)_x64-setup\.exe$')
    if (-not $m.Success) { throw "the installer name does not carry a version: $($found[0].Name)" }
    Note "$folder $($found[0].Name), sha256 $((Get-FileHash -LiteralPath $found[0].FullName -Algorithm SHA256).Hash)"
    return [pscustomobject]@{ Path = $found[0].FullName; Version = $m.Groups[1].Value }
}

function Get-ExeVersion {
    if (-not (Test-Path -LiteralPath $exe)) { return $null }
    $v = (Get-Item -LiteralPath $exe).VersionInfo.ProductVersion
    if ($null -eq $v) { return $null }
    return ([string]$v).Trim()
}

function Test-Version([string]$expected) { return (Get-ExeVersion) -in @($expected, "$expected.0") }

# Removes the queued journalko start events and returns them, one object each: Pid, ParentPid.
# $null when the trace is not running.
function Pop-StartEvents {
    if (-not $script:traceOn) { return $null }
    $ev = @(Get-Event -SourceIdentifier $traceId -ErrorAction SilentlyContinue)
    $list = New-Object System.Collections.Generic.List[object]
    foreach ($e in $ev) {
        $n = $e.SourceEventArgs.NewEvent
        $list.Add([pscustomobject]@{ Pid = [int]$n.ProcessID; ParentPid = [int]$n.ParentProcessID })
        Remove-Event -EventIdentifier $e.EventIdentifier -ErrorAction SilentlyContinue
    }
    $arr = $list.ToArray()
    return ,$arr
}

# Names each start: its parent and command line (read while the process is alive, else from the
# cache), whether it is still running, and where it came from (Origin):
#   script     started by this PowerShell: the app, or this script's own --quit
#   installer  started by one of the installers in $installerIds or a process under one: the
#              installer hook's --quit
#   run-pass   started by explorer.exe with the command line of Run\JournalKO: Explorer's sign-in
#              pass over the Run values
#   other      anything else
function Get-StartRecords($starts, [int[]]$installerIds, [string]$prefix = '') {
    $runValue = Get-RunValue $runKey 'JournalKO'
    $out = @()
    foreach ($s in @($starts)) {
        $self = Get-CimInstance Win32_Process -Filter "ProcessId=$($s.Pid)" -ErrorAction SilentlyContinue
        $alive = ($null -ne $self) -and ([string]$self.Name -eq 'journalko.exe')
        $cl = $null
        if ($alive) {
            $cl = [string]$self.CommandLine
            $script:procCache[[int]$s.Pid] = [pscustomobject]@{ Name = [string]$self.Name; Parent = [int]$self.ParentProcessId; CommandLine = $cl }
        } else {
            $c = $script:procCache[[int]$s.Pid]
            if ($null -ne $c -and $c.Name -eq 'journalko.exe') { $cl = $c.CommandLine }
        }
        $parentName = $null
        $pc = $script:procCache[[int]$s.ParentPid]
        if ($null -ne $pc) { $parentName = $pc.Name }
        else {
            $par = Get-CimInstance Win32_Process -Filter "ProcessId=$($s.ParentPid)" -ErrorAction SilentlyContinue
            if ($null -ne $par) { $parentName = [string]$par.Name }
        }
        if ($s.ParentPid -eq $PID) { $origin = 'script' }
        elseif (Test-UnderRoots $s.ParentPid $installerIds) { $origin = 'installer' }
        elseif ($parentName -eq 'explorer.exe' -and $cl -and $null -ne $runValue -and $cl.Trim() -eq ([string]$runValue).Trim()) { $origin = 'run-pass' }
        else { $origin = 'other' }
        $label = switch ($origin) { 'script' { 'this script' } 'installer' { 'the installer' } 'run-pass' { 'Explorer''s sign-in Run pass' } default { 'unexpected' } }
        $text = "${prefix}pid $($s.Pid) [$label], parent $($s.ParentPid) $(if ($parentName) { $parentName } else { '(ended before it was seen)' }), $(if ($alive) { 'running' } else { 'ended' }), command line: $(if ($cl) { $cl } else { '(ended before it could be read)' })"
        $out += [pscustomobject]@{ Pid = [int]$s.Pid; ParentPid = [int]$s.ParentPid; ParentName = $parentName; CommandLine = $cl; Alive = $alive; Origin = $origin; Text = $text }
    }
    return ,$out
}

function Join-StartTexts($records) {
    if ($null -eq $records) { return 'none' }
    $r = @($records)
    if ($r.Count -eq 0) { return 'none' }
    return (($r | ForEach-Object { $_.Text }) -join '; ')
}

# The start trace hands its events over late (a second or more after the start), so a read right
# after an action misses its starts and they land in the next step. This read keeps collecting:
# once $expected starts have come it stops after 2 s with nothing new; short of that, after 4 s
# with nothing new; never longer than 20 s. $null when the trace is not running.
function Pop-StartEventsSettled([int]$expected) {
    if (-not $script:traceOn) { return $null }
    $all = New-Object System.Collections.Generic.List[object]
    $begin = Get-Date
    $lastNew = $begin
    while ($true) {
        $batch = Pop-StartEvents
        if ($null -ne $batch -and $batch.Count -gt 0) {
            foreach ($x in $batch) { $all.Add($x) }
            $lastNew = Get-Date
        }
        $now = Get-Date
        $quiet = ($now - $lastNew).TotalSeconds
        if ($expected -gt 0 -and $all.Count -ge $expected -and $quiet -ge 2) { break }
        if ($quiet -ge 4) { break }
        if (($now - $begin).TotalSeconds -ge 20) { break }
        Start-Sleep -Milliseconds 100
    }
    $arr = $all.ToArray()
    return ,$arr
}

# Step 3's verdict: every start between steps 2 and 3 and in step 3 made by this script, and two
# in step 3 (the app and --quit). Returns @(passed, detail).
function Get-Step3Verdict($betweenRecords, $step3Records) {
    $between = @($betweenRecords | Where-Object { $null -ne $_ })
    $own = @($step3Records | Where-Object { $null -ne $_ })
    $foreign = @($between | Where-Object { $_.Origin -ne 'script' })
    $notOurs = @(@($own | Where-Object { $_.Origin -ne 'script' }) + $foreign)
    $ok = ($notOurs.Count -eq 0) -and ($own.Count -eq 2)
    $detail = "$($own.Count) start(s) in step 3 (2 expected), $($foreign.Count) between steps 2 and 3 not made by this script$(if ($notOurs.Count -gt 0) { '; not made by this script: ' + (Join-StartTexts $notOurs) })"
    return @($ok, $detail)
}

# Step 4's verdict: before the uninstall only this script starts journalko; during it, at most the
# uninstaller hook's one --quit. Returns @(passed, detail).
function Get-Step4Verdict($preRecords, $uRecords) {
    $pre = @($preRecords | Where-Object { $null -ne $_ })
    $during = @($uRecords | Where-Object { $null -ne $_ })
    $badPre = @($pre | Where-Object { $_.Origin -ne 'script' })
    $badU = @($during | Where-Object { $_.Origin -ne 'installer' })
    $hookQuits = @($during | Where-Object { $_.Origin -eq 'installer' })
    $bad = @($badPre + $badU)
    $ok = ($bad.Count -eq 0) -and ($hookQuits.Count -le 1)
    $detail = "before the uninstall: $($pre.Count) start(s), $($badPre.Count) not from this script; during it: $($during.Count) start(s), $($hookQuits.Count) from the uninstaller (at most 1 expected), $($badU.Count) from elsewhere$(if ($bad.Count -gt 0) { ': ' + (Join-StartTexts $bad) })"
    return @($ok, $detail)
}

# One step 5 round's starts, settled and named "install <n>: ...": Count (starts traced), Records,
# Error (a message when they could not be named, else $null). Never throws, so one round's trouble
# is a failed check, not the end of step 5.
function Get-RoundStarts([int]$round, [int]$setupPid) {
    $n = $null
    try {
        $n = Pop-StartEventsSettled 0
        if ($null -eq $n) { return [pscustomobject]@{ Count = 0; Records = @(); Error = $null } }
        $recs = Get-StartRecords $n @($setupPid) "install ${round}: "
        return [pscustomobject]@{ Count = $n.Count; Records = $recs; Error = $null }
    } catch {
        $count = if ($null -ne $n) { $n.Count } else { 0 }
        return [pscustomobject]@{ Count = $count; Records = @(); Error = "install ${round}: its starts could not be named: $($_.Exception.Message)" }
    }
}


if (Test-Path -LiteralPath $resultFile) {
    Remove-Item -LiteralPath $resultFile -Force
    Say "removed old $resultFile"
}

# The sentinel planted at the top: wait for Explorer's sign-in Run pass, then remove the value.
$runPassCheck = 'the sign-in Run pass is over before the test (sentinel Run\jk-run-pass)'
if ($null -ne $runPassPlantError) {
    # A value half planted is removed as well.
    Remove-ItemProperty -Path $runKey -Name $runPassName -ErrorAction SilentlyContinue
    Check $runPassCheck $false "the sentinel could not be planted: $runPassPlantError"
} else {
    $runPassFired = $false
    $runPassSecs = 0
    $runPassRemoveError = $null
    try {
        Say 'Waiting for Explorer''s sign-in Run pass (at most 60 s after the script started)'
        $runPassDeadline = $scriptStart.AddSeconds(60)
        while (-not (Test-Path -LiteralPath $runPassFlag) -and (Get-Date) -lt $runPassDeadline) { Start-Sleep -Milliseconds 250 }
        $runPassFired = Test-Path -LiteralPath $runPassFlag
        $runPassSecs = ((Get-Date) - $scriptStart).TotalSeconds
    } finally {
        # Removed however the wait ended.
        try { Remove-ItemProperty -Path $runKey -Name $runPassName -ErrorAction Stop }
        catch { $runPassRemoveError = $_.Exception.Message }
    }
    if ($runPassFired) { Note ("Explorer's sign-in Run pass fired {0:N1} s after the script started (sentinel Run\jk-run-pass)" -f $runPassSecs) }
    else { Note 'the sentinel Run\jk-run-pass was not seen within 60 s: the sign-in pass most likely ran before the script' }
    if ($null -ne $runPassRemoveError) { Check $runPassCheck $false "the sentinel value could not be removed: $runPassRemoveError" }
    else { Check $runPassCheck $true "$(if ($runPassFired) { 'fired' } else { 'not seen within 60 s' }); the value is removed" }
}

$scenario = $null
$scenarioFile = Join-Path $jk 'scenario.txt'
if (Test-Path -LiteralPath $scenarioFile) { $scenario = ([string](Get-Content -LiteralPath $scenarioFile -Raw)).Trim() }

if ($scenario -eq 'webview') {
    Plan @(
        'WebView2 registry entries removed before the install',
        'installer exit code 0',
        'program installed',
        'app.log has no "the window did not open" line',
        'a msedgewebview2 process runs under journalko'
    )
} elseif ($scenario -in @('lifecycle', 'update')) {
    Plan @(
        'step 1: installer exit code 0',
        'step 1: journalko.exe and uninstall.exe under Programs\JournalKO'
        if ($scenario -eq 'update') { 'step 1: the installed version is the live one' }
        'step 1: nothing added to the data folder',
        'step 1: raw files unchanged',
        'step 2: the app was tracking before the install (status: Watching)',
        'step 2: the app closed itself (exit line after the install began)',
        'step 2: installer exit code 0',
        'step 2: installed exe intact (its version reads back)',
        'step 2: every journalko start came from this script or the installer',
        'step 2: no journalko process left (unless the installer restarted it)',
        'step 3: the app was tracking before --quit (status: Watching)',
        'step 3: the process is gone within 3 s of --quit',
        'step 3: app.log ends with exit',
        'step 3: every journalko start came from this script (the app and --quit)',
        'step 4: the app wrote its start-with-Windows value',
        'step 4: the app closed itself (exit line after the uninstall began)',
        'step 4: program files gone',
        'step 4: both start-with-Windows values gone',
        'step 4: raw files unchanged',
        'step 4: no journalko process left',
        'step 4: every journalko start came from this script or the uninstaller''s --quit',
        'step 5: the installs with the app not running started no journalko process',
        'step 5: all five installs exited with code 0',
        'step 5: the data folder is gone',
        'step 5: nothing else under Local AppData is missing',
        'step 5: the junction target outside the data folder survived'
    )
} else {
    Write-Host "FAILED: C:\jk\scenario.txt must say webview, lifecycle or update, found '$scenario'" -ForegroundColor Red
    Check 'scenario named' $false "scenario.txt: '$scenario'"
    Write-Result
    return
}

Say "JournalKO install test, scenario: $scenario"
$isAdmin = ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)
Note "scenario $scenario; Windows $([Environment]::OSVersion.Version); PowerShell $($PSVersionTable.PSVersion); elevated: $isAdmin"

# In webview the installer downloads the WebView2 runtime.
$setupLimitSec = if ($scenario -eq 'webview') { 600 } else { 180 }
$preflightOk = $false
try {
    $new = Get-OnlySetup 'installer'
    $first = if ($scenario -eq 'update') { Get-OnlySetup 'previous' } else { $new }
    if (Test-Path -LiteralPath $dataDir) { throw "$dataDir already exists, this must be a clean Windows" }
    if (Test-Path -LiteralPath $progDir) { throw "$progDir already exists, this must be a clean Windows" }
    if ((Get-AppProcesses).Count -gt 0) { throw 'a journalko process is already running, this must be a clean Windows' }
    if (-not (Test-Path -LiteralPath (Join-Path $jk 'seed\raw'))) { throw 'C:\jk\seed\raw is missing' }
    $preflightOk = $true
}
catch { Step-Failed 'preparation' $_ }


if ($preflightOk -and $scenario -eq 'webview') {
    try {
        Say 'Copying the seed journal to the app data folder (so the window has something to show)'
        Copy-Item -LiteralPath (Join-Path $jk 'seed') -Destination $dataDir -Recurse

        Say 'Step 1: WebView2 state, then removing the registry entries the Sandbox reports'
        $before = Get-WebView2State
        Note "WebView2 before: $before"
        $id = '{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}'
        $removed = @()
        $failed = @()
        foreach ($key in @("HKLM:\SOFTWARE\WOW6432Node\Microsoft\EdgeUpdate\Clients\$id", "HKLM:\SOFTWARE\Microsoft\EdgeUpdate\Clients\$id", "HKCU:\Software\Microsoft\EdgeUpdate\Clients\$id")) {
            $pv = (Get-ItemProperty -Path $key -Name pv -ErrorAction SilentlyContinue).pv
            if (-not $pv) { continue }
            try {
                Remove-ItemProperty -Path $key -Name pv -ErrorAction Stop
                $removed += "$key pv=$pv"
            } catch {
                $failed += "$key ($($_.Exception.Message))"
            }
        }
        $left = Get-WebView2State
        Note "WebView2 after removing: $left"
        if ($failed.Count -gt 0) { Check 'WebView2 registry entries removed before the install' $false "could not remove: $($failed -join '; ')" }
        elseif ($left -notlike 'no registry entry*') { Check 'WebView2 registry entries removed before the install' $false "still there: $left" }
        else { Check 'WebView2 registry entries removed before the install' $true "removed $($removed.Count): $(if ($removed.Count -gt 0) { $removed -join '; ' } else { 'there were none' })" }

        Say 'Step 1b: installing silently'
        $r = Invoke-Setup $new.Path @('/S')
        Note ("install took {0:N1} s" -f $r.Seconds)
        Note "WebView2 after the install: $(Get-WebView2State)"
        Check-Setup 'installer exit code 0' $r
        $version = Get-ExeVersion
        Check 'program installed' ($null -ne $version) "$(if ($null -ne $version) { "$exe version $version" } else { "no $exe" })"
        if ($null -eq $version) { throw 'the program is not installed, the window cannot be tried' }

        Say 'Step 2: starting the app with its window, waiting 15 s'
        $mark = Get-LogMark
        $app = Start-App @()
        Start-Sleep -Seconds 15
        $started = Find-LogLine $mark $startLine
        $bad = Find-LogLine $mark 'the window did not open'
        # A missing WebView2 runtime shows a blocking message box before anything reaches app.log,
        # so the visible windows are looked at as well.
        $wins = Get-AppWindows
        if (-not $script:windowsApi) { Note "window listing fell back to MainWindowTitle ($script:windowsApiError)" }
        Note ("visible journalko windows: " + $(if ($wins.Count -gt 0) { ($wins | ForEach-Object { "'$($_.Title)' [$($_.Class)]$(if ($_.Text) { ' text: ' + $_.Text })" }) -join '; ' } else { 'none' }))
        $errorBoxes = @($wins | Where-Object { $_.Class -eq '#32770' -or $_.Title -eq 'Error' })

        $procs = @(Get-CimInstance Win32_Process)
        $byId = @{}
        foreach ($p in $procs) { $byId[[int]$p.ProcessId] = $p }
        $appIds = @($procs | Where-Object { $_.Name -eq 'journalko.exe' } | ForEach-Object { [int]$_.ProcessId })
        $views = @($procs | Where-Object { $_.Name -eq 'msedgewebview2.exe' })
        $under = 0
        foreach ($w in $views) {
            $cur = [int]$w.ParentProcessId
            for ($depth = 0; $depth -lt 10; $depth++) {
                if ($appIds -contains $cur) { $under++; break }
                if ($cur -le 0 -or -not $byId.ContainsKey($cur)) { break }
                $cur = [int]$byId[$cur].ParentProcessId
            }
        }
        $windowCheck = 'app.log has no "the window did not open" line'
        if ($errorBoxes.Count -gt 0) {
            $box = $errorBoxes[0]
            Check $windowCheck $false "an error box is showing: '$($box.Title)'$(if ($box.Text) { ', text: ' + $box.Text })"
        }
        elseif ($bad -ge 0) { Check $windowCheck $false (Get-LogLineAt $bad) }
        elseif ($started -lt 0) { Check $windowCheck $false 'cannot tell: the app wrote no start line' }
        elseif ($under -eq 0) { Check $windowCheck $false 'cannot tell: no such line, but no msedgewebview2 runs under journalko either' }
        else { Check $windowCheck $true 'none after the start line, no error box, WebView2 running under the app' }
        Check 'a msedgewebview2 process runs under journalko' ($under -gt 0) "$under of $($views.Count) msedgewebview2 processes have journalko ($($appIds -join ', ')) as an ancestor"
        if ($under -gt 0) { Note 'the window opened: the notice and the later window checks can be done in the Sandbox' }
        else { Note 'the window did not open: the notice and the later window checks are done on a real PC' }

        Say 'Closing the app with --quit'
        if (Stop-AppCleanly 5) { Note 'the app closed after --quit' }
        else { Note 'the app was still running 5 s after --quit (left running; the Sandbox is thrown away)' }
    }
    catch { Step-Failed 'webview' $_ }
}


if ($preflightOk -and $scenario -ne 'webview') {
    $topBefore = $null
    try {
        $topBefore = @(Get-ChildItem -LiteralPath $env:LOCALAPPDATA -Force | ForEach-Object { $_.Name })
        Note "Local AppData had $($topBefore.Count) entries at the start"
    } catch { Step-Failed 'listing Local AppData' $_ }
    $hashes = $null
    $installedOk = $false

    # Every journalko start, however short, is seen through the process start trace (needs an
    # elevated console). Step 3 proves it sees starts; steps 2 and 5 rely on it and name each
    # start's parent and command line.
    $script:traceOn = $false
    try {
        Register-CimIndicationEvent -Query "SELECT * FROM Win32_ProcessStartTrace WHERE ProcessName = 'journalko.exe'" -SourceIdentifier $traceId -ErrorAction Stop
        $script:traceOn = $true
    } catch {
        Note "the process start trace is not available ($($_.Exception.Message)); step 5 polls instead"
    }
    $traceSeen = $null
    $step1SetupPid = $null

    # Step 1: fresh silent install over a seeded journal.
    try {
        Say 'Step 1: seed journal, then a fresh silent install'
        Copy-Item -LiteralPath (Join-Path $jk 'seed') -Destination $dataDir -Recurse
        $hashes = Get-RawHashes
        $listing = Get-DataListing
        Note "seed: $($hashes.Count) raw files, $($listing.Count) entries in the data folder"
        $r = Invoke-Setup $first.Path @('/S') -Watch
        $step1SetupPid = $r.Pid
        Note ("step 1 install took {0:N1} s" -f $r.Seconds)
        Check-Setup 'step 1: installer exit code 0' $r
        $have = @()
        foreach ($f in $exe, $uninstaller) { if (Test-Path -LiteralPath $f) { $have += (Split-Path -Leaf $f) } }
        $installedOk = ($have.Count -eq 2)
        if (-not $installedOk) {
            $found = @(Get-ChildItem -LiteralPath $env:LOCALAPPDATA -Recurse -Filter 'journalko.exe' -File -ErrorAction SilentlyContinue | ForEach-Object { $_.FullName })
            Note ("journalko.exe found at: " + $(if ($found.Count -gt 0) { $found -join '; ' } else { 'nowhere under Local AppData' }))
        }
        Check 'step 1: journalko.exe and uninstall.exe under Programs\JournalKO' $installedOk "found in ${progDir}: $(if ($have.Count -gt 0) { $have -join ', ' } else { 'nothing' })"
        if ($scenario -eq 'update') {
            Check 'step 1: the installed version is the live one' (Test-Version $first.Version) "read '$(Get-ExeVersion)', expected $($first.Version)"
        }
        $after = Get-DataListing
        $added = @($after | Where-Object { $listing -notcontains $_ })
        $gone = @($listing | Where-Object { $after -notcontains $_ })
        Check 'step 1: nothing added to the data folder' (($added.Count + $gone.Count) -eq 0) "$($added.Count) added$(if ($added.Count -gt 0) { ': ' + (($added | Select-Object -First 5) -join ', ') }), $($gone.Count) gone"
        $cmp = Compare-Hashes $hashes (Get-RawHashes)
        Check 'step 1: raw files unchanged' $cmp[0] $cmp[1]
        $early = Get-AppProcesses
        if ($early.Count -gt 0) { Note "the silent install left $($early.Count) journalko process(es) running" }
    }
    catch { Step-Failed 'step 1' $_ }

    # Step 2: install over a running copy.
    if ($installedOk) {
        try {
            Say 'Step 2: the app in the tray, then the installer again'
            if (-not (Stop-AppCleanly 5)) { throw 'a journalko process from step 1 would not close' }
            $earlier = Pop-StartEventsSettled 0
            if ($null -ne $earlier -and $earlier.Count -gt 0) {
                $earlierIds = @()
                if ($null -ne $step1SetupPid) { $earlierIds += $step1SetupPid }
                Note "before step 2 the start trace saw $($earlier.Count) journalko start(s): $(Join-StartTexts (Get-StartRecords $earlier $earlierIds))"
            }
            $mark = Get-LogMark
            $app = Start-App @('--tray')
            $w = Wait-LogLine $mark $watchingLine 30
            Check 'step 2: the app was tracking before the install (status: Watching)' ($w -ge 0) "$(if ($w -ge 0) { Get-LogLineAt $w } else { 'no status: Watching within 30 s; last status: ' + (@((Get-LogLines) | Where-Object { $_ -match 'status: ' }) | Select-Object -Last 1) })"
            if ($app.HasExited) { throw "the app exited before the install (code $($app.ExitCode))" }
            $mark = Get-LogMark
            # /P /UPDATE is what the app's updater runs, without the /R that opens the app again.
            $arguments = if ($scenario -eq 'update') { @('/P', '/UPDATE') } else { @('/S') }
            $r = Invoke-Setup $new.Path $arguments -Watch
            Note ("step 2 install took {0:N1} s" -f $r.Seconds)
            if (-not $r.Finished) { Check-Setup 'step 2: installer exit code 0' $r }
            $e = Find-LogLine $mark $exitLine
            $appEnded = $app.HasExited
            $appCode = if ($appEnded) { $app.ExitCode } else { 'still running' }
            # A copy that closed itself exits with 0 after writing its exit line; one the installer
            # had to force-close writes no exit line.
            if ($e -lt 0) {
                Check 'step 2: the app closed itself (exit line after the install began)' $false "no exit line: the app was not asked or was force-closed (its exit code: $appCode)"
            } else {
                $t = Get-LogTime (Get-LogLineAt $e)
                if ($null -eq $t) { Check 'step 2: the app closed itself (exit line after the install began)' $false "exit line without a readable time: $(Get-LogLineAt $e)" }
                else {
                    $secs = ($t - $r.StartedUtc).TotalSeconds
                    Check 'step 2: the app closed itself (exit line after the install began)' ($appEnded -and $app.ExitCode -eq 0) ("exit {0:N2} s after the installer started (the hook waits at most 5 s); app exit code {1} (0 expected)" -f $secs, $appCode)
                }
            }
            Check-Setup 'step 2: installer exit code 0' $r
            Check 'step 2: installed exe intact (its version reads back)' (Test-Version $new.Version) "read '$(Get-ExeVersion)', expected $($new.Version)"
            Watch-Processes 3
            # Every start in this step, named by its parent: the app (this script), the hook's
            # --quit (the installer) and nothing else. Explorer's sign-in pass starting the app
            # from the Run value the app just wrote is the start-with-Windows feature, not a stray.
            $startCheck = 'step 2: every journalko start came from this script or the installer'
            $starts = Pop-StartEventsSettled 2
            $runPassIds = @()
            if ($null -eq $starts) { Check $startCheck $false 'cannot tell: no start trace' }
            else {
                $records = Get-StartRecords $starts @($r.Pid)
                Note "step 2: the start trace saw $($records.Count) journalko start(s): $(Join-StartTexts $records)"
                $fromRunPass = @($records | Where-Object { $_.Origin -eq 'run-pass' })
                $unexpected = @($records | Where-Object { $_.Origin -eq 'other' })
                foreach ($x in $fromRunPass) {
                    Note "Explorer's sign-in Run pass started the app: $($x.Text)"
                    $runPassIds += $x.Pid
                }
                $bySource = "{0} from this script, {1} from the installer, {2} from Explorer's sign-in Run pass, {3} unexpected" -f @($records | Where-Object { $_.Origin -eq 'script' }).Count, @($records | Where-Object { $_.Origin -eq 'installer' }).Count, $fromRunPass.Count, $unexpected.Count
                Check $startCheck ($unexpected.Count -eq 0) "$($records.Count) start(s): $bySource$(if ($unexpected.Count -gt 0) { ': ' + (Join-StartTexts $unexpected) })"
            }
            $left = Get-AppProcesses
            $old = @($left | Where-Object { $_.Id -eq $app.Id })
            $byRunPass = @($left | Where-Object { $runPassIds -contains $_.Id })
            $restarted = @($left | Where-Object { $_.Id -ne $app.Id -and $runPassIds -notcontains $_.Id })
            # This template restarts the app only when given /R, which is never passed here: a new
            # process is a stray (a --quit launch that did not end, say), not a restart.
            if ($old.Count -gt 0) { Check 'step 2: no journalko process left (unless the installer restarted it)' $false 'the copy that was running before the install is still running' }
            elseif ($restarted.Count -gt 0) {
                $strays = @($restarted | ForEach-Object {
                    $proc = Get-CimInstance Win32_Process -Filter "ProcessId=$($_.Id)" -ErrorAction SilentlyContinue
                    $cl = if ($null -ne $proc) { $proc.CommandLine } else { $null }
                    $ppid = if ($null -ne $proc) { [int]$proc.ParentProcessId } else { 0 }
                    $pinfo = $script:procCache[$ppid]
                    $pname = if ($null -ne $pinfo) { $pinfo.Name } elseif ($ppid -gt 0) { (Get-Process -Id $ppid -ErrorAction SilentlyContinue).ProcessName } else { $null }
                    "pid $($_.Id), parent $ppid $(if ($pname) { $pname } else { '(unknown)' }): $(if ($cl) { $cl } else { 'command line unreadable' })"
                })
                Check 'step 2: no journalko process left (unless the installer restarted it)' $false "$($restarted.Count) stray process(es) (no /R was passed, so not a restart): $($strays -join '; ')"
            }
            else { Check 'step 2: no journalko process left (unless the installer restarted it)' $true "none running$(if ($byRunPass.Count -gt 0) { " apart from $($byRunPass.Count) started by Explorer's sign-in Run pass" })" }
            # A copy Explorer started is closed the clean way before step 3.
            if ($byRunPass.Count -gt 0) {
                if (Stop-AppCleanly 5) { Note 'closed the copy Explorer started (--quit) before step 3' }
                else { throw 'the copy Explorer started would not close' }
            }
        }
        catch { Step-Failed 'step 2' $_ }
    }

    # Step 3: --quit.
    if ($installedOk) {
        try {
            Say 'Step 3: the app in the tray, then journalko.exe --quit'
            if (-not (Stop-AppCleanly 5)) { throw 'a journalko process from step 2 would not close' }
            $between = Pop-StartEventsSettled 0
            $betweenRecords = $null
            if ($null -ne $between) {
                $betweenRecords = Get-StartRecords $between @()
                $foreign = @($betweenRecords | Where-Object { $_.Origin -ne 'script' })
                if ($foreign.Count -gt 0) { Note "between step 2 and step 3 the start trace saw $($foreign.Count) journalko start(s) not made by this script: $(Join-StartTexts $foreign)" }
            }
            $mark = Get-LogMark
            $app = Start-App @('--tray')
            $w = Wait-LogLine $mark $watchingLine 30
            Check 'step 3: the app was tracking before --quit (status: Watching)' ($w -ge 0) "$(if ($w -ge 0) { Get-LogLineAt $w } else { 'no status: Watching within 30 s' })"
            if ($app.HasExited) { throw "the app exited before --quit (code $($app.ExitCode))" }
            $sent = Get-Date
            $q = Start-App @('--quit')
            $gone = $false
            while (((Get-Date) - $sent).TotalSeconds -lt 3) {
                if ($app.HasExited) { $gone = $true; break }
                Start-Sleep -Milliseconds 50
            }
            $took = ((Get-Date) - $sent).TotalSeconds
            $qDone = $q.WaitForExit(10000)
            $qCode = if ($qDone) { $q.ExitCode } else { 'still running after 10 s' }
            Check 'step 3: the process is gone within 3 s of --quit' $gone ("{0} after {1:N2} s; --quit exit code {2}" -f $(if ($gone) { 'gone' } else { 'still running' }), $took, $qCode)
            Start-Sleep -Milliseconds 500
            $last = @((Get-LogLines) | Where-Object { $_ -ne '' }) | Select-Object -Last 1
            Check 'step 3: app.log ends with exit' ([string]$last -match $exitLine) "last line: $last"
            $step3Starts = Pop-StartEventsSettled 2
            $step3Check = 'step 3: every journalko start came from this script (the app and --quit)'
            if ($null -eq $step3Starts) { Check $step3Check $false 'cannot tell: no start trace' }
            else {
                $traceSeen = $step3Starts.Count
                $step3Records = Get-StartRecords $step3Starts @()
                Note "the start trace saw $traceSeen journalko start(s) in step 3 (2 expected: the app and --quit): $(Join-StartTexts $step3Records)"
                $v = Get-Step3Verdict $betweenRecords $step3Records
                Check $step3Check $v[0] $v[1]
            }
        }
        catch { Step-Failed 'step 3' $_ }
    }

    # Step 4: uninstall, keeping the journal.
    if ($installedOk) {
        try {
            Say 'Step 4: the app writes its start-with-Windows value, runs again, then uninstall.exe /S'
            if (-not (Stop-AppCleanly 5)) { throw 'a journalko process from step 3 would not close' }
            # Steps 2 and 3 left a right value, and in update the live version wrote it. Pointed at another
            # path, it only comes right when the new version writes it. Deleting it would not do: the app
            # adds a missing value only once per journal.
            Set-ItemProperty -Path $runKey -Name 'JournalKO' -Value '"C:\jk\elsewhere\journalko.exe" --tray'
            $ownRun = '"' + $exe + '" --tray'
            $mark = Get-LogMark
            $app = Start-App @('--tray')
            # Up and tracking first: a --quit sent before the app is listening would start a copy
            # of its own instead of closing this one.
            $w = Wait-LogLine $mark $watchingLine 30
            if ($w -lt 0) { Note 'step 4: the first start reached no status: Watching within 30 s' }
            $deadline = (Get-Date).AddSeconds(20)
            while ((Get-RunValue $runKey 'JournalKO') -ne $ownRun -and (Get-Date) -lt $deadline) { Start-Sleep -Milliseconds 250 }
            if (-not (Stop-AppCleanly 5)) { throw 'the app would not close after writing its value' }
            $run = Get-RunValue $runKey 'JournalKO'
            Check 'step 4: the app wrote its start-with-Windows value' ($run -eq $ownRun) "Run\JournalKO = $(if ($null -ne $run) { $run } else { '(no value)' }), expected $ownRun"

            $mark = Get-LogMark
            $app = Start-App @('--tray')
            $w = Wait-LogLine $mark $watchingLine 30
            if ($w -lt 0) { Note 'step 4: the second start reached no status: Watching within 30 s' }
            # The app reads its start-with-Windows value only at start: let its startup work finish
            # before the Task Manager record the uninstaller must also remove is planted.
            Start-Sleep -Seconds 3
            # -Force creates a missing parent key; the guard keeps it from replacing an existing key.
            if (-not (Test-Path -LiteralPath $approvedKey)) { New-Item -Path $approvedKey -Force | Out-Null }
            New-ItemProperty -Path $approvedKey -Name 'JournalKO' -PropertyType Binary -Value ([byte[]](2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0)) -Force | Out-Null
            $present = @()
            if ($null -ne (Get-RunValue $runKey 'JournalKO')) { $present += 'Run\JournalKO' }
            if ($null -ne (Get-RunValue $approvedKey 'JournalKO')) { $present += 'StartupApproved\Run\JournalKO' }
            Note "before the uninstall: $($present -join ', ') present (the last one planted by this script)"
            if ($app.HasExited) { throw "the app exited before the uninstall (code $($app.ExitCode))" }
            # Starts so far in this step: the app twice and this script's --quit.
            $preStarts = Pop-StartEventsSettled 3

            $mark = Get-LogMark
            $u = Invoke-Uninstall @('/S')
            Note ("step 4 uninstall took {0:N1} s, uninstall.exe exit code {1}, finished: {2}" -f $u.Seconds, $u.Code, $u.Finished)
            $e = Find-LogLine $mark $exitLine
            $appCode = if ($app.HasExited) { $app.ExitCode } else { 'still running' }
            if ($e -lt 0) { Check 'step 4: the app closed itself (exit line after the uninstall began)' $false "no exit line (app exit code: $appCode)" }
            else {
                $t = Get-LogTime (Get-LogLineAt $e)
                $secs = if ($null -ne $t) { "{0:N2} s after uninstall.exe started" -f ($t - $u.StartedUtc).TotalSeconds } else { 'time unreadable' }
                Check 'step 4: the app closed itself (exit line after the uninstall began)' $true "exit $secs; app exit code $appCode"
            }
            $leftFiles = @()
            foreach ($f in $exe, $uninstaller) { if (Test-Path -LiteralPath $f) { $leftFiles += (Split-Path -Leaf $f) } }
            Check 'step 4: program files gone' ($u.Finished -and $leftFiles.Count -eq 0) "$(if (-not $u.Finished) { "the uninstaller was still running after $uninstallLimitSec s; " })left: $(if ($leftFiles.Count -gt 0) { $leftFiles -join ', ' } else { 'none' }); folder $(if (Test-Path -LiteralPath $progDir) { 'still there' } else { 'removed' })"
            $still = @()
            if ($null -ne (Get-RunValue $runKey 'JournalKO')) { $still += 'Run\JournalKO' }
            if ($null -ne (Get-RunValue $approvedKey 'JournalKO')) { $still += 'StartupApproved\Run\JournalKO' }
            Check 'step 4: both start-with-Windows values gone' ($still.Count -eq 0) "$(if ($still.Count -gt 0) { 'still there: ' + ($still -join ', ') } else { 'none left' })"
            $cmp = Compare-Hashes $hashes (Get-RawHashes)
            Check 'step 4: raw files unchanged' $cmp[0] $cmp[1]
            $procs = Get-AppProcesses
            Check 'step 4: no journalko process left' ($procs.Count -eq 0) "$($procs.Count) running"
            # Before the uninstall only this script starts journalko; during it, at most the
            # uninstaller hook's one --quit to the running copy (under uninstall.exe or the copy of
            # itself it runs from the temp folder).
            $step4Check = 'step 4: every journalko start came from this script or the uninstaller''s --quit'
            $uninstallStarts = Pop-StartEventsSettled 1
            if ($null -eq $preStarts -or $null -eq $uninstallStarts) { Check $step4Check $false 'cannot tell: no start trace' }
            else {
                $preRecords = Get-StartRecords $preStarts @()
                $uRecords = Get-StartRecords $uninstallStarts @($u.Pid)
                Note "step 4: before the uninstall the start trace saw $($preRecords.Count) journalko start(s): $(Join-StartTexts $preRecords)"
                Note "step 4: during the uninstall the start trace saw $($uRecords.Count) journalko start(s): $(Join-StartTexts $uRecords)"
                $v = Get-Step4Verdict $preRecords $uRecords
                Check $step4Check $v[0] $v[1]
            }
        }
        catch { Step-Failed 'step 4' $_ }
    }

    # Step 5: install again (five times, the last four over a copy that is installed and not
    # running), then uninstall deleting the journal. A locked program file alone must not make the
    # installer start anything: every journalko start here fails the step and is named.
    if ($installedOk) {
        try {
            $rounds = 5
            Say "Step 5: install $rounds times with the app not running, then uninstall.exe /S /DELETEAPPDATA"
            if ((Get-AppProcesses).Count -gt 0) { throw 'a journalko process was running before the reinstall, the check cannot run' }
            $seenIds = @{}
            $codes = @()
            $traced = 0
            $records = @()
            $roundErrors = @()
            # Whatever step 4 left in the trace is not counted here.
            $null = Pop-StartEventsSettled 0
            foreach ($round in 1..$rounds) {
                $started = Get-Date
                $p = Start-Process -FilePath $new.Path -ArgumentList '/S' -PassThru
                $null = $p.Handle
                $after = $null
                $cap = $started.AddSeconds($setupLimitSec)
                while ($true) {
                    if ((Get-Date) -gt $cap) {
                        $stuck = "install $round was still running after $setupLimitSec s"
                        Check 'step 5: all five installs exited with code 0' $false $stuck
                        throw $stuck
                    }
                    foreach ($x in @(Get-Process -Name 'journalko' -ErrorAction SilentlyContinue)) { $seenIds[$x.Id] = $round }
                    Update-ProcessCache
                    if ($null -eq $after -and $p.HasExited) { $after = (Get-Date).AddSeconds(3) }
                    if ($null -ne $after -and (Get-Date) -gt $after) { break }
                    Start-Sleep -Milliseconds 50
                }
                $codes += $p.ExitCode
                Note ("step 5 install {0} took {1:N1} s" -f $round, ($after.AddSeconds(-3) - $started).TotalSeconds)
                $rs = Get-RoundStarts $round ([int]$p.Id)
                $traced += $rs.Count
                foreach ($rec in @($rs.Records)) { $records += $rec }
                if ($null -ne $rs.Error) {
                    $roundErrors += $rs.Error
                    Write-Host "  FAILED: $($rs.Error)" -ForegroundColor Red
                }
                if ($round -eq 1 -and -not (Test-Path -LiteralPath $exe)) { throw 'the reinstall put no journalko.exe under Programs' }
            }
            # Processes the polling saw that the trace did not name (or with no trace at all).
            $untraced = @($seenIds.Keys | Where-Object { $id = [int]$_; -not (@($records | Where-Object { $_.Pid -eq $id })).Count } | ForEach-Object {
                $c = $script:procCache[[int]$_]
                $pp = if ($null -ne $c) { $c.Parent } else { 0 }
                $pn = if ($pp -gt 0 -and $null -ne $script:procCache[$pp]) { $script:procCache[$pp].Name } else { '(unknown)' }
                "install $($seenIds[$_]): pid $_, parent $pp $pn, command line: $(if ($null -ne $c -and $c.CommandLine) { $c.CommandLine } else { '(unreadable)' })"
            })
            $named = @(@($records | ForEach-Object { $_.Text }) + $untraced + $roundErrors)
            $listed = if ($named.Count -gt 0) { ': ' + ($named -join '; ') } else { '' }
            $traceCount = if ($null -ne $traceSeen) { [int]$traceSeen } else { 0 }
            $traceWorks = ($null -ne $traceSeen) -and ($traceCount -ge 2)
            if ($traceWorks) {
                Check 'step 5: the installs with the app not running started no journalko process' (($traced -eq 0) -and ($seenIds.Count -eq 0) -and ($roundErrors.Count -eq 0)) "start trace: $traced start(s); polling: $($seenIds.Count) process(es); during each of $rounds installs and 3 s after$listed"
            } else {
                $why = if ($script:traceOn) { "the start trace saw $traceSeen of the 2 starts in step 3" } else { 'no start trace' }
                Check 'step 5: the installs with the app not running started no journalko process' (($seenIds.Count -eq 0) -and ($roundErrors.Count -eq 0)) "polling only ($why; a start shorter than one poll could be missed): $($seenIds.Count) process(es)$listed"
            }
            Check 'step 5: all five installs exited with code 0' ((@($codes | Where-Object { $_ -ne 0 })).Count -eq 0 -and $codes.Count -eq $rounds) "exit codes $($codes -join ', ')"

            Say 'Step 5b: a junction inside the data folder to a folder outside it'
            New-Item -ItemType Directory -Force -Path $junctionTarget | Out-Null
            $marker = Join-Path $junctionTarget 'marker.txt'
            [IO.File]::WriteAllText($marker, 'must survive the uninstall')
            New-Item -ItemType Junction -Path $junction -Value $junctionTarget | Out-Null
            $isLink = ((Get-Item -LiteralPath $junction -Force).Attributes -band [IO.FileAttributes]::ReparsePoint) -ne 0
            $through = Test-Path -LiteralPath (Join-Path $junction 'marker.txt')
            if (-not ($isLink -and $through)) { throw "the junction was not made (reparse point: $isLink, marker visible through it: $through)" }

            # The uninstall may delete app.log with the data folder: keep a copy for the result.
            $script:logSnapshot = Get-LogLines
            $dataBefore = @(Get-ChildItem -LiteralPath $dataDir -Force | ForEach-Object { $_.Name })
            $u = Invoke-Uninstall @('/S', '/DELETEAPPDATA')
            Note ("step 5 uninstall took {0:N1} s, uninstall.exe exit code {1}, finished: {2}" -f $u.Seconds, $u.Code, $u.Finished)
            $dataGone = -not (Test-Path -LiteralPath $dataDir)
            $dataLeft = if ($dataGone) { '' } else { (@(Get-ChildItem -LiteralPath $dataDir -Force | ForEach-Object { $_.Name }) -join ', ') }
            Check 'step 5: the data folder is gone' ($u.Finished -and $dataGone) "$(if (-not $u.Finished) { "the uninstaller was still running after $uninstallLimitSec s; " })$(if ($dataGone) { 'gone' } else { "still there, holding: $dataLeft" })"
            if ($null -eq $topBefore) { Check 'step 5: nothing else under Local AppData is missing' $false 'cannot tell: Local AppData could not be listed at the start' }
            else {
                $topNow = @(Get-ChildItem -LiteralPath $env:LOCALAPPDATA -Force | ForEach-Object { $_.Name })
                $missing = @($topBefore | Where-Object { $topNow -notcontains $_ })
                Check 'step 5: nothing else under Local AppData is missing' ($missing.Count -eq 0) "$($topBefore.Count) entries at the start, $($missing.Count) missing$(if ($missing.Count -gt 0) { ': ' + ($missing -join ', ') })"
            }
            # Said from what is seen: the marker, what the uninstall removed from the data folder,
            # and whether the junction itself is still there.
            $survived = Test-Path -LiteralPath $marker
            $dataNow = if ($dataGone) { @() } else { @(Get-ChildItem -LiteralPath $dataDir -Force | ForEach-Object { $_.Name }) }
            $removed = @($dataBefore | Where-Object { $dataNow -notcontains $_ })
            $linkLeft = (-not $dataGone) -and (Test-Path -LiteralPath $junction)
            $seen = "data folder $(if ($dataGone) { 'gone' } else { 'still there' }); $($removed.Count) of $($dataBefore.Count) top-level entries removed; junction $(if ($linkLeft) { 'still there' } else { 'gone' }); target folder $(if (Test-Path -LiteralPath $junctionTarget) { 'still there' } else { 'gone' })"
            if (-not $survived) { Check 'step 5: the junction target outside the data folder survived' $false "the marker file outside the data folder is gone ($seen)" }
            elseif ($removed.Count -eq 0) { Check 'step 5: the junction target outside the data folder survived' $false "not tested: the uninstall removed nothing from the data folder ($seen)" }
            else { Check 'step 5: the junction target outside the data folder survived' $true "the marker file is still there ($seen)" }
        }
        catch { Step-Failed 'step 5' $_ }
    }

    if ($script:traceOn) {
        Unregister-Event -SourceIdentifier $traceId -ErrorAction SilentlyContinue
        Get-Event -SourceIdentifier $traceId -ErrorAction SilentlyContinue | Remove-Event -ErrorAction SilentlyContinue
    }
}

try { Write-Result }
catch {
    Write-Host "FAILED: writing the result: $($_.Exception.Message)" -ForegroundColor Red
    try {
        New-Item -ItemType Directory -Force -Path $outDir | Out-Null
        [IO.File]::WriteAllLines($resultFile, [string[]]@("FAIL: writing the result: $($_.Exception.Message)"), (New-Object Text.UTF8Encoding($false)))
    } catch { Write-Host "FAILED: result.txt could not be written: $($_.Exception.Message)" -ForegroundColor Red }
}

# After the result is written: the junction (removed as a link, never followed) and its target.
if ($scenario -ne 'webview') {
    $cleanup = @()
    try {
        if (Test-Path -LiteralPath $junction) {
            cmd.exe /c rmdir "$junction" | Out-Null
            $cleanup += "junction $(if (Test-Path -LiteralPath $junction) { 'NOT removed' } else { 'removed' })"
        }
        if (Test-Path -LiteralPath $junctionTarget) {
            Remove-Item -LiteralPath $junctionTarget -Recurse -Force
            $cleanup += "junction target $(if (Test-Path -LiteralPath $junctionTarget) { 'NOT removed' } else { 'removed' })"
        }
    } catch {
        $cleanup += "cleanup failed: $($_.Exception.Message)"
    }
    if ($cleanup.Count -gt 0) {
        $line = "--- after the result: $($cleanup -join '; ') ---"
        [IO.File]::AppendAllText($resultFile, $line + [Environment]::NewLine, (New-Object Text.UTF8Encoding($false)))
        Say $line
    }
}
