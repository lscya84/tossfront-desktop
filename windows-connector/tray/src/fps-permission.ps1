$ErrorActionPreference = 'Stop'
$member = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
if ($member -notmatch '^S-1-\d+(?:-\d+)+$') { exit 1 }

# Pass only the original user's SID to the approved elevated process.
# The approving administrator can be a different account.
$script = @'
$ErrorActionPreference = 'Stop'
try {
    $group = [System.Security.Principal.SecurityIdentifier]'S-1-5-32-559'
    $member = '__MEMBER_SID__'
    if (-not (Get-LocalGroupMember -SID $group | Where-Object { $_.SID.Value -eq $member })) {
        Add-LocalGroupMember -SID $group -Member $member
    }
    if (-not (Get-LocalGroupMember -SID $group | Where-Object { $_.SID.Value -eq $member })) { exit 1 }
    exit 0
} catch { exit 1 }
'@
$encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes($script.Replace('__MEMBER_SID__', $member)))
try {
    $process = Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -Verb RunAs -ArgumentList '-NoProfile', '-NonInteractive', '-EncodedCommand', $encoded -Wait -PassThru
    exit $process.ExitCode
} catch {
    if ($_.Exception.NativeErrorCode -eq 1223 -or $_.Exception.InnerException.NativeErrorCode -eq 1223) { exit 2 }
    exit 1
}
