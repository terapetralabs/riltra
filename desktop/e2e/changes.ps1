# SPDX-License-Identifier: Apache-2.0
# Graph proof, Changes, and the read-only, cleanup, size and network limits, in the
# installed app. Dot-sourced by installed.ps1, whose helpers and variables it uses.

# --- network: every TCP endpoint the app's processes ever hold, sampled ------------------
function Start-Watch {
    $script:watchOut = Join-Path $Work 'sockets.txt'
    $script:watchErrors = Join-Path $Work 'socket-errors.txt'
    $script:watchStop = Join-Path $Work 'sockets.stop'
    Set-Content $script:watchOut ''
    Set-Content $script:watchErrors ''
    $script:watch = Start-ThreadJob -ArgumentList $install, $script:watchOut, $script:watchErrors, $script:watchStop -ScriptBlock {
        param($install, $out, $errors, $stop)
        while (-not (Test-Path $stop)) {
            try {
                $all = @(Get-CimInstance Win32_Process -ErrorAction Stop)
                $ids = [Collections.Generic.HashSet[int]]::new()
                $queue = [Collections.Generic.Queue[object]]::new()
                foreach ($p in $all | Where-Object { $_.ExecutablePath -like "$install\*" }) { $queue.Enqueue($p) }
                while ($queue.Count) {
                    $parent = $queue.Dequeue()
                    if ($ids.Add([int]$parent.ProcessId)) {
                        foreach ($child in $all | Where-Object { $_.ParentProcessId -eq $parent.ProcessId -and $_.CreationDate -ge $parent.CreationDate }) {
                            $queue.Enqueue($child)
                        }
                    }
                }
                if ($ids.Count) {
                    $owners = @{}; foreach ($p in $all) { $owners[[int]$p.ProcessId] = $p }
                    $connections = @(Get-NetTCPConnection -ErrorAction Stop | Where-Object { $ids.Contains([int]$_.OwningProcess) })
                    $after = @{}; foreach ($p in (Get-CimInstance Win32_Process -ErrorAction Stop)) { $after[[int]$p.ProcessId] = $p }
                    foreach ($c in $connections) {
                        $id = [int]$c.OwningProcess; $before = $owners[$id]; $current = $after[$id]
                        if (-not $current -or $current.CreationDate -ne $before.CreationDate) {
                            if ($c.RemoteAddress -notin '127.0.0.1', '::1', '0.0.0.0', '::') {
                                Add-Content $errors "Unresolved socket owner $id $($c.RemoteAddress):$($c.RemotePort)" -ErrorAction Stop
                            }
                            continue
                        }
                        $time = [DateTime]::UtcNow.ToString('o')
                        "$($before.Name)|$($c.State)|$($c.RemoteAddress)|$($c.RemotePort)|$id|$($before.CreationDate.ToString('o'))|$($before.ParentProcessId)|$($c.LocalAddress)|$($c.LocalPort)|$time|$($before.ExecutablePath)" | Add-Content $out -ErrorAction Stop
                    }
                }
            } catch {
                Add-Content $errors "Socket sampling failed: $_" -ErrorAction Stop
                break
            }
            Start-Sleep -Milliseconds 200
        }
    }
}
function Stop-Watch {
    Set-Content $script:watchStop 'stop'
    $finished = Wait-Job $script:watch -Timeout 30
    $jobOk = $finished -and $script:watch.State -eq 'Completed'
    $jobErrors = @($script:watch.Error) + @($script:watch.ChildJobs | ForEach-Object { $_.Error })
    if (-not $jobOk) { Stop-Job $script:watch -ErrorAction SilentlyContinue }
    Remove-Job $script:watch -Force
    $errors = @(Get-Content $script:watchErrors | Where-Object { $_ }) + $jobErrors
    $seen = @(Get-Content $script:watchOut | Where-Object { $_ } | Sort-Object -Unique)
    $away = @($seen | Where-Object { $_.Split('|')[2] -notin '127.0.0.1', '::1', '0.0.0.0', '::' })
    Check 'socket watch : completed without sampling errors' ($jobOk -and $errors.Count -eq 0) ($errors -join '; ')
    $debug = @($seen | Where-Object { $v = $_.Split('|'); $v[0] -eq 'msedgewebview2.exe' -and $v[1] -eq 'Listen' -and $v[8] -eq "$port" })
    Check 'control : the socket watch sees the app''s debug listener' ($debug.Count -gt 0) "$($seen.Count) sampled endpoints"
    Check 'network : no remote TCP observed in samples' ($jobOk -and $errors.Count -eq 0 -and $debug.Count -gt 0 -and $away.Count -eq 0) ($away -join '; ')
}

# --- fixtures ----------------------------------------------------------------------------
function New-ChangeRepo($name, $riltraHome, [switch]$Dirty) {
    $r = Join-Path $extra $name
    New-Item -ItemType Directory (Join-Path $r 'src'), (Join-Path $r 'tests') -Force | Out-Null
    Set-Content (Join-Path $r 'src\lib.rs') "pub fn load() -> u32 { helper() }`nfn helper() -> u32 { 1 }`npub fn other() -> u32 { load() }"
    Set-Content (Join-Path $r 'tests\lib_test.rs') "#[test]`nfn loads() {}"
    Set-Content (Join-Path $r 'AGENTS.md') @'
# Checks

```sh
cargo test
```
'@
    & $git -C $r init -q
    & $git -C $r config core.autocrlf false
    & $git -C $r add -A
    & $git -C $r -c user.name=t -c user.email=t@example.invalid commit -q -m base
    & $git -C $r branch start
    $env:RILTRA_HOME = $riltraHome
    & $core init --repo $r --name $name | Out-Null
    & $core index --repo $name | Out-Null
    $env:RILTRA_HOME = $null
    if ($Dirty) {
        Set-Content (Join-Path $r 'src\lib.rs') "pub fn load() -> u32 { helper() + 1 }`nfn helper() -> u32 { 1 }`npub fn other() -> u32 { load() }"
        Set-Content (Join-Path $r 'src\staged.rs') 'pub fn staged() {}'
        & $git -C $r add src/staged.rs
        Set-Content (Join-Path $r 'notes.txt') 'untracked'
    }
    $r
}
function Copies { @(Get-ChildItem (Join-Path $data 'tmp\app-*\sidecar-*\riltra-changes-*\index') -ErrorAction SilentlyContinue) }
function Index-State($repo) { $f = Get-Item (Join-Path $repo '.git\index') -Force; "$(Sha $f.FullName) $($f.LastWriteTimeUtc.Ticks)" }
function Choose-Scope($scope) {
    Page-Eval "(() => { const s = document.getElementById('scope'); s.value = '$scope'; s.dispatchEvent(new Event('change', { bubbles: true })); return true })()" | Out-Null
}
function Load-Scope($scope) {
    Choose-Scope $scope
    $null = Tab-To "e.id === 'load-changes'"
    Key 'Enter'
}
function Wait-Reports($pattern, $seconds = 30) {
    [bool](Wait-Until { if ((Text 'changes-state') -match $pattern -and (Page-Eval "!!document.getElementById('disclaimer')")) { $true } } $seconds)
}
function Open-Changes { Open-Row 'nav-changes' }

function Test-Changes {
    $home9 = Join-Path $extra 'changes-home'
    New-Item -ItemType Directory $home9 | Out-Null
    $chg = New-ChangeRepo 'chg' $home9 -Dirty
    $null = New-ChangeRepo 'chgold' $home9 -Dirty
    $null = New-ChangeRepo 'chgnew' $home9 -Dirty
    foreach ($pair in @(@('chgold', 5), @('chgnew', 7))) {
        $db = Join-Path $home9 "index\$($pair[0]).db"
        $bytes = [IO.File]::ReadAllBytes($db); $bytes[60] = 0; $bytes[61] = 0; $bytes[62] = 0; $bytes[63] = $pair[1]
        [IO.File]::WriteAllBytes($db, $bytes)
    }
    $null = New-ChangeRepo 'proof' $home9
    Set-Content (Join-Path $Work 'unproof.py') @'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
print(c.execute("DELETE FROM meta WHERE key = 'graph_proof'").rowcount)
c.commit()
c.close()
'@
    $deleted = python -B (Join-Path $Work 'unproof.py') (Join-Path $home9 'index\proof.db')
    Check 'proof : the fixture index lost its graph proof' ($deleted -eq '1') "rows deleted: $deleted"
    # An index whose word table was never built, as after a migration without a rebuild.
    $null = New-ChangeRepo 'concept' $home9
    Set-Content (Join-Path $Work 'unconcept.py') @'
import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
print(c.execute("DELETE FROM concept_fts").rowcount)
c.commit()
c.close()
'@
    $emptied = python -B (Join-Path $Work 'unconcept.py') (Join-Path $home9 'index\concept.db')
    Check 'concept : the fixture index lost its word rows' ([int]$emptied -gt 0) "rows deleted: $emptied"
    $big = New-ChangeRepo 'big' $home9
    [IO.File]::WriteAllText((Join-Path $big 'src\many.rs'), ((0..39999 | ForEach-Object { "fn f$_() {}" }) -join "`n"))
    # A change with nothing to suggest, and more files than one report lists.
    $nocand = New-ChangeRepo 'nocand' $home9
    foreach ($n in 1..60) { Set-Content (Join-Path $nocand "extra$n.txt") 'untracked' }
    # Two areas with a call by name between them, so the map has name-match candidates.
    $null = New-Repo 'cand' $home9 -parent $extra
    $hook = Join-Path $Work 'hook-changes.log'
    [IO.File]::WriteAllText((Join-Path $chg '.git\hooks\post-index-change'), "#!/bin/sh`necho fired >> `"$($hook.Replace('\','/'))`"`n")
    $untouched = Snapshot $chg
    $userIndex = Index-State $chg

    @{ data_folder = $home9 } | ConvertTo-Json | Set-Content (Join-Path $data 'preference.json')
    $app = Start-App $null

    # --- graph proof ----------------------------------------------------------------------
    Select-Repo 'chg'
    Show-List
    $mapped = Wait-Until { if (Page-Eval "!!document.querySelector('.areas .row')") { $true } } 20
    Check 'control, proof : a healthy index shows no proof notice' ($mapped -and -not (Page-Eval "!!document.getElementById('proof-strip')"))
    Select-Repo 'proof'
    Check 'proof : the window says why relations are withheld' ([bool](Wait-Until { if ((Proof-Text) -match 'do not pass the current graph-proof check') { $true } })) (Proof-Text)
    Show-List
    $rows = Page-Eval "[...document.querySelectorAll('.areas .row')].map(r => r.innerText).join(' / ')"
    Check 'proof : areas stay listed, without relation counts' ($rows -match 'src' -and $rows -match 'definitions' -and $rows -notmatch 'proven in') ($rows -replace '\s+', ' ')
    Page-Eval "document.querySelector('.areas .row').click(); true" | Out-Null
    Side-Tab 'connections'
    $relations = Wait-Until { $t = Shown-Text '.overview .side'; if ($t -match 'Withheld') { $t } } 10
    Side-Tab 'details'
    $report = Shown-Text '.overview .side'
    Check 'proof : the panel withholds relations and names the proof' ($relations -match 'Withheld: graph_proof incompatible' -and $report -match 'graph_proof\s+incompatible') (("$relations $report") -replace '\s+', ' ')
    Check 'proof : the omission is listed' ((Body) -match 'graph_proof_incompatible')
    Shot '12-proof'
    # Without the repair contract the window has no button, and the fixture reindexes itself.
    $copied = 'riltra index --full --repo proof'
    if ($RepairContract) {
        # The block starts closed for a proof alone: its button can be focused once it is open.
        $null = Proof-Text
        $null = Page-Eval "document.querySelector('#proof-strip .command button').focus(); true"
        $copied = Check-Copy 'proof : the full reindex command is copied' $copied
    } else {
        Check 'proof : no command the core did not send' (-not (Page-Eval "!!document.querySelector('#proof-strip .command')"))
    }
    Set-Content (Join-Path $extra 'line.ps1') "Set-Alias riltra '$($core.Replace("'", "''"))'`n$copied`nexit `$LASTEXITCODE"
    $env:RILTRA_HOME = $home9
    $p = Start-Process pwsh -ArgumentList '-NoProfile', '-File', 'line.ps1' -WorkingDirectory $extra -Wait -PassThru -WindowStyle Hidden
    $env:RILTRA_HOME = $null
    Click 'reload'
    $healed = [bool](Wait-Until { if ((Page-Eval "!document.getElementById('proof-strip')") -and (Shown-Text '.overview .side') -match 'graph_proof\s+current') { $true } } 20)
    Check 'proof : after that command the proof is current' ($p.ExitCode -eq 0 -and $healed) "exit $($p.ExitCode)"
    # --- word search on an index without its word table -------------------------------------
    Select-Repo 'concept'
    Search-Dialog 'load' 'words'
    Check 'concept : the window shows the core message' (Wait-Text 'results' 'concept search table .* was never built') (Text 'results')
    $copied = 'riltra index --repo concept'
    if ($RepairContract) {
        $null = Page-Eval "document.querySelector('#results .command button').focus(); true"
        $copied = Check-Copy 'concept : the core rebuild command is copied' $copied
    } else {
        Check 'concept : no command the core did not send' (-not (Page-Eval "!!document.querySelector('#results .command')"))
    }
    Set-Content (Join-Path $extra 'line.ps1') "Set-Alias riltra '$($core.Replace("'", "''"))'`n$copied`nexit `$LASTEXITCODE"
    $env:RILTRA_HOME = $home9
    $p = Start-Process pwsh -ArgumentList '-NoProfile', '-File', 'line.ps1' -WorkingDirectory $extra -Wait -PassThru -WindowStyle Hidden
    $env:RILTRA_HOME = $null
    Click 'reload'
    $built = Has "document.getElementById('result-0') && /\(words\)/.test(document.getElementById('search-state')?.innerText ?? '')" 20
    Check 'concept : after that command the words search answers' ($p.ExitCode -eq 0 -and $built) "exit $($p.ExitCode)"
    Open-Row 'nav-overview'

    # From here on nothing may write to the data folder; the reindex above wrote by design.
    $stores = Snapshot $home9

    # --- name-match candidates stay hidden until asked --------------------------------------
    $env:RILTRA_HOME = $home9
    $map = & $core map --repo cand | ConvertFrom-Json
    $env:RILTRA_HOME = $null
    $link = @($map.candidate_links)[0]
    Check 'control, candidates : the report holds a name-match link' ($null -ne $link) "$($link.from) -> $($link.to)"
    Select-Repo 'cand'
    Show-List
    $null = Wait-Until { if (Page-Eval "!!document.querySelector('.areas .row[data-area=""$($link.from)""]')") { $true } } 20
    Page-Eval "document.querySelector('.areas .row[data-area=""$($link.from)""]').click(); true" | Out-Null
    Side-Tab 'connections'
    $side = Wait-Until { $t = Shown-Text '.overview .side'; if ($t -match 'Proven relations') { $t } } 10
    Check 'candidates : hidden by default' ($side -match 'Show name-match candidates' -and $side -notmatch 'name_matches \d')
    $null = Tab-To "e.type === 'checkbox'"
    Key 'Space'
    Check 'candidates : shown after asking, by keyboard' (Has "/name_matches \d/.test(document.querySelector('.overview .side').innerText)")

    # --- changes and test candidates, by keyboard ------------------------------------------
    Select-Repo 'chg'
    $null = Wait-Index 'Index: '
    Open-Changes
    Check 'changes : both reports load for scope all' (Wait-Reports 'scope all\s.*3 files') (Text 'changes-state')
    Check 'changes : freshness and load time are shown' ((Text 'changes-state') -match 'index_freshness: stale' -and (Text 'changes-state') -match 'loaded \d') (Text 'changes-state')
    $files = Text 'files'
    Check 'changes : touched definitions with caller edges or the reason' ($files -match 'load[\s\S]*inbound_edges 1' -and $files -match 'staged[\s\S]*callers: added') ($files -replace '\s+', ' ')
    Check 'changes : a file that is not analysed stays listed' ($files -match 'notes\.txt[\s\S]*symbols not-established[\s\S]*language-unsupported')
    $candidates = Text 'candidates-list'
    Check 'checks : a candidate with its basis and reason' ($candidates -match 'tests/lib_test\.rs' -and $candidates -match 'basis path-convention' -and $candidates -match 'same-stem') ($candidates -replace '\s+', ' ')
    Check 'checks : the disclaimer is shown in full' ((Text 'disclaimer') -match 'riltra ran no test.*project''s required checks still apply\.')
    # Coverage, limits, instructions and commands are in the right panel.
    Show-Panel
    Check 'checks : traversed of total definitions' ((Text 'traversed') -match 'traversed_definitions \d+ of total_definitions 2') (Text 'traversed')
    Check 'checks : coverage limits are listed' ((Text 'limits') -match 'file-not-analysed')
    $limits = Text 'limits'
    Check 'checks : a limit count and its paths are apart' ($limits -match '× \d+ \S' -and $limits -notmatch '× \d+[^\d\s]') ($limits -replace '\s+', ' ')
    $side = Shown-Text '.changes .side'
    Check 'checks : the project instruction is quoted with its line' ($side -match 'AGENTS\.md:\d+' -and $side -match 'cargo test')
    if ($RepairContract) {
        $null = Page-Eval "document.querySelector('.changes .side .command button').focus(); true"
        $null = Check-Copy 'checks : the command is copied, never run' 'riltra index --repo chg'
    } else {
        Check 'checks : no command the core did not send' (-not (Page-Eval "!!document.querySelector('.changes .side .command')"))
    }
    Shot '13-changes'

    Load-Scope 'staged'
    Check 'changes : scope staged' (Wait-Reports 'scope staged\s.*1 files') (Text 'changes-state')
    Load-Scope 'unstaged'
    Check 'changes : scope unstaged' (Wait-Reports 'scope unstaged\s.*2 files') (Text 'changes-state')
    Choose-Scope 'compare'
    $null = Tab-To "e.id === 'base'"
    $null = Page-Send 'Input.insertText' @{ text = 'start' }
    Key 'Enter'
    Check 'changes : scope compare with a base' (Wait-Reports 'scope compare start\s.*3 files') (Text 'changes-state')
    Page-Eval "(() => { const b = document.getElementById('base'); b.value = ''; b.dispatchEvent(new Event('input', { bubbles: true })); b.focus(); return true })()" | Out-Null
    $null = Page-Send 'Input.insertText' @{ text = 'no-such-ref' }
    Key 'Enter'
    Check 'changes : an unknown base is an error, not an empty list' (Wait-Text 'changes-state' 'unknown ref' 30) (Text 'changes-state')
    Load-Scope 'all'
    $null = Wait-Reports 'scope all\s'

    Check 'changes : Tab reaches a touched definition' (Tab-To "e.id === 'touched-0'") (Focused)
    Key 'Enter'
    Check 'changes : Enter opens that definition' (Has "document.activeElement.id === 'detail-title' && /src\/lib\.rs:1:/.test(document.activeElement.innerText)" 30) (Focused)
    Key 'ArrowLeft' 1
    Check 'changes owner task 3 : Back returns from the definition to Changes' (Has "document.activeElement.id === 'changes-title' && document.getElementById('touched-0')?.checkVisibility()" 30) (Focused)

    $scale = [W.V]::GetDpiForWindow($app.MainWindowHandle) / 96
    $null = [W.V]::SetWindowPos($app.MainWindowHandle, [IntPtr]::Zero, 20, 20, [int](1024 * $scale), [int](720 * $scale), 4)
    Start-Sleep -Milliseconds 500
    Open-Changes
    $null = Wait-Reports 'scope all\s'
    Check '1024x720 changes : panel closed, coverage limits show in the middle' (Has "(() => { const l = document.querySelector('.changes ul.when-closed'); return !!l?.checkVisibility() && l.innerText.includes('file-not-analysed') && !document.querySelector('.changes .side').checkVisibility() })()")
    No-SideScroll '1024x720 changes'
    $null = Tab-To "e.id === 'touched-0'"
    Key 'Enter'
    Check '1024x720 changes : the definition is the view that shows' (Has (Shown '#detail-title') 30)
    Open-Changes
    $before = [double](Page-Eval 'devicePixelRatio')
    $sent = Focus-App $app
    foreach ($step in 1..5) { $sent = (Press-Zoom $app 0xBB) -and $sent }
    $zoomed = [double](Page-Eval 'devicePixelRatio')
    Check 'changes zoom 200% : reached' ([math]::Abs($zoomed / $before - 2) -lt 0.05) (Size-Text)
    $null = Wait-Reports 'scope all\s'
    No-SideScroll 'zoom200 changes'
    Check 'changes zoom 200% : Tab reaches Load and a definition' ((Tab-To "e.id === 'load-changes'") -and (Tab-To "e.id === 'touched-0'")) (Focused)
    Shot '14-changes-zoom'
    $null = Press-Zoom $app 0x30

    Select-Repo 'nocand' 'changes'
    Check 'checks : an empty list says so, not that no test is needed' (Wait-Text 'no-candidates' '^\s*No test candidates returned\.\s*$' 40) (Text 'no-candidates')
    Check 'checks : the disclaimer stays with the empty list' ((Text 'disclaimer') -match 'empty or short list does not mean no test is needed')
    Check 'changes : a cut file list is said to be cut' ((Text 'changes-state') -match '60 files, list truncated') (Text 'changes-state')

    Select-Repo 'chgold' 'changes'
    Check 'changes, older schema : files stay, candidates are unavailable' (Wait-Text 'no-candidates' 'unavailable\. schema_outdated\.' 40) (Text 'no-candidates')
    Check 'changes, older schema : caller counts marked unavailable' ((Body) -match 'caller counts are not available' -and (Text 'files') -match 'callers: index-unavailable')
    Select-Repo 'chgnew' 'changes'
    Check 'changes, newer schema : candidates are unavailable' (Wait-Text 'no-candidates' 'unavailable\. schema_ahead\.' 40) (Text 'no-candidates')
    Show-Panel
    $side = Shown-Text '.changes .side'
    Check 'changes, newer schema : no reindex is offered' ($side -match 'Project instructions' -and $side -notmatch 'riltra index')

    # --- cancel, close and kill while Git reads the private copy of the index ----------------
    Select-Repo 'chg' 'changes'
    $null = Wait-Reports 'scope all\s' 40
    Set-Content (Join-Path $shimDir 'hold_env.txt') 'GIT_INDEX_FILE'
    Hold 45000
    Click 'reload'
    $procs = Wait-Git $app
    Check-Running 'changes cancel' $procs
    Check 'control, changes cancel : a private index copy exists while Git runs' ([bool](Wait-Until { if (Copies) { $true } } 10)) "$(@(Copies).Count) copies"
    Click 'cancel-checks'
    Click 'cancel-changes'
    Check 'changes cancel : shown as cancelled' (Wait-Text 'changes-state' 'Cancelled' 10) (Text 'changes-state')
    $null = Wait-Until { if (-not (Alive $procs) -and -not (Copies)) { $true } } 10
    Check 'changes cancel : sidecar and git stopped' (-not (Alive $procs))
    Check 'changes cancel : the index copy is removed' (-not (Copies))
    Check 'changes cancel : the repository index is untouched' ((Index-State $chg) -eq $userIndex)

    Click 'reload'
    $procs = Wait-Git $app
    Check-Running 'changes close' $procs
    $null = Wait-Until { if (Copies) { $true } } 10
    $had = @(Copies).Count
    $below = @(Tree $app.Id)
    $null = $app.CloseMainWindow()
    $null = Wait-Until { if (-not (Alive $below) -and -not (Copies)) { $true } } 30
    Check 'changes close : sidecar and git stopped' (-not (Alive $procs))
    Check 'changes close : no index copy left' ($had -gt 0 -and -not (Copies)) "had $had"

    Hold 0
    $app = Start-App $null
    Select-Repo 'chg'
    $null = Wait-Index 'Index: '
    Hold 45000
    Open-Changes
    $procs = Wait-Git $app
    Check-Running 'changes kill' $procs
    $null = Wait-Until { if (Copies) { $true } } 10
    $below = @(Tree $app.Id)
    Stop-Process -Id $app.Id -Force
    $null = Wait-Until { if (-not (Alive $below)) { $true } } 30
    $left = @(Copies).Count
    Check 'changes kill : sidecar and git stopped' (-not (Alive $procs))
    Check 'changes kill : the copy is left behind until the next start' ($left -gt 0) "$left copies"
    Hold 0
    Remove-Item (Join-Path $shimDir 'hold_env.txt')
    $app = Start-App $null
    Check 'changes kill : the next start removes the copy' ([bool](Wait-Until { if (-not (Copies)) { $true } } 15))

    # --- an answer larger than the app reads ------------------------------------------------
    Select-Repo 'big'
    $null = Wait-Index 'Index: ' 30
    Open-Changes
    Check 'payload : an oversize answer is refused by name' (Wait-Text 'changes-state' 'payload_too_large' 60) (Text 'changes-state')
    Note "payload : app working set after refusing: $([math]::Round((Get-Process -Id $app.Id).WorkingSet64 / 1MB)) MiB"
    Select-Repo 'chg' 'changes'
    Check 'payload : the next repository loads normally' (Wait-Reports 'scope all\s.*3 files' 40) (Text 'changes-state')
    Close-App $app

    $moved = @(Changed $untouched (Snapshot $chg))
    Check 'changes : source, .git and index of the repository unchanged' ($untouched.Count -gt 5 -and $moved.Count -eq 0) "$($untouched.Count) files; changed: $($moved -join ' ')"
    Check 'changes : post-index-change hook never ran' (-not (Test-Path $hook))
    $after = Snapshot $home9
    $all = @(Changed $stores $after)
    $companions = @($all | Where-Object { $_ -match '\.db-(wal|shm)$' })
    $written = @($all | Where-Object { $_ -notmatch '\.db-(wal|shm)$' })
    Note "changes : WAL/SHM changes in the data folder: $($companions.Count)"
    $population = @($stores.Keys | Where-Object { $_ -match 'registry\.json$|\\index\\[^\\]+\.db$' })
    Check 'changes : registry and index databases unchanged' ($population.Count -ge 7 -and $written.Count -eq 0) "$($population.Count) stores; changed: $($written -join ' ')"
}
