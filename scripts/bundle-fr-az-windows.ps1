# The player includes its scripts, device definitions and notices.
# The CI artifact is a transport wrapper around this single executable.
param(
    [string]$Binary = 'target/release/opendj-tablet.exe',
    [string]$Destination = 'dist/FR-AZ'
)
$ErrorActionPreference = 'Stop'

# Check PE32+, AMD64 and the main thread stack before distributing it.
$stream = [IO.File]::OpenRead((Resolve-Path -LiteralPath $Binary).Path)
try {
    $header = [byte[]]::new(4096)
    if ($stream.Read($header, 0, $header.Length) -ne $header.Length) {
        throw 'Short Windows executable'
    }
} finally {
    $stream.Dispose()
}
$pe = [BitConverter]::ToInt32($header, 0x3C)
if ([BitConverter]::ToUInt32($header, $pe) -ne 0x4550 -or
    [BitConverter]::ToUInt16($header, $pe + 4) -ne 0x8664 -or
    [BitConverter]::ToUInt16($header, $pe + 24) -ne 0x20b -or
    [BitConverter]::ToUInt64($header, $pe + 24 + 72) -lt 8MB) {
    throw 'Expected an x64 Windows executable with at least 8 MB of stack'
}

# Never include residue from a previous build.
if (Test-Path -LiteralPath $Destination) {
    throw "Use an empty staging path. $Destination already exists."
}
$dest = (New-Item -ItemType Directory -Path $Destination).FullName
Copy-Item -LiteralPath $Binary -Destination "$dest/FR-AZ.exe"
Get-FileHash -Algorithm SHA256 -LiteralPath "$dest/FR-AZ.exe"
