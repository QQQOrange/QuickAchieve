param([int]$RootPid)

# Sum WorkingSet / PrivatePageCount over a whole process tree (root + descendants).
# Used by the memory probes: WebView2 spawns 5-6 helper processes, and the number
# the user cares about is the whole tree, not just the host exe.
#
# Output: "<WS MB> <Private MB> <process count>"
#
# Notes for PowerShell 5.1:
#   - No backticks inside double-quoted strings (they are the escape character and
#     will silently break the string across lines).
#   - $PID is reserved, so the loop variable is $cur.
#   - Keep this file ASCII-only; the console codepage is not UTF-8 by default.

$ErrorActionPreference = 'Stop'

$all = Get-CimInstance Win32_Process |
    Select-Object ProcessId, ParentProcessId, WorkingSetSize, PrivatePageCount

$byParent = @{}
foreach ($p in $all) {
    $k = [int]$p.ParentProcessId
    if (-not $byParent.ContainsKey($k)) { $byParent[$k] = New-Object 'System.Collections.Generic.List[int]' }
    $byParent[$k].Add([int]$p.ProcessId)
}

$byId = @{}
foreach ($p in $all) { $byId[[int]$p.ProcessId] = $p }

$seen = New-Object 'System.Collections.Generic.HashSet[int]'
$stack = New-Object 'System.Collections.Generic.Stack[int]'
$stack.Push($RootPid)

$ws = 0
$priv = 0
$n = 0

while ($stack.Count -gt 0) {
    $cur = $stack.Pop()
    if (-not $seen.Add($cur)) { continue }
    $p = $byId[$cur]
    if ($null -ne $p) {
        $ws += [int64]$p.WorkingSetSize
        $priv += [int64]$p.PrivatePageCount
        $n++
    }
    if ($byParent.ContainsKey($cur)) {
        foreach ($child in $byParent[$cur]) { $stack.Push($child) }
    }
}

$wsMb = [math]::Round($ws / 1MB, 1)
$privMb = [math]::Round($priv / 1MB, 1)
"{0} {1} {2}" -f $wsMb, $privMb, $n
