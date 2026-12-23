# SPDX-License-Identifier: Apache-2.0
# The Project records view in a running app, by keyboard: search, read a note, follow a
# relation, come in from a definition and go back, and hostile note text. Dot-sourced by
# installed.ps1; it runs inside Test-Ui (ui.ps1), on the repositories of New-UiRepo.

function Set-QueryMode($mode) {
    Page-Eval "(() => { const s = document.getElementById('query-mode'); s.value = '$mode'; s.dispatchEvent(new Event('change', { bubbles: true })); return true })()" | Out-Null
}
# Type into the box of Project records, replacing what an earlier step left there, and press
# Enter. The box is on the list page only.
function Submit-Search($text) {
    $null = Tab-To "e.id === 'query'"
    Page-Eval "document.getElementById('query').value = ''; true" | Out-Null
    $null = Page-Send 'Input.insertText' @{ text = $text }
    Key 'Enter'
}
# The open note, by the first two entries of its Details tab: id and revision.
function Shows-Note($id, $revision) {
    # The adapter says when the note is there. The panel is opened only then, so a move still
    # on its way cannot close it again.
    $null = Wait-Until { if (Page-Eval "window.__TAURI_INTERNALS__.invoke('view').then(v => v.note.state === 'done' && v.note.data.result.id === '$id' && v.note.data.result.revision === $revision)") { $true } }
    Side-Tab 'details'
    Has "(() => { const m = document.getElementById('note-meta'); const d = m?.querySelectorAll('dd') ?? []; return !!m?.checkVisibility() && d[0]?.innerText === '$id' && d[1]?.innerText === '$revision' })()"
}

# $label names the window size in the check lines. It starts anywhere and ends on Overview.
function Test-Knowledge($label, [bool]$narrow) {
    $at = "$label knowledge"
    Open-Row 'nav-knowledge'
    Check "$at : opened with the keyboard" (Has "document.getElementById('notes-state')")
    Set-QueryMode 'text'

    # --- the two empty answers ---
    Select-Repo 'plain' 'knowledge'
    Submit-Search 'bounded'
    Check "$at : a repository without a store says it has no notes" (Wait-Text 'notes-state' 'No notes recorded for this repository yet') (Text 'notes-state')
    Select-Repo 'code' 'knowledge'
    Check "$at : another repository starts without a search" (Wait-Text 'notes-state' '^Search notes by text or evidence path\.$') (Text 'notes-state')
    Submit-Search 'zzznothing'
    Check "$at : a store without a match says so" (Wait-Text 'notes-state' '0 for .zzznothing. \(text\)\s*·\s*No notes match') (Text 'notes-state')

    # --- by evidence path: a long one stays whole, a real one is found ---
    $long = 'src/' + ('a' * 194) + '.rs'
    $null = Tab-To "e.id === 'query'"
    Key 'Tab'
    Key 'ArrowDown'
    Check "$at : Path is chosen with the arrow keys" (Has "document.getElementById('query-mode').value === 'path'")
    Submit-Search $long
    $kept = Page-Eval "document.getElementById('query').value.length"
    Check "$at : the box keeps all 201 characters of a path" ($long.Length -eq 201 -and $kept -eq 201) "$kept"
    $whole = Wait-Until { $t = Text 'notes-state'; if ($t.Contains($long) -and $t -match '\(path\)\s*·\s*No notes match') { $true } }
    Check "$at : the state line holds the whole path" ([bool]$whole) (Text 'notes-state')
    No-SideScroll "$at long path"
    Submit-Search 'src/lib.rs'
    Check "$at : an evidence path finds the revision that has it" ((Wait-Text 'notes-state' '1 for .src/lib\.rs. \(path\)') -and (Has "/revision 2/.test(document.getElementById('note-hit-0')?.innerText ?? '')")) (Text 'notes-state')
    Set-QueryMode 'text'

    # --- search by text, open, read ---
    Submit-Search 'bounded'
    Check "$at : text search lists the head revision with its labels" ((Wait-Text 'notes-state' '1 for .bounded. \(text\)') -and (Has "/decision · active · revision 2/.test(document.getElementById('note-hit-0')?.innerText ?? '') && !document.getElementById('note-hit-1')")) (Text 'notes-state')
    Check "$at : Tab reaches the result" (Tab-To "e.id === 'note-hit-0'") (Focused)
    Key 'Enter'
    Check "$at : opening moves focus to the note" (Has "document.activeElement.id === 'note-title'") (Focused)
    if ($narrow) {
        Check "$at : panel closed, the evidence freshness shows in the middle" (Has "document.getElementById('note-freshness')?.checkVisibility()")
    }
    Check "$at : the picked note and revision are shown" (Shows-Note 'ui-note' 2)
    $note = (Text 'note-view') + "`n" + (Text 'note-meta')
    Check "$at : labels and body as sent" ($note -match 'confirm_state\s+candidate' -and $note -match 'verification\s+Unverified' -and $note -match 'support\s+unverified' -and $note -match 'revised body') ($note -replace '\s+', ' ')
    $evidence = Text 'note-evidence'
    Check "$at : the evidence with its freshness" ($evidence -match 'src/lib\.rs' -and $evidence -match 'whole file\s*·\s*fresh') ($evidence -replace '\s+', ' ')
    Side-Tab 'connections'
    Check "$at : from a search no code binding is claimed" ((Text 'note-binding') -match 'Code bindings of a note are not available from this core\.') (Text 'note-binding')
    Check "$at : the note replaces the results" ((Page-Eval (Shown '#note-title')) -and -not (Page-Eval (Shown '#notes-title')))
    Check "$at : the incoming relation is listed" (Has "/supports · ui-limit revision 1/.test(document.getElementById('note-relations')?.innerText ?? '')") (Text 'note-relations')
    No-SideScroll "$at note"
    Shot "ui-$label-note"
    if ($label -eq 'wide') {
        Side-Tab 'details'
        $null = Tab-To "e.tagName === 'BUTTON' && !!e.closest('#note-evidence')"
        $null = Check-Copy "$at : Copy path copies the evidence path" 'src/lib.rs'
        Side-Tab 'connections'
    }

    # --- follow the relation, then back one step at a time ---
    Check "$at : Tab reaches the related note" (Tab-To "e.getAttribute('aria-label') === 'Open ui-limit revision 1'") (Focused)
    Key 'Enter'
    $other = Shows-Note 'ui-limit' 1
    Side-Tab 'connections'
    Check "$at : the relation opens the note on its other end" ($other -and (Has "/supports · ui-note revision 2/.test(document.getElementById('note-relations')?.innerText ?? '')")) (Text 'note-relations')
    Key 'ArrowLeft' 1
    Check "$at : Back returns to the note before" (Has "document.activeElement.id === 'note-title' && document.getElementById('note-title').innerText === 'Load <b>stays</b> bounded'") (Focused)
    Key 'ArrowLeft' 1
    Check "$at : Back again returns to the results, focus on their heading" (Has "document.activeElement.id === 'notes-title' && document.getElementById('note-hit-0')") (Focused)

    # --- from a definition: the bound revision, its binding, and back ---
    Search-Dialog 'load' 'name'
    $null = Has "document.getElementById('result-0') && /for .load. \(name\)/.test(document.getElementById('search-state')?.innerText ?? '')"
    $null = Tab-To "e.id === 'result-0'"
    Key 'Enter'
    $opened = Has "document.activeElement.id === 'detail-title'"
    Show-Panel
    $null = Tab-To "e.id === 'tab-relations'"
    Key 'Enter'
    Check "$at : the definition lists its linked note" ($opened -and (Has "/revision 1/.test(document.getElementById('notes')?.innerText ?? '') && document.getElementById('linked-0')")) (Focused)
    Check "$at : Tab reaches the linked note" (Tab-To "e.id === 'linked-0'") (Focused)
    Key 'Enter'
    $bound = Has "document.activeElement.id === 'note-title' && document.getElementById('note-body')?.innerText === 'b'"
    Check "$at : the linked note opens at the bound revision, not the head" ($bound -and (Shows-Note 'ui-note' 1)) (Text 'note-view')
    Check "$at : its markup title stays text" (Has "document.getElementById('note-title').innerText === 'Load <b>stays</b> bounded' && !document.querySelector('#note-view b')")
    Side-Tab 'connections'
    $binding = Text 'note-binding'
    Check "$at : the code binding it came through" ($binding -match 'src/lib\.rs:1:8' -and $binding -match 'documents\s*·\s*binding fresh' -and $binding -match 'Unverified') ($binding -replace '\s+', ' ')
    Check "$at : Tab reaches Open definition" (Tab-To "e.id === 'back-definition'") (Focused)
    Key 'Enter'
    Check "$at : back at the definition, focus on its title" (Has "document.activeElement.id === 'detail-title' && /src\/lib\.rs:1:/.test(document.activeElement.innerText)") (Focused)

    # --- hostile note text ---
    Open-Row 'nav-knowledge'
    Submit-Search 'onerror'
    $null = Wait-Text 'notes-state' '1 for .onerror. \(text\)'
    $null = Tab-To "e.id === 'note-hit-0'"
    Key 'Enter'
    # Control for the element check below: the markup title is on screen, as text.
    $title = Get-HostileTitle
    Check "$at : the hostile title is visible as text" ((Shows-Note 'hostile' 1) -and (Has "(() => { const t = document.getElementById('note-title'); return t.getClientRects().length > 0 && t.innerText === '$title' })()")) (Text 'note-title')
    $made = '#note-view img, #note-view script, #note-view a, .results img, .results script, .results a, .side img, .side script, .side a'
    Check "$at : control, a link inside the note is found and one outside is not" (Page-Eval "(() => { const found = () => !!document.querySelector('$made'); const a = document.createElement('a'); document.querySelector('header').append(a); const outside = found(); document.getElementById('note-view').append(a); const inside = found(); a.remove(); return inside && !outside })()")
    Check "$at : note text builds no image, script or link" (-not (Page-Eval "!!document.querySelector('$made')"))
    Check "$at : all 64 KiB of the body are there as text" (Has "(() => { const t = document.getElementById('note-body')?.textContent ?? ''; return new TextEncoder().encode(t).length === 65536 && t.includes('<script>alert(1)</script>') && t.includes('[x](javascript:alert(1))') && t.includes('\u202E') && t.includes('\u0007') })()")
    No-SideScroll "$at hostile note"
    Shot "ui-$label-hostile"

    # Changing repository forgets the search and the definition: the next Test-Flow must not
    # find its answer already on screen.
    Select-Repo 'plain'
    Select-Repo 'code'
    Check "$at : another project and back leaves no search or definition" (Has "document.getElementById('areas-title') && !document.getElementById('search-state') && !document.getElementById('result-0') && !document.getElementById('detail-title')")
}
