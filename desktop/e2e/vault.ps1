# SPDX-License-Identifier: Apache-2.0
# The Vault view in the installed app, by keyboard: no vault, zones and projects, a note
# as plain text, links and backlinks, search, pages, and nothing written. Dot-sourced by
# installed.ps1, after ui.ps1 (Key, Tab-To, Has, Search-Dialog).
# The expected values are what the installed core answers for the same vault.

Add-Type -Namespace W -Name In -MemberDefinition @'
[StructLayout(LayoutKind.Explicit, CharSet = CharSet.Unicode)] public struct Record {
    [FieldOffset(0)] public ushort Type; [FieldOffset(4)] public int Down; [FieldOffset(8)] public ushort Repeat;
    [FieldOffset(10)] public ushort Key; [FieldOffset(14)] public char Char; [FieldOffset(16)] public int State; }  // 20 bytes, as INPUT_RECORD
[DllImport("kernel32.dll")] static extern IntPtr GetStdHandle(int which);
[DllImport("kernel32.dll")] static extern bool FlushConsoleInputBuffer(IntPtr h);
[DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern bool WriteConsoleInputW(IntPtr h, Record[] r, int n, out int written);
// The line, then Enter, into this console's own input, for the next program that reads it.
public static bool Line(string line) {
    var h = GetStdHandle(-10); var text = line + "\r"; var r = new Record[text.Length * 2]; int n;
    for (int i = 0; i < r.Length; i++) { var c = text[i / 2];
        r[i] = new Record { Type = 1, Down = i % 2 == 0 ? 1 : 0, Repeat = 1, Key = (ushort)(c == '\r' ? 13 : 0), Char = c }; }
    return FlushConsoleInputBuffer(h) && WriteConsoleInputW(h, r, r.Length, out n) && n == r.Length;
}
'@

# One `vault` command of the installed core; $env:RILTRA_HOME must name the fixture home.
function Core-Vault {
    $saved = [Console]::OutputEncoding
    try {
        [Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)
        (& $core vault @args) -join "`n" | ConvertFrom-Json
    } finally { [Console]::OutputEncoding = $saved }
}
# The core asks for a path typed back before it sets up a vault or writes outside Scratch.
function Confirmed-Vault([string]$typed) {
    if (-not [W.In]::Line($typed)) { throw 'the console took no input: run this in a terminal' }
    Core-Vault @args
}

function New-UiVault($folder, $work) {
    $made = Confirmed-Vault $folder init --path $folder
    if (-not $made.vault_id) { throw "vault init failed: $($made | ConvertTo-Json -Compress)" }
    function Add-Note($zone, $name, $text) {
        $file = Join-Path $work 'note.md'
        [IO.File]::WriteAllText($file, $text)
        $done = if ($zone -eq 'Scratch') { Core-Vault create --zone $zone --name $name --file $file }
        else { Confirmed-Vault "$zone/$name.md" create --zone $zone --name $name --file $file }
        if (-not $done.hash) { throw "vault create $zone/$name failed: $($done | ConvertTo-Json -Compress)" }
    }
    # 55 notes, so that the list and a search both have a second page.
    foreach ($i in 1..55) { Add-Note Scratch ('isi-{0:d2}' -f $i) "pengisi $i`n" }
    Add-Note Scratch 'Ganda' "first of two`n"
    Add-Note Wiki 'Ganda' "second of two`n"
    Add-Note Wiki 'Indeks pilot' "---`nprojects: pilot`n---`nindex body`n"
    Add-Note Workspace 'Catatan jahat' (@'
---
title: Catatan <b>jahat</b>
projects: pilot, semantic
projects: pilot
---
<script>alert(1)</script>
<img src=x onerror=alert(2)>
[web](http://example.invalid/page)
[[Indeks pilot]] [[Ganda]] [[Tidak ada]]
'@ -replace "`r`n", "`n")
}

function Test-Vault {
    $at = 'vault'
    $script:noOutline = @()
    $vh = Join-Path $extra 'vault-home'; $notes = Join-Path $extra 'vault-notes'
    New-Item -ItemType Directory $vh, $notes | Out-Null
    @{ data_folder = $vh } | ConvertTo-Json | Set-Content (Join-Path $data 'preference.json')

    # The paged list, or the folders of one zone.
    function Rows($ids) { Page-Eval "[...document.querySelectorAll('[id^=$ids]')].map(e => e.title).join('\n')" }
    # The rows on screen are the paths the core gives, in its order. An empty answer fails.
    function Check-Rows($name, $answer, $ids = 'vault-row-') {
        $want = @($answer.notes.path) -join "`n"
        $same = [bool]$want -and [bool](Wait-Until { if ((Rows $ids) -ceq $want) { $true } })
        Check "$at : $name" $same ("{0} rows, core {1}" -f @((Rows $ids) -split "`n" | Where-Object { $_ }).Count, @($answer.notes).Count)
    }
    # Keyboard only: reach the control, then press it.
    function Use($name, $test) {
        $reached = Tab-To $test 200
        Check "$at : Tab reaches $name" $reached (Focused)
        if ($reached) { Key 'Enter' }
    }
    function Opened($answer) {
        $title = ConvertTo-Json $answer.title; $text = ConvertTo-Json $answer.content
        Has "document.activeElement.id === 'vault-note-title' && document.activeElement.innerText === $title && document.getElementById('vault-content')?.textContent === $text"
    }
    $links = "[...document.querySelectorAll('.v-detail li.edge')].map(li => li.querySelector('bdi').textContent + ' ' + li.querySelector('span.muted').textContent + ' ' + [...li.querySelectorAll('button')].map(b => b.textContent).join(',')).join('\n')"
    $back = "[...document.querySelectorAll('.v-detail h3')].find(h => h.textContent === 'Backlinks')?.nextElementSibling"

    $env:RILTRA_HOME = $vh
    $app = Start-App $null
    $scale = [W.V]::GetDpiForWindow($app.MainWindowHandle) / 96
    $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int](1400 * $scale), [int](900 * $scale), 4)

    # --- no vault yet ---
    $missing = (Core-Vault status).error
    Check "$at : an empty folder without a vault shows the folder card on the first screen" (Has "document.querySelector('.content #folder.card #choose')?.checkVisibility()") (Text 'folder-state')
    Use 'Notes' "e.id === 'nav-vault'"
    $want = "$($missing.code): $($missing.message)"
    Check "$at : control, the core says there is no vault" ($missing.code -eq 'vault_missing' -and $missing.message) $want
    Check "$at : no vault shows the core's message as sent" (Wait-Text 'vaultstatus-state' "^$([regex]::Escape($want))$") (Text 'vaultstatus-state')
    Shot 'vault-1-missing'

    New-UiVault $notes $Work
    $env:RILTRA_HOME = $vh
    $before = Snapshot $notes, $vh
    $status = Core-Vault status
    Use 'Reload data' "e.id === 'reload'"

    # --- zones, projects, pages ---
    $zonesWant = "$($status.notes.Scratch),$($status.notes.Workspace),$($status.notes.Wiki)"
    $zonesGot = "['Scratch','Workspace','Wiki'].map(z => document.querySelector('#zone-' + z + ' span.muted')?.textContent).join(',')"
    Check "$at : control, the three zones hold different numbers" (@($zonesWant -split ',' | Sort-Object -Unique).Count -eq 3) $zonesWant
    Check "$at : the three zones with the core's counts" (Has "$zonesGot === '$zonesWant'") "$(Page-Eval $zonesGot) / core $zonesWant"
    $projectsWant = @($status.projects | ForEach-Object { "$($_.name)=$($_.notes)" }) -join ','
    $projectsGot = "[...document.querySelectorAll('.v-projects li button')].slice(1).map(b => b.querySelector('bdi').textContent + '=' + b.querySelector('span').textContent).join(',')"
    Check "$at : the projects with the core's counts" ($projectsWant -and (Has "$projectsGot === $(ConvertTo-Json $projectsWant)")) "$(Page-Eval $projectsGot) / core $projectsWant"
    $folder = ConvertTo-Json $notes
    Check "$at : the vault folder is shown" (Has "document.getElementById('vault-path')?.textContent === $folder") (Text 'vault-path')

    Check-Rows 'all zones, first page' (Core-Vault list --limit 50)
    Use 'Next page' "e.id === 'vault-next'"
    Check-Rows 'all zones, second page' (Core-Vault list --limit 50 --offset 50)
    Use 'Previous page' "e.id === 'vault-previous'"
    Check-Rows 'back on the first page' (Core-Vault list --limit 50)
    Use 'Projects' "e.tagName === 'SUMMARY' && !!e.closest('.v-projects')"
    Use 'project semantic' "!!e.closest('.v-projects li') && e.querySelector('bdi')?.textContent === 'semantic'"
    Check-Rows 'a project filters the list' (Core-Vault list --project semantic --limit 50)
    Use 'All projects' "!!e.closest('.v-projects li') && e.textContent.trim() === 'All projects'"
    Use 'zone Wiki' "e.id === 'zone-Wiki'"
    Check-Rows 'a zone shows its notes in folders' (Core-Vault list --zone Wiki --limit 1000) 'tree-Wiki-'

    # --- open a note, and Esc back to its row ---
    $second = (Core-Vault list --zone Wiki).notes[1].path
    Use 'the second Wiki row' "e.id === 'tree-Wiki-1'"
    Check "$at : the note opens as sent and takes focus" (Opened (Core-Vault read $second)) (Text 'vault-note-title')
    Key 'ArrowLeft' 1
    Check "$at : Back returns from the note to the list" (Has "document.activeElement.id === 'vault-list-title' && !document.getElementById('vault-content')") (Focused)

    Use 'zone Workspace' "e.id === 'zone-Workspace'"
    $hostile = 'Workspace/Catatan jahat.md'
    Check-Rows 'the Workspace zone' (Core-Vault list --zone Workspace --limit 1000) 'tree-Workspace-'
    Use 'the hostile note' "e.id === 'tree-Workspace-0'"
    $read = Core-Vault read $hostile
    Check "$at : markup, script and link are all there as text" ((Opened $read) -and $read.content.Contains('<script>alert(1)</script>') -and $read.content.Contains('<img src=x') -and $read.content.Contains('http://example.invalid/page')) (Text 'vault-content')
    # A warning of the core stays in sight with the panel closed (under 1200 px).
    $warned = @($read.duplicate_keys) -contains 'projects'
    Check "$at : control, the core warns of the repeated key" $warned (@($read.duplicate_keys) -join ',')
    Check "$at : the warning is in the panel" ((Text 'vault-warnings') -match 'duplicate_keys: projects') (Text 'vault-warnings')
    $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int](1024 * $scale), [int](720 * $scale), 4)
    Start-Sleep -Milliseconds 500
    Check "$at : panel closed, the warning shows in the middle" (Has "(() => { const w = document.querySelector('.v-main .v-warnings'); return !!w?.checkVisibility() && w.innerText.includes('duplicate_keys: projects') && !document.querySelector('.v-detail').checkVisibility() })()")
    $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int](1400 * $scale), [int](900 * $scale), 4)
    Start-Sleep -Milliseconds 500

    # --- a zone or a filter leaves the note ---
    Use 'All zones' "e.id === 'zone-all'"
    Check "$at : All zones shows its list instead of the note" (Has "/^All zones/.test(document.getElementById('vault-list-title')?.innerText ?? '') && !document.getElementById('vault-content')")
    Key 'ArrowLeft' 1
    Check "$at : Back returns to the note" (Opened $read) (Text 'vault-note-title')
    $made = ':is(#vault-content, #vault-note-title, .v-detail, #tree) :is(script, img, a, b)'
    Check "$at : control, a link inside the note is found and one outside is not" (Page-Eval "(() => { const found = () => !!document.querySelector('$made'); const a = document.createElement('a'); document.querySelector('header').append(a); const outside = found(); document.getElementById('vault-content').append(a); const inside = found(); a.remove(); return inside && !outside })()")
    Check "$at : note text builds no script, image, link or markup" (-not (Page-Eval "!!document.querySelector('$made')"))
    Shot 'vault-2-hostile'

    # --- links and backlinks ---
    $answer = Core-Vault links $hostile
    $linksWant = @($answer.links | ForEach-Object { "$($_.target) $($_.status) $($_.paths -join ',')" }) -join "`n"
    $kinds = @($answer.links.status | Sort-Object -Unique) -join ','
    Check "$at : control, the fixture has a resolved, an ambiguous and a broken link" ($kinds -eq 'ambiguous,broken,resolved') $kinds
    Check "$at : links with their status and candidates as the core sends them" (Has "$links === $(ConvertTo-Json $linksWant)") (Page-Eval $links)
    Use 'the resolved link' "!!e.closest('.edge') && e.textContent === 'Wiki/Indeks pilot.md'"
    Check "$at : the link opens its note" (Opened (Core-Vault read 'Wiki/Indeks pilot.md')) (Text 'vault-note-title')
    $backWant = @((Core-Vault backlinks 'Wiki/Indeks pilot.md').backlinks) -join "`n"
    Check "$at : backlinks as the core sends them" ($backWant -and (Has "[...($back)?.querySelectorAll('button') ?? []].map(b => b.textContent).join('\n') === $(ConvertTo-Json $backWant)")) $backWant
    Use 'the backlink' "!!($back)?.contains(e) && e.textContent === '$hostile'"
    Check "$at : the backlink opens its note" (Opened $read) (Text 'vault-note-title')
    Key 'ArrowLeft' 1
    Check "$at : Back steps to the note linked from" (Opened (Core-Vault read 'Wiki/Indeks pilot.md')) (Text 'vault-note-title')
    Key 'ArrowLeft' 1
    Check "$at : Back again steps to the note before it" (Opened $read) (Text 'vault-note-title')

    # --- owner task 1: find a note and see what links to it ---
    Search-Dialog 'Indeks pilot' 'notes'
    Check "$at : the dialog finds the note" (Has "/^Search: Indeks pilot$/.test(document.getElementById('vault-list-title')?.innerText ?? '') && [...document.querySelectorAll('[id^=vault-row-]')].some(e => e.title === 'Wiki/Indeks pilot.md')") (Text 'vault-list-title')
    Use 'the found note' "e.title === 'Wiki/Indeks pilot.md' && e.id.startsWith('vault-row-')"
    Check "$at owner task 1 : the found note shows what links to it" ((Opened (Core-Vault read 'Wiki/Indeks pilot.md')) -and (Has "[...($back)?.querySelectorAll('button') ?? []].map(b => b.textContent).includes('$hostile')")) $backWant

    # --- search and its pages ---
    Search-Dialog 'pengisi' 'notes'
    Check "$at : the search has its heading" (Wait-Text 'vault-list-title' '^Search: pengisi$') (Text 'vault-list-title')
    Check-Rows 'search, first page' (Core-Vault search pengisi --limit 50)
    Use 'Next page' "e.id === 'vault-next'"
    Check-Rows 'search, second page' (Core-Vault search pengisi --limit 50 --offset 50)
    Search-Dialog 'onerror' 'notes'
    Check-Rows 'another search replaces the list' (Core-Vault search onerror --limit 50)
    No-SideScroll $at
    Shot 'vault-3-search'
    Check "$at : every Tab stop showed a focus outline" ($script:noOutline.Count -eq 0) (($script:noOutline | Sort-Object -Unique) -join ', ')
    Close-App $app
    $env:RILTRA_HOME = $null

    # --- nothing written: every file of the vault folder and of its data folder ---
    $after = Snapshot $notes, $vh
    $changed = @(Changed $before $after | Where-Object { $_ -notmatch '\.db-(wal|shm)$' })
    $mine = @($before.Keys | Where-Object { $_ -like "$notes\*.md" })
    Check "$at : no vault file changed, appeared or went" ($mine.Count -eq 59 -and $changed.Count -eq 0) "$($before.Count) files compared; changed: $($changed -join ' ')"
    Add-Content (Join-Path $notes 'Scratch\Ganda.md') 'planted'
    $seen = @(Changed $after (Snapshot $notes, $vh))
    Check "$at : control, one changed note is detected" (($seen -join ',') -eq (Join-Path $notes 'Scratch\Ganda.md')) ($seen -join ' ')
}
