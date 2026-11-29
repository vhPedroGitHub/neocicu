param(
    [Parameter(Mandatory = $true)]
    [ValidateSet("Install", "Uninstall")]
    [string] $Mode,
    [Parameter(Mandatory = $true)]
    [string] $ShortcutPath,
    [Parameter(Mandatory = $true)]
    [string] $ExpectedTarget,
    [Parameter(Mandatory = $true)]
    [string] $MarkerPath
)

$ErrorActionPreference = "Stop"
$comparer = [StringComparer]::OrdinalIgnoreCase

function Get-NormalizedPath([string] $Path) {
    return [IO.Path]::GetFullPath($Path)
}

if ($Mode -eq "Install") {
    if ([IO.File]::Exists($ShortcutPath) -or [IO.Directory]::Exists($ShortcutPath)) {
        throw "Refusing to replace a preexisting Start Menu link."
    }

    $temporaryLink = Join-Path ([IO.Path]::GetDirectoryName($ShortcutPath)) (".neocicu-" + [Guid]::NewGuid().ToString("N") + ".lnk")
    $temporaryMarker = $MarkerPath + "." + [Guid]::NewGuid().ToString("N") + ".tmp"
    try {
        $shell = New-Object -ComObject WScript.Shell
        $link = $shell.CreateShortcut($temporaryLink)
        $link.TargetPath = $ExpectedTarget
        $link.WorkingDirectory = [IO.Path]::GetDirectoryName($ExpectedTarget)
        $link.Save()

        # File.Move without overwrite fails atomically if another file appeared.
        [IO.File]::Move($temporaryLink, $ShortcutPath)
        $digest = (Get-FileHash -LiteralPath $ShortcutPath -Algorithm SHA256).Hash.ToLowerInvariant()
        [IO.File]::WriteAllText($temporaryMarker, $digest, [Text.Encoding]::ASCII)
        [IO.File]::Move($temporaryMarker, $MarkerPath)
    }
    finally {
        if ([IO.File]::Exists($temporaryLink)) { [IO.File]::Delete($temporaryLink) }
        if ([IO.File]::Exists($temporaryMarker)) { [IO.File]::Delete($temporaryMarker) }
    }
    exit 0
}

if (-not [IO.File]::Exists($ShortcutPath) -or -not [IO.File]::Exists($MarkerPath)) {
    exit 0
}

try {
    $expectedDigest = [IO.File]::ReadAllText($MarkerPath).Trim().ToLowerInvariant()
    if ($expectedDigest -notmatch '^[0-9a-f]{64}$') { exit 0 }
    $actualDigest = (Get-FileHash -LiteralPath $ShortcutPath -Algorithm SHA256).Hash.ToLowerInvariant()
    if ($actualDigest -ne $expectedDigest) { exit 0 }

    $shell = New-Object -ComObject WScript.Shell
    $link = $shell.CreateShortcut($ShortcutPath)
    if (-not $comparer.Equals((Get-NormalizedPath $link.TargetPath), (Get-NormalizedPath $ExpectedTarget))) {
        exit 0
    }
    [IO.File]::Delete($ShortcutPath)
}
catch {
    # An unreadable/replaced link is not ours to remove. Keep uninstall bounded.
    exit 0
}

exit 0
