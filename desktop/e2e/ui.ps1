# SPDX-License-Identifier: Apache-2.0
# Code flow, relations, impact and Overview in a running app: keyboard only, a 1024x720
# window and 200% zoom. Dot-sourced by installed.ps1, whose helpers it uses (Check, Note,
# Wait-Until, Page-Eval, Page-Send, Shot). New-UiRepo writes the repositories it and
# knowledge.ps1 expect.

# Feed one JSON document to a `knowledge` command; a refusal stops the run.
function Write-UiNote($core, [string]$json, [string[]]$arguments) {
    $answer = $json | & $core knowledge @arguments --input -
    if ($LASTEXITCODE -ne 0) { throw "knowledge $($arguments[0]) failed with exit $LASTEXITCODE : $answer" }
}

# The hostile note's title: markup, then one unbroken run up to the 512 bytes the core allows.
function Get-HostileTitle { '<img src=x onerror=alert(1)>'.PadRight(512, 'y') }

function New-UiRepo($git, $core, $path, $riltraHome) {
    # Note text reaches the core as UTF-8, whatever the console is set to.
    $OutputEncoding = [Text.UTF8Encoding]::new($false)
    New-Item -ItemType Directory (Join-Path $path 'src') -Force | Out-Null
    Set-Content (Join-Path $path 'src\lib.rs') @'
pub fn load() -> u32 {
    let _s = "<b>bold</b> https://example.invalid/a-very-long-line-that-cannot-wrap-because-a-source-box-scrolls-sideways-inside-itself-and-never-moves-the-page-around-it-at-any-size";
    helper()
}
fn helper() -> u32 { 1 }
pub fn run_all() -> u32 { load() }
struct A; struct B;
impl A { fn new() -> A { A } }
impl B { fn new() -> B { B } }
'@
    & $git -C $path init -q
    & $git -C $path config core.autocrlf false
    & $git -C $path add -A
    & $git -C $path -c user.name=t -c user.email=t@example.invalid commit -q -m base
    $env:RILTRA_HOME = $riltraHome
    & $core init --repo $path --name code | Out-Null
    & $core index --repo code | Out-Null
    # One note bound to `load`, so the definition has a linked note to list.
    Write-UiNote $core '{"id":"ui-note","kind":"decision","title":"Load <b>stays</b> bounded","body":"b","status":"active","author":"t","evidence":[]}' 'create', '--repo', 'code'
    Write-UiNote $core '{"record_id":"ui-note","record_revision":1,"relation":"documents","author":"t","rationale":"r","provenance":"p"}' 'bind', '--repo', 'code', '--path', 'src/lib.rs', '--line', '1', '--col', '8'
    # A second revision: the binding stays on the first one, only this one has evidence.
    Write-UiNote $core '{"title":"Load <b>stays</b> bounded","body":"revised body","status":"active","author":"t","evidence":[{"path":"src/lib.rs"}]}' 'update', '--repo', 'code', '--id', 'ui-note', '--expected-revision', '1'
    # A note related to that second revision.
    Write-UiNote $core '{"id":"ui-limit","kind":"constraint","title":"Helper limit","body":"helper returns one","status":"active","author":"t","evidence":[]}' 'create', '--repo', 'code'
    Write-UiNote $core '{"relation_id":"ui-link","src_id":"ui-limit","src_revision":1,"dst_id":"ui-note","dst_revision":2,"kind":"supports","author":"t","rationale":"the helper keeps it small"}' 'link', '--repo', 'code'
    # Hostile text: markup, a script link, a right-to-left override, a control character,
    # then one unbroken run up to the 64 KiB the core allows.
    $body = "<script>alert(1)</script>`n[x](javascript:alert(1))`n$([char]0x202E)reversed`n$([char]7)`n"
    $body += 'x' * (65536 - [Text.Encoding]::UTF8.GetByteCount($body))
    $hostile = [ordered]@{ id = 'hostile'; kind = 'decision'; title = Get-HostileTitle; body = $body; status = 'active'; author = 't'; evidence = @() }
    Write-UiNote $core ($hostile | ConvertTo-Json -Compress) 'create', '--repo', 'code'

    # A second repository, indexed and never given a note.
    $plain = Join-Path (Split-Path $path) 'plain'
    New-Item -ItemType Directory (Join-Path $plain 'src') -Force | Out-Null
    Set-Content (Join-Path $plain 'src\lib.rs') 'pub fn plain() {}'
    & $git -C $plain init -q
    & $git -C $plain config core.autocrlf false
    & $git -C $plain add -A
    & $git -C $plain -c user.name=t -c user.email=t@example.invalid commit -q -m base
    & $core init --repo $plain --name plain | Out-Null
    & $core index --repo plain | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "indexing the repository without notes failed with exit $LASTEXITCODE" }
    if ($env:RILTRA_R7_MEDIUM_REPO) {
        & $core init --repo $env:RILTRA_R7_MEDIUM_REPO --name medium | Out-Null
        if ($LASTEXITCODE -ne 0) { throw 'R7 medium repo registration failed' }
        & $core index --repo medium | Set-Content -LiteralPath (Join-Path $Work 'r7-medium-index.json') -Encoding utf8NoBOM
        if ($LASTEXITCODE -ne 0) { throw 'R7 medium repo indexing failed' }
    }
    $env:RILTRA_HOME = $null
    # Optional prebuilt large-repo evidence: copy the database; never open the source for writing.
    if ($env:RILTRA_R7_SCALE_HOME) {
        $source = $env:RILTRA_R7_SCALE_HOME
        $database = Join-Path $source 'index/scale.db'
        $wal = "$database-wal"
        if ((Test-Path -LiteralPath $wal) -and (Get-Item -LiteralPath $wal).Length -ne 0) { throw 'R7 source WAL is not empty' }
        $before = (Get-FileHash -LiteralPath $database -Algorithm SHA256).Hash
        $sourceRegistry = Get-Content -LiteralPath (Join-Path $source 'registry.json') -Raw | ConvertFrom-Json
        $scale = @($sourceRegistry.repos | Where-Object name -eq 'scale')
        if ($scale.Count -ne 1) { throw 'R7 scale fixture is not registered exactly once' }
        Copy-Item -LiteralPath $database -Destination (Join-Path $riltraHome 'index/scale.db')
        $after = (Get-FileHash -LiteralPath $database -Algorithm SHA256).Hash
        $copied = (Get-FileHash -LiteralPath (Join-Path $riltraHome 'index/scale.db') -Algorithm SHA256).Hash
        if ($before -ne $after -or $before -ne $copied) { throw 'R7 scale index hash changed during copy' }
        $registryPath = Join-Path $riltraHome 'registry.json'
        $registry = Get-Content -LiteralPath $registryPath -Raw | ConvertFrom-Json
        $registry.repos = @($registry.repos) + @($scale[0])
        $registry | ConvertTo-Json -Depth 20 -Compress | Set-Content -LiteralPath $registryPath -Encoding utf8NoBOM
    }
}

Add-Type -Namespace W -Name V -MemberDefinition @'
[DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
[DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr w, IntPtr after, int x, int y, int cx, int cy, uint flags);
[DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr w);
[DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
[DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr w);
[DllImport("user32.dll")] public static extern void keybd_event(byte key, byte scan, uint flags, IntPtr extra);
[DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
[DllImport("user32.dll")] public static extern void mouse_event(uint flags, int dx, int dy, uint data, IntPtr extra);
[DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr w, out RECT r);
public struct RECT { public int Left, Top, Right, Bottom; }
'@
$null = [W.V]::SetProcessDPIAware()

$keys = @{ Enter = 13; Tab = 9; Space = 32; Home = 36; End = 35; ArrowDown = 40; ArrowUp = 38; ArrowLeft = 37; ArrowRight = 39; Escape = 27 }
function Key($name, [int]$modifiers = 0) {
    $letter = $name.Length -eq 1 -and $name -match '^[a-zA-Z0-9]$'
    $vk = if ($letter) { [int][char]$name.ToUpperInvariant() } else { $keys[$name] }
    $code = if ($letter -and $name -match '[a-zA-Z]') { 'Key' + $name.ToUpperInvariant() } elseif ($letter) { 'Digit' + $name } else { $name }
    $e = @{ key = $(if ($name -eq 'Space') { ' ' } else { $name }); code = $code; windowsVirtualKeyCode = $vk; modifiers = $modifiers }
    $down = $e.Clone(); $down.type = 'keyDown'
    if ($name -eq 'Enter') { $down.text = "`r" } elseif ($name -eq 'Space') { $down.text = ' ' } elseif ($letter -and $modifiers -eq 0) { $down.text = $name }
    $null = Page-Send 'Input.dispatchKeyEvent' $down
    $e.type = 'keyUp'
    $null = Page-Send 'Input.dispatchKeyEvent' $e
    Start-Sleep -Milliseconds 80
}
function Focused { Page-Eval "(() => { const e = document.activeElement; return e.id || e.dataset.area || (e.innerText || '').split('\n')[0] })()" }
# Press Tab until the focused element matches; every stop must show a focus outline.
# The tree adds many stops, hence the limit.
function Tab-To([string]$test, [int]$limit = 200) {
    for ($i = 0; $i -lt $limit; $i++) {
        if (Page-Eval "(() => { const e = document.activeElement; return !!($test) })()") { return $true }
        Key 'Tab'
        $bad = Page-Eval "(() => { const e = document.activeElement; return e !== document.body && getComputedStyle(e).outlineStyle === 'none' ? [e.id, 'focus=' + e.matches(':focus'), 'visible=' + e.matches(':focus-visible'), 'window=' + document.hasFocus()].join(' ') : '' })()"
        if ($bad) { $script:noOutline += @($bad) }
    }
    return $false
}
function Has($js, $seconds = 15) { [bool](Wait-Until { if (Page-Eval "!!($js)") { $true } } $seconds) }
function Shown($selector) { "(() => { const e = document.querySelector('$selector'); return e && e.getClientRects().length > 0 })()" }
# The tree starts closed below 760 px.
function Show-Tree {
    if (-not (Page-Eval "!!document.getElementById('tree')")) { if (Tab-To "e.id === 'show-left'") { Key 'Enter' } }
    $null = Has "document.getElementById('tree')"
}
function Open-Row($id) {
    Show-Tree
    if (Tab-To "e.id === '$id'") { Key 'Enter' }
}
# The right panel starts closed below 1200 px and closes again on every move.
function Show-Panel {
    $null = Has "document.getElementById('toggle-details') && !document.getElementById('toggle-details').disabled"
    if ((Page-Eval "document.getElementById('toggle-details')?.getAttribute('aria-pressed')") -ne 'true') { if (Tab-To "e.id === 'toggle-details'") { Key 'Enter' } }
    $null = Has (Shown '.side')
}
# Overview opens as a graph: a step that reads the list chooses it first, by keyboard.
function Choose-List {
    $null = Has "document.getElementById('view-list')"
    if ((Page-Eval "document.getElementById('view-list')?.getAttribute('aria-pressed')") -ne 'true') { if (Tab-To "e.id === 'view-list'") { Key 'Enter' } }
}
# The panel's Connections or Details tab; the choice is kept from one page to the next.
function Side-Tab($name) {
    $null = Has "document.getElementById('side-$name')"
    Show-Panel
    if ((Page-Eval "document.getElementById('side-$name')?.getAttribute('aria-pressed')") -ne 'true') { if (Tab-To "e.id === 'side-$name'") { Key 'Enter' } }
}
# One search from the dialog, by the keyboard alone: Ctrl+L, the kind (Shift+Tab, Home,
# arrows), the text, Enter. $modifiers 2 is Ctrl+Enter, a new tab. The dialog keeps the
# kind of the last search, so it is chosen every time.
function Search-Dialog([string]$text, [string]$kind = 'name', [int]$modifiers = 0) {
    Key 'l' 2
    $null = Has "document.activeElement?.id === 'palette-text'"
    Key 'Tab' 8
    Key 'Home'
    for ($i = 0; $i -lt 2 -and (Page-Eval "document.getElementById('palette-kind').value") -ne $kind; $i++) { Key 'ArrowDown' }
    Key 'Tab'
    $null = Page-Send 'Input.insertText' @{ text = $text }
    Key 'Enter' $modifiers
}
# A mouse click with Ctrl on the middle of an element: the page sees a trusted event.
function Ctrl-Click($selector) {
    $p = Page-Eval "(() => { const e = document.querySelector('$selector'); e?.scrollIntoView({ block: 'nearest' }); const r = e?.getBoundingClientRect(); return r ? [r.x + r.width / 2, r.y + r.height / 2].join(' ') : '' })()"
    if (-not $p) { return }
    $x, $y = "$p".Split(' ') | ForEach-Object { [double]$_ }
    foreach ($type in 'mousePressed', 'mouseReleased') { $null = Page-Send 'Input.dispatchMouseEvent' @{ type = $type; x = $x; y = $y; button = 'left'; clickCount = 1; modifiers = 2 } }
}
function No-SideScroll($where) {
    $w = Page-Eval '[document.documentElement.scrollWidth, document.documentElement.clientWidth].join(" ")'
    $a, $b = "$w".Split(' ')
    Check "$where : the page does not scroll sideways" ([int]$a -le [int]$b) "$a / $b"
}
function Size-Text { Page-Eval '`${innerWidth}x${innerHeight} dpr ${devicePixelRatio}`' }

# Real input: zoom hotkeys are handled by the webview itself, not by the page. A click on
# the blank bottom-left padding gives the webview the keyboard the way a user would.
function Focus-App($app) {
    $w = $app.MainWindowHandle
    $null = [W.V]::SetWindowPos($w, [IntPtr](-1), 0, 0, 0, 0, 3)      # topmost, so the click lands
    $r = New-Object W.V+RECT
    $null = [W.V]::GetWindowRect($w, [ref]$r)
    $null = [W.V]::SetCursorPos($r.Left + 14, $r.Bottom - 14)
    [W.V]::mouse_event(2, 0, 0, 0, [IntPtr]::Zero)
    [W.V]::mouse_event(4, 0, 0, 0, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 300
    $null = [W.V]::SetWindowPos($w, [IntPtr](-2), 0, 0, 0, 0, 3)
    [W.V]::GetForegroundWindow() -eq $w
}
function Press-Zoom($app, [byte]$vk) {
    if ([W.V]::GetForegroundWindow() -ne $app.MainWindowHandle -and -not (Focus-App $app)) { return $false }
    [W.V]::keybd_event(0x11, 0, 0, [IntPtr]::Zero)
    [W.V]::keybd_event($vk, 0, 0, [IntPtr]::Zero)
    [W.V]::keybd_event($vk, 0, 2, [IntPtr]::Zero)
    [W.V]::keybd_event(0x11, 0, 2, [IntPtr]::Zero)
    Start-Sleep -Milliseconds 300
    return $true
}

# Press the focused Copy button and read the real clipboard, then put its text back. A
# clipboard holding something other than text is left alone and the check is skipped.
function Check-Copy($name, $expected) {
    Add-Type -AssemblyName System.Windows.Forms
    $held = [System.Windows.Forms.Clipboard]::GetDataObject()
    if ($held -and $held.GetFormats().Count -gt 0 -and -not [System.Windows.Forms.Clipboard]::ContainsText()) {
        Note "$name : skipped, the clipboard holds something that is not text"
        return
    }
    $old = Get-Clipboard -Raw
    Set-Clipboard -Value 'before-copy'
    Key 'Enter'
    $got = Wait-Until { $c = Get-Clipboard -Raw; if ($c -ne 'before-copy') { $c } } 5
    Check $name ($got -ceq $expected) "$got"
    if ($null -ne $old) { Set-Clipboard -Value $old } else { Set-Clipboard -Value '' }
    # The caller may run what comes back: only the expected text, never whatever is there.
    if ($got -ceq $expected) { $got }
}

# The whole flow with the keyboard. $label names the window size in the check lines; $narrow
# is a page under 1200 px, where the right panel covers the page and starts closed.
function Test-Flow($label, [bool]$narrow) {
    Check "$label : the page is $(if ($narrow) { 'under' } else { 'at least' }) 1200 px wide" (([int](Page-Eval 'innerWidth') -lt 1200) -eq $narrow) (Size-Text)
    Key 'l' 2
    Check "$label : Ctrl+L opens the search dialog on its box" (Has "document.activeElement?.id === 'palette-text'") (Focused)
    Search-Dialog 'load' 'name'
    Check "$label : Enter searches by name" (Has "document.getElementById('result-0') && /for .load. \(name\)/.test(document.getElementById('search-state').innerText)")
    Check "$label : Tab reaches the first result" (Tab-To "e.id === 'result-0'") (Focused)
    Key 'Tab'
    Check "$label : the row has its own Copy anchor" ((Focused) -eq 'copy-0') (Focused)
    if ($label -eq 'wide') { $null = Check-Copy "$label : a name result copies path:line:col" 'src/lib.rs:1:1' }
    Key 'Tab' 8
    Key 'Enter'
    Check "$label : opening moves focus to the definition" (Has "document.activeElement.id === 'detail-title'") (Focused)
    if ($narrow) {
        Check "$label : panel closed, freshness, impact state and relation limits show in the middle" (Has "(() => { const on = e => !!e?.checkVisibility(); const line = document.getElementById('impact-line'); const rest = [...document.querySelectorAll('.definition .when-closed')]; return !on(document.getElementById('inspector')) && on(document.getElementById('detail-freshness')) && on(line) && line.innerText === 'Impact: not requested' && rest.length === 2 && rest.every(on) })()")
    }
    Show-Panel
    Check "$label : Tab reaches Connections" (Tab-To "e.id === 'tab-relations'") (Focused)
    Key 'Enter'
    Check "$label : relationships show in the panel" (Has "document.querySelector('#callees .edge button')?.checkVisibility() && document.querySelector('#callers .edge')")
    $rel = (Text 'callers') + "`n" + (Text 'callees')
    Check "$label : backend labels as sent" ($rel -match 'POTENTIAL_CALL' -and $rel -match 'Unverified' -and $rel -match 'src/lib\.rs bytes \d+.\d+ calls load' -and $rel -match 'helper')
    Check "$label : caller and callee coverage are shown" (Has "['callers','callees'].every(id => /coverage:\s*\d+ of (?:at least )?\d+/.test(document.getElementById(id).innerText))")
    No-SideScroll "$label relations"
    Check "$label : the definition replaces the results" ((Page-Eval (Shown '#detail-title')) -and -not (Page-Eval (Shown '#results')))
    Check "$label : Tab reaches Impact" (Tab-To "e.id === 'tab-impact'") (Focused)
    Key 'Space'
    Check "$label : impact verdict is UNKNOWN, partial" (Has "document.getElementById('verdict')?.innerText === 'UNKNOWN' && /partial/.test(document.getElementById('impact').innerText)")
    Check "$label : the impact line in the middle reports it" (Has "/^Impact: UNKNOWN · partial/.test(document.getElementById('impact-line').innerText)") (Text 'impact-line')
    Check "$label : impact coverage is shown" (Has "/coverage\s+\d+ of (?:at least )?\d+/.test(document.getElementById('impact').innerText)")
    Check "$label : name-match paths hidden until asked" (Has "document.getElementById('show-candidates') && !/calls load/.test(document.querySelector('#impact ul').innerText)")
    Check "$label : Tab reaches the candidates box" (Tab-To "e.id === 'show-candidates'") (Focused)
    Key 'Space'
    Check "$label : asked, the name-match paths show" (Has "/calls load/.test(document.querySelector('#impact ul').innerText)")
    No-SideScroll "$label impact"
    Check "$label : Tab reaches Details" (Tab-To "e.id === 'tab-source'") (Focused)
    Key 'Enter'
    Check "$label : the checked source is in the middle, its evidence in Details" (Has "/helper\(\)/.test(document.getElementById('source')?.innerText ?? '') && /index-digest-match/.test(document.getElementById('inspector')?.innerText ?? '')")
    Check "$label : source markup stays text, no link" (Has "/<b>bold<\/b>/.test(document.getElementById('source').innerText) && !document.querySelector('#source b, #source a')")
    $null = Tab-To "e.id === 'tab-relations'"
    Key 'Enter'
    $null = Has "document.getElementById('notes')"
    $notes = Text 'notes'
    Check "$label : the linked note is listed as sent" ($notes -match 'Load <b>stays</b> bounded' -and $notes -match 'decision' -and $notes -match 'active' -and $notes -match 'revision 1' -and $notes -match 'documents' -and $notes -match 'binding fresh' -and $notes -match 'Unverified') ($notes -replace '\s+', ' ')
    Check "$label : the note title stays text" (-not (Page-Eval "!!document.querySelector('#notes b')"))
    Check "$label : Tab reaches the source box" (Tab-To "e.id === 'source'") (Focused)
    Check "$label : the long line scrolls inside the source box" (Has "document.getElementById('source').scrollWidth > document.getElementById('source').clientWidth")
    No-SideScroll "$label source"
    Shot "ui-$label-source"
    # Left on Details: the next definition must open there.
    $null = Tab-To "e.id === 'tab-source'"
    Key 'Enter'
    Check "$label : Tab reaches Back" (Tab-To "e.id === 'history-back'") (Focused)
    Key 'Enter'
    Check "$label owner task 2 : Back returns from the definition to the results" (Has "document.getElementById('result-0')?.checkVisibility() && document.activeElement.id === 'results-title'") (Focused)

    # Words: two definitions of one name in one file, so the backend offers candidates.
    Search-Dialog 'new' 'words'
    Check "$label : the mode is chosen with the arrow keys" ((Page-Eval "document.getElementById('palette-kind').value") -eq 'words')
    Check "$label : words search lists both definitions" (Has "/\(words\)/.test(document.getElementById('search-state')?.innerText) && document.getElementById('result-1')")
    $null = Tab-To "e.id === 'result-0'"
    if ($label -eq 'wide') {
        Key 'Tab'
        $null = Check-Copy "$label : a words result copies path:line" 'src/lib.rs:8'
        Key 'Tab' 8
    }
    Key 'Enter'
    Check "$label : ambiguous shows candidates, none chosen" (Has "document.querySelectorAll('#candidates .row').length === 2 && /ambiguous/.test(document.getElementById('detail-state').innerText) && !document.getElementById('source') && !document.getElementById('callers')")
    Shot "ui-$label-candidates"
    No-SideScroll "$label candidates"
    $null = Tab-To "e.closest('#candidates')"
    Key 'Enter'
    Check "$label : a candidate opens its definition" (Has "/src\/lib\.rs:8:/.test(document.getElementById('detail-title').innerText)") (Text 'detail-title')
    Check "$label : the next definition opens on the tab chosen last" (Has "document.getElementById('tab-source')?.getAttribute('aria-pressed') === 'true'")
    Show-Panel
    $null = Tab-To "e.id === 'tab-source'"
    Key 'Enter'
    Check "$label history : Details is active" (Has "document.getElementById('tab-source')?.getAttribute('aria-pressed') === 'true'")
    Open-Row 'nav-overview'
    Check "$label history : overview is open" (Has "document.getElementById('nav-overview')?.getAttribute('aria-current') === 'page'")
    Key 'ArrowLeft' 1
    Check "$label history : Alt+Left restores the definition and tab" (Has "document.getElementById('tab-source')?.getAttribute('aria-pressed') === 'true' && document.getElementById('detail-title')?.getClientRects().length > 0")
    Key 'ArrowRight' 1
    Check "$label history : Alt+Right restores Overview" (Has "document.getElementById('nav-overview')?.getAttribute('aria-current') === 'page'")
    Key 'ArrowLeft' 1
    Check "$label history : focus returns to the visible definition" (Has "document.activeElement.id === 'detail-title' && document.activeElement.getClientRects().length > 0") (Focused)
}

function Test-Overview($label) {
    Open-Row 'nav-overview'
    Choose-List
    Check "$label overview : opened with the keyboard" (Has "document.querySelector('.areas .row')")
    $null = Tab-To "e.matches('.areas .row')"
    $area = Focused
    Key 'Enter'
    Check "$label overview : focus moves to the chosen area" (Has "document.activeElement.id === 'area-title'") (Focused)
    No-SideScroll "$label overview"
    Shot "ui-$label-overview"
    $null = Tab-To "e.id === 'history-back'"
    Key 'Enter'
    Check "$label overview : Back returns to the area list" (Has "document.querySelector('.areas .row') && !document.getElementById('area-view')") "$area / $(Focused)"
    Check "$label overview : Back focuses the list heading" (Has "document.activeElement.id === 'areas-title'" 5) (Focused)
}

# Owner task 4 and the project switch: several things open at once, then another project.
function Test-Tabs {
    $at = 'tabs'
    $count = "document.querySelectorAll('.tabstrip [role=tab]').length"
    Select-Repo 'code'
    Choose-List
    Search-Dialog 'load' 'name' 2
    Check "$at owner task 4 : Ctrl+Enter in the search dialog answers in a new tab" (Has "$count === 2 && document.getElementById('result-0')") (Page-Eval $count)
    Check "$at : Tab reaches the first result" (Tab-To "e.id === 'result-0'") (Focused)
    Key 'Enter' 2
    Check "$at owner task 4 : Ctrl+Enter on a row opens the definition in a new tab" (Has "$count === 3 && /src\/lib\.rs:1:/.test(document.getElementById('detail-title')?.innerText ?? '')") (Page-Eval $count)
    Show-Tree
    Ctrl-Click '#nav-vault'
    Check "$at owner task 4 : Ctrl+click on Notes opens them in a new tab beside the code" (Has "$count === 4 && document.querySelector('.tabstrip [aria-selected=true]').title.startsWith('Notes')") (Page-Eval $count)
    $null = Tab-To "e.id === 'wtab-0'"
    Key 'Enter'
    Check "$at : the first tab kept its place" (Has "document.getElementById('wtab-0')?.getAttribute('aria-selected') === 'true' && document.querySelector('.areas .row') && !document.getElementById('detail-title')")
    $null = Tab-To "e.id === 'wtab-1'"
    Key 'Enter'
    Check "$at : the search stays in its own tab" (Has "document.getElementById('wtab-1')?.getAttribute('aria-selected') === 'true' && document.getElementById('result-0') && !document.getElementById('detail-title')")
    Select-Repo 'plain'
    Check "$at : another project is announced" (Wait-Text 'notice' '^Project changed to plain\. Open tabs and earlier places of code were reset\.$') (Text 'notice')
    Check "$at : the Notes tab stays, the old project's places are gone" (Has "$count === 4 && document.getElementById('wtab-3').title.startsWith('Notes') && document.getElementById('wtab-2').title === 'Code' && document.getElementById('wtab-1').title === 'Overview' && document.getElementById('history-back').disabled") (Page-Eval "[...document.querySelectorAll('.tabstrip [role=tab]')].map(t => t.title).join(' | ')")
    foreach ($i in 1..6) { if ((Page-Eval $count) -gt 1) { Key 'w' 2; Start-Sleep -Milliseconds 300 } }
    Check "$at : Ctrl+W closes the extra tabs" ((Page-Eval $count) -eq 1) (Page-Eval $count)
    Select-Repo 'code'
}

# Compare the installed UI to the one report produced by the installed core, before
# exercising each area and the candidate control with keyboard events.
function Test-R4Report {
    $report = Get-Content (Join-Path $Work 'r4/map.json') -Raw | ConvertFrom-Json
    $json = $report | ConvertTo-Json -Depth 40 -Compress
    Check 'R4 fixture : core report contains entry points, hubs, proven links, candidates and omissions' (
        @($report.areas | Where-Object { $_.entry_points.Count -gt 0 }).Count -gt 0 -and
        @($report.areas | Where-Object { $_.hubs.Count -gt 0 }).Count -gt 0 -and
        @($report.links).Count -gt 0 -and @($report.candidate_links).Count -gt 0 -and @($report.omissions).Count -gt 0
    ) (Join-Path $Work 'r4/map.json')
    # Repository setup is separate from the keyboard-only area interaction.
    Select-Repo 'semantic'
    Open-Row 'nav-overview'
    Check 'R4 : Overview of another project opens on the graph' (Has "document.getElementById('view-graph')?.getAttribute('aria-pressed') === 'true' && document.querySelector('#graph [data-area]')")
    Choose-List
    Check 'R4 : report loaded' (Has "document.querySelectorAll('.areas .row').length === $($report.areas.Count)")
    $rows = Page-Eval "(() => { const r = $json; const rows = [...document.querySelectorAll('.areas .row')]; return rows.length === r.areas.length && r.areas.every((a,i) => { const t = rows[i].innerText.replace(/\s+/g,' ').trim(); return rows[i].dataset.area === a.area && t === a.area + ' ' + a.files + ' files · ' + a.definitions + ' definitions · proven in ' + a.proven_in + ' / out ' + a.proven_out + ' · unresolved ' + a.unresolved_calls; }); })()"
    Check 'R4 : every area and its counts match the core report' $rows
    Check 'R4 : panel closed, the omissions count shows in the middle' (Has "(() => { const p = document.querySelector('.areas .when-closed'); return !!p?.checkVisibility() && p.innerText.startsWith('omissions: $(@($report.omissions).Count)') && !document.querySelector('.overview .side').checkVisibility() })()")
    Show-Panel
    $omissions = Page-Eval "(() => { const r = $json; const h = [...document.querySelectorAll('.overview aside h3')].find(e => e.innerText === 'Omissions'); const rows = h ? [...h.nextElementSibling.children].map(e => e.innerText) : []; return !!h?.checkVisibility() && rows.length === r.omissions.length && r.omissions.every((o,i) => rows[i] === o.section + ': ' + o.reason + ', ' + (o.omitted_count === null ? 'Omitted count unavailable' : o.omitted_count)); })()"
    Check 'R4 : every omission and its count match the core report' $omissions
    foreach ($a in $report.areas) {
        $name = $a.area | ConvertTo-Json -Compress
        Check "R4 $($a.area) : area reachable by Tab" (Tab-To "e.dataset.area === $name") (Focused)
        Check "R4 $($a.area) : area focus visible" (Page-Eval "getComputedStyle(document.activeElement).outlineStyle !== 'none' && document.activeElement.getClientRects().length > 0")
        Key 'Enter'
        Check "R4 $($a.area) : selection moves focus" (Has "document.activeElement.id === 'area-title' && document.activeElement.innerText === $name") (Focused)
        Check "R4 $($a.area) : selected title focus visible" (Page-Eval "getComputedStyle(document.activeElement).outlineStyle !== 'none' && document.activeElement.getClientRects().length > 0")
        # The middle: entry points and hubs, a button only where the core gives a place to open.
        $middle = Page-Eval "(() => { const r = $json; const a = r.areas.find(x => x.area === $name); const items = title => { const h = [...document.querySelectorAll('#area-view h4')].find(e => e.innerText === title); const out = []; for (let e = h?.nextElementSibling; e && e.tagName !== 'H4'; e = e.nextElementSibling) out.push([e.tagName, e.innerText.replace(/\s+/g,' ').trim()]); return out; }; const can = x => (x.line !== null && x.col !== null) || x.name !== null; const want = (rows, text) => rows.length ? rows.map(x => [can(x) ? 'BUTTON' : 'DIV', text(x)]) : [['P', 'None reported.']]; const entries = want(a.entry_points, e => ((e.name ?? '') + ' ' + e.path + (e.line === null ? '' : ':' + e.line) + ' ' + e.basis).trim()); const hubs = want(a.hubs, h => ((h.name ?? '') + ' ' + h.path + ':' + h.line + ' ' + h.kind + ', inbound_proven ' + h.inbound_proven).trim()); return JSON.stringify(items('Entry points')) === JSON.stringify(entries) && JSON.stringify(items('Hubs')) === JSON.stringify(hubs); })()"
        Side-Tab 'connections'
        $relations = Page-Eval "(() => { const r = $json; const side = document.querySelector('.overview .side'); const h = [...side.querySelectorAll('h4')].find(e => e.innerText === 'Proven relations'); const out = []; for (let e = h?.nextElementSibling; e && e.tagName !== 'H4'; e = e.nextElementSibling) if (e.tagName === 'P') out.push(e.innerText.replace(/\s+/g,' ').trim()); const links = r.links.filter(l => l.from === $name || l.to === $name).map(l => l.from + ' → ' + l.to + ' ' + l.kind + ' × ' + l.count); return side.checkVisibility() && JSON.stringify(out) === JSON.stringify(links.length ? links : ['No proven links for this area in this report.']); })()"
        Side-Tab 'details'
        $counts = Page-Eval "(() => { const r = $json; const side = document.querySelector('.overview .side'); const t = side.innerText.replace(/\s+/g,' '); return side.checkVisibility() && t.includes('edges read / total ' + r.completeness.edges_read + ' / ' + r.completeness.edges_total) && t.includes('proven_total ' + r.completeness.proven_total) && t.includes('proven_complete ' + r.completeness.proven_complete); })()"
        Check "R4 $($a.area) : entries, hubs, relations and report counts match core" ($middle -and $relations -and $counts) "middle=$middle relations=$relations counts=$counts"
        Key 'ArrowLeft' 1
        Check "R4 $($a.area) : Back returns to the area list" (Has "document.querySelector('.areas .row') && !document.getElementById('area-view')") (Focused)
    }
    # gamma has a real name-match candidate in the same report.
    $candidate = @($report.candidate_links)[0]
    $from = $candidate.from | ConvertTo-Json -Compress
    $null = Tab-To "e.dataset.area === $from"
    Key 'Enter'
    $null = Has "document.activeElement.id === 'area-title' && document.activeElement.innerText === $from"
    Side-Tab 'connections'
    Check 'R4 : candidates hidden by default' (Page-Eval "(() => { const s = document.querySelector('.overview .side'); const c = s.querySelector('input[type=checkbox]'); return s.checkVisibility() && !!c && !c.checked && !s.innerText.includes('name_matches'); })()")
    Check 'R4 : candidate control reachable by Tab' (Tab-To "e.matches('.overview .side input[type=checkbox]')") (Focused)
    Check 'R4 : candidate focus visible' (Page-Eval "getComputedStyle(document.activeElement).outlineStyle !== 'none' && document.activeElement.getClientRects().length > 0")
    Shot 'ui-r4-candidate-focus'
    Key 'Space'
    Check 'R4 : candidates match report after Space' (Page-Eval "(() => { const r = $json; const name = $from; const t = document.querySelector('.overview .side').innerText.replace(/\s+/g,' '); return r.candidate_links.filter(l => l.from === name || l.to === name).every(l => t.includes(l.from + ' → ' + l.to) && t.includes(l.basis + ', name_matches ' + l.name_matches)); })()")
    Key 'Space'
    Check 'R4 : Space hides candidates again' (Page-Eval "!document.querySelector('.overview .side input[type=checkbox]').checked && !document.querySelector('.overview .side').innerText.includes('name_matches')")
    # The same way back in a narrow window.
    $dpi = [W.V]::GetDpiForWindow($app.MainWindowHandle) / 96
    $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int](700 * $dpi), [int](720 * $dpi), 4)
    Start-Sleep -Milliseconds 500
    Check 'R4 : Back reachable by keyboard' (Tab-To "e.id === 'history-back'") (Focused)
    Key 'Enter'
    Check 'R4 : Back returns to the area list in a narrow window' (Has "document.querySelector('.areas .row') && !document.getElementById('area-view')") (Focused)
    Check 'R4 : Back focuses the list heading in a narrow window' (Has "document.activeElement.id === 'areas-title'" 5) (Focused)
    $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int](1024 * $dpi), [int](720 * $dpi), 4)
    Start-Sleep -Milliseconds 500

    # What the toggle of the panel says on another screen: the graph must leave it so.
    $toggle = "document.getElementById('toggle-details').getAttribute('aria-pressed')"
    Open-Row 'nav-changes'
    $null = Has "document.getElementById('nav-changes')?.getAttribute('aria-current') === 'page' && document.getElementById('toggle-details')"
    $elsewhere = Page-Eval $toggle
    Open-Row 'nav-overview'
    $null = Has "document.querySelector('.areas .row')"

    # The same report as a graph: one dot an area, one proven line a related pair.
    Page-Eval "window.__csp = []; addEventListener('securitypolicyviolation', e => __csp.push(e.violatedDirective)); true" | Out-Null
    Check 'R4 graph : Graph reachable by Tab' (Tab-To "e.id === 'view-graph'") (Focused)
    Key 'Enter'
    Check 'R4 graph : one dot for every area of the report' (Has "document.querySelectorAll('#graph [data-area]').length === $($report.areas.Count)")
    # installed.ps1 switched Animation off at the first start.
    Check 'R4 graph : nothing moves with animation off' (Page-Eval "(async () => { const at = () => [...document.querySelectorAll('#graph .node')].map(n => n.getAttribute('transform')).join(); const before = at(); await new Promise(r => setTimeout(r, 1000)); return before === at() && document.getAnimations().length === 0; })()")
    $lines = "(() => { const r = $json; const areas = new Set(r.areas.map(a => a.area)); const listed = l => areas.has(l.from) && areas.has(l.to); const pair = l => [l.from, l.to].sort().join('\n'); const proven = new Set(r.links.filter(listed).map(pair)); const guess = new Set(r.candidate_links.filter(listed).map(pair).filter(p => !proven.has(p))); const drawn = c => [...document.querySelectorAll('#graph line')].filter(l => l.dataset.candidate === c).map(l => l.dataset.a + '\n' + l.dataset.b).sort().join('|'); const same = set => [...set].sort().join('|'); return { proven: drawn('false') === same(proven), none: drawn('true') === '', guess: drawn('true') === same(guess) }; })()"
    Check 'R4 graph : proven lines are the report pairs, candidates hidden' (Page-Eval "(() => { const x = $lines; return x.proven && x.none; })()")
    Check 'R4 graph : Filter reachable by Tab' (Tab-To "e.id === 'graph-filter'") (Focused)
    Key 'Enter'
    Check 'R4 graph : candidate control reachable by Tab' (Tab-To "e.id === 'graph-candidates'") (Focused)
    Key 'Space'
    Check 'R4 graph : candidate lines after Space' (Has "(() => { const x = $lines; return x.proven && x.guess; })()")
    Key 'Space'
    Check 'R4 graph : Space hides the candidate lines again' (Has "(() => { const x = $lines; return x.proven && x.none; })()")
    Key 'Escape'
    Check 'R4 graph : Escape closes the filter and returns to its button' (Has "!document.getElementById('graph-filter-pop') && document.activeElement.id === 'graph-filter'") (Focused)
    $dot = @($report.areas)[0].area | ConvertTo-Json -Compress
    Check 'R4 graph : a dot reachable by Tab' (Tab-To "e.matches('#graph [data-area]') && e.dataset.area === $dot") (Focused)
    R7-Focus 'R4 graph dot'
    Shot 'ui-r4-graph'
    Key 'Space'
    Check 'R4 graph : Space picks the dot and stays on the graph' (Has "document.getElementById('picked-title')?.textContent === $dot && document.activeElement.dataset.area === $dot && !document.getElementById('area-view')") (Focused)
    Check 'R4 graph : the card of the picked dot shows' (Has (Shown '#graph-card'))
    Key 'Tab'
    Check 'R4 graph : Tab moves into the card' (Has "document.activeElement.id === 'graph-open'") (Focused)
    R7-Focus 'R4 graph card'
    Key 'Escape'
    Check 'R4 graph : Escape closes the card and returns to the dot' (Has "document.activeElement.dataset.area === $dot && !document.getElementById('graph-card')") (Focused)
    Key 'Space'
    Key 'Tab'
    Key 'Tab'
    Check 'R4 graph : Details reachable in the card' (Has "document.activeElement.id === 'graph-details'") (Focused)
    Key 'Enter'
    Check 'R4 graph : Details shows the panel' (Has (Shown '.overview .side'))
    Check 'R4 graph : Close panel reachable by Tab' (Tab-To "e.id === 'side-close'") (Focused)
    Key 'Enter'
    Check 'R4 graph : Close panel hides it again' (Has "!document.querySelector('.overview .side').checkVisibility()")
    Check 'R4 graph : the dot reachable again' (Tab-To "e.dataset.area === $dot") (Focused)
    Key 'Enter'
    Check 'R4 graph : Enter opens the area' (Has "document.activeElement.id === 'area-title' && document.activeElement.innerText === $dot") (Focused)
    Key 'ArrowLeft' 1
    Check 'R4 graph : Back returns to the graph' (Has "document.querySelector('#graph [data-area]') && document.activeElement.id === 'areas-title'") (Focused)
    Check 'R4 graph : nothing blocked by the content security policy' (Page-Eval "__csp.length === 0") (Page-Eval "__csp.join(' ')")
    Check 'R4 graph : List reachable by Tab' (Tab-To "e.id === 'view-list'") (Focused)
    Key 'Enter'
    Check 'R4 graph : List shows every area again' (Has "document.querySelectorAll('.areas .row').length === $($report.areas.Count)")
    Open-Row 'nav-changes'
    Check 'R4 graph : the panel on Changes is as it was' (Has "document.getElementById('nav-changes')?.getAttribute('aria-current') === 'page' && $toggle === '$elsewhere'") "was $elsewhere"
    Open-Row 'nav-overview'
    Check 'R4 graph : back on the list' (Has "document.querySelector('.areas .row')")
}

# The R7 checks below use only key events to select and operate controls. Page-Eval
# observes state and focus; it never sets a value, clicks a control, or submits a form.
function R7-Focus([string]$label) {
    $visible = Page-Eval "(() => { const e = document.activeElement, s = getComputedStyle(e); return e !== document.body && e.matches(':focus-visible') && e.getClientRects().length > 0 && s.outlineStyle !== 'none' && parseFloat(s.outlineWidth) > 0 })()"
    Check "$label : keyboard focus visible" $visible (Focused)
}
function R7-Repo([string]$name, [string]$label) {
    Show-Tree
    Check "$label : project row reachable" (Tab-To "e.matches('#tree .v-project') && e.querySelector('bdi').textContent === '$name'") (Focused)
    R7-Focus "$label project"
    if ((Page-Eval "document.activeElement.getAttribute('aria-expanded')") -ne 'true') { Key 'Enter' }
    # The row under an unfolded project is its Overview.
    Key 'Tab'
    Key 'Enter'
    Check "$label : project selected by keys" (Has "$ActiveJs === '$name'") (Focused)
}
function R7-Text([string]$text) { foreach ($ch in $text.ToCharArray()) { Key "$ch" } }
function Test-R7Flow([string]$label) {
    Page-Eval "window.__r7keys=[]; if(window.__r7keyListener) window.removeEventListener('keydown',window.__r7keyListener,true); window.__r7keyListener=e=>window.__r7keys.push({key:e.key,trusted:e.isTrusted}); window.addEventListener('keydown',window.__r7keyListener,true); true" | Out-Null
    R7-Repo 'plain' "$label first repo"
    R7-Repo 'code' "$label target repo"
    Check "$label : code repository becomes ready" (Has "$ActiveJs === 'code' && /Index: fresh/.test($IndexJs)" 40)
    Key 'k' 2
    Check "$label : Ctrl+K opens the search dialog" (Has "document.activeElement?.id === 'palette-text'") (Focused)
    Key 'Tab' 8
    Check "$label : search mode reachable" ((Focused) -eq 'palette-kind') (Focused)
    R7-Focus "$label mode"
    Key 'End'
    Check "$label : Words selected by key" ((Page-Eval "document.getElementById('palette-kind').value") -eq 'words')
    Key 'Home'
    Key 'ArrowDown'
    Check "$label : Name selected by key" ((Page-Eval "document.getElementById('palette-kind').value") -eq 'name')
    Key 'Tab'
    Check "$label : search has focus" ((Focused) -eq 'palette-text') (Focused)
    R7-Focus "$label query"
    R7-Text 'load'
    Key 'Enter'
    Check "$label : search returns load" (Has "document.getElementById('result-0') && /for .load. \(name\)/.test(document.getElementById('search-state').innerText)" 40)
    Check "$label : result reachable" (Tab-To "e.id === 'result-0'") (Focused)
    R7-Focus "$label result"
    Key 'Enter'
    Check "$label : detail opens and takes focus" (Has "document.activeElement.id === 'detail-title' && document.getElementById('inspector')" 40) (Focused)
    R7-Focus "$label detail"
    Show-Panel
    # Only the first definition of this app has no tab chosen before it.
    if ($label -eq 'r7-wide') { Check "$label : the first definition's panel opens on Connections" (Has "document.getElementById('tab-relations')?.getAttribute('aria-pressed') === 'true'") }
    Check "$label : impact reachable" (Tab-To "e.id === 'tab-impact'") (Focused)
    R7-Focus "$label impact control"
    Key 'Enter'
    Check "$label : impact shown" (Has "document.getElementById('tab-impact')?.getAttribute('aria-pressed') === 'true' && document.getElementById('verdict')?.checkVisibility() && /partial/.test(document.getElementById('impact').innerText)" 40)
    Check "$label : source reachable" (Tab-To "e.id === 'tab-source'") (Focused)
    R7-Focus "$label source control"
    Key 'Enter'
    Check "$label : source and evidence shown" (Has "document.getElementById('source') && document.getElementById('copy-anchor')?.checkVisibility()" 40)
    Check "$label : copy anchor reachable" (Tab-To "e.id === 'copy-anchor'") (Focused)
    R7-Focus "$label copy control"
    $copied = Check-Copy "$label : anchor copied by keyboard" 'src/lib.rs:1:1'
    Check "$label : clipboard was actually checked" ($copied -eq 'src/lib.rs:1:1')
    Show-Tree
    Check "$label : exit detail to navigation" (Tab-To "e.id === 'nav-overview'") (Focused)
    R7-Focus "$label exit"
    Key 'Enter'
    Check "$label : overview reached" (Has "document.getElementById('nav-overview')?.getAttribute('aria-current') === 'page'")
    Key 'ArrowLeft' 1
    Check "$label : Back restores Source" (Has "document.getElementById('detail-title')?.checkVisibility() && document.getElementById('tab-source')?.getAttribute('aria-pressed') === 'true'")
    R7-Focus "$label Back"
    Key 'ArrowRight' 1
    Check "$label : Forward restores Overview" (Has "document.getElementById('nav-overview')?.getAttribute('aria-current') === 'page'")
    R7-Focus "$label Forward"
    Check "$label : keyboard events are trusted" (Page-Eval "window.__r7keys.length > 0 && window.__r7keys.every(e => e.trusted) && window.__r7keys.some(e => e.key === 'Enter') && window.__r7keys.some(e => e.key === 'Tab')")
}
function Test-R7Long([string]$label) {
    if (-not $env:RILTRA_R7_SCALE_HOME) { Note "$label : SKIPPED R7 long request: no scale fixture"; return }
    R7-Repo 'scale' "$label scale"
    Check "$label : long Overview is running" (Has "/Overview: Loading/.test(document.getElementById('map-state')?.innerText ?? '')" 20)
    $start = [Diagnostics.Stopwatch]::StartNew()
    Check "$label : navigation reachable while pending" (Tab-To "e.id === 'nav-changes'") (Focused)
    R7-Focus "$label pending navigation"
    Key 'Enter'
    Check "$label : panel changes while request is pending" ((Has "document.getElementById('nav-changes')?.getAttribute('aria-current') === 'page'" 5) -and $start.Elapsed.TotalSeconds -lt 8) "$($start.ElapsedMilliseconds) ms"
    Search-Dialog 'aes' 'name'
    Check "$label : search waits while earlier request runs" (Has "/Search: (Queued|Loading)/.test(document.getElementById('search-state')?.innerText ?? '')" 5)
    Page-Eval "window.__r7seen=[]; window.__r7watch?.disconnect(); window.__r7watch=new MutationObserver(() => { if($ActiveJs==='code') window.__r7seen.push([...document.querySelectorAll('#results .hit')].map(e=>e.innerText)); }); window.__r7watch.observe(document.body,{subtree:true,childList:true,characterData:true,attributes:true}); true" | Out-Null
    R7-Repo 'code' "$label switch while pending"
    Check "$label : new repo becomes ready" (Has "$ActiveJs === 'code' && /Index: fresh/.test($IndexJs)" 40)
    Start-Sleep -Seconds 12
    Check "$label : no old search result after repo switch" (Page-Eval "window.__r7seen.length > 0 && window.__r7seen.every(rows => rows.length === 0) && !document.querySelector('#results .hit')")
    R7-Repo 'scale' "$label timeout repo"
    Check "$label : real timeout shown" (Has "document.getElementById('map-state')?.innerText === 'Overview: Timed out'" 45)
    Check "$label : Retry reachable" (Tab-To "e.tagName === 'BUTTON' && e.textContent.trim() === 'Retry' && e.previousElementSibling?.id === 'map-state'") (Focused)
    R7-Focus "$label Retry"
    Key 'Enter'
    Check "$label : Retry starts another request" (Has "/Overview: (Queued|Loading)/.test(document.getElementById('map-state')?.innerText ?? '')" 10)
    R7-Repo 'code' "$label leave retry"
    Check "$label : escaped after Retry" (Has "$ActiveJs === 'code' && /Index: fresh/.test($IndexJs)" 40)
}

function Test-Ui($app) {
    $script:noOutline = @()
    Check 'ui : repository chosen' (Has "$ProjectsJs.split(',').includes('code')")
    $r7Scale = [W.V]::GetDpiForWindow($app.MainWindowHandle) / 96
    foreach ($r7 in @(@('r7-wide', 1400, 900), @('r7-medium', 1024, 720), @('r7-small', 800, 600))) {
        $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int]($r7[1] * $r7Scale), [int]($r7[2] * $r7Scale), 4)
        Start-Sleep -Milliseconds 500
        Check "$($r7[0]) : page zoom 100%" ([math]::Abs([double](Page-Eval 'devicePixelRatio') / $r7Scale - 1) -lt 0.05) (Size-Text)
        Test-R7Flow $r7[0]
        Test-R7Long $r7[0]
    }
    Select-Repo 'code'
    Check 'ui : index is fresh' (Has "/Index: fresh/.test($IndexJs)")
    $scale = [W.V]::GetDpiForWindow($app.MainWindowHandle) / 96
    $size = { param($w, $h) $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int]($w * $scale), [int]($h * $scale), 4); Start-Sleep -Milliseconds 500 }

    & $size 1280 800
    Note "wide: window 1280x800, display scale $scale, page $(Size-Text)"
    Test-Flow 'wide' $false
    Test-Overview 'wide'
    Test-Knowledge 'wide' $false
    Test-Tabs

    & $size 1024 720
    Note "1024x720: page $(Size-Text)"
    Test-Flow '1024x720' $true
    Test-Overview '1024x720'
    Test-Knowledge '1024x720' $true

    $before = [double](Page-Eval 'devicePixelRatio')
    $width = [int](Page-Eval 'innerWidth')
    $focused = Focus-App $app
    $sent = $true
    foreach ($step in 1..5) { $sent = (Press-Zoom $app 0xBB) -and $sent }
    $zoomed = [double](Page-Eval 'devicePixelRatio')
    Check 'zoom 200% : reached with Ctrl and plus' ($sent -and [math]::Abs($zoomed / $before - 2) -lt 0.05) "page $(Size-Text), from width $width; app in front $focused, keys sent $sent"
    Test-Flow 'zoom200' $true
    Test-Overview 'zoom200'
    Test-Knowledge 'zoom200' $true
    $null = Press-Zoom $app 0x30
    Check 'zoom : Ctrl+0 restores 100%' ([math]::Abs([double](Page-Eval 'devicePixelRatio') - $before) -lt 0.01) (Size-Text)
    Test-R4Report
    if ($env:RILTRA_R7_METRICS_SCRIPT) {
        & node $env:RILTRA_R7_METRICS_SCRIPT $app.Id $Work $uiHome $core $shimDir
        Check 'R7 : installed measurements completed' ($LASTEXITCODE -eq 0) (Join-Path $Work 'r7-measurements.jsonl')
    } else { Note 'SKIPPED R7 measurements: measurement script was not supplied' }
    Check 'ui : every Tab stop showed a focus outline' ($script:noOutline.Count -eq 0) (($script:noOutline | Sort-Object -Unique) -join ', ')
}
