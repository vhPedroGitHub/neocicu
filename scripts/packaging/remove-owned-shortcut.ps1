$ErrorActionPreference = "Stop"

Add-Type -TypeDefinition @"
using System;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

public static class NeocicuOwnedPath
{
    const uint GENERIC_READ = 0x80000000;
    const uint GENERIC_WRITE = 0x40000000;
    const uint DELETE = 0x00010000;
    const uint FILE_READ_ATTRIBUTES = 0x00000080;
    const uint FILE_SHARE_READ = 0x00000001;
    const uint FILE_SHARE_WRITE = 0x00000002;
    const uint OPEN_EXISTING = 3;
    const uint CREATE_NEW = 1;
    const uint FILE_FLAG_BACKUP_SEMANTICS = 0x02000000;
    const uint FILE_FLAG_OPEN_REPARSE_POINT = 0x00200000;
    const uint FILE_ATTRIBUTE_DIRECTORY = 0x00000010;
    const uint FILE_ATTRIBUTE_REPARSE_POINT = 0x00000400;
    const int FileDispositionInfo = 4;
    const uint DUPLICATE_SAME_ACCESS = 0x00000002;

    [StructLayout(LayoutKind.Sequential)]
    public struct HandleInfo
    {
        public uint Attributes;
        public uint CreationLow, CreationHigh;
        public uint AccessLow, AccessHigh;
        public uint WriteLow, WriteHigh;
        public uint VolumeSerial, SizeHigh, SizeLow, Links, IndexHigh, IndexLow;
    }

    [StructLayout(LayoutKind.Sequential)]
    struct DispositionInfo
    {
        [MarshalAs(UnmanagedType.Bool)] public bool DeleteFile;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern SafeFileHandle CreateFileW(string path, uint access, uint share,
        IntPtr security, uint creation, uint flags, IntPtr template);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool GetFileInformationByHandle(SafeFileHandle handle, out HandleInfo info);
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    static extern uint GetFinalPathNameByHandleW(SafeFileHandle handle, StringBuilder path, uint size, uint flags);
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool SetFileInformationByHandle(SafeFileHandle handle, int infoClass,
        ref DispositionInfo info, uint size);
    [DllImport("kernel32.dll")]
    static extern IntPtr GetCurrentProcess();
    [DllImport("kernel32.dll", SetLastError = true)]
    static extern bool DuplicateHandle(IntPtr sourceProcess, SafeFileHandle source,
        IntPtr targetProcess, out IntPtr target, uint access, bool inherit, uint options);

    public static SafeFileHandle OpenDirectory(string path)
    {
        // Do not share writes or deletes: while this handle is held, the
        // directory cannot be renamed/replaced and directory entries cannot
        // be modified by another opener requesting write access.
        return CreateFileW(path, FILE_READ_ATTRIBUTES | DELETE, FILE_SHARE_READ,
            IntPtr.Zero, OPEN_EXISTING, FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT, IntPtr.Zero);
    }

    public static SafeFileHandle OpenFileForDelete(string path)
    {
        return CreateFileW(path, GENERIC_READ | DELETE, FILE_SHARE_READ,
            IntPtr.Zero, OPEN_EXISTING, FILE_FLAG_OPEN_REPARSE_POINT, IntPtr.Zero);
    }

    public static SafeFileHandle CreateNewFile(string path)
    {
        return CreateFileW(path, GENERIC_WRITE, 0, IntPtr.Zero, CREATE_NEW,
            FILE_FLAG_OPEN_REPARSE_POINT, IntPtr.Zero);
    }

    public static HandleInfo Info(SafeFileHandle handle)
    {
        HandleInfo info;
        if (!GetFileInformationByHandle(handle, out info))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return info;
    }

    public static string FinalPath(SafeFileHandle handle)
    {
        StringBuilder path = new StringBuilder(32768);
        uint size = GetFinalPathNameByHandleW(handle, path, (uint)path.Capacity, 0);
        if (size == 0 || size >= path.Capacity)
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return path.ToString();
    }

    public static SafeFileHandle DuplicateForRead(SafeFileHandle handle)
    {
        IntPtr copy;
        if (!DuplicateHandle(GetCurrentProcess(), handle, GetCurrentProcess(),
            out copy, 0, false, DUPLICATE_SAME_ACCESS))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
        return new SafeFileHandle(copy, true);
    }

    public static void DeleteByHandle(SafeFileHandle handle)
    {
        DispositionInfo info = new DispositionInfo { DeleteFile = true };
        if (!SetFileInformationByHandle(handle, FileDispositionInfo, ref info,
            (uint)Marshal.SizeOf(typeof(DispositionInfo))))
            throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
    }
}
"@

function Assert-ValidHandle([Microsoft.Win32.SafeHandles.SafeFileHandle] $Handle, [string] $Description) {
    if ($null -eq $Handle -or $Handle.IsInvalid) {
        $code = [Runtime.InteropServices.Marshal]::GetLastWin32Error()
        throw "$Description could not be safely opened (Win32 error $code)."
    }
}

function Assert-ContainedFile($Handle, [string] $Name, [string] $CanonicalRoot) {
    $info = [NeocicuOwnedPath]::Info($Handle)
    if (($info.Attributes -band 0x400) -ne 0 -or ($info.Attributes -band 0x10) -ne 0) {
        throw "Refusing reparse-point or directory at install file '$Name'."
    }
    if ($info.Links -ne 1) {
        throw "Refusing multiply-linked install file '$Name'."
    }
    $expected = $CanonicalRoot.TrimEnd('\') + '\' + $Name
    if (-not [StringComparer]::OrdinalIgnoreCase.Equals([NeocicuOwnedPath]::FinalPath($Handle), $expected)) {
        throw "Install file '$Name' resolves outside the expected install directory."
    }
}

function Read-HandleText($Handle, [Text.Encoding] $Encoding) {
    $duplicate = [NeocicuOwnedPath]::DuplicateForRead($Handle)
    try {
        $stream = [IO.FileStream]::new($duplicate, [IO.FileAccess]::Read)
        $reader = [IO.StreamReader]::new($stream, $Encoding, $true)
        try { return $reader.ReadToEnd() }
        finally { $reader.Dispose() }
    }
    finally {
        if (-not $duplicate.IsClosed) { $duplicate.Dispose() }
    }
}

function Get-HandleDigest($Handle) {
    $duplicate = [NeocicuOwnedPath]::DuplicateForRead($Handle)
    try {
        $stream = [IO.FileStream]::new($duplicate, [IO.FileAccess]::Read)
        $sha = [Security.Cryptography.SHA256]::Create()
        try {
            $bytes = $sha.ComputeHash($stream)
            return ([BitConverter]::ToString($bytes).Replace("-", "")).ToLowerInvariant()
        }
        finally {
            $sha.Dispose()
            $stream.Dispose()
        }
    }
    finally {
        if (-not $duplicate.IsClosed) { $duplicate.Dispose() }
    }
}

function Write-NewFile([string] $Path, [byte[]] $Bytes) {
    $handle = [NeocicuOwnedPath]::CreateNewFile($Path)
    Assert-ValidHandle $handle "New marker file"
    try {
        $stream = [IO.FileStream]::new($handle, [IO.FileAccess]::Write)
        try { $stream.Write($Bytes, 0, $Bytes.Length); $stream.Flush($true) }
        finally { $stream.Dispose() }
    }
    finally {
        if (-not $handle.IsClosed) { $handle.Dispose() }
    }
}

function Invoke-Install {
    $installDir = [Environment]::GetEnvironmentVariable("NEOCICU_INSTALL_DIR")
    $shortcutPath = [Environment]::GetEnvironmentVariable("NEOCICU_SHORTCUT_PATH")
    $shortcutMarker = [Environment]::GetEnvironmentVariable("NEOCICU_SHORTCUT_MARKER")
    $rootMarker = [Environment]::GetEnvironmentVariable("NEOCICU_ROOT_MARKER")
    $expectedTarget = Join-Path $installDir "neocicu.exe"
    $root = [NeocicuOwnedPath]::OpenDirectory($installDir)
    Assert-ValidHandle $root "New install directory"
    try {
        $rootInfo = [NeocicuOwnedPath]::Info($root)
        if (($rootInfo.Attributes -band 0x10) -eq 0 -or ($rootInfo.Attributes -band 0x400) -ne 0) {
            throw "Install directory is not a new regular directory."
        }
        $canonicalRoot = [NeocicuOwnedPath]::FinalPath($root)
        Write-NewFile $rootMarker ([Text.Encoding]::Unicode.GetBytes($canonicalRoot))
    }
    finally { $root.Dispose() }

    $menuDir = [IO.Path]::GetDirectoryName($shortcutPath)
    $menu = [NeocicuOwnedPath]::OpenDirectory($menuDir)
    Assert-ValidHandle $menu "Neocicu Start Menu directory"
    $temporaryLink = Join-Path $menuDir (".neocicu-" + [Guid]::NewGuid().ToString("N") + ".lnk")
    $shell = $null
    $link = $null
    try {
        $shell = New-Object -ComObject WScript.Shell
        $link = $shell.CreateShortcut($temporaryLink)
        $link.TargetPath = $expectedTarget
        $link.WorkingDirectory = $installDir
        $link.Save()
        $digest = (Get-FileHash -LiteralPath $temporaryLink -Algorithm SHA256).Hash.ToLowerInvariant()
        Write-NewFile $shortcutMarker ([Text.Encoding]::ASCII.GetBytes($digest))
        [IO.File]::Move($temporaryLink, $shortcutPath)
    }
    finally {
        if ($null -ne $link) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($link) }
        if ($null -ne $shell) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell) }
        if ([IO.File]::Exists($temporaryLink)) { [IO.File]::Delete($temporaryLink) }
        $menu.Dispose()
    }
}

function Invoke-Uninstall {
    $installDir = [Environment]::GetEnvironmentVariable("NEOCICU_INSTALL_DIR")
    $shortcutPath = [Environment]::GetEnvironmentVariable("NEOCICU_SHORTCUT_PATH")
    $rootMarkerName = ".neocicu-install-root"
    $rootMarker = Join-Path $installDir $rootMarkerName
    $root = [NeocicuOwnedPath]::OpenDirectory($installDir)
    Assert-ValidHandle $root "Install directory"
    $handles = @{}
    $menu = $null
    $shortcut = $null
    try {
        $rootInfo = [NeocicuOwnedPath]::Info($root)
        if (($rootInfo.Attributes -band 0x10) -eq 0 -or ($rootInfo.Attributes -band 0x400) -ne 0) {
            throw "Refusing to uninstall through an install-directory reparse point."
        }
        $canonicalRoot = [NeocicuOwnedPath]::FinalPath($root)

        $rootMarkHandle = [NeocicuOwnedPath]::OpenFileForDelete($rootMarker)
        Assert-ValidHandle $rootMarkHandle "Install-root ownership marker"
        Assert-ContainedFile $rootMarkHandle $rootMarkerName $canonicalRoot
        $handles[$rootMarkerName] = $rootMarkHandle
        $recordedRoot = Read-HandleText $rootMarkHandle ([Text.Encoding]::Unicode)
        if (-not [StringComparer]::OrdinalIgnoreCase.Equals($recordedRoot.Trim(), $canonicalRoot)) {
            throw "Install path no longer resolves to its recorded directory."
        }

        $known = @("neocicu.exe", "neocicu-cli.exe", "neocicu-mcp.exe",
            "LICENSE", "README.md", ".neocicu-shortcut.sha256")
        foreach ($name in $known) {
            $path = Join-Path $installDir $name
            if ([IO.Directory]::Exists($path)) { throw "Refusing unexpected directory at known install file '$name'." }
            if (-not [IO.File]::Exists($path)) { continue }
            $handle = [NeocicuOwnedPath]::OpenFileForDelete($path)
            Assert-ValidHandle $handle "Install file '$name'"
            Assert-ContainedFile $handle $name $canonicalRoot
            $handles[$name] = $handle
        }
        $uninstallerName = "uninstall.exe"
        $uninstallerPath = Join-Path $installDir $uninstallerName
        $uninstaller = [NeocicuOwnedPath]::OpenFileForDelete($uninstallerPath)
        Assert-ValidHandle $uninstaller "Installed uninstaller"
        Assert-ContainedFile $uninstaller $uninstallerName $canonicalRoot
        $handles[$uninstallerName] = $uninstaller

        # Preflight every target before the first delete. The file and parent
        # handles deny write/delete sharing, so verified names cannot be swapped.
        $ownedShortcut = $false
        $menuDir = [IO.Path]::GetDirectoryName($shortcutPath)
        if ([IO.Directory]::Exists($menuDir)) {
            $menu = [NeocicuOwnedPath]::OpenDirectory($menuDir)
            Assert-ValidHandle $menu "Start Menu directory"
            $menuInfo = [NeocicuOwnedPath]::Info($menu)
            if (($menuInfo.Attributes -band 0x10) -eq 0 -or ($menuInfo.Attributes -band 0x400) -ne 0) {
                throw "Refusing to inspect a Start Menu reparse point."
            }
            $menuRoot = [NeocicuOwnedPath]::FinalPath($menu)
            if ([IO.File]::Exists($shortcutPath)) {
                $shortcut = [NeocicuOwnedPath]::OpenFileForDelete($shortcutPath)
                Assert-ValidHandle $shortcut "Start Menu shortcut"
                Assert-ContainedFile $shortcut "Neocicu.lnk" $menuRoot
                if ($handles.ContainsKey(".neocicu-shortcut.sha256")) {
                    $expectedDigest = Read-HandleText $handles[".neocicu-shortcut.sha256"] ([Text.Encoding]::ASCII)
                    $actualDigest = Get-HandleDigest $shortcut
                    if ($expectedDigest.Trim().ToLowerInvariant() -eq $actualDigest) {
                        $shell = New-Object -ComObject WScript.Shell
                        try {
                            $link = $shell.CreateShortcut($shortcutPath)
                            $ownedShortcut = [StringComparer]::OrdinalIgnoreCase.Equals(
                                [IO.Path]::GetFullPath($link.TargetPath),
                                [IO.Path]::GetFullPath((Join-Path $installDir "neocicu.exe")))
                        }
                        finally {
                            if ($null -ne $link) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($link) }
                            if ($null -ne $shell) { [void][Runtime.InteropServices.Marshal]::FinalReleaseComObject($shell) }
                        }
                    }
                }
            }
        }

        if ($ownedShortcut) {
            [NeocicuOwnedPath]::DeleteByHandle($shortcut)
            $shortcut.Dispose()
            $shortcut = $null
        }
        if ($null -ne $menu -and @(Get-ChildItem -LiteralPath $menuDir -Force).Count -eq 0) {
            # Remove only this exact, locked directory handle and only while it
            # is empty; a concurrent or unrelated entry makes this fail closed.
            try { [NeocicuOwnedPath]::DeleteByHandle($menu) } catch {}
        }
        # Remove every validated child, including the on-disk NSIS uninstaller,
        # through its held handle. Close each child before marking the directory
        # itself for deletion, while retaining the exclusive root handle.
        foreach ($name in @("uninstall.exe", ".neocicu-shortcut.sha256",
                "neocicu.exe", "neocicu-cli.exe", "neocicu-mcp.exe",
                "LICENSE", "README.md", $rootMarkerName)) {
            if ($handles.ContainsKey($name)) {
                $handle = $handles[$name]
                [NeocicuOwnedPath]::DeleteByHandle($handle)
                $handle.Dispose()
                [void]$handles.Remove($name)
            }
        }
        # Non-recursive, handle-based final cleanup: this fails closed if any
        # unknown entry remains, and no name-based operation follows it.
        [NeocicuOwnedPath]::DeleteByHandle($root)
    }
    finally {
        if ($null -ne $shortcut) { $shortcut.Dispose() }
        if ($null -ne $menu) { $menu.Dispose() }
        foreach ($handle in $handles.Values) { $handle.Dispose() }
        $root.Dispose()
    }
}

try {
    $mode = [Environment]::GetEnvironmentVariable("NEOCICU_MODE")
    if ($mode -eq "Install") { Invoke-Install; exit 0 }
    if ($mode -eq "Uninstall") { Invoke-Uninstall; exit 0 }
    throw "Missing or invalid operation mode."
}
catch {
    [Console]::Error.WriteLine($_.Exception.Message)
    exit 1
}
