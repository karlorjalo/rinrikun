# Compare the answers of two builds of the server on the same database.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\perf\compare_servers.ps1 `
#       -Before old\rinrikun.exe -After server\target\release\rinrikun.exe -Database anime_vec.db
#
# Use it for a change that must not change an answer (a move of code, a faster formula). The
# script starts the two programs with --read-only on two local ports, asks each of them for each
# GET address of the API, and compares the status, the cache headers and each byte of the body.
# Then it stops the two programs. The exit code is 1 if an answer is different.
#
# A server with --read-only writes nothing: not the data of the user, and not the log of the
# lists. Thus the script is safe on the real database, also while the live server runs. Before
# its first GET request, the script makes sure that each of the two servers refuses a change.
#
# Not compared: /api/discover (its cards come from the clock), /api/frames and /api/poster (they
# need AniList and the library server), and the pages (they need the page server).
param(
    [Parameter(Mandatory = $true)][string]$Before,
    [Parameter(Mandatory = $true)][string]$After,
    [Parameter(Mandatory = $true)][string]$Database,
    [int]$PortBefore = 8791,
    [int]$PortAfter = 8792,
    # The time to wait for the load of the data, in seconds
    [int]$StartTimeout = 120
)
$ErrorActionPreference = "Stop"
$ProgressPreference = "SilentlyContinue"

$work = Join-Path ([System.IO.Path]::GetTempPath()) "rinrikun-compare-$PID"
New-Item -ItemType Directory -Force $work | Out-Null

function Start-Server([string]$Program, [int]$Port, [string]$Name) {
    # --web gets an address where nothing listens: this script asks for no page
    $arguments = @("serve", "`"$((Resolve-Path $Database).Path)`"", "--listen", "127.0.0.1:$Port", "--read-only", "--web", "http://127.0.0.1:9")
    Start-Process -FilePath (Resolve-Path $Program).Path -ArgumentList $arguments -PassThru -WindowStyle Hidden `
        -RedirectStandardError (Join-Path $work "$Name.log") -RedirectStandardOutput (Join-Path $work "$Name.out")
}

function Wait-Port([int]$Port, $Process) {
    $end = (Get-Date).AddSeconds($StartTimeout)
    while ((Get-Date) -lt $end) {
        if ($Process.HasExited) { throw "the server for port $Port stopped: $(Get-Content (Join-Path $work '*.log') -Raw)" }
        $client = New-Object System.Net.Sockets.TcpClient
        try { $client.Connect("127.0.0.1", $Port); return } catch { Start-Sleep -Milliseconds 200 } finally { $client.Close() }
    }
    throw "no server on port $Port after $StartTimeout seconds"
}

# One request with curl.exe. The headers of the request come from a file: Windows PowerShell 5.1
# drops the quotes of an argument, and an ETag has quotes.
function Get-Answer([int]$Port, [string]$Path, [string[]]$Headers, [string]$Name, [string]$Post = "") {
    $body = Join-Path $work "$Name.body"
    $head = Join-Path $work "$Name.head"
    $sent = Join-Path $work "$Name.sent"
    Set-Content -Path $sent -Value $Headers -Encoding ascii
    # An answer without a body (304) must not keep the body of the request before it
    Set-Content -Path $body -Value "" -NoNewline
    $url = "http://127.0.0.1:$Port$Path"
    if ($Post) {
        # The body of a POST comes from a file too
        $data = Join-Path $work "$Name.data"
        Set-Content -Path $data -Value $Post -Encoding ascii -NoNewline
        $status = curl.exe -s -o $body -D $head -H "@$sent" --data-binary "@$data" -w "%{http_code}" $url
    }
    else {
        $status = curl.exe -s -o $body -D $head -H "@$sent" -w "%{http_code}" $url
    }
    $kept = @{}
    foreach ($line in Get-Content $head) {
        if ($line -match "^(content-type|content-encoding|cache-control|etag|vary|location):\s*(.*)$") { $kept[$Matches[1].ToLower()] = $Matches[2].Trim() }
    }
    [pscustomobject]@{
        Status  = $status
        Headers = (($kept.Keys | Sort-Object | ForEach-Object { "${_}: $($kept[$_])" }) -join "; ")
        ETag    = $kept["etag"]
        Hash    = (Get-FileHash $body -Algorithm SHA256).Hash
        Size    = (Get-Item $body).Length
        Body    = $body
    }
}

$script:different = 0
$script:count = 0
# The answer of the first server to the last request: its ETag is for the next request
$script:answer = $null
function Compare-Address([string]$Path, [string[]]$Headers = @()) {
    $a = Get-Answer $PortBefore $Path $Headers "before"
    $b = Get-Answer $PortAfter $Path $Headers "after"
    $script:count++
    $what = @()
    if ($a.Status -ne $b.Status) { $what += "status $($a.Status) / $($b.Status)" }
    if ($a.Headers -ne $b.Headers) { $what += "headers [$($a.Headers)] / [$($b.Headers)]" }
    if ($a.Hash -ne $b.Hash) { $what += "body $($a.Size) B / $($b.Size) B" }
    $label = if ($Headers.Count) { "$Path  ($($Headers -join ', '))" } else { $Path }
    if ($what.Count) {
        $script:different++
        "DIFFERENT {0}`n          {1}" -f $label, ($what -join "`n          ")
    }
    else {
        "same      {0,-78} {1} {2,9} B" -f $label, $a.Status, $a.Size
    }
    $script:answer = $a
}

$servers = @()
try {
    $servers += Start-Server $Before $PortBefore "before"
    $servers += Start-Server $After $PortAfter "after"
    Wait-Port $PortBefore $servers[0]
    Wait-Port $PortAfter $servers[1]

    # Each server must refuse a change. A server that can write would answer 404 for this
    # unknown show, and it would change nothing.
    foreach ($port in $PortBefore, $PortAfter) {
        $refusal = Get-Answer $port "/api/dismissed" @("Content-Type: application/json") "check" '{"id": "no-such-show"}'
        if ($refusal.Status -ne "405") { throw "the server on port $port does not run with --read-only (status $($refusal.Status)): stop" }
    }

    # The shows of the requests: three rated shows, one show of the watch list, one removed
    # show, and two shows of a list. A database without such a show gives fewer requests.
    $pick = {
        param($Path, [int[]]$Places)
        # Windows PowerShell 5.1 gives a JSON list as one object: the pipe makes its rows
        $rows = @(Invoke-RestMethod "http://127.0.0.1:$PortBefore$Path" | ForEach-Object { $_ })
        $Places | ForEach-Object { if ($_ -lt 0) { $rows.Count + $_ } else { $_ } } | Where-Object { $_ -ge 0 -and $_ -lt $rows.Count } | ForEach-Object { $rows[$_].id }
    }
    $ids = @()
    $ids += & $pick "/api/ratings" 0, 40, -1
    $ids += & $pick "/api/interest" 0
    $ids += & $pick "/api/dismissed" 0
    $ids += & $pick "/api/recommend?k=10&new_only=false" 0, 9
    $ids = @($ids | Where-Object { $_ } | Select-Object -Unique | ForEach-Object { [uri]::EscapeDataString($_) })
    "shows of the requests: $($ids -join ', ')"

    $paths = @(
        "/api/profile", "/api/weights", "/api/rec-log", "/api/interest/results", "/api/interest",
        "/api/ratings", "/api/watched", "/api/dismissed",
        "/api/review-queue", "/api/review-queue?unrated_only=true",
        "/api/vector-map/match", "/api/vector-map/user",
        "/api/recommend", "/api/recommend?k=100",
        "/api/recommend?k=40&mode=hybrid&kinds=usual&links=true&new_only=true",
        "/api/recommend?k=40&mode=diverse&kinds=usual&links=true&new_only=true",
        "/api/recommend?k=100&mode=hybrid&kinds=all&links=false&new_only=false",
        "/api/recommend?k=100&mode=diverse&kinds=all&links=false&new_only=false",
        "/api/recommend/steps", "/api/recommend/steps?k=40&new_only=true&kinds=usual&links=true",
        "/api/recommend/steps?k=100&new_only=false&kinds=all&links=false",
        # The errors
        "/api/show/no-such-show", "/api/similar", "/api/similar?id=no-such-show", "/api/recommend?k=0",
        "/api/recommend?seed=no-such-show", "/api/review-queue?unrated_only=maybe", "/api/frames", "/api/nothing"
    )
    foreach ($id in $ids) {
        $paths += "/api/show/$id", "/api/similar?id=$id&k=24", "/api/similar?id=$id&k=100",
        "/api/recommend?k=40&seed=$id", "/api/recommend?k=40&seed=$id&new_only=true"
    }
    foreach ($path in $paths) { Compare-Address $path }
    # The compression of a usual answer
    Compare-Address "/api/ratings" @("Accept-Encoding: gzip")
    # The large answers that the server keeps with their gzip bytes and their ETag
    foreach ($path in "/api/vector-map", "/api/shows") {
        Compare-Address $path
        $etag = $script:answer.ETag
        Compare-Address $path @("Accept-Encoding: gzip")
        if ($etag) { Compare-Address $path @("If-None-Match: $etag") }
    }
    ""
    if ($script:different) { "$($script:different) of $($script:count) answers are DIFFERENT" } else { "all $($script:count) answers are the same" }
}
finally {
    foreach ($server in $servers) { if ($server -and -not $server.HasExited) { Stop-Process -Id $server.Id -Force } }
    Remove-Item -Recurse -Force $work -ErrorAction SilentlyContinue
}
if ($script:different) { exit 1 }
