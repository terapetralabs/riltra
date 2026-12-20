# SPDX-License-Identifier: Apache-2.0
# The Knowledge view in a running app, by keyboard: search, read a note, follow a relation,
# come in from a definition and go back, and hostile note text. Dot-sourced by
# installed.ps1; it runs inside Test-Ui (ui.ps1), on the repositories of New-UiRepo.

# Select a repository and wait until the window shows that one.
function Choose-Repo($name) {
    Select-Repo $name
    if (-not (Has "document.querySelector('main > p.mono')?.innerText.endsWith('$name')")) { throw "the window did not take the repository $name" }
}
function Set-QueryMode($mode) {
    Page-Eval "(() => { const s = document.getElementById('query-mode'); s.value = '$mode'; s.dispatchEvent(new Event('change', { bubbles: true })); return true })()" | Out-Null
}
# Type into the search box, replacing what an earlier step left there, and press Enter.
function Submit-Search($text) {
    Key 'k' 2
    Page-Eval "document.getElementById('query').value = ''; true" | Out-Null
    $null = Page-Send 'Input.insertText' @{ text = $text }
    Key 'Enter'
}
# The open note, by the first two entries of its labels: id and revision.
function Shows-Note($id, $revision) {
    Has "(() => { const d = document.querySelectorAll('#note-meta dd'); return d[0]?.innerText === '$id' && d[1]?.innerText === '$revision' })()"
}

# $label names the window size in the check lines. It starts anywhere and ends on Code.
function Test-Knowledge($label, [bool]$narrow) {
    $at = "$label knowledge"
    $null = Tab-To "e.id === 'nav-knowledge'"
    Key 'Enter'
    Check "$at : opened with the keyboard" (Has "document.getElementById('notes-state')")
    Set-QueryMode 'text'

    # --- the two empty answers ---
    Choose-Repo 'plain'
    Submit-Search 'bounded'
    Check "$at : a repository without a store says it has no notes" (Wait-Text 'notes-state' 'No notes recorded for this repository yet') (Text 'notes-state')
    Choose-Repo 'code'
    Check "$at : another repository starts without a search" (Wait-Text 'notes-state' '^Search notes by text or evidence path\.$') (Text 'notes-state')
    Submit-Search 'zzznothing'
    Check "$at : a store without a match says so" (Wait-Text 'notes-state' '0 for .zzznothing. \(text\)\s*·\s*No notes match') (Text 'notes-state')

    # --- by evidence path: a long one stays whole, a real one is found ---
    $long = 'src/' + ('a' * 194) + '.rs'
    Key 'k' 2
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
    Check "$at : opening moves focus to the note" ((Shows-Note 'ui-note' 2) -and (Has "document.activeElement.id === 'note-title'")) (Focused)
    $note = Text 'note-view'
    Check "$at : labels and body as sent" ($note -match 'confirm_state\s+candidate' -and $note -match 'verification\s+Unverified' -and $note -match 'support\s+unverified' -and $note -match 'revised body') ($note -replace '\s+', ' ')
    $evidence = Text 'note-evidence'
    Check "$at : the evidence with its freshness" ($evidence -match 'src/lib\.rs' -and $evidence -match 'whole file\s*·\s*fresh') ($evidence -replace '\s+', ' ')
    Check "$at : from a search no code binding is claimed" ((Text 'note-binding') -match 'Code bindings of a note are not available from this core\.') (Text 'note-binding')
    if ($narrow) {
        Check "$at : the note replaces the results" ((Page-Eval (Shown '#back-notes')) -and -not (Page-Eval (Shown '#notes-title')))
    } else {
        Check "$at : results and note side by side" ((Page-Eval (Shown '#notes-title')) -and (Page-Eval (Shown '#note-title')) -and -not (Page-Eval (Shown '#back-notes')))
    }
    Check "$at : the incoming relation is listed" (Has "/supports · ui-limit revision 1/.test(document.getElementById('note-relations')?.innerText ?? '')") (Text 'note-relations')
    No-SideScroll "$at note"
    Shot "ui-$label-note"
    if ($label -eq 'wide') {
        $null = Tab-To "e.tagName === 'BUTTON' && !!e.closest('#note-evidence')"
        $null = Check-Copy "$at : Copy path copies the evidence path" 'src/lib.rs'
    }

    # --- follow the relation ---
    Check "$at : Tab reaches the related note" (Tab-To "e.getAttribute('aria-label') === 'Open ui-limit revision 1'") (Focused)
    Key 'Enter'
    Check "$at : the relation opens the note on its other end" ((Shows-Note 'ui-limit' 1) -and (Has "/supports · ui-note revision 2/.test(document.getElementById('note-relations')?.innerText ?? '')")) (Text 'note-relations')
    if ($narrow) {
        Check "$at : Tab reaches Back to results" (Tab-To "e.id === 'back-notes'") (Focused)
        Key 'Enter'
        Check "$at : Back returns focus to the picked result" (Has "document.activeElement.id === 'note-hit-0'") (Focused)
    }

    # --- from a definition: the bound revision, its binding, and back ---
    $null = Tab-To "e.id === 'nav-code'"
    Key 'Enter'
    Set-QueryMode 'name'
    Submit-Search 'load'
    $null = Has "document.getElementById('result-0') && /for .load. \(name\)/.test(document.getElementById('search-state')?.innerText ?? '')"
    $null = Tab-To "e.id === 'result-0'"
    Key 'Enter'
    Check "$at : the definition lists its linked note" (Has "document.activeElement.id === 'detail-title' && /revision 1/.test(document.getElementById('notes')?.innerText ?? '') && document.getElementById('linked-0')") (Focused)
    Check "$at : Tab reaches the linked note" (Tab-To "e.id === 'linked-0'") (Focused)
    Key 'Enter'
    Check "$at : the linked note opens at the bound revision, not the head" ((Shows-Note 'ui-note' 1) -and (Has "document.activeElement.id === 'note-title' && document.getElementById('note-body')?.innerText === 'b'")) (Text 'note-view')
    Check "$at : its markup title stays text" (Has "document.getElementById('note-title').innerText === 'Load <b>stays</b> bounded' && !document.querySelector('#note-view b')")
    $binding = Text 'note-binding'
    Check "$at : the code binding it came through" ($binding -match 'src/lib\.rs:1:8' -and $binding -match 'documents\s*·\s*binding fresh' -and $binding -match 'Unverified') ($binding -replace '\s+', ' ')
    Check "$at : Tab reaches Back to definition" (Tab-To "e.id === 'back-definition'") (Focused)
    Key 'Enter'
    Check "$at : back at the definition, focus on its title" (Has "document.activeElement.id === 'detail-title' && /src\/lib\.rs:1:/.test(document.activeElement.innerText)") (Focused)

    # --- hostile note text ---
    $null = Tab-To "e.id === 'nav-knowledge'"
    Key 'Enter'
    Submit-Search 'onerror'
    $null = Wait-Text 'notes-state' '1 for .onerror. \(text\)'
    $null = Tab-To "e.id === 'note-hit-0'"
    Key 'Enter'
    # Control for the element check below: the markup title is on screen, as text.
    $title = Get-HostileTitle
    Check "$at : the hostile title is visible as text" ((Shows-Note 'hostile' 1) -and (Has "(() => { const t = document.getElementById('note-title'); return t.getClientRects().length > 0 && t.innerText === '$title' })()")) (Text 'note-title')
    $made = '#note-view img, #note-view script, #note-view a, .results img, .results script, .results a'
    Check "$at : control, a link inside the note is found and one outside is not" (Page-Eval "(() => { const found = () => !!document.querySelector('$made'); const a = document.createElement('a'); document.querySelector('header').append(a); const outside = found(); document.getElementById('note-view').append(a); const inside = found(); a.remove(); return inside && !outside })()")
    Check "$at : note text builds no image, script or link" (-not (Page-Eval "!!document.querySelector('$made')"))
    Check "$at : all 64 KiB of the body are there as text" (Has "(() => { const t = document.getElementById('note-body')?.textContent ?? ''; return new TextEncoder().encode(t).length === 65536 && t.includes('<script>alert(1)</script>') && t.includes('[x](javascript:alert(1))') && t.includes('\u202E') && t.includes('\u0007') })()")
    No-SideScroll "$at hostile note"
    Shot "ui-$label-hostile"

    # Changing repository forgets the search and the definition: the next Test-Flow must not
    # find its answer already on screen.
    Choose-Repo 'plain'
    Choose-Repo 'code'
    $null = Tab-To "e.id === 'nav-code'"
    Key 'Enter'
    Check "$at : ends on an empty Code screen" (Has "document.getElementById('results-title') && !document.getElementById('search-state') && !document.getElementById('result-0') && !document.getElementById('detail-title')")
}
