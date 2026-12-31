param([string]$Folder, [switch]$Signed)
$ErrorActionPreference = 'Stop'
$version = (Get-Content Cargo.toml | Select-String '^version\s*=\s*"([\d.]+)"$').Matches[0].Groups[1].Value
if (!$version -or ($env:GITHUB_REF_TYPE -eq 'tag' -and $env:GITHUB_REF_NAME -ne "v$version")) { throw 'Version mismatch' }
foreach ($name in 'reforged.exe','reforged-cli.exe') {
    $file = Get-Item (Join-Path $Folder $name)
    $v = $file.VersionInfo
    if ($v.ProductName -ne 'ComicRack Reforged' -or $v.ProductVersion -ne $version -or $v.FileVersion -ne $version -or $v.OriginalFilename -ne $name) { throw "Incorrect metadata on $name" }
    if ($Signed) {
        $sig = Get-AuthenticodeSignature $file.FullName
        if ($sig.Status -ne 'Valid' -or !$sig.TimeStamperCertificate -or $sig.SignerCertificate.GetNameInfo('SimpleName',$false) -ne 'SignPath Foundation') { throw "Invalid publisher, timestamp or signature for $name" }
    }
    Write-Host "$name $version OK"
}
