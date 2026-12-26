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
        "struct" { return "/// 用于承载${label}相关数据。" }
        "enum" { return "/// 用于表示${label}相关状态。" }
        "fn" {
            if ($Name -match '^(get|load|fetch|read|probe|find)') {
                return "/// 用于获取${label}相关信息。"
            }
            if ($Name -match '^(build|create|spawn|start|prepare)') {
                return "/// 用于构建或启动${label}相关流程。"
            }
            if ($Name -match '^(update|save|set|refresh|persist|register)') {
                return "/// 用于更新${label}相关状态。"
            }
            if ($Name -match '^(parse|deserialize|extract|split|normalize|sanitize|format|convert)') {
                return "/// 用于解析或转换${label}相关内容。"
            }
            if ($Name -match '^(append|configure|resolve|choose|compute|match|handle|emit|validate|ensure)') {
                return "/// 用于处理${label}相关逻辑。"
            }
            if ($Name -match '^(cancel|pause|resume|remove|clear|delete|kill|open|download|install)') {
                return "/// 用于执行${label}相关操作。"
            }
            return "/// 用于处理${label}相关逻辑。"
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
    [System.IO.File]::WriteAllText($Path, $content, New-Object System.Text.UTF8Encoding($false))
}

$root = Resolve-Path "."
$targets = @(
    (Join-Path $root "src-tauri\build.rs")
    (Join-Path $root "src-tauri\src\lib.rs")
    (Join-Path $root "src-tauri\src\main.rs")
)
$targets += Get-ChildItem -Path (Join-Path $root "src-tauri\src\app") -Filter *.rs | Select-Object -ExpandProperty FullName

foreach ($target in $targets) {
    Add-DocCommentsToFile -Path $target
}
