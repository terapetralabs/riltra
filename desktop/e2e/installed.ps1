# SPDX-License-Identifier: Apache-2.0
# Install the package, drive the first flow in the installed app with fixtures of its own,
# check that nothing it only read changed, then uninstall. PowerShell 7, a normal user, a
# terminal that sees the real %LOCALAPPDATA% and HKCU.
#   -Installer  the NSIS setup to test
#   -Work       a folder that does not exist yet; fixtures and the transcript go there
#   -Shim       testkit/gitshim built in release (git.exe)
#   -Offline    for a machine with the network cut: the run refuses to start, and fails at
#               the end, if another machine can be reached
param(
    [Parameter(Mandatory)][string]$Installer,
    [Parameter(Mandatory)][string]$Work,
    [Parameter(Mandatory)][string]$Shim,
    [string]$CoreSha = '11e2ec55349953f3574e6e5505fc7390de961763ffffabb3594a18ca3c4d6d52',
    [switch]$Offline
)
$ErrorActionPreference = 'Stop'
# The pinned core sends repair commands. Set to $false to drive a core older than that contract.
$RepairContract = $true
$product = 'Riltra Desktop'
$install = Join-Path $env:LOCALAPPDATA $product
$data = Join-Path $env:LOCALAPPDATA 'dev.riltra.desktop.p0'
$vendorKey = 'HKCU:\Software\riltra'
$port = 9224
$script:pass = 0; $script:fail = 0

# A server that answers while the network is up, for the offline precondition.
function Reachable { try { $null = Invoke-WebRequest 'https://static.crates.io/crates/option-ext/option-ext-0.2.0.crate' -Method Head -TimeoutSec 10; $true } catch { $false } }
if ($Offline -and (Reachable)) { throw 'the network is reachable: cut it before an -Offline run' }
if (Test-Path $Work) { throw "work folder exists: $Work" }
if (Test-Path $install) { throw "already installed: $install" }
# A data folder that is already there is the user's own: it is set aside for the run.
$aside = "$data.before-e2e"
if (Test-Path $aside) { throw "an earlier run left a data folder set aside: rename $aside back to $data first" }
New-Item -ItemType Directory $Work | Out-Null
$Work = (Resolve-Path $Work).Path
Start-Transcript (Join-Path $Work 'transcript.txt') | Out-Null

function Check($name, [bool]$ok, $detail = '') {
    if ($ok) { $script:pass++ } else { $script:fail++ }
    Write-Host ("{0} {1} :: {2}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $name, $detail)
}
function Note($text) { Write-Host "OBS  $text" }
function Sha($path) { (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLower() }
function Wait-Until([scriptblock]$test, [int]$seconds = 20) {
    $end = (Get-Date).AddSeconds($seconds)
    while ((Get-Date) -lt $end) { $v = & $test; if ($v) { return $v }; Start-Sleep -Milliseconds 150 }
    return $null
}
function Tree([int]$rootPid, $rootCreation = $null) {
    $all = @(Get-CimInstance Win32_Process -ErrorAction Stop)
    $root = @($all | Where-Object ProcessId -eq $rootPid)[0]
    if (-not $root -or ($null -ne $rootCreation -and $root.CreationDate.Ticks -ne ($rootCreation.Ticks - ($rootCreation.Ticks % 10)))) { return }
    $out = @(); $queue = [Collections.Generic.Queue[object]]::new(); $queue.Enqueue($root)
    while ($queue.Count) {
        $parent = $queue.Dequeue()
        foreach ($child in $all | Where-Object { $_.ParentProcessId -eq $parent.ProcessId -and $_.ProcessId -ne $parent.ProcessId -and $_.CreationDate -ge $parent.CreationDate }) {
            $out += $child; $queue.Enqueue($child)
        }
    }
    $out
}
function Alive($procs) {
    $now = Get-CimInstance Win32_Process
    @($procs | Where-Object { $p = $_; $now | Where-Object { $_.ProcessId -eq $p.ProcessId -and $_.CreationDate -eq $p.CreationDate } })
}

# --- the page, through the WebView2 debugging port ------------------------------------
function Page-Eval([string]$js) {
    $page = Wait-Until { try { @(Invoke-RestMethod "http://127.0.0.1:$port/json" -TimeoutSec 2 | Where-Object { $_.type -eq 'page' })[0] } catch {} } 20
    if (-not $page) { throw 'no page on the debugging port' }
    $ws = [Net.WebSockets.ClientWebSocket]::new(); $none = [Threading.CancellationToken]::None
    # `GetResult` of a plain task writes an object to the pipeline: discard it, or every
    # value returned here becomes an array, and an array of "false" is true.
    $null = $ws.ConnectAsync([uri]$page.webSocketDebuggerUrl, $none).GetAwaiter().GetResult()
    $msg = @{ id = 1; method = 'Runtime.evaluate'; params = @{ expression = $js; returnByValue = $true; awaitPromise = $true } } | ConvertTo-Json -Depth 4 -Compress
    $null = $ws.SendAsync([ArraySegment[byte]]::new([Text.Encoding]::UTF8.GetBytes($msg)), 'Text', $true, $none).GetAwaiter().GetResult()
    $buf = [byte[]]::new(65536); $all = [IO.MemoryStream]::new()
    do { $r = $ws.ReceiveAsync([ArraySegment[byte]]::new($buf), $none).GetAwaiter().GetResult(); $all.Write($buf, 0, $r.Count) } until ($r.EndOfMessage)
    $ws.Dispose()
    $reply = [Text.Encoding]::UTF8.GetString($all.ToArray()) | ConvertFrom-Json
    if ($reply.result.exceptionDetails) { throw "page script failed: $($reply.result.exceptionDetails.exception.description)" }
    $reply.result.result.value
}
function Page-Send([string]$method, $params) {
    $page = @(Invoke-RestMethod "http://127.0.0.1:$port/json" -TimeoutSec 5 | Where-Object { $_.type -eq 'page' })[0]
    $ws = [Net.WebSockets.ClientWebSocket]::new(); $none = [Threading.CancellationToken]::None
    $null = $ws.ConnectAsync([uri]$page.webSocketDebuggerUrl, $none).GetAwaiter().GetResult()
    $msg = @{ id = 1; method = $method; params = $params } | ConvertTo-Json -Depth 4 -Compress
    $null = $ws.SendAsync([ArraySegment[byte]]::new([Text.Encoding]::UTF8.GetBytes($msg)), 'Text', $true, $none).GetAwaiter().GetResult()
    $buf = [byte[]]::new(65536); $all = [IO.MemoryStream]::new()
    do { $r = $ws.ReceiveAsync([ArraySegment[byte]]::new($buf), $none).GetAwaiter().GetResult(); $all.Write($buf, 0, $r.Count) } until ($r.EndOfMessage)
    $ws.Dispose()
    $reply = [Text.Encoding]::UTF8.GetString($all.ToArray()) | ConvertFrom-Json
    if ($reply.error) { throw "$method failed: $($reply.error.message)" }
    $reply.result
}
function Shot($name) {
    $png = (Page-Send 'Page.captureScreenshot' @{}).data
    [IO.File]::WriteAllBytes((Join-Path $Work "$name.png"), [Convert]::FromBase64String($png))
}
# Only what is on screen: `innerText` of a hidden element is its whole `textContent`, so a
# check could pass on a closed panel or block.
function Shown-Text($selector) { Page-Eval "(() => { const e = document.querySelector('$selector'); return e?.checkVisibility() ? e.innerText : '' })()" }
function Text($id) { Shown-Text "#$id" }
function Body { Page-Eval 'document.body.innerText' }
function Wait-Text($id, $pattern, $seconds = 20) { [bool](Wait-Until { if ((Text $id) -match $pattern) { $true } } $seconds) }
function Click($id) {
    if (-not (Wait-Until { Page-Eval "!!document.getElementById('$id') && !document.getElementById('$id').disabled" } 15)) { throw "no button: $id" }
    Page-Eval "document.getElementById('$id').click(); true" | Out-Null
}
# The settings are a dialog: the gear opens it, its own button closes it, and it closes
# itself when the folder becomes ready, so a read of the folder opens it again.
function Expanded { (Page-Eval "document.getElementById('settings').getAttribute('aria-expanded')") -eq 'true' }
function Open-Settings { if (-not (Expanded)) { Click 'settings' } }
function Close-Settings {
    Page-Eval "document.getElementById('close-settings')?.click(); true" | Out-Null
    $null = Wait-Until { if (-not (Expanded)) { $true } } 5
}
function Folder-Text($id) { Open-Settings; Text $id }
function Wait-Folder($id, $pattern, $seconds = 20) { [bool](Wait-Until { if ((Folder-Text $id) -match $pattern) { $true } } $seconds) }

# The index state, read one way everywhere: the header names it, except while the warning
# block above the page does.
$IndexJs = "(() => { const h = document.getElementById('index-status')?.innerText ?? ''; if (h) return h; const s = [...document.querySelectorAll('#strip strong')].find(e => !e.innerText.startsWith('graph_proof')); return s ? 'Index: ' + s.innerText : '' })()"
function Index-Text { Page-Eval $IndexJs }
function Wait-Index($pattern, $seconds = 20) { [bool](Wait-Until { if ((Index-Text) -match $pattern) { $true } } $seconds) }

# The warning block with its folded part open: opened and read in one step, and empty when
# it did not open, so no check of its content passes on a closed block.
function Strip-Text { Page-Eval "(() => { const s = document.getElementById('strip'), d = s?.querySelector('details'); if (d && !d.open) d.querySelector('summary').click(); return s && (!d || d.open) ? s.innerText : '' })()" }
function Wait-Strip($pattern, $seconds = 20) { [bool](Wait-Until { if ((Strip-Text) -match $pattern) { $true } } $seconds) }
function Proof-Text { $null = Strip-Text; Text 'proof-strip' }

# A project is a row of the tree: unfold it, then press one of its screens. Pressing the
# screen already on show, at its root, asks for nothing.
function Select-Repo($name, $screen = 'overview') {
    $js = ConvertTo-Json "$name"
    $label = @{ overview = 'Overview'; changes = 'Changes'; knowledge = 'Project records' }[$screen]
    $row = "[...document.querySelectorAll('#tree .v-project')].find(b => b.querySelector('bdi').textContent === $js)"
    if (-not (Wait-Until { Page-Eval "(() => { if (!document.getElementById('tree')) document.getElementById('show-left')?.click(); return !!($row) })()" } 15)) { throw "no repository: $name" }
    Page-Eval "(() => { const b = $row; if (b.getAttribute('aria-expanded') !== 'true') b.click(); return true })()" | Out-Null
    if (-not (Wait-Until { Page-Eval "(() => { const r = [...($row).parentElement.querySelectorAll('button')].find(e => e.textContent.trim() === '$label'); r?.click(); return !!r })()" } 5)) { throw "no $label row: $name" }
    if (-not (Wait-Until { if ((Active-Repo) -ceq "$name") { $true } } 10)) { throw "the window did not take the repository $name" }
}
$ActiveJs = "(document.querySelector('#tree .v-project[aria-current] bdi')?.textContent ?? '')"
$ProjectsJs = "[...document.querySelectorAll('#tree .v-project bdi')].map(e => e.textContent).join(',')"
# Overview opens as a graph: a step that reads the list chooses it first.
function Show-List { $null = Wait-Until { Page-Eval "(() => { const b = document.getElementById('view-list'); b?.click(); return !!b })()" } }
function Active-Repo { Page-Eval $ActiveJs }
function Repo-Options { Page-Eval $ProjectsJs }
# Record every state the page ever renders from now on: active project, the projects
# listed, the location bar and the text.
function Watch-Page { Page-Eval "window.__seen = []; window.__watch?.disconnect(); window.__watch = new MutationObserver(() => window.__seen.push([$ActiveJs, $ProjectsJs, document.querySelector('.crumbs')?.innerText ?? '', document.body.innerText].join('|'))); window.__watch.observe(document.body, { subtree: true, childList: true, characterData: true, attributes: true }); true" | Out-Null }
function Seen { @(Page-Eval 'window.__seen') }

# The native folder picker, through UI Automation.
Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
Add-Type -Namespace W -Name U -MemberDefinition @'
[DllImport("user32.dll")] public static extern IntPtr GetDlgItem(IntPtr dialog, int id);
[DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string title);
[DllImport("user32.dll", CharSet = CharSet.Unicode, EntryPoint = "SendMessageW")] public static extern IntPtr SendText(IntPtr window, int message, IntPtr w, string l);
[DllImport("user32.dll")] public static extern bool PostMessage(IntPtr window, int message, IntPtr w, IntPtr l);
'@
# Name a folder in the picker the app has just opened.
function Pick-Folder($app, $path) {
    $A = [Windows.Automation.AutomationElement]
    $scope = [Windows.Automation.TreeScope]
    function Cond($property, $value) { [Windows.Automation.PropertyCondition]::new($property, $value) }
    $dialog = Wait-Until {
        foreach ($w in $A::RootElement.FindAll($scope::Children, (Cond $A::ProcessIdProperty $app.Id))) {
            if ($w.Current.ClassName -eq '#32770') { return $w }
            $d = $w.FindFirst($scope::Descendants, (Cond $A::ClassNameProperty '#32770'))
            if ($d) { return $d }
        }
    } 20
    if (-not $dialog) { throw 'no folder dialog' }
    # The picker's name box and button are plain Win32 controls: window messages.
    $hwnd = [IntPtr]$dialog.Current.NativeWindowHandle
    $box = Wait-Until {
        $h = [W.U]::GetDlgItem($hwnd, 1152)
        if ($h -ne [IntPtr]::Zero) {
            $inner = [W.U]::FindWindowEx($h, [IntPtr]::Zero, 'Edit', $null)
            if ($inner -ne [IntPtr]::Zero) { $inner } else { $h }
        }
    } 10
    if (-not $box) { throw 'no folder name box in the dialog' }
    $null = [W.U]::SendText($box, 0x000C, [IntPtr]::Zero, $path)           # WM_SETTEXT
    $null = [W.U]::PostMessage([W.U]::GetDlgItem($hwnd, 1), 0x00F5, [IntPtr]::Zero, [IntPtr]::Zero)  # BM_CLICK
}
function Choose-Folder($app, $path) {
    Open-Settings
    Click 'choose'
    Pick-Folder $app $path
    if (-not (Wait-Until { if ((Folder-Text 'folder-path') -eq $path) { $true } } 15)) { throw "the app did not take the folder $path" }
}

# Launched through WMI: no process tree inherited from this terminal. The slow git is first
# on PATH, which the sidecar inherits from the app; the app itself has no test hooks.
# Without a RILTRA_HOME the default folder is under APPDATA: a fixture one, so a lost saved
# choice cannot open the real default folder.
function Start-App([string]$riltraHome, [string]$appData = $(if ($riltraHome) { $env:APPDATA } else { Join-Path $Work 'appdata' }), [string]$temp = $env:TEMP, [bool]$noGit = $false) {
    $vars = @(Get-ChildItem env: | Where-Object { $_.Name -notin 'RILTRA_HOME', 'PATH', 'APPDATA', 'TMP', 'TEMP' } | ForEach-Object { "$($_.Name)=$($_.Value)" })
    $appPath = if ($noGit) { Join-Path $Work 'no-git' } else { "$shimDir;$env:PATH" }
    $vars += "PATH=$appPath", "TMP=$temp", "TEMP=$temp", "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS=--remote-debugging-port=$port"
    if ($appData) { $vars += "APPDATA=$appData" }
    if ($riltraHome) { $vars += "RILTRA_HOME=$riltraHome" }
    $startup = New-CimInstance -CimClass (Get-CimClass Win32_ProcessStartup) -Property @{ EnvironmentVariables = [string[]]$vars } -ClientOnly
    $made = Invoke-CimMethod -ClassName Win32_Process -MethodName Create -Arguments @{ CommandLine = "`"$install\riltra-desktop.exe`""; ProcessStartupInformation = $startup }
    if ($made.ReturnValue -ne 0) { throw "launch failed: $($made.ReturnValue)" }
    $p = Get-Process -Id $made.ProcessId
    if (-not (Wait-Until { try { Page-Eval "!!document.getElementById('settings')" } catch {} } 30)) { throw 'page did not come up' }
    $p
}
function Close-App($app) {
    $below = @(Tree $app.Id $app.StartTime)
    $null = $app.CloseMainWindow()
    $gone = Wait-Until { if (-not (Get-Process -Id $app.Id -ErrorAction SilentlyContinue) -and -not (Alive @($below | Where-Object Name -in 'riltra-core.exe', 'git.exe'))) { $true } } 25
    Check 'close : app, sidecar and git gone' ([bool]$gone) $app.Id
}
function Hold($ms) { Set-Content (Join-Path $shimDir 'hold_ms.txt') "$ms" }
# Wait until a real git runs under the app's sidecar; returns the sidecar and its children.
function Wait-Git($app) {
    $procs = Wait-Until {
        $side = @(Tree $app.Id $app.StartTime | Where-Object Name -eq 'riltra-core.exe')[0]
        if ($side) {
            $t = @(Tree $side.ProcessId $side.CreationDate)
            if ($t | Where-Object { $_.CommandLine -match 'hash-object --stdin' }) { , (@($side) + $t) }
        }
    } 20
    if (-not $procs) { throw 'git never ran under the sidecar' }
    $procs
}

# The sidecar of the app and everything below it, or nothing.
function Sidecar-Tree($app) {
    $side = @(Tree $app.Id $app.StartTime | Where-Object Name -eq 'riltra-core.exe')
    if ($side) { @($side) + @(Tree $side[0].ProcessId $side[0].CreationDate) }
}
# Retry and return the new sidecar's tree. The one being replaced can still be listed for a
# moment, so wait until the only sidecar is one that was not there before the click.
function Retry-Held($app) {
    $before = @(Sidecar-Tree $app).ProcessId
    Click 'retry'
    Wait-Until {
        $t = @(Sidecar-Tree $app)
        $side = @($t | Where-Object Name -eq 'riltra-core.exe')
        if ($side.Count -eq 1 -and $side[0].ProcessId -notin $before) { , $t }
    } 15
}
# End the app one way while a git runs under its sidecar; sidecar and git are judged apart.
function End-While-Busy($label, $app, [scriptblock]$end) {
    Hold 45000
    # The project already on show is not asked for again by its row: reload it.
    if ((Active-Repo) -ceq 'one') { Click 'reload' } else { Select-Repo 'one' }
    $procs = Wait-Git $app
    Check-Running "$label" $procs
    $below = @(Tree $app.Id $app.StartTime)
    & $end $app
    $null = Wait-Until { if (-not (Get-Process -Id $app.Id -ErrorAction SilentlyContinue) -and -not (Alive $procs)) { $true } } 25
    Check "job object, $label : the app is gone" (-not (Get-Process -Id $app.Id -ErrorAction SilentlyContinue)) $app.Id
    foreach ($name in 'riltra-core.exe', 'git.exe') {
        $mine = @($procs | Where-Object Name -eq $name)
        $left = @(Alive $mine)
        Check "job object, $label : $name under the sidecar stopped" ($mine.Count -gt 0 -and $left.Count -eq 0) "$($mine.Count) were running; left: $($left.ProcessId -join ',')"
    }
    Hold 0
    # The webview ends on its own; the next launch must not find its debugging port.
    $null = Wait-Until { if (-not (Alive $below)) { $true } } 30
}

# Control for every "stopped" check: the same test must first see these processes running.
function Check-Running($label, $procs) {
    $mine = @($procs | Where-Object Name -in 'riltra-core.exe', 'git.exe')
    $seen = @(Alive $mine).Count
    Check "control, $label : seen running before" ($mine.Count -gt 0 -and $seen -eq $mine.Count) "$seen of $($mine.Count)"
}

# Every file under the given folders: content hash and write time. WAL/SHM kept apart.
function Snapshot($folders) {
    $state = @{}
    foreach ($f in Get-ChildItem -LiteralPath $folders -Recurse -Force -File) {
        $state[$f.FullName] = "$(Sha $f.FullName) $($f.LastWriteTimeUtc.Ticks)"
    }
    $state
}
function Changed($before, $after) {
    @(@($before.Keys) + @($after.Keys) | Sort-Object -Unique | Where-Object { $before[$_] -ne $after[$_] })
}
# Knowledge stores whose write-ahead log holds data: a reader leaves it empty or absent.
function Busy-Wal($folders) {
    @(Get-ChildItem -LiteralPath $folders -Recurse -Force -File | Where-Object { $_.Name -like '*.db-wal' -and $_.Directory.Name -eq 'knowledge' -and $_.Length -gt 0 })
}

# What the app must leave alone outside its own data: the user's environment variables and
# MCP client settings. Only hashes and names are kept; nothing of the content is printed.
function Text-Sha([string]$text) { [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData([Text.Encoding]::UTF8.GetBytes($text))) }
function Outside-State {
    $state = @{}
    $key = Get-Item HKCU:\Environment
    foreach ($name in $key.GetValueNames()) { $state["user variable $name"] = Text-Sha "$($key.GetValue($name, $null, 'DoNotExpandEnvironmentNames'))" }
    foreach ($file in '.codex\config.toml', 'AppData\Roaming\Claude\claude_desktop_config.json', '.config\opencode\opencode.json', '.cursor\mcp.json') {
        $path = Join-Path $env:USERPROFILE $file
        if (Test-Path $path) { $state["client config $file"] = Sha $path }
    }
    # This file is rewritten all the time by its owner; only its server list is compared.
    $claude = Join-Path $env:USERPROFILE '.claude.json'
    if (Test-Path $claude) { $state['client config .claude.json servers'] = "$((Get-Content $claude -Raw | ConvertFrom-Json -AsHashtable).mcpServers | ConvertTo-Json -Depth 20)"
        $state['client config .claude.json servers'] = Text-Sha $state['client config .claude.json servers'] }
    $state
}

. (Join-Path $PSScriptRoot 'ui.ps1')
. (Join-Path $PSScriptRoot 'changes.ps1')
. (Join-Path $PSScriptRoot 'knowledge.ps1')
. (Join-Path $PSScriptRoot 'vault.ps1')

# The user's saved folder choice and web view data: moved whole, and moved back at the end.
# Before `try`, so a failed move never reaches the cleanup, which removes $data.
$ownerDataSetAside = Test-Path $data
if ($ownerDataSetAside) { Rename-Item -LiteralPath $data (Split-Path $aside -Leaf); Note "data folder set aside: $aside" }

try {
    # --- 0. fixtures ------------------------------------------------------------------
    $git = (Get-Command git).Source
    $shimDir = Join-Path $Work 'shim'
    $repos = Join-Path $Work 'repos'; $homes = Join-Path $Work 'homes'
    $h = Join-Path $homes 'main'; $other = Join-Path $homes 'other'; $empty = Join-Path $homes 'empty'
    $missing = Join-Path $homes 'missing'; $hookLog = Join-Path $Work 'hook-fired.log'
    New-Item -ItemType Directory $shimDir, $repos, $h, $other, $empty | Out-Null
    Copy-Item $Shim (Join-Path $shimDir 'git.exe')
    Set-Content (Join-Path $shimDir 'real_git.txt') $git
    Hold 0

    $outside = Outside-State
    Check 'running as a normal user' (-not ([Security.Principal.WindowsPrincipal][Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole('Administrators')) $env:USERNAME
    Note "installer sha256=$(Sha $Installer)  pwsh $($PSVersionTable.PSVersion)  git $(& $git --version)"
    $i = Start-Process $Installer -ArgumentList '/S' -Wait -PassThru
    $core = Join-Path $install 'riltra-core.exe'
    Check 'installed per user' ($i.ExitCode -eq 0 -and (Test-Path $core)) $install
    Check 'installed core is the released v0.7.0 binary' ((Sha $core) -eq $CoreSha) (Sha $core)
    Get-ChildItem $install -File | ForEach-Object { Note "installed $($_.Name) sha256=$(Sha $_.FullName)" }

    # The bundler patches the executable, so the release gate reads this installed copy.
    Copy-Item (Join-Path $install 'riltra-desktop.exe') (Join-Path $Work 'installed-riltra-desktop.exe')

    # --- no local paths in the installer, its payload or the installed files ---
    $checkout = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
    $needles = @($env:USERPROFILE, "Users\$env:USERNAME", $env:USERNAME, $checkout, (Split-Path $Installer), 'DEV\riltra') |
        ForEach-Object { '--needle'; $_ }
    $scan = @(python -B (Join-Path $PSScriptRoot 'scan_paths.py') @needles --setup $Installer $install)
    $clean = $LASTEXITCODE -eq 0
    $scan | ForEach-Object { Note "scan $_" }
    Check 'paths : installer, payload and installed files carry no local path' $clean ($scan | Select-Object -Last 1)
    # The executable embeds the page compressed, so scan dist/ of the same build as well.
    $page = @(python -B (Join-Path $PSScriptRoot 'scan_paths.py') @needles (Join-Path $PSScriptRoot '..\dist'))
    Check 'paths : the page embedded in the executable carries no local path' ($LASTEXITCODE -eq 0) ($page | Select-Object -Last 1)
    $sdk = Join-Path $PSScriptRoot '..\third-party\webview2-sdk-LICENSE.txt'
    Check 'notices : the WebView2 licence is installed byte for byte' ((Sha (Join-Path $install 'licenses\webview2-sdk-LICENSE.txt')) -eq (Sha $sdk)) (Sha $sdk)

    # --- licence notices in the installed package ---
    $built = (Resolve-Path (Join-Path $PSScriptRoot '..\src-tauri\notices')).Path
    $licenses = Join-Path $install 'licenses'
    $wanted = @(Get-ChildItem $built -Recurse -File)
    $wrong = @($wanted | ForEach-Object {
        $copy = Join-Path $licenses $_.FullName.Substring($built.Length + 1)
        if (-not (Test-Path $copy) -or (Sha $copy) -ne (Sha $_.FullName)) { $copy }
    })
    Check 'notices : every notice file is installed unchanged' ($wanted.Count -ge 8 -and $wrong.Count -eq 0) "$($wanted.Count) files; wrong: $($wrong -join ' ')"
    $text = Get-Content (Join-Path $licenses 'THIRD_PARTY_NOTICES.txt') -Raw
    $links = @([regex]::Matches($text, '(?m)^Source: (https://\S+)') | ForEach-Object { $_.Groups[1].Value })
    Check 'notices : the installed file names the MPL source' ($links.Count -ge 1 -and $text -match 'Mozilla Public License 2\.0') ($links -join ' ')
    if ($Offline) { Note 'SKIPPED, not passed: the source link is not fetched in an offline run'; $links = @() }
    foreach ($link in $links) {
        $status = try { (Invoke-WebRequest $link -Method Head -TimeoutSec 30).StatusCode } catch { "$($_.Exception.Message)" }
        Check 'notices : the source link answers' ($status -eq 200) "$link -> $status"
    }

    function New-Repo($name, $riltraHome, [switch]$NoIndex, $parent = $repos, $folder = $name) {
        $r = Join-Path $parent $folder
        New-Item -ItemType Directory (Join-Path $r 'src\util') -Force | Out-Null
        Set-Content (Join-Path $r 'src\main.rs') "mod util;`nfn main() { util::text::trim(`"a`"); }"
        Set-Content (Join-Path $r 'src\util\mod.rs') 'pub mod text;'
        Set-Content (Join-Path $r 'src\util\text.rs') 'pub fn trim(s: &str) -> &str { s.trim() }'
        & $git -C $r init -q
        & $git -C $r config core.autocrlf false
        & $git -C $r add -A
        & $git -C $r -c user.name=t -c user.email=t@example.invalid commit -q -m base
        $env:RILTRA_HOME = $riltraHome
        & $core init --repo $r --name $name | Out-Null
        if (-not $NoIndex) { & $core index --repo $name | Out-Null }
        $env:RILTRA_HOME = $null
        $r
    }
    $one = New-Repo 'one' $h; $two = New-Repo 'two' $h
    $null = New-Repo 'bare' $h -NoIndex
    $null = New-Repo 'old' $h; $null = New-Repo 'new' $h
    $null = New-Repo 'three' $other
    $env:RILTRA_HOME = $h
    '{"id":"trial-note","kind":"decision","title":"trial note","body":"b","status":"active","author":"t","evidence":[]}' | & $core knowledge create --repo one --input - | Out-Null
    $env:RILTRA_HOME = $null
    Check 'fixture has a knowledge store' (Test-Path (Join-Path $h 'knowledge\one.db'))
    # two: a commit after indexing makes it stale. old/new: only the version in the header.
    Add-Content (Join-Path $two 'src\main.rs') 'fn later() {}'
    & $git -C $two -c user.name=t -c user.email=t@example.invalid commit -q -am later
    foreach ($pair in @(@('old', 5), @('new', 7))) {
        $db = Join-Path $h "index\$($pair[0]).db"
        $bytes = [IO.File]::ReadAllBytes($db); $bytes[60] = 0; $bytes[61] = 0; $bytes[62] = 0; $bytes[63] = $pair[1]
        [IO.File]::WriteAllBytes($db, $bytes)
    }
    # one: dirty in every way, plus a hook that records any write of the index.
    Add-Content (Join-Path $one 'src\util\text.rs') 'pub fn unstaged() {}'
    Add-Content (Join-Path $one 'src\util\mod.rs') 'pub fn staged() {}'
    & $git -C $one add src/util/mod.rs
    Set-Content (Join-Path $one 'untracked.txt') 'x'
    (Get-Item (Join-Path $one 'src\main.rs')).LastWriteTime = (Get-Date).AddMinutes(-5)
    [IO.File]::WriteAllText((Join-Path $one '.git\hooks\post-index-change'), "#!/bin/sh`necho fired >> `"$($hookLog.Replace('\','/'))`"`n")

    $uiHome = Join-Path $homes 'ui'
    New-Item -ItemType Directory $uiHome | Out-Null
    New-UiRepo $git $core (Join-Path $repos 'code') $uiHome
    & python (Join-Path $PSScriptRoot 'r4_fixture.py') (Join-Path $repos 'semantic') $uiHome (Join-Path $Work 'r4') $core
    if ($LASTEXITCODE -ne 0) { throw 'R4 fixture preparation failed' }

    $before = Snapshot $repos, $homes
    Start-Watch

    # --- 1. data folder states -----------------------------------------------------------
    New-Item -ItemType Directory $data | Out-Null
    @{ data_folder = $missing } | ConvertTo-Json | Set-Content (Join-Path $data 'preference.json')
    $app = Start-App $other
    Check 'missing folder : reported as unavailable' (Wait-Text 'folder-state' 'Data folder unavailable: folder does not exist') (Text 'folder-state')
    Check 'missing folder : source is the saved choice, no silent fallback' ((Text 'folder-origin') -eq 'Saved choice' -and -not (Page-Eval "!!document.getElementById('tree')") -and (Repo-Options) -eq '') (Text 'folder-path')
    Check 'missing folder : not created' (-not (Test-Path $missing))
    $side = @(Tree $app.Id $app.StartTime | Where-Object Name -eq 'riltra-core.exe')
    Check 'missing folder : no sidecar started' ($side.Count -eq 0)
    Shot '1-missing-folder'

    # The Animation switch: on at a first start, whatever Windows says. It is switched off
    # here, so that nothing later is judged or shot mid-motion.
    Check 'animation : on at the first start' ((Page-Eval 'document.documentElement.dataset.motion') -eq 'on')
    Open-Settings
    Click 'animation'
    Check 'animation : the switch turns it off' ([bool](Wait-Until { if ((Page-Eval "document.getElementById('animation').getAttribute('aria-checked') + ' ' + document.documentElement.dataset.motion") -eq 'false off') { $true } } 5))
    Close-Settings

    Open-Settings
    Click 'use-default'
    Check 'settings : the dialog closes itself when the folder becomes ready' ([bool](Wait-Until { if (-not (Expanded) -and (Repo-Options) -eq 'three') { $true } })) (Repo-Options)
    Check 'use default : the inherited RILTRA_HOME applies' ((Wait-Folder 'folder-origin' '^Inherited RILTRA_HOME$') -and (Repo-Options) -eq 'three') (Folder-Text 'folder-path')
    Check 'use default : the saved choice is removed' ($null -eq (Get-Content (Join-Path $data 'preference.json') -Raw | ConvertFrom-Json).data_folder)
    $side = @(Tree $app.Id $app.StartTime | Where-Object Name -eq 'riltra-core.exe')[0]
    Check 'running sidecar is the installed core' ($side.ExecutablePath -eq $core -and (Sha $side.ExecutablePath) -eq $CoreSha) "pid=$($side.ProcessId)"

    Close-Settings
    Choose-Folder $app $empty
    Check 'empty registry : "No registered repositories"' (Wait-Folder 'folder-state' 'No registered repositories') (Folder-Text 'folder-state')
    Check 'empty registry : differs from the missing folder' ((Folder-Text 'folder-state') -notmatch 'unavailable')
    Check 'empty registry : active folder, source and core version shown' ((Folder-Text 'folder-path') -eq $empty -and (Folder-Text 'folder-origin') -eq 'Saved choice' -and (Folder-Text 'folder') -match 'riltra 0\.7\.0') ((Folder-Text 'folder') -replace '\s+', ' ')
    Close-Settings
    Check 'empty registry without a vault : the folder card with Choose folder is on the page' ([bool](Wait-Until { if (Page-Eval "!!document.querySelector('.content #folder.card #choose')?.checkVisibility()") { $true } })) (Text 'folder-state')

    Choose-Folder $app $h
    Check 'chosen folder : its five repositories' ([bool](Wait-Until { if ((Repo-Options) -eq 'bare,new,old,one,two') { $true } })) (Repo-Options)
    Check 'chosen folder : saved as the preference' ((Get-Content (Join-Path $data 'preference.json') -Raw | ConvertFrom-Json).data_folder -eq $h)
    Close-Settings

    # --- 2. index states ------------------------------------------------------------------
    Select-Repo 'bare'
    Check 'no index : top bar' (Wait-Index 'Index: no-index') (Index-Text)
    Check 'no index : map is unavailable, not an empty list' (Wait-Text 'map-state' 'Map unavailable\. no-index') (Text 'map-state')
    if ($RepairContract) {
        Check 'no index : remediation command' (Wait-Strip 'riltra index --repo bare') (Strip-Text)
    } else {
        $strip = Strip-Text
        Check 'no index : no command the core did not send' ($strip -match 'no-index' -and $strip -notmatch 'riltra index') $strip
    }
    Shot '2-no-index'
    Select-Repo 'two'
    Check 'stale : reasons shown' (Wait-Index 'stale:.*head-changed') (Index-Text)
    Select-Repo 'old'
    Check 'older schema' (Wait-Text 'map-state' 'schema_outdated') (Text 'map-state')
    Check 'older schema : core manual migration command' (Wait-Strip 'riltra index status --repo old') (Strip-Text)
    Select-Repo 'new'
    Check 'newer schema' (Wait-Text 'map-state' 'schema_ahead') (Text 'map-state')
    $guidance = 'keep the store untouched.*use a Riltra build that supports it.*do not reindex'
    Check 'newer schema : core manual guidance' (Wait-Strip $guidance) (Strip-Text)
    $strip = Strip-Text
    Check 'newer schema : no reindex suggested' ($strip -match $guidance -and $strip -notmatch 'riltra index') $strip

    Select-Repo 'one'
    Check 'overview : status is shown' (Wait-Index 'Index: (fresh|stale)') (Index-Text)
    Show-List
    $areas = Wait-Until { $n = Page-Eval "document.querySelectorAll('.areas .row').length"; if ($n -gt 0) { $n } }
    Check 'overview : areas listed' ($areas -ge 2) "$areas areas"
    Page-Eval "document.querySelector('.areas .row').click(); true" | Out-Null
    Check 'overview : the chosen area is shown in the middle' ([bool](Wait-Until { if ((Shown-Text '#area-view') -match 'Entry points[\s\S]*main') { $true } }))
    Shot '3-overview'

    # --- 3. switching while a query runs ------------------------------------------------------
    Hold 45000
    Select-Repo 'two'
    $procs = Wait-Git $app
    Check-Running 'repo switch' $procs
    Hold 0
    Watch-Page
    $t = Get-Date
    Select-Repo 'one'
    Check 'repo switch : the new repository answers without waiting' ([bool](Wait-Until { if ((Index-Text) -match 'Index: (fresh|stale)' -and (Page-Eval "document.getElementById('view-list')?.click(); document.querySelectorAll('.areas .row').length") -gt 0) { $true } } 15)) ("{0:N1}s" -f ((Get-Date) - $t).TotalSeconds)
    Check 'repo switch : old sidecar and git stopped' (-not (Alive $procs)) (($procs.ProcessId) -join ',')
    Start-Sleep -Seconds 4
    $seen = Seen
    # Of the renders that show `one`: neither the location bar names `two` nor its status shows.
    $new = @($seen | Where-Object { $_ -match '^one\|' })
    $bad = @($new | Where-Object { $_ -match '^one\|[^|]*\|[^|]*\btwo\b' -or $_ -match 'head-changed' })
    Check 'repo switch : nothing of the old repository was ever rendered' ($new.Count -gt 0 -and $bad.Count -eq 0) "$($new.Count) of $($seen.Count) renders"

    Hold 45000
    Select-Repo 'two'
    $procs = Wait-Git $app
    Check-Running 'folder switch' $procs
    Hold 0
    Open-Settings
    Watch-Page
    Click 'use-default'
    Check 'folder switch : only the new folder''s repositories' ([bool](Wait-Until { if ((Repo-Options) -eq 'three') { $true } } 15)) (Repo-Options)
    Check 'folder switch : old sidecar and git stopped' (-not (Alive $procs))
    Start-Sleep -Seconds 4
    $seen = Seen
    # From the first render that no longer has the old selection, nothing of it comes back.
    $first = 0; while ($first -lt $seen.Count -and $seen[$first] -match '^two\|') { $first++ }
    $later = @($seen | Select-Object -Skip $first)
    # The second field lists the projects: none of the old folder's comes back.
    $bad = @($later | Where-Object { $_ -match '^two\|' -or $_ -match '^[^|]*\|[^|]*\b(one|two)\b' -or $_ -match 'head-changed' })
    Check 'folder switch : nothing of the old folder was rendered afterwards' ($later.Count -gt 0 -and $bad.Count -eq 0) "$($later.Count) renders after the switch"
    Check 'folder switch : the folder shown is the inherited one' (Wait-Folder 'folder-origin' '^Inherited RILTRA_HOME$') (Folder-Text 'folder-path')

    # --- 4. timeout and the next query ---------------------------------------------------------
    Choose-Folder $app $h
    $null = Wait-Until { if ((Repo-Options) -match 'one') { $true } }
    Close-Settings
    Hold 45000
    Select-Repo 'one'
    $procs = Wait-Git $app
    Check-Running 'timeout' $procs
    Check 'timeout : shown after the 10 s limit' (Wait-Index 'Timed out' 20) (Index-Text)
    Check 'timeout : sidecar and git stopped' (-not (Alive $procs))
    Hold 0
    $null = Wait-Until { if ((Text 'map-state') -notmatch 'Queued|Loading') { $true } } 20
    Click 'reload'
    Check 'timeout : reload works on a new sidecar' (Wait-Index 'Index: (fresh|stale)') (Index-Text)
    Close-App $app
    Check 'close : no instance temp folder left' (@(Get-ChildItem (Join-Path $data 'tmp') -ErrorAction SilentlyContinue).Count -eq 0)

    # --- 5. restart: saved choice, then default -------------------------------------------------
    $app = Start-App $other
    Check 'restart : the saved choice wins over the inherited variable' ([bool](Wait-Until { if ((Repo-Options) -eq 'bare,new,old,one,two') { $true } }))
    Check 'animation : still off after a restart' ([bool](Wait-Until { if ((Page-Eval 'document.documentElement.dataset.motion') -eq 'off') { $true } } 5))
    Close-App $app
    Remove-Item (Join-Path $data 'preference.json')
    # The default is under %APPDATA%: point that at the fixtures, not at the real profile.
    $appData = Join-Path $Work 'appdata'
    New-Item -ItemType Directory $appData -Force | Out-Null
    $default = Join-Path $appData 'riltra'
    $app = Start-App $null $appData
    # The card leaves the Notes screen while the vault is asked for: read the dialog.
    Check 'default folder absent : empty registry' (Wait-Folder 'folder-state' 'No registered repositories') (Folder-Text 'folder-state')
    Check 'default folder : source says Default and it stays absent' ((Folder-Text 'folder-origin') -eq 'Default' -and (Folder-Text 'folder-path') -eq $default -and -not (Test-Path $default)) (Folder-Text 'folder-path')
    Close-App $app

    # --- 6. code flow, relations, impact: keyboard, 1024x720, zoom 200% -------------------------
    $app = Start-App $uiHome $appData
    Test-Ui $app
    $r7Tree = @(Tree $app.Id $app.StartTime)
    Close-App $app
    $null = Wait-Until { if (-not (Alive $r7Tree)) { $true } } 30
    $r7Left = @(Alive $r7Tree)
    $r7Temp = @(Get-ChildItem -LiteralPath (Join-Path $data 'tmp') -Force -ErrorAction SilentlyContinue)
    @{ before = @($r7Tree | Select-Object ProcessId, Name, CreationDate); remaining = @($r7Left | Select-Object ProcessId, Name, CreationDate); temporary = @($r7Temp | Select-Object Name) } | ConvertTo-Json -Depth 8 | Set-Content -LiteralPath (Join-Path $Work 'r7-cleanup.json') -Encoding utf8NoBOM
    Check 'R7 : process tree exits after close' ($r7Tree.Count -gt 0 -and $r7Left.Count -eq 0) "$($r7Tree.Count) observed; $($r7Left.Count) remaining"
    Check 'R7 : no instance temporary files after close' ($r7Temp.Count -eq 0) "$($r7Temp.Count) remaining"

    # The child core gets an empty PATH, and no Git executable is beside the core or in
    # Windows' executable search directories. The healthy fixture was indexed above.
    New-Item -ItemType Directory (Join-Path $Work 'no-git') | Out-Null
    foreach ($dir in @($install, (Join-Path $env:SystemRoot 'System32'), $env:SystemRoot)) {
        if (Test-Path -LiteralPath (Join-Path $dir 'git.exe')) { throw "Git is discoverable in $dir" }
    }
    $app = Start-App $uiHome $appData $env:TEMP $true
    Select-Repo 'code'
    Check 'git unavailable : non-fresh index state is shown' (Wait-Index 'Index: unknown:.*git-unavailable') (Index-Text)
    # Ask the installed core in the same Git-free environment: UI guidance must be
    # exactly the core's response, not a separately invented desktop message.
    $savedPath = $env:PATH; $savedHome = $env:RILTRA_HOME
    try {
        $env:PATH = Join-Path $Work 'no-git'; $env:RILTRA_HOME = $uiHome
        $statusJson = & $core index status --repo code
        if ($LASTEXITCODE -ne 0) { throw "core index status failed: $LASTEXITCODE" }
        $coreRepair = ($statusJson | ConvertFrom-Json).repair
    } finally {
        $env:PATH = $savedPath; $env:RILTRA_HOME = $savedHome
    }
    Check 'git unavailable : core supplies Git recovery and check command' ($coreRepair.condition -eq 'git_unavailable' -and $coreRepair.message -and $coreRepair.command -eq 'git --version') ($coreRepair | ConvertTo-Json -Compress)
    # The block starts closed for this state: it is opened before its parts are read.
    $strip = Strip-Text
    Check 'git unavailable : recovery message is exactly from core' ((Shown-Text '#strip p') -ceq $coreRepair.message) $strip
    Check 'git unavailable : check command is exactly from core' ((Shown-Text '#strip code') -ceq $coreRepair.command) $strip
    Check 'git unavailable : no false identity change or rebuild' ($strip -match 'git --version' -and $strip -notmatch 'head-changed|branch-changed|riltra index') $strip
    Close-App $app

    # --- 7. default folder without APPDATA and RILTRA_HOME ----------------------------------------
    # The core's last fallback is the temp folder; the sidecar has a temp folder of its own.
    # These fixtures are outside the folders of the read-only comparison.
    $extra = Join-Path $Work 'extra'
    $fallbackTemp = Join-Path $extra 'tmp'; $fallback = Join-Path $fallbackTemp 'riltra'
    New-Item -ItemType Directory $fallback | Out-Null
    $null = New-Repo 'fallback' $fallback -parent $extra
    Check 'fallback : the fixture registry holds a repository' ((Get-Content (Join-Path $fallback 'registry.json') -Raw) -match 'fallback')
    $app = Start-App $null '' $fallbackTemp
    # The settings are read once the folder is ready: the dialog closes itself on the way.
    $listed = [bool](Wait-Until { if ((Repo-Options) -eq 'fallback') { $true } } 20)
    Check 'fallback : the folder shown is under the temp folder' ((Folder-Text 'folder-origin') -eq 'Default' -and (Folder-Text 'folder-path') -eq $fallback) (Folder-Text 'folder-path')
    Check 'fallback : its repository is listed' $listed "$(Repo-Options) | $(Folder-Text 'folder-state')"
    Shot '7-fallback'
    Close-App $app

    # --- 8. cancel and folder change while the handshake hangs ------------------------------------
    # For this section only, the installed sidecar is swapped for the slow shim, which waits
    # and then runs a copy of the same core. The app executable is untouched.
    $slow = Join-Path $Work 'slowcore'
    New-Item -ItemType Directory $slow | Out-Null
    $realCore = Join-Path $slow 'riltra-core-real.exe'
    Copy-Item $core $realCore
    @{ data_folder = $h } | ConvertTo-Json | Set-Content (Join-Path $data 'preference.json')
    try {
        Copy-Item $Shim $core -Force
        Set-Content (Join-Path $install 'real_git.txt') $realCore
        Set-Content (Join-Path $install 'hold_ms.txt') '45000'
        $app = Start-App $other
        $held = Retry-Held $app
        Check-Running 'startup cancel' @($held | Where-Object Name -eq 'riltra-core.exe')
        Check 'startup : a sidecar is starting and the folder is being checked' ($held -and (Text 'folder-state') -match 'Checking folder') (Text 'folder-state')
        $t = Get-Date
        Click 'cancel-folder'
        $cancelled = Wait-Text 'folder-state' 'Folder check cancelled' 5
        Check 'startup : Cancel applies during the handshake' $cancelled ("{0:N1}s : {1}" -f ((Get-Date) - $t).TotalSeconds, (Text 'folder-state'))
        $null = Wait-Until { if (-not (Alive $held)) { $true } } 5
        $survivors = @(Alive $held)
        $detail = ($survivors | ForEach-Object { "$($_.Name) pid=$($_.ProcessId) started=$($_.CreationDate) parent=$($_.ParentProcessId) path=$($_.ExecutablePath)" }) -join '; '
        Check 'startup : the cancelled sidecar stopped' ($held -and $survivors.Count -eq 0) $detail

        $null = Wait-Until { if ((Text 'folder-state') -notmatch 'Checking') { $true } } 15
        $held = Retry-Held $app
        Check-Running 'startup folder change' @($held | Where-Object Name -eq 'riltra-core.exe')
        Set-Content (Join-Path $install 'hold_ms.txt') '0'
        $t = Get-Date
        Click 'use-default'
        $switched = [bool](Wait-Until { if ((Repo-Options) -eq 'three') { $true } } 6)
        Check 'startup : another folder applies during the handshake' $switched ("{0:N1}s : {1}" -f ((Get-Date) - $t).TotalSeconds, (Repo-Options))
        $null = Wait-Until { if (-not (Alive $held)) { $true } } 5
        Check 'startup : the sidecar of the old folder stopped' ($held -and -not (Alive $held))
        Close-App $app
    }
    finally {
        Get-Process riltra-desktop -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$install\*" } | Stop-Process -Force
        $null = Wait-Until { if (-not (Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -like "$install\*" })) { $true } } 60
        Copy-Item $realCore $core -Force
        Remove-Item (Join-Path $install 'real_git.txt'), (Join-Path $install 'hold_ms.txt') -ErrorAction SilentlyContinue
    }
    Check 'startup : the installed core is back' ((Sha $core) -eq $CoreSha) (Sha $core)

    # --- 9. the copied command, run in PowerShell ---------------------------------------------------
    $copyHome = Join-Path $extra 'copy-home'; $run = Join-Path $extra 'copy-run'
    New-Item -ItemType Directory $copyHome, $run | Out-Null
    $names = 'demo repo', "it's here", 'a $(Set-Content canary 1) b'
    foreach ($i in 0..2) { $null = New-Repo $names[$i] $copyHome -NoIndex -parent $extra -folder "copy$i" }
    $quoted = "'demo repo'", "'it''s here'", "'a `$(Set-Content canary 1) b'"
    # Runs one command line as the user would, with `riltra` meaning the installed core.
    function Run-Line($line) {
        Set-Content (Join-Path $run 'line.ps1') "Set-Alias riltra '$($core.Replace("'", "''"))'`n$line`nexit `$LASTEXITCODE"
        $env:RILTRA_HOME = $copyHome
        $p = Start-Process pwsh -ArgumentList '-NoProfile', '-File', 'line.ps1' -WorkingDirectory $run -Wait -PassThru -WindowStyle Hidden
        $env:RILTRA_HOME = $null
        $p.ExitCode
    }
    @{ data_folder = $copyHome } | ConvertTo-Json | Set-Content (Join-Path $data 'preference.json')
    $app = Start-App $null
    foreach ($i in 0..2) {
        Select-Repo $names[$i]
        $null = Wait-Strip 'no-index' 15
        if (-not $RepairContract) {
            Check "copy $i : no command the core did not send" (-not (Page-Eval "!!document.querySelector('#strip .command')"))
            continue
        }
        $label = Page-Eval "(() => { const b = document.querySelector('#strip .command button'); b?.focus(); return b?.innerText ?? '' })()"
        Check "copy $i : the button names PowerShell" ($label -eq 'Copy PowerShell command') $label
        $copied = Check-Copy "copy $i : clipboard holds the quoted command" "riltra index --repo $($quoted[$i])"
        $code = if ($copied) { Run-Line $copied } else { 'not run' }
        $db = Join-Path $copyHome "index\$($names[$i]).db"
        Check "copy $i : PowerShell runs the copied text and the index appears" ($code -eq 0 -and (Test-Path -LiteralPath $db)) "exit $code"
    }
    Shot '9-copy'
    Check 'copy : nothing in a name was executed' (-not (Test-Path (Join-Path $run 'canary')))
    # Control: the same name unquoted does execute, so the check above can fail.
    $null = Run-Line "riltra index --repo $($names[2])"
    Check 'copy control : an unquoted name is detected' (Test-Path (Join-Path $run 'canary'))
    Close-App $app

    # --- 10. job object: cancel, window closed, process killed, each while git runs --------------------
    @{ data_folder = $h } | ConvertTo-Json | Set-Content (Join-Path $data 'preference.json')
    $app = Start-App $null
    Hold 45000
    Select-Repo 'one'
    $procs = Wait-Git $app
    Check-Running 'cancel' $procs
    Hold 0
    Click 'cancel-status'
    Check 'job object, cancel : the status request is cancelled' (Wait-Index 'Cancelled' 5) (Index-Text)
    $null = Wait-Until { if (-not (Alive $procs)) { $true } } 10
    foreach ($name in 'riltra-core.exe', 'git.exe') {
        $mine = @($procs | Where-Object Name -eq $name)
        $left = @(Alive $mine)
        Check "job object, cancel : $name under the sidecar stopped" ($mine.Count -gt 0 -and $left.Count -eq 0) "$($mine.Count) were running; left: $($left.ProcessId -join ',')"
    }
    End-While-Busy 'window closed' $app { param($a) $null = $a.CloseMainWindow() }
    Check 'job object, window closed : no instance temp folder left' (@(Get-ChildItem (Join-Path $data 'tmp') -ErrorAction SilentlyContinue).Count -eq 0)
    $app = Start-App $null
    End-While-Busy 'process killed' $app { param($a) Stop-Process -Id $a.Id -Force }
    $left = @(Get-ChildItem (Join-Path $data 'tmp') -ErrorAction SilentlyContinue).Name
    Note "job object, process killed : instance temp folders left behind: $($left -join ' ')"
    $app = Start-App $null
    $swept = Wait-Until { if (-not (@(Get-ChildItem (Join-Path $data 'tmp') -ErrorAction SilentlyContinue).Name | Where-Object { $_ -in $left })) { $true } } 15
    Check 'job object, process killed : the next start removes what was left' ($left.Count -gt 0 -and $swept) ($left -join ' ')
    Close-App $app

    # --- 11. graph proof, changes, and their limits (changes.ps1) ---------------------------------
    Test-Changes

    # --- the Vault view, on a vault of its own (vault.ps1) -------------------------------------
    Test-Vault
    Test-VaultWrite
    Stop-Watch

    if ($Offline) { Check 'offline : the network was still cut when the app checks ended' (-not (Reachable)) }

    # --- 12. read-only ----------------------------------------------------------------------------
    $after = Snapshot $repos, $homes
    $changed = Changed $before $after
    $companions = @($changed | Where-Object { $_ -match '\.db-(wal|shm)$' })
    $real = @($changed | Where-Object { $_ -notmatch '\.db-(wal|shm)$' })
    Note "files compared: $($before.Count) before, $($after.Count) after; WAL/SHM changes: $(($companions | ForEach-Object { $_.Substring($Work.Length) }) -join ' ')"
    foreach ($group in @{ '.git/index' = '[\\]\.git[\\]index$'; 'source and .git' = '[\\]repos[\\]'; 'registry' = 'registry\.json$'; 'index databases' = '\\index\\[^\\]+\.db$'; 'knowledge' = '\\knowledge\\[^\\]+\.db$' }.GetEnumerator()) {
        $population = @($before.Keys | Where-Object { $_ -match $group.Value })
        $hit = @($real | Where-Object { $_ -match $group.Value })
        Check "read-only : $($group.Key) unchanged" ($population.Count -gt 0 -and $hit.Count -eq 0) "$($population.Count) files; changed: $($hit -join ' ')"
    }
    Check 'read-only : nothing else changed' ($real.Count -eq 0) ($real -join ' ')
    Check 'read-only : the store the Knowledge view read is among those compared' ($before.Keys -contains (Join-Path $uiHome 'knowledge\code.db'))
    # Control: a log with data is found; an empty one and one beside an index are not.
    $wal = Join-Path $Work 'wal-control'
    New-Item -ItemType Directory (Join-Path $wal 'knowledge'), (Join-Path $wal 'index') | Out-Null
    Set-Content (Join-Path $wal 'knowledge\full.db-wal'), (Join-Path $wal 'index\other.db-wal') 'x'
    $null = New-Item -ItemType File (Join-Path $wal 'knowledge\empty.db-wal')
    $found = @(Busy-Wal $wal).Name -join ','
    Check 'control : a knowledge write-ahead log with data is detected' ($found -eq 'full.db-wal') $found
    $busy = @(Busy-Wal $homes)
    Check 'read-only : knowledge write-ahead logs are empty or absent' ($busy.Count -eq 0) ($busy.FullName -join ' ')
    Check 'read-only : post-index-change hook never ran' (-not (Test-Path $hookLog))
    $now = Outside-State
    # Control, in memory only: one altered, one added and one removed entry are all reported.
    $planted = $now.Clone()
    $first, $second = @($planted.Keys | Sort-Object)[0, 1]
    $planted[$first] = 'altered'; $planted.Remove($second); $planted['user variable planted'] = 'added'
    $found = @(Changed $now $planted)
    Check 'control : a change outside is detected' (($found | Sort-Object) -join '|' -eq (@($first, $second, 'user variable planted' | Sort-Object) -join '|')) "$($found.Count) of 3"
    $moved = @(Changed $outside $now)
    $configs = @($outside.Keys | Where-Object { $_ -like 'client config*' })
    Check 'outside : user variables and MCP client settings unchanged' ($outside.Count -gt $configs.Count -and $configs.Count -gt 0 -and $moved.Count -eq 0) "$($outside.Count - $configs.Count) variables, $($configs.Count) client configs; changed: $($moved -join ', ')"
    # Control: a plain `git status` on the same repository is seen by both detectors.
    $savedOptionalLocks = $env:GIT_OPTIONAL_LOCKS
    try {
        $env:GIT_OPTIONAL_LOCKS = $null
        & $git -C $one status | Out-Null
    } finally { $env:GIT_OPTIONAL_LOCKS = $savedOptionalLocks }
    $moved = Changed $after (Snapshot $repos, $homes)
    Check 'control : plain git status is detected' (($moved -match '[\\]one[\\]\.git[\\]index$') -and (Test-Path $hookLog)) ($moved -join ' ')
}
catch {
    Check 'run finished without an exception' $false "$_ at line $($_.InvocationInfo.ScriptLineNumber)"
}
finally { try {
    $env:RILTRA_HOME = $null
    Get-Process riltra-desktop -ErrorAction SilentlyContinue | Where-Object { $_.Path -like "$install\*" } | Stop-Process -Force
    # The silent uninstaller gives up while a file of the package still runs.
    $null = Wait-Until { if (-not (Get-CimInstance Win32_Process | Where-Object { $_.ExecutablePath -like "$install\*" })) { $true } } 30
    $un =Join-Path $install 'uninstall.exe'
    if (Test-Path $un) { Start-Process $un -ArgumentList '/S' -Wait; $null = Wait-Until { if (-not (Test-Path $install)) { $true } } 60 }
    Check 'uninstall : program folder gone' (-not (Test-Path $install))
    $entry = Get-ChildItem HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall -ErrorAction SilentlyContinue | Where-Object { $_.GetValue('DisplayName') -eq $product }
    Check 'uninstall : HKCU uninstall entry gone' (-not $entry)
    # The silent uninstaller keeps these two; they are test data here.
    if (Test-Path $data) { Note "left by the uninstaller, removed: $data"; Remove-Item -Recurse -Force $data }
    if (Test-Path "$vendorKey\$product") {
        Note "left by the uninstaller, removed: $vendorKey\$product"
        Remove-Item -Recurse "$vendorKey\$product"
        $v = Get-Item $vendorKey
        if ($v.SubKeyCount -eq 0 -and $v.ValueCount -eq 0) { Remove-Item $vendorKey }
    }
} finally {
    # Put back even when the cleanup above failed.
    if ($ownerDataSetAside) {
        if (Test-Path $data) { Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue }
        if (-not (Test-Path $data)) { Rename-Item -LiteralPath $aside (Split-Path $data -Leaf) -ErrorAction SilentlyContinue }
        Check 'data folder set aside for the run is back' ((Test-Path $data) -and -not (Test-Path $aside)) $(if (Test-Path $aside) { "NOT restored, it is at $aside" } else { $data })
    }
    Write-Host "E2E-DONE pass=$script:pass fail=$script:fail"
    Stop-Transcript | Out-Null
} }

if ($script:fail -gt 0) { exit 1 }
