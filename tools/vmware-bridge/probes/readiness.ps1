$windowsVersion = Get-ItemProperty -LiteralPath "HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion"

Write-Output "username=$env:USERNAME"
Write-Output "computer=$env:COMPUTERNAME"
Write-Output "windows_build=$($windowsVersion.CurrentBuildNumber)"
Write-Output "culture=$((Get-Culture).Name)"
Write-Output "vmware_tools=$((Get-Service -Name VMTools).Status)"
