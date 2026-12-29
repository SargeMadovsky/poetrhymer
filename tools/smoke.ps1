# Run from the project root. Only the disposable copy may replace itself.
[CmdletBinding()]
param(
    [string]$Dictionary = 'Rhymes 3',
    [switch]$Light,
    [string]$VerseFont,
    [string]$InterfaceFont,
    [string]$ReadingVerse,
    [string]$ReadingInterface,
    [switch]$DyslexicVerse,
    [switch]$DyslexicInterface,
    [string[]]$Cases = @('files', 'dictionary-cache', 'rhymes-list@1', 'rhymes-pages', 'rhymes-compact@1.25', 'preview@1.5',
        'formatter', 'stress', 'meter', 'navigation', 'stanzas', 'history', 'restart',
        'cover', 'rhythm', 'rhythm-cover', 'rhythm-words', 'rhythm-cover-stress@1', 'rhythm-popup@1', 'rhythm-narrow@1.25',
        'rhythm-cover-words', 'rhythm-cover-words-wide', 'rhythm-cover-words-narrow@1.5',
        'rhythm-columns', 'rhythm-cover-columns', 'rhythm-cover-columns-wide', 'rhythm-cover-columns-narrow@1.5',
        'rhymes-keyboard@1', 'stress-keyboard@1', 'focus', 'focus-stress@1', 'focus-meter@1.25', 'stress-clean@1',
        'menu-pinned@1', 'rhymes-no-exact@1', 'rhymes-manual@1.25', 'meter-keyboard@1', 'find-keyboard@1',
        'find-history@1', 'find-dictionary@1', 'fonts@1')
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$previousDictionary = $env:POETRHYMER_TEST_DICTIONARY
$previousReadingVerse = $env:POETRHYMER_TEST_READING_VERSE
$previousReadingUI = $env:POETRHYMER_TEST_READING_UI
$previousScale = $env:POETRHYMER_TEST_SCALE
$previousLight = $env:POETRHYMER_TEST_LIGHT
$previousVerse = $env:POETRHYMER_TEST_VERSE_FONT
$previousInterface = $env:POETRHYMER_TEST_UI_FONT
$previousODVerse = $env:POETRHYMER_TEST_OD_VERSE
$previousODUI = $env:POETRHYMER_TEST_OD_UI
$testCache = $null
Push-Location -LiteralPath $root
try {
    $env:POETRHYMER_TEST_LIGHT = if ($Light) { '1' } else { $null }
    $env:POETRHYMER_TEST_VERSE_FONT = if ($VerseFont) { $VerseFont } else { $null }
    $env:POETRHYMER_TEST_UI_FONT = if ($InterfaceFont) { $InterfaceFont } else { $null }
    $env:POETRHYMER_TEST_READING_VERSE = if ($ReadingVerse) { $ReadingVerse } else { $null }
    $env:POETRHYMER_TEST_READING_UI = if ($ReadingInterface) { $ReadingInterface } else { $null }
    $env:POETRHYMER_TEST_OD_VERSE = if ($DyslexicVerse) { '1' } else { $null }
    $env:POETRHYMER_TEST_OD_UI = if ($DyslexicInterface) { '1' } else { $null }
    $env:POETRHYMER_TEST_DICTIONARY = (Resolve-Path -LiteralPath $Dictionary).Path
    if (!(Test-Path -LiteralPath (Join-Path $Dictionary 'rus_rhymes.dic') -PathType Leaf)) {
        throw 'Missing rus_rhymes.dic'
    }
    cargo build --locked --profile diagnostics --features smoke
    if ($LASTEXITCODE) { throw 'Diagnostic build failed' }
    $out = Join-Path $root ('tmp\smoke-' + [guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory -Path $out | Out-Null
    $testCache = Join-Path $out 'tmp\smoke-test\cache\rhymes-v4.cache'
    Write-Output $out
    $exe = Join-Path $out 'Poetrhymer.exe'
    Copy-Item -LiteralPath 'target\diagnostics\poetrhymer.exe' -Destination $exe
    New-Item -ItemType File -Path "$out\.restart-sandbox" | Out-Null
    foreach ($case in $Cases) {
        if ($case -notmatch '^([a-z-]+)(?:@(1|1\.25|1\.5))?$') { throw "Invalid case $case" }
        $mode = $Matches[1]
        if ($mode -notin @('files', 'dictionary-cache', 'rhymes-list', 'rhymes-pages', 'rhymes-compact', 'preview', 'formatter',
                'cover', 'rhythm', 'rhythm-cover', 'rhythm-words', 'rhythm-stress', 'rhythm-popup', 'rhythm-narrow',
                'rhythm-cover-words', 'rhythm-cover-words-wide', 'rhythm-cover-words-narrow', 'rhythm-cover-words-stress', 'rhythm-words-narrow', 'rhythm-cover-stress', 'rhythm-cover-narrow',
                'rhythm-columns', 'rhythm-columns-stress', 'rhythm-columns-narrow', 'rhythm-cover-columns', 'rhythm-cover-columns-wide',
                'rhythm-cover-columns-hover', 'rhythm-cover-columns-stress', 'rhythm-cover-columns-narrow',
                'stress', 'stress-dictionary', 'meter', 'navigation', 'stanzas', 'history',
                'restart', 'rhymes-syllables', 'updates', 'menu', 'rhymes-keyboard', 'stress-keyboard',
                'meter-keyboard', 'find-keyboard', 'find-history', 'find-dictionary',
                'focus', 'focus-stress', 'focus-meter', 'stress-clean', 'stress-help',
                'columns-stress', 'columns-meter', 'columns-wide', 'fonts', 'font-list', 'rhymes-loading',
                'menu-pinned', 'rhymes-no-exact', 'rhymes-manual')) { throw "Unknown mode $mode" }
        $env:POETRHYMER_TEST_SCALE = $Matches[2]
        $report = if ($mode -eq 'restart') { "$out\restart-result.txt" } else { "$out\tmp\smoke-test\result.txt" }
        $stamp = [datetime]::UtcNow
        $proc = Start-Process -FilePath $exe -WorkingDirectory $out -WindowStyle Hidden -PassThru -ArgumentList @('--smoke-test', "--smoke-$mode")
        if (!$proc.WaitForExit(100000)) { throw "Timeout in $case (PID $($proc.Id))" }
        if ($proc.ExitCode) { throw "$case exited with $($proc.ExitCode)" }
        # Restart delegates its final assertion to the replacement process.
        $result = $null
        $deadline = [datetime]::UtcNow.AddSeconds(15)
        do {
            if ((Test-Path -LiteralPath $report) -and (Get-Item -LiteralPath $report).LastWriteTimeUtc -ge $stamp) {
                $result = Get-Content -LiteralPath $report -Raw -Encoding UTF8
                if ($result) { break }
            }
            Start-Sleep -Milliseconds 100
        } while ([datetime]::UtcNow -lt $deadline)
        if (!$result -or !$result.StartsWith('PASS')) { throw "Failure in $case - $result" }
        Write-Output "$case - $result"
        Copy-Item -LiteralPath $report -Destination (Join-Path $out "$case.txt")
        if ($mode -notin @('files','restart')) {
            $png = "$out\tmp\smoke-test\prototype.png"
            if ((Get-Item -LiteralPath $png).LastWriteTimeUtc -lt $stamp) { throw "Missing screenshot for $case" }
            Copy-Item -LiteralPath $png -Destination (Join-Path $out "$case.png")
        }
    }
} finally {
    $env:POETRHYMER_TEST_READING_VERSE = $previousReadingVerse
    $env:POETRHYMER_TEST_READING_UI = $previousReadingUI
    $env:POETRHYMER_TEST_SCALE = $previousScale
    $env:POETRHYMER_TEST_LIGHT = $previousLight
    $env:POETRHYMER_TEST_VERSE_FONT = $previousVerse
    $env:POETRHYMER_TEST_UI_FONT = $previousInterface
    $env:POETRHYMER_TEST_OD_VERSE = $previousODVerse
    $env:POETRHYMER_TEST_OD_UI = $previousODUI
    $env:POETRHYMER_TEST_DICTIONARY = $previousDictionary
    Pop-Location
    # Do not retain the local dictionary in the test reports directory.
    if ($testCache -and (Test-Path -LiteralPath $testCache -PathType Leaf)) {
        Remove-Item -LiteralPath $testCache -Force
    }
}
