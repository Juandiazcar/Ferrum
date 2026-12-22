# Ferrum shell integration for PowerShell 5.1 and 7 (FR-SESS-005): OSC 7 reports the working
# directory and OSC 133 marks prompt (A), input (B), output (C, with PSReadLine) and the exit
# status (D). Ferrum loads this file with `-NoExit -Command`, after the user's profile, and never
# edits it.

$global:__FerrumEsc = [char]27
$global:__FerrumBel = [char]7
$global:__FerrumUserPrompt = $function:prompt
$global:__FerrumUserReadLine = $null
# Whether a command ran since the last prompt. Without PSReadLine every line counts as one.
$global:__FerrumRan = $false
$global:__FerrumIsNew = $true

# The file URI of a directory. `System.Uri` keeps what looks escaped already (`a%41` would be
# reported as `aA`), so each name is escaped on its own; a drive (`C:`) stays as it is.
function global:__FerrumUri([string]$path, [char]$separator) {
    $names = foreach ($name in $path.Split($separator)) {
        if ($separator -eq '\' -and $name -match '^[A-Za-z]:$') { $name }
        else { [System.Uri]::EscapeDataString($name) }
    }
    $uri = $names -join '/'
    if ($uri.StartsWith('//')) { "file:$uri" } # a network share: its server is the host
    elseif ($uri.StartsWith('/')) { "file://$uri" }
    else { "file:///$uri" }
}

function global:prompt {
    $succeeded = $?
    # The user's strict mode would refuse a variable no program has set yet. It ends with this
    # function.
    Set-StrictMode -Off
    $exitCode = $global:LASTEXITCODE
    if ($global:__FerrumIsNew) {
        # This script is the first entry of the history: only the user's commands belong there.
        $global:__FerrumIsNew = $false
        Get-History | Where-Object CommandLine -Like '*__FerrumIsNew*' |
            ForEach-Object { Clear-History -Id $_.Id }
    }
    $e = $global:__FerrumEsc
    $b = $global:__FerrumBel
    $marks = ""
    if ($global:__FerrumRan) {
        $status = if ($succeeded) { 0 } elseif ($exitCode) { $exitCode } else { 1 }
        $marks += "$e]133;D;$status$b"
    }
    $global:__FerrumRan = $null -eq $global:__FerrumUserReadLine
    if ($PWD.Provider.Name -eq "FileSystem") {
        $marks += "$e]7;$(__FerrumUri $PWD.ProviderPath ([System.IO.Path]::DirectorySeparatorChar))$b"
    }
    # The user's prompt sees the status of the last command: an ignored error sets `$?` to false.
    if (-not $succeeded) { Write-Error "status" -ErrorAction Ignore }
    $userPrompt = & $global:__FerrumUserPrompt
    if ("$userPrompt" -eq "") { $userPrompt = "PS>" } # as PowerShell does
    $global:LASTEXITCODE = $exitCode
    "$marks$e]133;A$b$userPrompt$e]133;B$b"
}

# Reads each line through the function PSReadLine (or the user) defined, so key bindings stay as
# they are, and marks the start of the output.
if ((Get-Module PSReadLine) -and (Test-Path Function:\PSConsoleHostReadLine)) {
    $global:__FerrumUserReadLine = $function:PSConsoleHostReadLine
    function global:PSConsoleHostReadLine {
        $line = & $global:__FerrumUserReadLine
        if (-not [string]::IsNullOrWhiteSpace($line)) {
            $global:__FerrumRan = $true
            [Console]::Write("$($global:__FerrumEsc)]133;C$($global:__FerrumBel)")
        }
        $line
    }
}
