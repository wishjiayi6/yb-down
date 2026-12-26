$ErrorActionPreference = "Stop"

function Split-IdentifierWords {
    param([string]$Name)

    if ([string]::IsNullOrWhiteSpace($Name)) {
        return @()
    }

    $normalized = $Name -replace '([a-z0-9])([A-Z])', '$1 $2'
    $normalized = $normalized -replace '[_\-]+', ' '
    return $normalized.Split(' ', [System.StringSplitOptions]::RemoveEmptyEntries) |
        ForEach-Object { $_.ToLowerInvariant() }
}

function Join-IdentifierText {
    param([string]$Name)

    $words = Split-IdentifierWords $Name
    if ($words.Count -eq 0) {
        return $Name
    }
    return ($words -join "")
}

function Get-DocComment {
    param(
        [string]$Kind,
        [string]$Name
    )

    $label = Join-IdentifierText $Name
    switch ($Kind) {
        "struct" { return "/// Describes the purpose of ${label} data." }
        "enum" { return "/// Describes the states represented by ${label}." }
        "fn" {
            if ($Name -match '^(get|load|fetch|read|probe|find)') {
                return "/// Retrieves ${label} related information."
            }
            if ($Name -match '^(build|create|spawn|start|prepare)') {
                return "/// Builds or starts ${label} related work."
            }
            if ($Name -match '^(update|save|set|refresh|persist|register)') {
                return "/// Updates ${label} related state."
            }
            if ($Name -match '^(parse|deserialize|extract|split|normalize|sanitize|format|convert)') {
                return "/// Parses or converts ${label} related content."
            }
            if ($Name -match '^(append|configure|resolve|choose|compute|match|handle|emit|validate|ensure)') {
                return "/// Handles ${label} related logic."
            }
            if ($Name -match '^(cancel|pause|resume|remove|clear|delete|kill|open|download|install)') {
                return "/// Performs ${label} related operations."
            }
            return "/// Handles ${label} related logic."
        }
        default { return $null }
    }
}

function Get-ItemInfo {
    param([string]$Line)

    if ($Line -match '^\s*(?:pub(?:\([^)]*\))?\s+)?struct\s+([A-Za-z_][A-Za-z0-9_]*)\b') {
        return @{ kind = "struct"; name = $Matches[1] }
    }
    if ($Line -match '^\s*(?:pub(?:\([^)]*\))?\s+)?enum\s+([A-Za-z_][A-Za-z0-9_]*)\b') {
        return @{ kind = "enum"; name = $Matches[1] }
    }
    if ($Line -match '^\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?(?:const\s+)?(?:unsafe\s+)?fn\s+([A-Za-z_][A-Za-z0-9_]*)\b') {
        return @{ kind = "fn"; name = $Matches[1] }
    }
    return $null
}

function Add-DocCommentsToFile {
    param([string]$Path)

    $lines = [System.Collections.Generic.List[string]]::new()
    foreach ($line in [System.IO.File]::ReadAllLines($Path)) {
        [void]$lines.Add($line)
    }

    $insertions = @{}
    for ($i = 0; $i -lt $lines.Count; $i++) {
        $info = Get-ItemInfo $lines[$i]
        if ($null -eq $info) {
            continue
        }

        $insertAt = $i
        while ($insertAt -gt 0 -and $lines[$insertAt - 1].TrimStart().StartsWith("#[")) {
            $insertAt--
        }

        if ($insertAt -gt 0) {
            $previous = $lines[$insertAt - 1].TrimStart()
            if ($previous.StartsWith("///") -or $previous.StartsWith("//!")) {
                continue
            }
        }

        if ($insertions.ContainsKey($insertAt)) {
            continue
        }

        $comment = Get-DocComment -Kind $info.kind -Name $info.name
        if ($null -ne $comment) {
            $insertions[$insertAt] = $comment
        }
    }

    if ($insertions.Count -eq 0) {
        return
    }

    $output = [System.Collections.Generic.List[string]]::new()
    for ($i = 0; $i -lt $lines.Count; $i++) {
        if ($insertions.ContainsKey($i)) {
            [void]$output.Add($insertions[$i])
        }
        [void]$output.Add($lines[$i])
    }

    $content = [string]::Join([Environment]::NewLine, $output)
    if (-not $content.EndsWith([Environment]::NewLine)) {
        $content += [Environment]::NewLine
    }

    $utf8 = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllText($Path, $content, $utf8)
}

$root = Resolve-Path "."
$targets = @(
    (Join-Path $root "src-tauri\\build.rs")
    (Join-Path $root "src-tauri\\src\\lib.rs")
    (Join-Path $root "src-tauri\\src\\main.rs")
)
$targets += Get-ChildItem -Path (Join-Path $root "src-tauri\\src\\app") -Filter *.rs | Select-Object -ExpandProperty FullName

foreach ($target in $targets) {
    Add-DocCommentsToFile -Path $target
}
